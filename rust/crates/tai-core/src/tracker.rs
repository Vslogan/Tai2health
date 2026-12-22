//! Background tracking: polls the foreground window once a second, feeds the
//! [`session::Engine`] and writes finished segments to the database.
//!
//! Polling (instead of the C# WinEvent hook + timers + events) keeps one owner of
//! all state on one thread: no races between "app changed", "timer fired" and
//! "went to sleep" callbacks, which caused most of the old counting bugs.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use chrono::{Local, NaiveDateTime};
use parking_lot::{Mutex, RwLock};

use crate::config::Config;
use crate::db::Db;
use crate::presence::Live;
use crate::reminders::{Engine as ReminderEngine, Fired, Signals};
use crate::filter::Filter;
use crate::session::{Engine, Observation, Observed, Segment, State};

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

/// Sleep windows kept for clipping late browser records (the extension resends failed records every 10 s).
const WEB_WINDOW_KEEP_HOURS: i64 = 48;

/// Stretches in which nothing is counted (Away / Locked / Paused / suspended), for the browser records (issue #326).
#[derive(Debug, Default)]
struct WebGate {
    /// Start of the current stretch; None while counting.
    open: Option<NaiveDateTime>,
    /// Closed stretches `[from, to)`, oldest first.
    closed: Vec<(NaiveDateTime, NaiveDateTime)>,
}

impl WebGate {
    /// Seconds of a browser record `[start, start + secs)` that may be stored: 0 when it starts inside a stretch,
    /// cut at the start of the first stretch it runs into.
    fn allowed(&self, start: NaiveDateTime, secs: i64) -> i64 {
        let mut end = start + chrono::Duration::seconds(secs.max(0));
        let open = self.open.map(|a| (a, NaiveDateTime::MAX));
        for &(a, b) in self.closed.iter().chain(open.iter()) {
            if start >= a && start < b {
                return 0;
            }
            if start < a && end > a {
                end = a;
            }
        }
        (end - start).num_seconds().max(0)
    }
}

/// Shared, live-updatable tracking context.
pub struct Shared {
    pub db: Arc<Db>,
    pub data_dir: PathBuf,
    pub config: RwLock<Config>,
    pub filter: RwLock<Filter>,
    pub status: Mutex<Status>,
    /// 摄像头在座检测的共享状态（跟踪线程读、摄像头线程写）；线程本身由外壳按开关启停。
    pub presence: Arc<Live>,
    /// 健康提醒状态机：跟踪线程每秒推进，外壳命令读日志 / 写「稍后再说」。
    pub reminders: Mutex<ReminderEngine>,
    /// 有新提醒要说时的回调（外壳负责开窗或发系统通知）。在跟踪线程里执行，别做重活。
    pub on_reminder: Mutex<Option<Box<dyn Fn(&Fired) + Send + Sync>>>,
    /// Recording paused by the user. Runtime only: not persisted, a restart records again.
    paused: AtomicBool,
    /// When the current pause began (None while recording). Browser records are cut here even before the tracker's
    /// next tick opens the web gate, so time from before the pause is kept.
    paused_at: Mutex<Option<NaiveDateTime>>,
    /// Called after segments are written (UI refresh hook).
    pub on_update: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
    /// Called from the tracker thread whenever [`Status`] changes (state or process).
    pub on_status: Mutex<Option<StatusHook>>,
    /// Called from the tracker thread with `"sleep"` when counting stops (Away / Locked / Paused) and `"wake"` when
    /// it resumes; a suspend gap while counting sends both. The shell forwards them to the browser extensions.
    pub on_web: Mutex<Option<WebHook>>,
    web_gate: Mutex<WebGate>,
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
            reminders: Mutex::new(ReminderEngine::default()),
            on_reminder: Mutex::new(None),
            paused: AtomicBool::new(false),
            paused_at: Mutex::new(None),
            on_update: Mutex::new(None),
            on_status: Mutex::new(None),
            on_web: Mutex::new(None),
            web_gate: Mutex::new(WebGate::default()),
        })
    }

    /// True while nothing is counted (Away / Locked / Paused): a newly connected extension starts asleep.
    pub fn is_web_asleep(&self) -> bool {
        self.is_paused() || self.web_gate.lock().open.is_some()
    }

    /// Seconds of a browser record starting at `start` that may be stored (0 = drop it): nothing that starts inside
    /// an Away / Locked / Paused / suspended stretch (or after the current pause began), and a record running into
    /// one is cut where it began.
    pub fn web_allowed_seconds(&self, start: NaiveDateTime, secs: i64) -> i64 {
        let paused_at = *self.paused_at.lock();
        let allowed = self.web_gate.lock().allowed(start, secs);
        match paused_at {
            Some(p) if start >= p => 0,
            Some(p) => allowed.min((p - start).num_seconds()),
            None => allowed,
        }
    }

    /// Feed the engine's sleep state after a tick: keeps the stretches for [`Shared::web_allowed_seconds`] and fires
    /// `on_web` on transitions.
    /// 推进健康提醒状态机（每秒一次）。功能关掉时也走一遍，好把内部计数清零。
    pub fn tick_reminders(&self, obs: &Observation, state: State, now: NaiveDateTime) -> Vec<Fired> {
        #[cfg(windows)]
        let (last_key_ms, tick_ms, hook_on) = {
            let s = crate::win::key_stats();
            (s.last_key_ms(), crate::win::tick_ms(), s.is_watching())
        };
        #[cfg(not(windows))]
        let (last_key_ms, tick_ms, hook_on) = (0u64, 0u64, false);
        let sig = Signals {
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
        self.reminders.lock().tick(&cfg.reminders, now, &sig)
    }

    pub fn update_web_gate(&self, now: NaiveDateTime, asleep_since: Option<NaiveDateTime>, gap: Option<(NaiveDateTime, NaiveDateTime)>) {
        let mut signals: Vec<&'static str> = Vec::new();
        {
            let mut g = self.web_gate.lock();
            let was = g.open;
            if let Some(w) = gap {
                g.closed.push(w);
            }
            match (was, asleep_since) {
                (None, Some(a)) => {
                    g.open = Some(a);
                    signals.push("sleep");
                }
                (Some(a), None) => {
                    g.open = None;
                    g.closed.push((a, now));
                    signals.push("wake");
                }
                (None, None) if gap.is_some() => signals.extend(["sleep", "wake"]),
                _ => {}
            }
            let keep = now - chrono::Duration::hours(WEB_WINDOW_KEEP_HOURS);
            g.closed.retain(|w| w.1 >= keep);
            g.closed.sort();
        }
        if signals.is_empty() {
            return;
        }
        log::debug!("web gate: {signals:?}");
        if let Some(f) = self.on_web.lock().as_ref() {
            for m in signals {
                f(m);
            }
        }
    }

    /// Pause or resume recording. The tracker notices within ~100 ms: on pause it closes
    /// the open session at that tick, on resume it starts a fresh session.
    /// Returns whether the flag changed.
    pub fn set_paused(&self, paused: bool) -> bool {
        self.set_paused_at(paused, now())
    }

    fn set_paused_at(&self, paused: bool, at: NaiveDateTime) -> bool {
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
}

#[cfg(windows)]
impl OsProbe {
    fn new() -> Self {
        Self { audio: crate::win::AudioMeter::new() }
    }

    fn observe(&mut self, shared: &Shared, t: NaiveDateTime, paused: bool, sleep_watch: bool) -> Observation {
        let idle = crate::win::idle_millis();
        // While paused nothing is recorded, so skip the window/filter/audio work.
        let fg = if paused { None } else { crate::win::foreground_app() }.map(|f| {
            let trackable = !f.is_system && shared.filter.read().should_track_app(&f.process, &f.exe_path);
            Observed { process: f.process, exe_path: f.exe_path, trackable }
        });
        let locked = crate::win::is_session_locked();
        let cfg = shared.config.read();
        // 空闲一会儿之后请摄像头看一眼：标定区域里没人就立刻按离座处理（关掉功能时永远是 false）。
        let absent = shared
            .presence
            .observe(&cfg.presence, idle, locked || paused || !sleep_watch, shared.status.lock().state == State::Away);
        drop(cfg);
        Observation {
            now: t,
            foreground: fg,
            idle_ms: idle,
            locked,
            // Only sample audio when it matters (idle), it's a COM call.
            audio_playing: !paused && idle >= crate::session::AWAY_AFTER_MS && self.audio.is_playing(),
            sleep_watch,
            paused,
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
        Observation { now: t, foreground: None, idle_ms: 0, locked: false, audio_playing: false, sleep_watch, paused, presence_absent: false }
    }
}

fn run(shared: Arc<Shared>, stop: Arc<AtomicBool>) {
    #[cfg(windows)]
    crate::win::com_init();
    log::info!("tracker started");
    let mut probe = OsProbe::new();
    run_loop(&shared, &stop, Duration::from_secs(1), |sh, t, paused, sleep_watch| probe.observe(sh, t, paused, sleep_watch));
    log::info!("tracker stopped");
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
    // Apps whose metadata/icon was refreshed today (C# refreshed once per day too).
    let mut refreshed: HashSet<String> = HashSet::new();
    let mut refreshed_day = now().date();
    let mut fails: u32 = 0;

    while !stop.load(Ordering::SeqCst) {
        let paused = shared.is_paused();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let t = now();
            if t.date() != refreshed_day {
                refreshed.clear();
                refreshed_day = t.date();
            }
            let sleep_watch = shared.config.read().behavior.is_sleep_watch;
            let obs = observe(shared, t, paused, sleep_watch);

            if let Some(f) = obs.foreground.as_ref().filter(|f| f.trackable) {
                if !refreshed.contains(&f.process) {
                    refreshed.insert(f.process.clone());
                    ensure_app(shared, &f.process, &f.exe_path);
                }
            }

            let segs = engine.tick(&obs);
            // 健康提醒：用同一次观察结果推进状态机（功能关掉时什么都不做）。
            let fired = shared.tick_reminders(&obs, engine.state(), t);
            if let Some((from, to)) = engine.last_gap() {
                log::info!("suspend gap: {from} -> {to} ({} min)", (to - from).num_minutes());
            }
            write(shared, segs);
            if !fired.is_empty() {
                let hook = shared.on_reminder.lock();
                if let Some(hook) = hook.as_ref() {
                    for f in &fired {
                        hook(f);
                    }
                }
            }
            shared.publish_status(Status { state: engine.state(), process: engine.current_process().map(str::to_owned) });
            shared.update_web_gate(t, engine.asleep_since(), engine.last_gap());
        }));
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
                    let segs = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| engine.finish(now()))).unwrap_or_default();
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| write(shared, segs)));
                    engine = Engine::new();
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
    let segs = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| engine.finish(now()))).unwrap_or_default();
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| write(shared, segs))).is_err() {
        log::error!("tracker: final write failed");
    }
}

/// Create or refresh the app row (description, path, icon).
fn ensure_app(shared: &Shared, process: &str, exe: &str) {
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
        let mut app = db.ensure_app(process, &description, exe, &icon)?;
        if !known {
            log::info!("new app: {process} ({exe})");
        }
        let mut changed = false;
        if !description.is_empty() && app.description != description {
            app.description = description.clone();
            changed = true;
        }
        if app.file != exe {
            app.file = exe.to_string();
            changed = true;
        }
        if !icon.is_empty() && app.icon_file != icon {
            app.icon_file = icon.clone();
            changed = true;
        }
        // Directory-match auto categorization.
        if app.category_id == 0 {
            if let Some(cat) = match_category(db, exe)? {
                app.category_id = cat;
                changed = true;
            }
        }
        if changed {
            db.update_app(&app)?;
        }
        Ok(())
    })();
    if let Err(e) = result {
        log::error!("ensure_app {process}: {e:#}");
    }
}

/// Same naming rule as the C# `Iconer`, so existing `AppIcons` files are reused.
pub fn icon_file_name(process: &str, description: &str) -> String {
    let mut s: String = format!("{process}{description}").chars().filter(|c| !c.is_whitespace()).collect();
    s.retain(|c| !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '\'' | '<' | '>' | '|'));
    format!("{s}.png")
}

fn match_category(db: &Db, exe: &str) -> anyhow::Result<Option<i64>> {
    let exe_l = exe.to_lowercase();
    for c in db.categories()? {
        if c.is_directory_match
            && c.directories.iter().any(|d| !d.is_empty() && exe_l.starts_with(&d.to_lowercase()))
        {
            return Ok(Some(c.id));
        }
    }
    Ok(None)
}

fn write(shared: &Shared, segs: Vec<Segment>) {
    if segs.is_empty() {
        return;
    }
    let links = shared.config.read().links.clone();
    let mut running: Option<HashSet<String>> = None;
    for s in &segs {
        log::debug!("segment: {} {} +{}s", s.process, s.start, s.seconds);
        if let Err(e) = shared.db.record_app_duration(&s.process, s.seconds, s.start) {
            log::error!("record {}: {e:#}", s.process);
        }
        // Linked processes get the same time if they are running.
        for link in links.iter().filter(|l| l.process_list.len() >= 2 && l.process_list.contains(&s.process)) {
            #[cfg(windows)]
            let run = running.get_or_insert_with(|| crate::win::running_process_names().into_iter().collect());
            #[cfg(not(windows))]
            let run = running.get_or_insert_with(HashSet::new);
            // Kept apart from the app's own time (`LinkLogModels`): linked time must not add to any total.
            for other in link.process_list.iter().filter(|p| **p != s.process && run.contains(*p)) {
                log::debug!("segment (linked via {}): {other} +{}s", s.process, s.seconds);
                if let Err(e) = shared.db.record_link_duration(other, s.seconds, s.start) {
                    log::error!("record link {other}: {e:#}");
                }
            }
        }
    }
    shared.notify();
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

    /// #326: sleep/wake signals follow the engine's stretches, and browser time inside them is dropped or cut.
    #[test]
    fn web_gate_signals_and_clips() {
        let shared = shared_mem();
        let got = Arc::new(Mutex::new(Vec::<&'static str>::new()));
        let g2 = got.clone();
        *shared.on_web.lock() = Some(Box::new(move |m| g2.lock().push(m)));
        shared.update_web_gate(ndt("10:00:00"), None, None);
        assert!(got.lock().is_empty());
        assert!(!shared.is_web_asleep());
        // away from 10:05 (last input), detected at 10:10
        shared.update_web_gate(ndt("10:10:00"), Some(ndt("10:05:00")), None);
        shared.update_web_gate(ndt("10:10:01"), Some(ndt("10:05:00")), None);
        assert_eq!(*got.lock(), ["sleep"]);
        assert!(shared.is_web_asleep());
        // a record from 10:00 that the extension kept counting through the away stretch is cut at 10:05
        assert_eq!(shared.web_allowed_seconds(ndt("10:00:00"), 900), 300);
        // a record starting inside the open stretch is dropped
        assert_eq!(shared.web_allowed_seconds(ndt("10:06:00"), 60), 0);
        // back at 10:20
        shared.update_web_gate(ndt("10:20:00"), None, None);
        assert_eq!(*got.lock(), ["sleep", "wake"]);
        assert!(!shared.is_web_asleep());
        assert_eq!(shared.web_allowed_seconds(ndt("10:12:00"), 60), 0, "inside the closed stretch");
        assert_eq!(shared.web_allowed_seconds(ndt("10:20:00"), 60), 60);
        // suspend gap while counting: sleep + wake, the gap is a stretch
        shared.update_web_gate(ndt("12:00:00"), None, Some((ndt("10:30:00"), ndt("12:00:00"))));
        assert_eq!(*got.lock(), ["sleep", "wake", "sleep", "wake"]);
        assert_eq!(shared.web_allowed_seconds(ndt("10:25:00"), 7200), 300);
        // paused at 12:30: a new client starts asleep, records starting after it are dropped
        shared.set_paused_at(true, ndt("12:30:00"));
        assert!(shared.is_web_asleep());
        assert_eq!(shared.web_allowed_seconds(ndt("12:31:00"), 60), 0);
        // a record from before the pause, sent right after it (before the tracker ticks), is cut at the pause
        assert_eq!(shared.web_allowed_seconds(ndt("12:00:00"), 1800 + 5), 1800);
        assert_eq!(shared.web_allowed_seconds(ndt("12:10:00"), 60), 60);
        // resumed: the cut goes away (the engine's closed stretch covers the pause from then on)
        shared.set_paused_at(false, ndt("12:40:00"));
        assert_eq!(shared.web_allowed_seconds(ndt("12:41:00"), 60), 60);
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
                let fg = Observed { process: "testapp".into(), exe_path: r"C:\nowhere\testapp.exe".into(), trackable: true };
                Observation { now: t, foreground: Some(fg), idle_ms: 0, locked: false, audio_playing: false, sleep_watch, paused, presence_absent: false }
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

        let mut ws1 = connect();
        let mut ws2: Option<Ws> = None;
        let (mut got1, mut got2) = (Vec::<String>::new(), Vec::<String>::new());
        let stop = AtomicBool::new(false);
        let (mut n, mut t2, mut t3) = (0, now(), now());
        // Assertions inside the loop would be swallowed by its catch_unwind: collect, assert afterwards.
        run_loop(&shared, &stop, Duration::from_millis(5), |sh, t, _, sleep_watch| {
            n += 1;
            let fg = Some(Observed { process: "testapp".into(), exe_path: r"C:\nowhere\testapp.exe".into(), trackable: true });
            let mut o = Observation { now: t, foreground: fg, idle_ms: 0, locked: false, audio_playing: false, sleep_watch, paused: false, presence_absent: false };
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
                    o.now = now();
                    o.paused = true;
                }
                // a browser connecting during the pause starts asleep; resume -> "wake"
                5 => {
                    got1.push(read(&mut ws1));
                    let mut w = connect();
                    got2.push(read(&mut w));
                    // started during the pause: dropped
                    w.send(record(now(), 30)).unwrap();
                    std::thread::sleep(Duration::from_millis(200));
                    ws2 = Some(w);
                    sh.set_paused(false);
                }
                // lock -> "sleep"
                6 => {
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
        assert_eq!(n, 7);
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
