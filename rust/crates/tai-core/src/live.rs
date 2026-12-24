//! The live numbers of the taskbar timer: how long the app in front has been used now ([`RunTracker`]), and today.
//!
//! The tracker writes a segment about once a minute. What is on the screen is the database plus the seconds not
//! written yet, so both must belong to the same moment: [`Shared::live_seq`] is odd while the tracker writes, and a
//! reader that saw it change keeps its last picture. The tracker never waits for a reader.

use std::sync::atomic::Ordering;

use anyhow::Result;
use chrono::{Duration, NaiveDateTime, NaiveTime};

use crate::app_names::Names;
use crate::session::{Segment, State};
use crate::tracker::Shared;

/// A click on the taskbar, the desktop or Tai itself does not end the current use: it goes on when the same app is
/// back within this time. The time in between is not counted.
pub const HOLD_SECS: i64 = 60;
/// Without a tick for this long there are no numbers.
pub const STALE_SECS: i64 = 15;
/// The numbers run at most this far ahead of the last tick.
pub const AHEAD_SECS: i64 = 2;

/// How long the app in front has been used without a break.
#[derive(Debug, Default)]
pub struct RunTracker {
    run: Option<Run>,
}

#[derive(Debug)]
struct Run {
    process: String,
    /// Seconds in finished segments.
    closed: i64,
    /// No counted app in front since then, see [`HOLD_SECS`].
    left_at: Option<NaiveDateTime>,
}

/// See [`RunTracker`]; `open_from` = start of the part that is not written yet, None while held.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunNow {
    pub process: String,
    pub closed: i64,
    pub open_from: Option<NaiveDateTime>,
}

/// What the tracker says after each tick.
#[derive(Debug, Clone)]
pub struct LiveNow {
    pub state: State,
    pub tick: NaiveDateTime,
    pub run: Option<RunNow>,
}

impl RunTracker {
    /// One tick: the segments it finished, the app in front with the start of its open part, the state, and whether
    /// the computer slept before it. Programs that `names` leads to one app are the same app.
    pub(crate) fn feed(&mut self, now: NaiveDateTime, segs: &[Segment], open: Option<(&str, NaiveDateTime)>, state: State, gap: bool, names: &Names) -> Option<RunNow> {
        let same = |a: &str, b: &str| a == b || names.who(a) == names.who(b);
        if let Some(r) = &mut self.run {
            r.closed += segs.iter().filter(|s| same(&s.process, &r.process)).map(|s| s.seconds).sum::<i64>();
        }
        if gap || matches!(state, State::Away | State::Locked | State::Paused | State::Error) {
            self.run = None;
        }
        match open {
            Some((p, _)) => match &mut self.run {
                Some(r) if same(&r.process, p) => r.left_at = None,
                _ => self.run = Some(Run { process: p.to_string(), closed: 0, left_at: None }),
            },
            None => {
                if self.run.as_mut().is_some_and(|r| (now - *r.left_at.get_or_insert(now)).num_seconds() >= HOLD_SECS) {
                    self.run = None;
                }
            }
        }
        self.run.as_ref().map(|r| RunNow { process: r.process.clone(), closed: r.closed, open_from: open.map(|o| o.1) })
    }
}

/// What the taskbar timer shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StripView {
    /// Seconds: this use, the app today, all apps today.
    Time { session: i64, app_today: i64, screen_today: i64 },
    /// Nothing is counted.
    Word(State),
}

impl Shared {
    /// None = keep the last picture (locked, or the database is busy).
    pub fn strip_view(&self, now: NaiveDateTime) -> Result<Option<StripView>> {
        let seq = self.live_seq.load(Ordering::SeqCst);
        if seq % 2 == 1 {
            return Ok(None);
        }
        let live = self.live.lock().clone();
        match live.state {
            State::Paused | State::Away | State::Error => return Ok(Some(StripView::Word(live.state))),
            State::Locked => return Ok(None),
            State::Idle | State::Tracking => {}
        }
        let Some(run) = live.run.filter(|_| (now - live.tick).num_seconds() <= STALE_SECS) else {
            return Ok(Some(StripView::Word(State::Idle)));
        };
        let Some((app, total)) = self.db.live_totals(&run.process, now.date())? else {
            return Ok(None);
        };
        if self.live_seq.load(Ordering::SeqCst) != seq {
            return Ok(None);
        }
        let (mut open, mut extra) = (0, 0);
        if let Some(from) = run.open_from {
            let end = now.min(live.tick + Duration::seconds(AHEAD_SECS)).max(from);
            open = (end - from).num_seconds();
            let midnight = now.date().and_time(NaiveTime::MIN);
            // an app has at most 24 hours a day
            extra = (end - from.max(midnight)).num_seconds().max(0).min((86400 - app).max(0));
        }
        Ok(Some(StripView::Time { session: run.closed + open, app_today: app + extra, screen_today: total + extra }))
    }
}

/// `05:12`, `1:20:23`.
pub fn clock_text(sec: i64) -> String {
    let s = sec.clamp(0, 359_999);
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::config::Config;
    use crate::db::Db;
    use crate::session::{Engine, Observation, Observed};
    use crate::tracker::{commit, LiveGuard, Ticked};

    fn at(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(&format!("2026-12-14 {s}"), "%Y-%m-%d %H:%M:%S").unwrap()
    }

    /// The tracker without its thread: one tick a second.
    struct Sim {
        shared: Arc<Shared>,
        engine: Engine,
        runs: RunTracker,
        now: NaiveDateTime,
        input: NaiveDateTime,
    }

    impl Sim {
        fn new(start: &str) -> Self {
            let shared = Shared::new(Arc::new(Db::open_in_memory().unwrap()), std::env::temp_dir(), Config::default());
            for p in ["a", "b"] {
                shared.db.ensure_app(p, "", "", "").unwrap();
            }
            Self { shared, engine: Engine::new(), runs: RunTracker::default(), now: at(start), input: at(start) }
        }

        fn tick(&mut self, now: NaiveDateTime, app: Option<&str>) {
            self.now = now;
            let foreground = app.map(|p| Observed { process: p.into(), exe_path: String::new(), trackable: true, title: None });
            let idle_ms = (now - self.input).num_milliseconds() as u64;
            // 摄像头在座检测只在真追踪里生效，这里固定 false
            let segs = self.engine.tick(&Observation { now, foreground, idle_ms, locked: false, audio_playing: false, sleep_watch: true, paused: false, fullscreen: false, presence_absent: false });
            commit(&self.shared, &mut self.runs, now, Ticked::of(&mut self.engine, segs));
        }

        /// Ticks up to and with `to`, with input all the time.
        fn until(&mut self, to: &str, app: Option<&str>) {
            while self.now < at(to) {
                self.input = self.now + Duration::seconds(1);
                self.tick(self.input, app);
            }
        }

        /// Ticks up to and with `to`, without input.
        fn still(&mut self, to: &str, app: Option<&str>) {
            while self.now < at(to) {
                self.tick(self.now + Duration::seconds(1), app);
            }
        }

        fn start(start: &str) -> Self {
            let mut s = Self::new(start);
            s.tick(at(start), Some("a"));
            s
        }

        fn time(&self) -> (i64, i64, i64) {
            match self.view() {
                StripView::Time { session, app_today, screen_today } => (session, app_today, screen_today),
                w => panic!("{w:?} at {}", self.now),
            }
        }

        fn view(&self) -> StripView {
            self.shared.strip_view(self.now).unwrap().expect("a picture")
        }
    }

    const IDLE: StripView = StripView::Word(State::Idle);

    #[test]
    fn session_and_today() {
        let mut s = Sim::new("10:00:00");
        // earlier today: 4511 s of A, 17500 s of others
        s.shared.db.record_app_duration("a", 3600, at("07:00:00")).unwrap();
        s.shared.db.record_app_duration("a", 911, at("08:00:00")).unwrap();
        for h in 2..6 {
            s.shared.db.record_app_duration("b", 3600, at(&format!("0{h}:00:00"))).unwrap();
        }
        s.shared.db.record_app_duration("b", 3100, at("06:00:00")).unwrap();
        s.tick(at("10:00:00"), Some("a"));
        s.until("10:05:12", Some("a"));
        assert_eq!(s.time(), (312, 4823, 22323));
        assert_eq!(clock_text(312) + " " + &clock_text(4823) + " " + &clock_text(22323), "05:12 1:20:23 6:12:03");
    }

    #[test]
    fn the_taskbar_does_not_end_a_use() {
        let mut s = Sim::start("10:00:00");
        s.until("10:05:12", Some("a"));
        s.until("10:05:15", None);
        // the tick at 10:05:13 is the first one without A
        assert_eq!(s.time().0, 313);
        s.until("10:05:20", None);
        s.until("10:05:30", Some("a"));
        assert_eq!(s.time(), (313 + 9, 313 + 9, 313 + 9));

        let mut s = Sim::start("10:00:00");
        s.until("10:05:12", Some("a"));
        s.until("10:06:12", None);
        assert_eq!(s.time().0, 313);
        s.until("10:06:13", None);
        assert_eq!(s.view(), IDLE);
    }

    #[test]
    fn another_app_starts_over() {
        let mut s = Sim::start("10:00:00");
        s.until("10:01:00", Some("a"));
        s.until("10:01:05", Some("b"));
        assert_eq!(s.time().0, 4);
        s.until("10:01:06", Some("a"));
        assert_eq!(s.time(), (0, 61, 66));
        s.until("10:01:26", Some("a"));
        assert_eq!(s.time(), (20, 81, 86));
    }

    /// Both programs are still used after the merge, whichever of them the time goes to.
    #[test]
    fn merged_programs_are_one_use() {
        for (source, target) in [(1, 2), (2, 1)] {
            let mut s = Sim::start("10:00:00");
            s.until("10:01:00", Some("a"));
            s.shared.db.merge_apps(source, target).unwrap();
            s.until("10:01:05", Some("b"));
            assert_eq!(s.time(), (65, 65, 65), "{source} into {target}");
            s.until("10:02:00", Some("a"));
            assert_eq!(s.time(), (120, 120, 120), "{source} into {target}");
        }
    }

    #[test]
    fn away_and_sleep() {
        let mut s = Sim::start("10:00:00");
        s.until("10:05:12", Some("a"));
        s.still("10:10:11", Some("a"));
        assert_eq!(s.time().0, 611);
        s.still("10:10:12", Some("a"));
        assert_eq!(s.view(), StripView::Word(State::Away));
        assert_eq!(s.shared.db.total_seconds(at("00:00:00").date(), at("00:00:00").date()).unwrap(), 312);

        let mut s = Sim::start("10:00:00");
        s.until("10:05:12", Some("a"));
        s.input = at("11:00:00");
        s.tick(at("11:00:00"), Some("a"));
        assert_eq!(s.time(), (0, 312, 312));
        s.until("11:00:07", Some("a"));
        assert_eq!(s.time(), (7, 319, 319));
    }

    /// The last tick was at 10:05:12; the reader's clock goes on.
    #[test]
    fn no_new_ticks() {
        let mut s = Sim::start("10:00:00");
        s.until("10:05:12", Some("a"));
        for (now, want) in [("10:05:13", Some(313)), ("10:05:20", Some(314)), ("10:05:27", Some(314)), ("10:05:28", None)] {
            let v = s.shared.strip_view(at(now)).unwrap().unwrap();
            assert_eq!(v, want.map_or(IDLE, |n| StripView::Time { session: n, app_today: n, screen_today: n }), "{now}");
        }
    }

    #[test]
    fn midnight() {
        let s = Sim::new("23:00:00");
        let next = |t: &str| at(t) + Duration::days(1);
        *s.shared.live.lock() = LiveNow {
            state: State::Tracking,
            tick: next("00:00:20"),
            run: Some(RunNow { process: "a".into(), closed: 120, open_from: Some(at("23:59:30")) }),
        };
        let v = s.shared.strip_view(next("00:00:20")).unwrap().unwrap();
        assert_eq!(v, StripView::Time { session: 170, app_today: 20, screen_today: 20 });
    }

    #[test]
    fn readers_never_see_half_a_write() {
        let mut s = Sim::start("10:00:00");
        s.until("10:00:30", Some("a"));
        let guard = LiveGuard::new(&s.shared);
        assert_eq!(s.shared.strip_view(s.now).unwrap(), None);
        // dropped without `done`: the write failed half way
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _g = guard;
            panic!("test");
        }));
        assert!(r.is_err());
        assert_eq!(s.shared.live_seq.load(Ordering::SeqCst) % 2, 0);
        assert!(s.shared.live.lock().run.is_none());
        assert_eq!(s.view(), IDLE);

        // somebody holds the database
        s.until("10:00:31", Some("a"));
        assert_eq!(s.time().0, 31);
        let c = s.shared.db.conn();
        let (shared, now) = (s.shared.clone(), s.now);
        assert_eq!(std::thread::spawn(move || shared.strip_view(now).unwrap()).join().unwrap(), None);
        drop(c);
        assert_eq!(s.time().0, 31);
    }

    /// What is shown is always what is really counted.
    #[test]
    fn an_hour_of_switching() {
        let mut s = Sim::new("10:00:00");
        let (mut seed, mut front, mut counted) = (7u32, None, 0);
        for i in 0..3600 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            let next = match (seed >> 16) & 63 {
                0..=2 => Some("a"),
                3..=5 => Some("b"),
                6 | 7 => None,
                _ => front,
            };
            counted += i64::from(i > 0 && front.is_some());
            front = next;
            s.input = at("10:00:00") + Duration::seconds(i);
            s.tick(s.input, front);
            match s.view() {
                StripView::Time { screen_today, session, app_today } => {
                    assert_eq!(screen_today, counted, "tick {i}");
                    assert!(session <= app_today && app_today <= screen_today);
                }
                v => assert_eq!((v, front), (IDLE, None)),
            }
        }
        assert!(counted > 2000);
    }

    #[test]
    fn clock() {
        let all = [-5, 0, 312, 3599, 3600, 4823, 36000, 86400, 360000].map(clock_text);
        assert_eq!(all, ["00:00", "00:00", "05:12", "59:59", "1:00:00", "1:20:23", "10:00:00", "24:00:00", "99:59:59"]);
    }
}
