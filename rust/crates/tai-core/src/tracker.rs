//! Background tracking: polls the foreground window once a second, feeds the
//! [`session::Engine`] and writes finished segments to the database.
//!
//! Polling (instead of the C# WinEvent hook + timers + events) keeps one owner of
//! all state on one thread: no races between "app changed", "timer fired" and
//! "went to sleep" callbacks, which caused most of the old counting bugs.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use chrono::{Local, NaiveDateTime};
use parking_lot::{Mutex, RwLock};

use crate::app_names::{same_name, Names, Who};
use crate::config::{Config, Link};
use crate::db::Db;
use crate::presence::Live;
use crate::health::{Engine as HealthEngine, Fired as HealthFired, Signals as HealthSignals};
use crate::filter::Filter;
use crate::live::{LiveNow, RunTracker};
use crate::pending::{Pending, Write};
use crate::reminders::{Fired, Notice};
use crate::session::{Engine, Observation, Observed, Segment, State, TitleSpan, SUSPEND_GAP_SECS};
use crate::web_gate::WebGate;
#[cfg(windows)]
use crate::session::{PadWatch, SAMPLE_FROM_MS};

/// What the tracker is doing right now (for the UI).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub state: State,
    pub process: Option<String>,
}

/// Status-change callback, see [`Shared::on_status`].
pub type StatusHook = Box<dyn Fn(&Status) + Send + Sync>;
/// Browser-extension signal callback (`"sleep"` / `"wake"`), see [`Shared::on_web`].
pub type WebHook = Box<dyn Fn(&'static str) + Send + Sync>;
/// A usage reminder fired, see [`Shared::on_reminder`].
pub type ReminderHook = Box<dyn Fn(Notice) + Send + Sync>;

/// Shared, live-updatable tracking context.
pub struct Shared {
    pub db: Arc<Db>,
    pub data_dir: PathBuf,
    pub config: RwLock<Config>,
    pub filter: RwLock<Filter>,
    pub status: Mutex<Status>,
    /// 摄像头在座检测的共享状态（跟踪线程读、摄像头线程写）；线程本身由外壳按开关启停。
    pub presence: Arc<Live>,
    /// 健康提醒状态机（`health.rs`）：跟踪线程每秒推进，外壳命令读日志 / 写「稍后再说」。
    /// 与下面的 `reminders`（主仓库的「使用时长提醒」）是两件事。
    pub health: Mutex<HealthEngine>,
    /// 健康提醒要说时的回调（外壳负责开窗或发系统通知）。在跟踪线程里执行，别做重活。
    pub on_health: Mutex<Option<Box<dyn Fn(&HealthFired) + Send + Sync>>>,
    /// Recording paused by the user. Runtime only: not persisted, a restart records again.
    paused: AtomicBool,
    /// When the current pause began (None while recording). Browser records are cut here even before the tracker's
    /// next tick opens the web gate, so time from before the pause is kept.
    pub(crate) paused_at: Mutex<Option<NaiveDateTime>>,
    /// Called after segments are written (UI refresh hook).
    pub on_update: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
    /// Called from the tracker thread whenever [`Status`] changes (state or process).
    pub on_status: Mutex<Option<StatusHook>>,
    /// Called from the tracker thread with `"sleep"` when counting stops (Away / Locked / Paused) and `"wake"` when
    /// it resumes; a suspend gap while counting sends both. The shell forwards them to the browser extensions.
    pub on_web: Mutex<Option<WebHook>>,
    /// Called from the tracker or an extension thread for each reminder that fires; the shell shows the notification.
    pub on_reminder: Mutex<Option<ReminderHook>>,
    /// The reminders that fired today; None until first needed (then read from disk).
    pub(crate) reminders_fired: Mutex<Option<Fired>>,
    /// See `web_gate.rs`.
    pub(crate) web_gate: Mutex<WebGate>,
    /// Website icons that were tried, see [`crate::webserver::want_icon`].
    pub(crate) icons_tried: Arc<Mutex<HashMap<String, std::time::Instant>>>,
    /// See `pending.rs`.
    pub(crate) pending: Mutex<Pending>,
    /// Since when writing fails. Apart from `pending`, which is locked for as long as a write takes.
    pub(crate) failing_since: Mutex<Option<std::time::Instant>>,
    /// For the taskbar timer, see `live.rs`.
    pub(crate) live: Mutex<LiveNow>,
    /// Odd while the tracker writes: the database and `live` do not fit together then.
    pub(crate) live_seq: AtomicU64,
}

impl Shared {
    pub fn new(db: Arc<Db>, data_dir: PathBuf, config: Config) -> Arc<Self> {
        let filter = Filter::new(&config.behavior);
        db.set_stats_filter(config.stats_filter());
        Arc::new(Self {
            db,
            data_dir,
            config: RwLock::new(config),
            filter: RwLock::new(filter),
            status: Mutex::new(Status { state: State::Idle, process: None }),
            presence: Live::new(),
            health: Mutex::new(HealthEngine::default()),
            on_health: Mutex::new(None),
            paused: AtomicBool::new(false),
            paused_at: Mutex::new(None),
            on_update: Mutex::new(None),
            on_status: Mutex::new(None),
            on_web: Mutex::new(None),
            on_reminder: Mutex::new(None),
            reminders_fired: Mutex::new(None),
            web_gate: Mutex::default(),
            icons_tried: Arc::default(),
            pending: Mutex::default(),
            failing_since: Mutex::new(None),
            live: Mutex::new(LiveNow { state: State::Idle, tick: now(), run: None }),
            live_seq: AtomicU64::new(0),
        })
    }

    /// 推进健康提醒状态机（每秒一次）。功能关掉时也走一遍，好把内部计数清零。
    pub fn tick_health(&self, obs: &Observation, state: State, now: NaiveDateTime) -> Vec<HealthFired> {
        #[cfg(windows)]
        let (last_key_ms, tick_ms, hook_on) = {
            let s = crate::win::key_stats();
            (s.last_key_ms(), crate::win::tick_ms(), s.is_watching())
        };
        #[cfg(not(windows))]
        let (last_key_ms, tick_ms, hook_on) = (0u64, 0u64, false);
        let sig = HealthSignals {
            app: obs.foreground.as_ref().filter(|f| f.trackable).map(|f| f.process.clone()),
            idle_ms: obs.idle_ms,
            away: matches!(state, State::Away),
            locked: obs.locked,
            paused: obs.paused,
            present: if obs.presence_absent { Some(false) } else { None },
            last_key_ms,
            tick_ms,
            hook_on,
        };
        let cfg = self.config.read();
        self.health.lock().tick(&cfg.health, now, &sig)
    }

    /// Pause or resume recording. The tracker notices within ~100 ms: on pause it closes
    /// the open session at that tick, on resume it starts a fresh session.
    /// Returns whether the flag changed.
    pub fn set_paused(&self, paused: bool) -> bool {
        self.set_paused_at(paused, now())
    }

    pub(crate) fn set_paused_at(&self, paused: bool, at: NaiveDateTime) -> bool {
        let mut since = self.paused_at.lock();
        let changed = self.paused.swap(paused, Ordering::SeqCst) != paused;
        if changed {
            *since = paused.then_some(at);
        }
        changed
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }

    pub fn status(&self) -> Status {
        self.status.lock().clone()
    }

    /// Store a new status; fires `on_status` only when it differs from the old one.
    fn publish_status(&self, st: Status) {
        let old = {
            let mut cur = self.status.lock();
            if *cur == st {
                return;
            }
            std::mem::replace(&mut *cur, st.clone())
        };
        if old.state != st.state {
            log_transition(&old, &st);
        }
        if let Some(f) = self.on_status.lock().as_ref() {
            f(&st);
        }
    }

    /// The tracker thread ended on its own (seen by the shell's watchdog): show [`State::Error`] instead of the last
    /// state the dead thread published.
    pub fn mark_tracker_dead(&self) {
        *self.live.lock() = LiveNow { state: State::Error, tick: now(), run: None };
        self.publish_status(Status { state: State::Error, process: None });
    }

    /// Replace the config and rebuild the filter (and the statistics rule when it changed).
    pub fn set_config(&self, c: Config) {
        let stats_changed = {
            let old = self.config.read();
            old.general.hide_ignored_in_stats != c.general.hide_ignored_in_stats
                || old.behavior.ignore_process_list != c.behavior.ignore_process_list
        };
        if stats_changed {
            self.db.set_stats_filter(c.stats_filter());
        }
        *self.filter.write() = Filter::new(&c.behavior);
        *self.config.write() = c;
    }

    pub fn icons_dir(&self) -> PathBuf {
        self.data_dir.join("AppIcons")
    }

    fn notify(&self) {
        if let Some(f) = self.on_update.lock().as_ref() {
            f();
        }
    }
}

pub struct Tracker {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Tracker {
    /// Start the tracking thread. A panic inside one tick is caught and logged; the loop keeps going (see
    /// [`FAILS_BEFORE_ERROR`]).
    pub fn start(shared: Arc<Shared>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let s2 = stop.clone();
        // Before the thread runs: an extension can be faster.
        shared.hold_pages();
        let handle = std::thread::Builder::new()
            .name("tai-tracker".into())
            .spawn(move || run(shared, s2))
            .expect("spawn tracker");
        Self { stop, handle: Some(handle) }
    }

    /// False once the thread has ended (it only ends on [`Tracker::stop`], unless something outside a tick panicked).
    pub fn is_alive(&self) -> bool {
        self.handle.as_ref().is_some_and(|h| !h.is_finished())
    }

    /// Stop and flush the open session.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for Tracker {
    fn drop(&mut self) {
        self.stop();
    }
}

fn now() -> NaiveDateTime {
    // Whole seconds keep stored durations integral and stable.
    let n = Local::now().naive_local();
    n - chrono::Duration::nanoseconds(n.and_utc().timestamp_subsec_nanos() as i64)
}

/// Log a tracking state change: info when it involves Away / Locked / Paused / Error (rare), debug for the frequent
/// Idle <-> Tracking flips.
fn log_transition(old: &Status, new: &Status) {
    let quiet = |s: State| matches!(s, State::Idle | State::Tracking);
    let level = if quiet(old.state) && quiet(new.state) { log::Level::Debug } else { log::Level::Info };
    log::log!(level, "tracking state: {:?} -> {:?}{}", old.state, new.state, new.process.as_deref().map(|p| format!(" ({p})")).unwrap_or_default());
}

/// When the shell's watchdog may restart a tracker thread that ended on its own: right away the first time, then
/// after 1 min and every 5 min, so a thread that dies on every start (a broken audio stack, COM setup) does not
/// restart and log every 10 s. A tracker that stayed up for [`RestartBackoff::STABLE`] starts the sequence over.
#[derive(Debug, Default)]
pub struct RestartBackoff {
    /// Restarts in the current sequence.
    pub restarts: u32,
    last: Option<std::time::Instant>,
}

impl RestartBackoff {
    /// Up this long after a restart = healthy again.
    pub const STABLE: Duration = Duration::from_secs(600);
    const WAIT: [Duration; 3] = [Duration::ZERO, Duration::from_secs(60), Duration::from_secs(300)];

    /// Whether to restart a dead tracker at `now`; counts the restart when it says yes.
    pub fn should_restart(&mut self, now: std::time::Instant) -> bool {
        if let Some(last) = self.last {
            let wait = Self::WAIT[(self.restarts as usize).min(Self::WAIT.len() - 1)];
            if now.duration_since(last) < wait {
                return false;
            }
        }
        self.restarts += 1;
        self.last = Some(now);
        true
    }

    /// The tracker is alive at `now`: forget the sequence once it has been up for [`RestartBackoff::STABLE`].
    pub fn alive(&mut self, now: std::time::Instant) {
        if self.last.is_some_and(|l| now.duration_since(l) >= Self::STABLE) {
            *self = Self::default();
        }
    }
}

/// Consecutive failed (panicking) ticks after which the tracker publishes [`State::Error`] and starts over with a
/// fresh session engine. A single failure is only logged.
pub const FAILS_BEFORE_ERROR: u32 = 3;

/// Reads the machine state for one tick.
#[cfg(windows)]
struct OsProbe {
    audio: crate::win::AudioMeter,
    pads: PadWatch,
    titles: crate::titles::TitleCleaner,
    /// File descriptions by path.
    descriptions: std::collections::HashMap<String, String>,
    /// See [`crate::win::registered_browsers`]; read again for every new process in `known`, it may have just been
    /// installed.
    browsers: HashSet<String>,
    known: HashSet<String>,
}

#[cfg(windows)]
impl OsProbe {
    fn new() -> Self {
        Self {
            audio: crate::win::AudioMeter::new(),
            pads: PadWatch::new(),
            titles: Default::default(),
            descriptions: Default::default(),
            browsers: Default::default(),
            known: Default::default(),
        }
    }

    /// The cleaned title of the window in front, None for a browser.
    fn title(&mut self, f: &crate::win::ForegroundApp) -> Option<crate::titles::WindowTitle> {
        let key = crate::filter::process_key(&f.process);
        if self.known.insert(key.clone()) {
            self.browsers = crate::win::registered_browsers();
        }
        if self.browsers.contains(&key) {
            return None;
        }
        if !self.descriptions.contains_key(&f.exe_path) {
            self.descriptions.insert(f.exe_path.clone(), crate::win::file_description(&f.exe_path));
        }
        Some(self.titles.clean(&f.process, &self.descriptions[&f.exe_path], &crate::win::window_title(f.hwnd)))
    }

    fn observe(&mut self, shared: &Shared, t: NaiveDateTime, paused: bool, sleep_watch: bool) -> Observation {
        let away_ms = shared.config.read().behavior.away_ms();
        let input_idle = crate::win::idle_millis();
        // Gamepads are polled only without keyboard / mouse input and only when it matters (#99).
        let idle = if paused || !sleep_watch {
            input_idle
        } else {
            self.pads.idle_ms(crate::win::tick_millis(), input_idle, crate::win::gamepad_state)
        };
        // While paused nothing is recorded, so skip the window/filter/audio work.
        let locked = crate::win::is_session_locked();
        let fg = if paused {
            None
        } else {
            // The filter is not held while the database is asked.
            let front = crate::win::foreground_app(&shared.filter.read());
            front.map(|f| {
                let to = if f.is_system { None } else { shared.db.leads_to(&f.process) };
                let to = to.as_ref().map(|(name, path)| (name.as_str(), path.as_str()));
                let (trackable, with_title) = {
                    let filter = shared.filter.read();
                    let trackable = !f.is_system && filter.counts(&f.process, &f.exe_path, to);
                    (trackable, trackable && filter.records_title(&f.process) && to.is_none_or(|t| filter.records_title(t.0)))
                };
                let title = if with_title { self.title(&f) } else { None };
                Observed { process: f.process, exe_path: f.exe_path, trackable, title }
            })
        };
        // Only sample audio / full-screen state when it matters (idle for a while): both are system calls.
        let idle_long = !paused && sleep_watch && idle >= away_ms.min(SAMPLE_FROM_MS);
        // 我们的旁路：空闲一会儿之后请摄像头看一眼，标定区域里没人就提前按离座处理。
        // 关掉功能、锁屏、暂停或已离座时永远是 false，统计规则与不用摄像头时一致。
        let cfg = shared.config.read();
        let absent = shared.presence.observe(
            &cfg.presence,
            idle,
            locked || paused || !sleep_watch,
            shared.status.lock().state == State::Away,
        );
        drop(cfg);
        Observation {
            now: t,
            foreground: fg,
            idle_ms: idle,
            locked,
            audio_playing: idle_long && self.audio.is_playing(),
            sleep_watch,
            paused,
            fullscreen: idle_long && crate::win::is_d3d_fullscreen(),
            presence_absent: absent,
        }
    }
}

#[cfg(not(windows))]
struct OsProbe;

#[cfg(not(windows))]
impl OsProbe {
    fn new() -> Self {
        Self
    }

    fn observe(&mut self, _: &Shared, t: NaiveDateTime, paused: bool, sleep_watch: bool) -> Observation {
        Observation { now: t, foreground: None, idle_ms: 0, locked: false, audio_playing: false, sleep_watch, paused, fullscreen: false, presence_absent: false }
    }
}

fn run(shared: Arc<Shared>, stop: Arc<AtomicBool>) {
    #[cfg(windows)]
    crate::win::com_init();
    log::info!("tracker started");
    match shared.db.repair_titles() {
        Ok(0) => {}
        Ok(n) => log::info!("{n} window title row(s) without app time removed"),
        Err(e) => log::error!("repair window titles: {e:#}"),
    }
    let mut probe = OsProbe::new();
    run_loop(&shared, &stop, Duration::from_secs(1), |sh, t, paused, sleep_watch| probe.observe(sh, t, paused, sleep_watch));
    log::info!("tracker stopped");
}

/// A longer gap is always taken for a suspend: the computer can go to sleep while a tick waits for the database.
const HELD_UP_MAX_SECS: i64 = 120;

/// The tick comes `gap_secs` after the last one because that one took so long (`work`; the database was locked), not
/// because the computer slept.
fn held_up(gap_secs: i64, work: Duration) -> bool {
    gap_secs > SUSPEND_GAP_SECS && gap_secs <= HELD_UP_MAX_SECS && work.as_secs() as i64 + SUSPEND_GAP_SECS >= gap_secs
}

/// The tracking loop: one tick every `every` (sooner on stop or a pause toggle). Each tick runs under
/// `catch_unwind`, so a panic (a weird window, a bad row, a bug) costs that tick instead of silently ending all
/// recording (L2). After [`FAILS_BEFORE_ERROR`] failures in a row the status becomes [`State::Error`] and the engine
/// starts over; the next good tick publishes the normal status again.
fn run_loop(
    shared: &Shared,
    stop: &AtomicBool,
    every: Duration,
    mut observe: impl FnMut(&Shared, NaiveDateTime, bool, bool) -> Observation,
) {
    let mut engine = Engine::new();
    let mut runs = RunTracker::default();
    // Apps whose metadata/icon was refreshed today (C# refreshed once per day too).
    let mut refreshed: HashSet<String> = HashSet::new();
    // Storing an app failed: not again before this tick.
    let mut retry_app: Option<NaiveDateTime> = None;
    // The last tick, and how long it took.
    let mut last: Option<NaiveDateTime> = None;
    let mut work = Duration::ZERO;
    let mut refreshed_day = now().date();
    let mut fails: u32 = 0;

    while !stop.load(Ordering::SeqCst) {
        let paused = shared.is_paused();
        let started = std::time::Instant::now();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let t = now();
            if t.date() != refreshed_day {
                refreshed.clear();
                refreshed_day = t.date();
            }
            let (sleep_watch, away_ms) = {
                let c = shared.config.read();
                (c.behavior.is_sleep_watch, c.behavior.away_ms())
            };
            // Applied live: a changed away time counts from the next tick.
            engine.set_away_ms(away_ms);
            let gap = last.replace(t).map_or(0, |t0| (t - t0).num_seconds());
            if held_up(gap, work) {
                engine.next_is_late();
                log::warn!("tracker held up for {gap} s");
            }
            let obs = observe(shared, t, paused, sleep_watch);

            if let Some(f) = &obs.foreground {
                shared.saw_in_front(t, &f.process);
            }
            if let Some(f) = obs.foreground.as_ref().filter(|f| f.trackable) {
                if !refreshed.contains(&f.process) && retry_app.is_none_or(|at| t >= at) {
                    // Marked first: if this panics, the next tick goes on without it.
                    refreshed.insert(f.process.clone());
                    retry_app = None;
                    if !ensure_app(shared, &f.process, &f.exe_path) {
                        refreshed.remove(&f.process);
                        retry_app = Some(t + chrono::Duration::seconds(30));
                    }
                }
            }

            let segs = engine.tick(&obs);
            // 健康提醒：用同一次观察结果推进状态机（功能关掉时什么都不做）。
            let fired = shared.tick_health(&obs, engine.state(), t);
            if let Some((from, to)) = engine.last_gap() {
                log::info!("suspend gap: {from} -> {to} ({} min)", (to - from).num_minutes());
            }
            // Before the write, which can take a while.
            if !fired.is_empty() {
                let hook = shared.on_health.lock();
                if let Some(hook) = hook.as_ref() {
                    for f in &fired {
                        hook(f);
                    }
                }
            }
            shared.update_web_gate(t, engine.asleep_since(), engine.last_gap());
            commit(shared, &mut runs, t, Ticked::of(&mut engine, segs));
            // Now, not `t`: records came in while the write took its time.
            shared.write_settled_pages(now(), engine.settled());
            // Not while paused: the page resumes only from the paused state.
            shared.publish_status(if !paused && shared.writes_failing() {
                Status { state: State::Error, process: None }
            } else {
                Status { state: engine.state(), process: engine.current_process().map(str::to_owned) }
            });
        }));
        work = started.elapsed();
        match result {
            Ok(()) => {
                if fails > 0 {
                    log::info!("tracker tick ok again after {fails} failed tick(s)");
                }
                fails = 0;
            }
            Err(p) => {
                fails += 1;
                // The panic hook has logged the details (throttled); keep this short and rare.
                if fails == 1 || fails == FAILS_BEFORE_ERROR || fails % 600 == 0 {
                    log::error!("tracker tick failed ({fails} in a row): {}", crate::diag::panic_text(p.as_ref()));
                }
                if fails == FAILS_BEFORE_ERROR {
                    // Save what the old engine holds, then start over.
                    let last = Ticked { state: State::Error, ..finish(&mut engine) };
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| commit(shared, &mut runs, now(), last)));
                    engine = Engine::new();
                    engine.set_away_ms(shared.config.read().behavior.away_ms());
                    refreshed.clear();
                    shared.publish_status(Status { state: State::Error, process: None });
                    log::error!("tracker keeps failing: status set to error, session restarted");
                }
            }
        }

        // Sleep, but wake promptly on stop or on a pause/resume toggle, so the session is closed (or restarted) at
        // the moment the user clicked.
        let slice = every.min(Duration::from_millis(100));
        let mut slept = Duration::ZERO;
        while slept < every {
            if stop.load(Ordering::SeqCst) || shared.is_paused() != paused {
                break;
            }
            std::thread::sleep(slice);
            slept += slice;
        }
    }
    let last = finish(&mut engine);
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| commit(shared, &mut runs, now(), last))).is_err() {
        log::error!("tracker: final write failed");
    }
    shared.write_all_pages();
    shared.write_waiting();
}

/// Everything the engine still holds; nothing when it panics.
fn finish(engine: &mut Engine) -> Ticked<'static> {
    let (segs, titles) =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (engine.finish(now()), engine.take_titles()))).unwrap_or_default();
    Ticked { segs, titles, open: None, state: State::Idle, gap: false }
}

/// Create or refresh the app row (description, path, icon). False when the database could not be read or written.
fn ensure_app(shared: &Shared, process: &str, exe: &str) -> bool {
    // Its time goes to another app, whose row says what that one is.
    if shared.db.leads_to(process).is_some() {
        return true;
    }
    #[cfg(windows)]
    let description = crate::win::file_description(exe);
    #[cfg(not(windows))]
    let description = String::new();

    let icon_name = icon_file_name(process, &description);
    let rel = format!("AppIcons\\{icon_name}");
    let abs = shared.icons_dir().join(&icon_name);
    #[cfg(windows)]
    let icon = if abs.exists() {
        rel
    } else if exe.is_empty() {
        // Path unreadable (protected process, #99): keep the default icon, retry when a path shows up.
        String::new()
    } else if crate::win::extract_icon_png(exe, &abs) {
        log::debug!("icon extracted for {process}");
        rel
    } else {
        log::warn!("icon extraction failed for {process} ({exe})");
        String::new()
    };
    #[cfg(not(windows))]
    let icon = { let _ = (&abs, &rel); String::new() };

    let db = &shared.db;
    let result = (|| -> anyhow::Result<()> {
        let known = db.app_by_name(process)?.is_some();
        let app = db.ensure_app(process, &description, exe, &icon)?;
        if !known {
            log::info!("new app: {process} ({exe})");
        }
        // An unreadable path (#99) never wipes a path recorded before.
        let differs = |new: &str, old: &str| !new.is_empty() && new != old;
        // Merged into another app a moment ago, or that could not be read above: that one stays as it is.
        let own = same_name(&app.name, process);
        if own && (differs(&description, &app.description) || differs(exe, &app.file) || differs(&icon, &app.icon_file)) {
            db.set_app_meta(app.id, &description, exe, &icon)?;
        }
        Ok(())
    })();
    if let Err(e) = &result {
        log::error!("ensure_app {process}: {e:#}");
    }
    result.is_ok()
}

/// Same naming rule as the C# `Iconer`, so existing `AppIcons` files are reused.
pub fn icon_file_name(process: &str, description: &str) -> String {
    let mut s: String = format!("{process}{description}").chars().filter(|c| !c.is_whitespace()).collect();
    s.retain(|c| !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '\'' | '<' | '>' | '|'));
    format!("{s}.png")
}

/// What one tick of the engine gave. Titles can come without segments, see [`Engine::take_titles`].
pub(crate) struct Ticked<'a> {
    segs: Vec<Segment>,
    titles: Vec<TitleSpan>,
    /// See [`Engine::open_from`].
    open: Option<(&'a str, NaiveDateTime)>,
    state: State,
    /// The computer slept before this tick.
    gap: bool,
}

impl<'a> Ticked<'a> {
    pub(crate) fn of(engine: &'a mut Engine, segs: Vec<Segment>) -> Self {
        let titles = engine.take_titles();
        Self { segs, titles, open: engine.open_from(), state: engine.state(), gap: engine.last_gap().is_some() }
    }
}

/// While it lives, [`Shared::live_seq`] is odd. Dropped without `done` (a write panicked): there are no live numbers
/// until the next tick.
pub(crate) struct LiveGuard<'a> {
    shared: &'a Shared,
    done: bool,
}

impl<'a> LiveGuard<'a> {
    pub(crate) fn new(shared: &'a Shared) -> Self {
        shared.live_seq.fetch_add(1, Ordering::SeqCst);
        Self { shared, done: false }
    }
}

impl Drop for LiveGuard<'_> {
    fn drop(&mut self) {
        if !self.done {
            self.shared.live.lock().run = None;
        }
        self.shared.live_seq.fetch_add(1, Ordering::SeqCst);
    }
}

/// Store what a tick gave and publish the live numbers, also when it gave nothing to store.
pub(crate) fn commit(shared: &Shared, runs: &mut RunTracker, t: NaiveDateTime, tick: Ticked) {
    // before the write, so the current use stays right when that fails
    let run = runs.feed(t, &tick.segs, tick.open, tick.state, tick.gap, &shared.db.names());
    let waiting = shared.has_pending();
    let some = !tick.segs.is_empty() || !tick.titles.is_empty();
    let written = {
        let mut guard = LiveGuard::new(shared);
        let written = (some || waiting) && record(shared, tick.segs, tick.titles);
        *shared.live.lock() = LiveNow { state: tick.state, tick: t, run };
        guard.done = true;
        written
    };
    // Both read the database: not when it is stuck, each would wait for it once more.
    if written {
        shared.check_reminders();
        shared.notify();
    }
}

/// The other apps in the link groups of `process` that are running, each once. A group is a list of apps, whatever name
/// they are written with; `running` gives the names of all processes in lower case.
fn linked(links: &[Link], names: &Names, process: &str, mut running: impl FnMut() -> HashSet<String>) -> Vec<String> {
    let me = names.who(process);
    let mut on: Option<HashSet<String>> = None;
    let mut out: Vec<(Who, String)> = Vec::new();
    for link in links {
        let mut apps: Vec<(Who, &String)> = Vec::new();
        for p in link.process_list.iter().filter(|p| !p.is_empty()) {
            let who = names.who(p);
            if apps.iter().all(|a| a.0 != who) {
                apps.push((who, p));
            }
        }
        if apps.len() < 2 || apps.iter().all(|a| a.0 != me) {
            continue;
        }
        let on = on.get_or_insert_with(&mut running);
        for (who, listed) in apps {
            if who == me || out.iter().any(|o| o.0 == who) {
                continue;
            }
            let (runs, name) = match &who {
                Who::App(id) => {
                    let own = names.of(*id).unwrap_or_default();
                    let mut all = names.aliases.iter().filter(|a| a.1 == *id).map(|a| a.0.as_str()).chain([own]);
                    (all.any(|n| on.contains(&n.to_lowercase())), own.to_string())
                }
                Who::Name(n) => (on.contains(n), listed.clone()),
            };
            if runs {
                out.push((who, name));
            }
        }
    }
    out.into_iter().map(|o| o.1).collect()
}

#[cfg(windows)]
fn running_processes() -> HashSet<String> {
    crate::win::running_process_names().into_iter().map(|n| n.to_lowercase()).collect()
}

#[cfg(not(windows))]
fn running_processes() -> HashSet<String> {
    HashSet::new()
}

/// See [`Shared::write_time`] for what it returns.
fn record(shared: &Shared, segs: Vec<Segment>, titles: Vec<TitleSpan>) -> bool {
    let mut links = shared.config.read().links.clone();
    links.retain(|l| l.process_list.len() >= 2);
    let names = if links.is_empty() || segs.is_empty() { Default::default() } else { shared.db.names() };
    let mut running: Option<HashSet<String>> = None;
    let mut writes = Vec::new();
    for s in segs {
        log::debug!("segment: {} {} +{}s", s.process, s.start, s.seconds);
        // Kept apart from the app's own time (`LinkLogModels`): linked time must not add to any total.
        let mut also: Vec<Write> = Vec::new();
        for process in linked(&links, &names, &s.process, || running.get_or_insert_with(running_processes).clone()) {
            log::debug!("segment (linked via {}): {process} +{}s", s.process, s.seconds);
            also.push(Write::Link { process, start: s.start, seconds: s.seconds });
        }
        writes.push(Write::App(s));
        writes.append(&mut also);
    }
    // After the app's time, which limits them, and before the reminders, which may count them for another category.
    if !titles.is_empty() {
        writes.push(Write::Titles(titles));
    }
    shared.write_time(writes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pause_flag_and_status_events() {
        let db = Arc::new(Db::open_in_memory().unwrap());
        let shared = Shared::new(db, std::env::temp_dir(), Config::default());
        let seen = Arc::new(Mutex::new(Vec::<State>::new()));
        let s2 = seen.clone();
        *shared.on_status.lock() = Some(Box::new(move |st| s2.lock().push(st.state)));
        assert!(!shared.is_paused());
        assert!(shared.set_paused(true));
        assert!(!shared.set_paused(true));
        assert!(shared.is_paused());
        shared.publish_status(Status { state: State::Paused, process: None });
        shared.publish_status(Status { state: State::Paused, process: None });
        assert!(shared.set_paused(false));
        shared.publish_status(Status { state: State::Tracking, process: Some("a".into()) });
        assert_eq!(*seen.lock(), vec![State::Paused, State::Tracking]);
        assert_eq!(shared.status().process.as_deref(), Some("a"));
    }

    /// Real tracker thread: toggling pause is reflected in the status within a tick.
    #[test]
    fn tracker_thread_reports_paused() {
        let db = Arc::new(Db::open_in_memory().unwrap());
        // Unpaused ticks see the real foreground window; keep any icon it extracts out of real data.
        let shared = Shared::new(db, std::env::temp_dir().join("tai-test-tracker"), Config::default());
        let mut tr = Tracker::start(shared.clone());
        let wait = |want: bool| {
            for _ in 0..50 {
                if (shared.status().state == State::Paused) == want {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            false
        };
        shared.set_paused(true);
        assert!(wait(true));
        assert_eq!(shared.status().process, None);
        shared.set_paused(false);
        assert!(wait(false));
        tr.stop();
    }

    #[test]
    fn held_up_is_not_asleep() {
        let secs = Duration::from_secs;
        assert!(!held_up(1, secs(0)));
        assert!(!held_up(15, secs(14)), "no gap at all");
        assert!(held_up(30, secs(29)));
        assert!(!held_up(30, secs(0)), "slept between two ticks");
        assert!(!held_up(3600, secs(3599)), "slept while a tick was waiting");
        assert!(!held_up(-5, secs(1)), "the clock was set back");
    }

    #[test]
    fn restart_backoff_slows_down_and_resets() {
        let t0 = std::time::Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let mut b = RestartBackoff::default();
        assert!(b.should_restart(at(0)));
        assert!(!b.should_restart(at(10)), "second restart waits 1 min");
        assert!(b.should_restart(at(60)));
        assert!(!b.should_restart(at(120)), "then 5 min");
        assert!(b.should_restart(at(360)));
        assert!(!b.should_restart(at(600)));
        assert!(b.should_restart(at(660)));
        assert_eq!(b.restarts, 4);
        b.alive(at(700));
        assert_eq!(b.restarts, 4, "not stable yet");
        b.alive(at(660 + 600));
        assert_eq!(b.restarts, 0);
        assert!(b.should_restart(at(1300)), "a fresh sequence restarts right away");
    }

    #[test]
    fn dead_tracker_shows_error() {
        let shared = shared_mem();
        shared.publish_status(Status { state: State::Tracking, process: Some("a".into()) });
        shared.mark_tracker_dead();
        assert_eq!(shared.status(), Status { state: State::Error, process: None });
    }

    fn ndt(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(&format!("2026-01-05 {s}"), "%Y-%m-%d %H:%M:%S").unwrap()
    }

    fn shared_mem() -> Arc<Shared> {
        Shared::new(Arc::new(Db::open_in_memory().unwrap()), std::env::temp_dir(), Config::default())
    }

    /// Another program has the database: only the write waits for it. Reminders and the page would each wait again, and
    /// a tick that takes too long looks like a sleeping computer.
    #[test]
    fn a_locked_database_is_asked_only_once() {
        use crate::config::Reminder;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.db");
        let config = Config { reminders: (1..4).map(|id| Reminder { id, target_id: 1, minutes: 1, ..Default::default() }).collect(), ..Default::default() };
        let shared = Shared::new(Arc::new(Db::open(&path).unwrap()), dir.path().into(), config);
        shared.db.ensure_app("code", "", "", "").unwrap();
        shared.db.conn().busy_timeout(Duration::from_millis(50)).unwrap();
        let (updates, fired) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
        let (u, f) = (updates.clone(), fired.clone());
        *shared.on_update.lock() = Some(Box::new(move || {
            u.fetch_add(1, Ordering::SeqCst);
        }));
        *shared.on_reminder.lock() = Some(Box::new(move |_| {
            f.fetch_add(1, Ordering::SeqCst);
        }));
        let start = now().date().and_hms_opt(0, 0, 0).unwrap();
        let seg = |min: i64| Segment { process: "code".into(), exe_path: String::new(), start: start + chrono::Duration::minutes(min), seconds: 60 };
        let ticked = |segs: Vec<Segment>| Ticked { segs, titles: vec![], open: None, state: State::Tracking, gap: false };
        let mut runs = RunTracker::default();

        let other = rusqlite::Connection::open(&path).unwrap();
        other.execute_batch("BEGIN EXCLUSIVE").unwrap();
        let logs = crate::diag::testlog::capture(|| commit(&shared, &mut runs, start, ticked(vec![seg(0), seg(1)])));
        assert_eq!(logs.iter().filter(|l| !l.starts_with("DEBUG")).count(), 1, "each question would log: {logs:?}");
        assert!(shared.has_pending());
        assert_eq!((updates.load(Ordering::SeqCst), fired.load(Ordering::SeqCst)), (0, 0));

        other.execute_batch("ROLLBACK").unwrap();
        shared.write_time_at(vec![], std::time::Instant::now() + Duration::from_secs(60), false);
        assert!(!shared.has_pending());
        commit(&shared, &mut runs, start, ticked(vec![seg(2)]));
        assert_eq!((updates.load(Ordering::SeqCst), fired.load(Ordering::SeqCst)), (1, 3));
        assert_eq!(shared.db.app_day_seconds(1, start.date()).unwrap(), 180);
    }

    /// Without the row of an app its time cannot be stored: when that fails, it is tried again, not only the next day.
    #[test]
    fn an_app_that_could_not_be_stored_is_stored_later() {
        let dir = tempfile::tempdir().unwrap();
        let shared = Shared::new(Arc::new(Db::open_in_memory().unwrap()), dir.path().to_path_buf(), Config::default());
        shared.db.conn().pragma_update(None, "query_only", true).unwrap();
        let stop = AtomicBool::new(false);
        let (t0, mut n) = (now(), 0);
        run_loop(&shared, &stop, Duration::from_millis(1), |sh, _, paused, sleep_watch| {
            n += 1;
            if n == 10 {
                sh.db.conn().pragma_update(None, "query_only", false).unwrap();
            }
            stop.store(n == 100, Ordering::SeqCst);
            let fg = Observed { process: "testapp".into(), exe_path: r"C:\nowhere\testapp.exe".into(), trackable: true, title: None };
            Observation { now: t0 + chrono::Duration::seconds(n), foreground: Some(fg), idle_ms: 0, locked: false, audio_playing: false, sleep_watch, paused, fullscreen: false, presence_absent: false }
        });
        let a = shared.db.app_by_name("testapp").unwrap().expect("stored when it could be");
        assert!(a.total_time >= 60, "{}", a.total_time);
    }

    /// #323 / #407: linked apps get their time in LinkLogModels, never in the hour / day tables behind totals.
    #[test]
    fn linked_time_is_not_counted_in_totals() {
        let shared = shared_mem();
        {
            let mut c = shared.config.read().clone();
            c.links = vec![crate::config::Link { name: "dev".into(), process_list: vec!["code".into(), "term".into()] }];
            shared.set_config(c);
        }
        shared.db.ensure_app("code", "", r"C:\code.exe", "").unwrap();
        shared.db.ensure_app("term", "", r"C:\term.exe", "").unwrap();
        let start = ndt("10:00:00");
        // `write` only credits linked apps that are running; call the recording directly like it does
        shared.db.record_app_duration("code", 1800, start).unwrap();
        shared.db.record_link_duration("term", 1800, start).unwrap();
        let d = start.date();
        assert_eq!(shared.db.total_seconds(d, d).unwrap(), 1800);
        assert_eq!(shared.db.hourly(d, None).unwrap()[10].seconds, 1800);
        let u = shared.db.app_usage(d, d, None, 0).unwrap();
        assert_eq!(u.iter().map(|x| x.app.name.as_str()).collect::<Vec<_>>(), ["code"]);
        assert_eq!(shared.db.link_hours(2, d, d).unwrap(), vec![(start, 1800)]);
        // capped per hour like the hour table
        shared.db.record_link_duration("term", 3000, start).unwrap();
        assert_eq!(shared.db.link_hours(2, d, d).unwrap(), vec![(start, 3600)]);
    }

    /// A link group is a list of apps: whatever name one is written with, it counts once.
    #[test]
    fn link_groups_know_merged_apps() {
        let db = Db::open_in_memory().unwrap();
        for a in ["tg", "Telegram", "code"] {
            db.ensure_app(a, "", "", "").unwrap();
        }
        db.merge_apps(1, 2).unwrap();
        let names = Names::load(&db.conn()).unwrap();
        let group = |list: &[&str]| Link { name: String::new(), process_list: list.iter().map(|s| s.to_string()).collect() };
        let get = |links: &[Link], front: &str, running: &[&str]| linked(links, &names, front, || running.iter().map(|s| s.to_lowercase()).collect());
        let one = [group(&["tg", "Code", "Telegram"])];
        assert_eq!(get(&one, "code", &["TG"]), ["Telegram"]);
        assert_eq!(get(&one, "code", &["tg", "telegram"]), ["Telegram"], "one app under two names");
        assert_eq!(get(&one, "tg", &["code", "telegram"]), ["code"], "not itself");
        assert_eq!(get(&one, "CODE", &["other"]), Vec::<String>::new());
        assert_eq!(get(&one, "other", &["tg", "code"]), Vec::<String>::new());
        // only one app is left in it
        assert_eq!(get(&[group(&["tg", "Telegram"])], "tg", &["telegram", "tg"]), Vec::<String>::new());
        // in two groups with it, and an app that was never recorded
        let two = [group(&["code", "tg"]), group(&["CODE", "telegram", "New", "new"])];
        assert_eq!(get(&two, "code", &["tg", "new"]), ["Telegram", "New"]);
    }

    /// The old program goes on under its name: its time goes to the app it was merged into, whose row stays as it is.
    #[test]
    fn a_merged_app_is_recorded_under_its_old_name() {
        let shared = shared_mem();
        shared.db.ensure_app("tg", "Old", r"C:\old\tg.exe", "").unwrap();
        shared.db.ensure_app("Telegram", "New", r"C:\new\Telegram.exe", "").unwrap();
        shared.db.merge_apps(1, 2).unwrap();
        assert!(ensure_app(&shared, "tg", r"C:\old\tg.exe"));
        let apps = shared.db.all_apps().unwrap();
        assert_eq!((apps.len(), apps[0].name.as_str(), apps[0].file.as_str(), apps[0].description.as_str()), (1, "Telegram", r"C:\new\Telegram.exe", "New"));
        let seg = |process: &str| Segment { process: process.into(), exe_path: format!(r"C:\old\{process}.exe"), start: ndt("10:00:00"), seconds: 60 };
        let title = TitleSpan { process: "tg".into(), start: ndt("10:00:00"), seconds: 60, title: Some("a".into()) };
        record(&shared, vec![seg("tg")], vec![title]);
        let day = ndt("10:00:00").date();
        assert_eq!((shared.db.all_apps().unwrap().len(), shared.db.app_day_seconds(2, day).unwrap()), (1, 60));
        assert_eq!(shared.db.app_windows(2, day, day).unwrap().named_secs, 60);
    }

    /// Merged between the two questions to the database, or the first one could not be answered.
    #[test]
    fn a_merge_in_between_leaves_the_target_as_it_is() {
        let shared = shared_mem();
        shared.db.ensure_app("Telegram", "New", r"C:\new\Telegram.exe", "").unwrap();
        assert_eq!(shared.db.leads_to("tg"), None);
        // nobody says that a row changed: the names from before are used
        shared.db.conn().execute_batch("INSERT INTO AppAliasModels (Name, AppID) VALUES ('tg', 1)").unwrap();
        assert_eq!(shared.db.leads_to("tg"), None);
        assert!(ensure_app(&shared, "tg", r"C:\old\tg.exe"));
        let apps = shared.db.all_apps().unwrap();
        assert_eq!((apps.len(), apps[0].name.as_str(), apps[0].file.as_str()), (1, "Telegram", r"C:\new\Telegram.exe"));
        // its own row follows the program, also when only the case differs
        assert!(ensure_app(&shared, "telegram", r"D:\Telegram.exe"));
        assert_eq!(shared.db.all_apps().unwrap()[0].file, r"D:\Telegram.exe");
    }

    /// L2: a panicking tick costs that tick only; three in a row publish Error and restart the engine; the next good
    /// tick reports the normal state again.
    #[test]
    fn panicking_ticks_do_not_stop_the_loop() {
        let dir = tempfile::tempdir().unwrap();
        let shared = Shared::new(Arc::new(Db::open_in_memory().unwrap()), dir.path().to_path_buf(), Config::default());
        let seen = Arc::new(Mutex::new(Vec::<State>::new()));
        let s2 = seen.clone();
        *shared.on_status.lock() = Some(Box::new(move |st| s2.lock().push(st.state)));
        let stop = AtomicBool::new(false);
        let mut n = 0;
        let logs = crate::diag::testlog::capture(|| {
            run_loop(&shared, &stop, Duration::from_millis(5), |_, t, paused, sleep_watch| {
                n += 1;
                if (2..=4).contains(&n) {
                    panic!("test tick {n}");
                }
                if n >= 7 {
                    stop.store(true, Ordering::SeqCst);
                }
                let fg = Observed { process: "testapp".into(), exe_path: r"C:\nowhere\testapp.exe".into(), trackable: true, title: None };
                Observation { now: t, foreground: Some(fg), idle_ms: 0, locked: false, audio_playing: false, sleep_watch, paused, fullscreen: false, presence_absent: false }
            });
        });
        assert_eq!(n, 7, "the loop kept ticking after the panics");
        assert_eq!(*seen.lock(), [State::Tracking, State::Error, State::Tracking]);
        let has = |p: &str| logs.iter().any(|l| l.contains(p));
        assert!(has("tracker tick failed (1 in a row): test tick 2"), "{logs:?}");
        assert!(has("status set to error"));
        assert!(has("tracker tick ok again after 3 failed tick(s)"));
        assert!(has("tracking state: Tracking -> Error"));
        assert!(has("new app: testapp"));
        assert!(shared.db.app_by_name("testapp").unwrap().is_some());
    }

    #[test]
    fn state_changes_are_logged_at_the_right_level() {
        let shared = shared_mem();
        let logs = crate::diag::testlog::capture(|| {
            shared.publish_status(Status { state: State::Tracking, process: Some("code".into()) });
            shared.publish_status(Status { state: State::Tracking, process: Some("term".into()) });
            shared.publish_status(Status { state: State::Away, process: None });
            shared.publish_status(Status { state: State::Idle, process: None });
        });
        assert_eq!(
            logs,
            [
                "DEBUG tracking state: Idle -> Tracking (code)",
                "INFO tracking state: Tracking -> Away",
                "INFO tracking state: Away -> Idle",
            ]
        );
    }

    /// #326 end to end: the tracking loop (scripted observations) drives a real WebServer through `on_web` the way the
    /// Tauri shell wires it, and real WebSocket clients get sleep on away / pause / lock, wake on return, start asleep
    /// when they connect during a pause, and the records they send for those stretches are dropped or cut.
    #[test]
    fn tracker_drives_extension_sleep_wake_end_to_end() {
        use crate::webserver::{WebServer, PATH};
        use tungstenite::stream::MaybeTlsStream;
        use tungstenite::Message;
        type Ws = tungstenite::WebSocket<MaybeTlsStream<std::net::TcpStream>>;

        let dir = tempfile::tempdir().unwrap();
        let shared = Shared::new(Arc::new(Db::open_in_memory().unwrap()), dir.path().to_path_buf(), Config::default());
        let server = Arc::new(Mutex::new(Some(WebServer::start_on(shared.clone(), 0).unwrap())));
        let port = server.lock().as_ref().unwrap().port();
        let s2 = server.clone();
        *shared.on_web.lock() = Some(Box::new(move |m| {
            if let Some(w) = s2.lock().as_ref() {
                w.broadcast(m);
            }
        }));
        let connect = || -> Ws {
            let (ws, _) = tungstenite::connect(format!("ws://127.0.0.1:{port}{PATH}")).unwrap();
            if let MaybeTlsStream::Plain(s) = ws.get_ref() {
                s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            }
            ws
        };
        let read = |ws: &mut Ws| match ws.read() {
            Ok(Message::Text(t)) => t.to_string(),
            other => format!("ERR {other:?}"),
        };
        // Real clock throughout: the loop closes web stretches at its own `now()`, like in the app.
        let secs = chrono::Duration::seconds;
        let ts = |t: NaiveDateTime| t.and_local_timezone(Local).unwrap().timestamp();
        let record = |start: NaiveDateTime, secs: i64| {
            Message::text(format!(r#"{{"Url":"https://github.com/x","Title":"X","Icon":"","Duration":{secs},"ActiveTime":{}}}"#, ts(start)))
        };
        let day0 = now().date();
        shared.hold_pages();

        let mut ws1 = connect();
        let mut ws2: Option<Ws> = None;
        let (mut got1, mut got2) = (Vec::<String>::new(), Vec::<String>::new());
        let stop = AtomicBool::new(false);
        let (mut n, mut t2, mut t3, mut paused_from) = (0, now(), now(), now());
        // Assertions inside the loop would be swallowed by its catch_unwind: collect, assert afterwards.
        run_loop(&shared, &stop, Duration::from_millis(5), |sh, t, _, sleep_watch| {
            n += 1;
            let fg = Some(Observed { process: "testapp".into(), exe_path: r"C:\nowhere\testapp.exe".into(), trackable: true, title: None });
            let mut o = Observation { now: t, foreground: fg, idle_ms: 0, locked: false, audio_playing: false, sleep_watch, paused: false, fullscreen: false, presence_absent: false };
            match n {
                1 => {}
                // no input for 400 s -> away since t2 - 400 s -> "sleep"
                2 => {
                    t2 = t;
                    o.idle_ms = 400_000;
                }
                // back (input again) -> "wake"
                3 => {
                    t3 = t;
                    got1.push(read(&mut ws1));
                    // ran into the away stretch: cut at its start (600 of 1000 s kept)
                    ws1.send(record(t2 - secs(1000), 1000)).unwrap();
                    // started inside it: dropped
                    ws1.send(record(t2 - secs(100), 60)).unwrap();
                }
                // pause -> "sleep"
                4 => {
                    got1.push(read(&mut ws1));
                    std::thread::sleep(Duration::from_millis(1100));
                    // counted after the return, before the pause: kept
                    ws1.send(record(t3, 1)).unwrap();
                    std::thread::sleep(Duration::from_millis(200));
                    sh.set_paused(true);
                    paused_from = now();
                    o.now = paused_from;
                    o.paused = true;
                }
                // a browser connecting during the pause starts asleep
                5 => {
                    got1.push(read(&mut ws1));
                    let mut w = connect();
                    got2.push(read(&mut w));
                    std::thread::sleep(Duration::from_millis(2100));
                    // read during the pause: dropped
                    w.send(record(paused_from, 2)).unwrap();
                    std::thread::sleep(Duration::from_millis(200));
                    ws2 = Some(w);
                    sh.set_paused(false);
                    o.paused = true;
                }
                // resume -> "wake"
                6 => {}
                // lock -> "sleep"
                7 => {
                    got1.push(read(&mut ws1));
                    got2.push(read(ws2.as_mut().unwrap()));
                    o.locked = true;
                }
                _ => {
                    got1.push(read(&mut ws1));
                    got2.push(read(ws2.as_mut().unwrap()));
                    o.locked = true;
                    stop.store(true, Ordering::SeqCst);
                }
            }
            o
        });
        assert_eq!(n, 8);
        assert_eq!(got1, ["sleep", "wake", "sleep", "wake", "sleep"]);
        assert_eq!(got2, ["sleep", "wake", "sleep"]);
        std::thread::sleep(Duration::from_millis(300));
        let (d0, d1) = (day0.pred_opt().unwrap(), day0.succ_opt().unwrap());
        assert_eq!(shared.db.web_totals(d0, d1).unwrap().0, 600 + 1);
        drop((ws1, ws2));
        let w = server.lock().take();
        w.unwrap().stop();
    }

    #[test]
    fn icon_names_match_csharp() {
        assert_eq!(icon_file_name("Code", "Visual Studio Code"), "CodeVisualStudioCode.png");
        assert_eq!(icon_file_name("a", "x/y:z?"), "axyz.png");
    }
}
