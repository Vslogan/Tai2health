//! Which part of the time the browser extensions report counts (#326).
//!
//! An extension knows the page, but not whether somebody is there. So a record waits here until the tracker has decided
//! that about all of its time ([`crate::session::Engine::settled`]). Then it loses what lies in a stretch without the
//! user (away, locked, paused, the computer asleep) and the time its browser was not in front, and is written.

use std::collections::VecDeque;

use chrono::{Duration, NaiveDateTime};

use crate::filter::process_key;
use crate::pending::Write;
use crate::session::SUSPEND_GAP_SECS;
use crate::tracker::Shared;

/// How long the stretches are kept, for records that come late: an extension sends what it could not deliver once it is
/// connected again.
const KEEP_HOURS: i64 = 48;
/// When more records wait, the oldest are written with what is known about their time.
const MAX_HELD: usize = 2000;
/// A record can end this much after the tick that looks at it.
const AHEAD_SECS: i64 = 5;

/// A record of an extension.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Page {
    /// The browser it came from, as a [`process_key`]. None = not known.
    pub browser: Option<String>,
    pub url: String,
    pub title: String,
    /// Address of the icon, or empty.
    pub icon: String,
    pub start: NaiveDateTime,
    pub seconds: i64,
}

impl Page {
    fn end(&self) -> NaiveDateTime {
        self.start + Duration::seconds(self.seconds)
    }
}

/// What decides which part of a browser record counts (issue #326): the stretches in which nothing is counted (Away /
/// Locked / Paused / suspended), and who was in front.
#[derive(Debug, Default)]
pub(crate) struct WebGate {
    /// Start of the current stretch; None while counting.
    open: Option<NaiveDateTime>,
    /// Closed stretches `[from, to)`, oldest first.
    closed: Vec<(NaiveDateTime, NaiveDateTime)>,
    /// Oldest first. Times without an entry are unknown.
    front: VecDeque<Front>,
    /// Records whose time is not settled yet, oldest first.
    held: VecDeque<Page>,
    /// A tracker is running and will settle them. Without one (tests) records are written at once.
    holding: bool,
    /// The latest moment heard of.
    clock: Option<NaiveDateTime>,
}

/// A program seen in front at every tick from `from` to `to`.
#[derive(Debug)]
struct Front {
    /// See [`process_key`].
    key: String,
    from: NaiveDateTime,
    to: NaiveDateTime,
}

impl WebGate {
    /// The clock was set back, or summer time ended: what lies after `now` was another time.
    fn at(&mut self, now: NaiveDateTime) {
        if self.clock.replace(now).is_some_and(|t| now < t) {
            self.front.retain(|f| f.from < now);
            self.closed.retain(|w| w.0 < now);
            self.front.iter_mut().for_each(|f| f.to = f.to.min(now));
            self.closed.iter_mut().for_each(|w| w.1 = w.1.min(now));
            self.open = self.open.map(|t| t.min(now));
        }
    }

    fn saw_in_front(&mut self, now: NaiveDateTime, key: String) {
        self.at(now);
        match self.front.back_mut() {
            Some(f) if f.key == key && now >= f.to && (now - f.to).num_seconds() <= SUSPEND_GAP_SECS => f.to = now,
            _ => {
                let keep = now - Duration::hours(KEEP_HOURS);
                while self.front.front().is_some_and(|f| f.to < keep) {
                    self.front.pop_front();
                }
                self.front.push_back(Front { key, from: now, to: now });
            }
        }
    }

    /// The parts of a record `[start, start + secs)` that count, in order: without the stretches and, for a known
    /// `browser`, without the time another program was in front. The extensions up to 0.1.2 also count a page that loads
    /// while the browser is in the background. A browser never seen in front is not judged: its windows can belong to a
    /// process with another name.
    fn parts(&self, browser: Option<&str>, start: NaiveDateTime, secs: i64) -> Vec<(NaiveDateTime, NaiveDateTime)> {
        let mut parts = vec![(start, start + Duration::seconds(secs.max(0)))];
        let open = self.open.map(|a| (a, NaiveDateTime::MAX));
        let browser = browser.filter(|b| self.front.iter().any(|f| f.key == *b));
        let others = self.front.iter().filter(|f| browser.is_some_and(|b| b != f.key)).map(|f| (f.from, f.to));
        for (lo, hi) in self.closed.iter().copied().chain(open).chain(others) {
            parts = without(parts, lo, hi);
        }
        parts
    }
}

/// `parts` without the time from `lo` to `hi`.
fn without(parts: Vec<(NaiveDateTime, NaiveDateTime)>, lo: NaiveDateTime, hi: NaiveDateTime) -> Vec<(NaiveDateTime, NaiveDateTime)> {
    parts.into_iter().flat_map(|(a, b)| if lo < hi && a < hi && b > lo { [(a, lo), (hi, b)] } else { [(a, b), (b, b)] }).filter(|(a, b)| a < b).collect()
}

impl Shared {
    /// True while nothing is counted (Away / Locked / Paused): a newly connected extension starts asleep.
    pub(crate) fn is_web_asleep(&self) -> bool {
        self.is_paused() || self.web_gate.lock().open.is_some()
    }

    /// The parts `(start, seconds)` of a browser record that may be stored: nothing inside an Away / Locked / Paused /
    /// suspended stretch (or after the current pause began), and nothing while another program than `browser` (a
    /// [`process_key`]) was in front. None = the browser is not known: whoever was in front does not matter then.
    pub(crate) fn web_parts(&self, browser: Option<&str>, start: NaiveDateTime, secs: i64) -> Vec<(NaiveDateTime, i64)> {
        let paused_at = *self.paused_at.lock();
        let mut parts = self.web_gate.lock().parts(browser, start, secs);
        if let Some(p) = paused_at {
            parts = without(parts, p, NaiveDateTime::MAX);
        }
        parts.into_iter().map(|(a, b)| (a, (b - a).num_seconds())).filter(|p| p.1 > 0).collect()
    }

    /// The program in front at this tick, counted or not, for [`Shared::web_parts`].
    pub(crate) fn saw_in_front(&self, now: NaiveDateTime, process: &str) {
        self.web_gate.lock().saw_in_front(now, process_key(process));
    }

    /// Feed the engine's sleep state after a tick: keeps the stretches for [`Shared::web_parts`] and fires `on_web` on
    /// transitions.
    pub(crate) fn update_web_gate(&self, now: NaiveDateTime, asleep_since: Option<NaiveDateTime>, gap: Option<(NaiveDateTime, NaiveDateTime)>) {
        let mut signals: Vec<&'static str> = Vec::new();
        {
            let mut g = self.web_gate.lock();
            g.at(now);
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
            let keep = now - Duration::hours(KEEP_HOURS);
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

    /// A tracker is running: from now on records wait until it has settled their time.
    pub(crate) fn hold_pages(&self) {
        self.web_gate.lock().holding = true;
    }

    /// A record of an extension came in.
    pub(crate) fn add_page(&self, page: Page) {
        let ready = {
            let mut g = self.web_gate.lock();
            g.held.push_back(page);
            let n = if g.holding { g.held.len().saturating_sub(MAX_HELD) } else { g.held.len() };
            g.held.drain(..n).collect()
        };
        self.write_pages(ready);
    }

    /// Write the records whose time is settled up to `settled`. Called at every tick, after [`Shared::update_web_gate`].
    pub(crate) fn write_settled_pages(&self, now: NaiveDateTime, settled: NaiveDateTime) {
        let ready = {
            let mut g = self.web_gate.lock();
            // One that ends later than now is from before the clock was set back: nothing more gets known about it.
            let ahead = now + Duration::seconds(AHEAD_SECS);
            let (ready, held): (VecDeque<Page>, VecDeque<Page>) = g.held.drain(..).partition(|p| p.end() <= settled || p.end() > ahead);
            g.held = held;
            ready.into()
        };
        self.write_pages(ready);
    }

    /// The tracker ends: write all that waits.
    pub(crate) fn write_all_pages(&self) {
        let ready = {
            let mut g = self.web_gate.lock();
            g.holding = false;
            g.held.drain(..).collect()
        };
        self.write_pages(ready);
    }

    fn write_pages(&self, pages: Vec<Page>) {
        let (mut writes, mut icons) = (Vec::new(), Vec::new());
        for p in pages {
            let parts = self.web_parts(p.browser.as_deref(), p.start, p.seconds);
            let secs: i64 = parts.iter().map(|x| x.1).sum();
            if secs < p.seconds {
                log::debug!("web record {}: dropped {} of {} s (paused / away / not in front)", crate::url::domain(&p.url), p.seconds - secs, p.seconds);
            }
            if secs > 0 {
                writes.extend(parts.into_iter().map(|(start, seconds)| Write::Page { url: p.url.clone(), title: p.title.clone(), start, seconds }));
                icons.push((p.url, p.icon));
            }
        }
        if writes.is_empty() || !self.write_time(writes) {
            return;
        }
        self.check_reminders();
        // After the pages, whose rows they go to.
        for (url, icon) in icons {
            crate::webserver::want_icon(self, &url, &icon);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use chrono::NaiveDate;
    use parking_lot::Mutex;

    use super::*;
    use crate::config::Config;
    use crate::db::Db;
    use crate::session::{Engine, Observation, Observed};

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
        assert_eq!(shared.web_parts(None, ndt("10:00:00"), 900), [(ndt("10:00:00"), 300)]);
        // a record starting inside the open stretch is dropped
        assert!(shared.web_parts(None, ndt("10:06:00"), 60).is_empty());
        // back at 10:20
        shared.update_web_gate(ndt("10:20:00"), None, None);
        assert_eq!(*got.lock(), ["sleep", "wake"]);
        assert!(!shared.is_web_asleep());
        assert!(shared.web_parts(None, ndt("10:12:00"), 60).is_empty(), "inside the closed stretch");
        assert_eq!(shared.web_parts(None, ndt("10:20:00"), 60), [(ndt("10:20:00"), 60)]);
        // suspend gap while counting: sleep + wake, the gap is a stretch
        shared.update_web_gate(ndt("12:00:00"), None, Some((ndt("10:30:00"), ndt("12:00:00"))));
        assert_eq!(*got.lock(), ["sleep", "wake", "sleep", "wake"]);
        assert_eq!(shared.web_parts(None, ndt("10:25:00"), 7200), [(ndt("10:25:00"), 300), (ndt("12:00:00"), 1500)], "before and after it");
        // paused at 12:30: a new client starts asleep, records starting after it are dropped
        shared.set_paused_at(true, ndt("12:30:00"));
        assert!(shared.is_web_asleep());
        assert!(shared.web_parts(None, ndt("12:31:00"), 60).is_empty());
        // a record from before the pause, sent right after it (before the tracker ticks), is cut at the pause
        assert_eq!(shared.web_parts(None, ndt("12:00:00"), 1800 + 5), [(ndt("12:00:00"), 1800)]);
        assert_eq!(shared.web_parts(None, ndt("12:10:00"), 60), [(ndt("12:10:00"), 60)]);
        // resumed: the cut goes away (the engine's closed stretch covers the pause from then on)
        shared.set_paused_at(false, ndt("12:40:00"));
        assert_eq!(shared.web_parts(None, ndt("12:41:00"), 60), [(ndt("12:41:00"), 60)]);
    }

    /// #326: a page counts only while its browser is in front, whatever the extension says.
    #[test]
    fn web_time_needs_the_browser_in_front() {
        let shared = shared_mem();
        let see = |from: &str, secs: i64, app: &str| {
            for i in 0..secs {
                shared.saw_in_front(ndt(from) + Duration::seconds(i), app);
            }
        };
        see("10:00:00", 60, "chrome");
        see("10:01:00", 1800, "Code");
        see("10:31:00", 30, "Chrome.exe");
        see("10:31:30", 30, "msedge");
        // a page that loaded behind the editor and was left at 10:31:30
        let parts = |b: Option<&str>, from: &str, secs| shared.web_parts(b, ndt(from), secs);
        assert_eq!(parts(Some("chrome"), "10:01:05", 1825), [(ndt("10:30:59"), 31)]);
        // counted all the time
        assert_eq!(parts(Some("chrome"), "10:00:00", 1890), [(ndt("10:00:00"), 60), (ndt("10:30:59"), 31)]);
        assert_eq!(parts(Some("msedge"), "10:31:30", 30), [(ndt("10:31:30"), 30)]);
        assert!(parts(Some("msedge"), "10:10:00", 60).is_empty());
        assert_eq!(parts(None, "10:10:00", 60), [(ndt("10:10:00"), 60)], "a browser nobody knows");
        assert_eq!(parts(Some("firefox"), "10:10:00", 60), [(ndt("10:10:00"), 60)], "never seen in front");
        // before Tai started, and while its ticks failed: not known, so it counts
        assert_eq!(parts(Some("chrome"), "09:59:00", 60), [(ndt("09:59:00"), 60)]);
        see("10:40:00", 10, "msedge");
        assert_eq!(parts(Some("chrome"), "10:32:00", 480), [(ndt("10:32:00"), 480)]);
        // both rules together
        see("10:50:00", 40, "chrome");
        shared.update_web_gate(ndt("10:50:40"), Some(ndt("10:50:30")), None);
        see("10:50:40", 10, "chrome");
        shared.update_web_gate(ndt("10:50:50"), None, None);
        see("10:50:50", 10, "chrome");
        see("10:51:00", 61, "Code");
        assert_eq!(parts(Some("chrome"), "10:50:00", 120), [(ndt("10:50:00"), 30), (ndt("10:50:50"), 10)]);
        // forgotten after two days
        shared.saw_in_front(ndt("10:00:00") + Duration::days(3), "Code");
        assert_eq!(shared.web_gate.lock().front.len(), 1);
    }

    /// The tracker with a clock of its own: one tick a second with the browser in front, and an extension that sends a
    /// record every minute like 0.1.3 or only when the page is left like 0.1.2.
    struct Sim {
        shared: Arc<Shared>,
        engine: Engine,
        now: NaiveDateTime,
        input: NaiveDateTime,
        sound: bool,
        /// The browser itself is on the ignore list.
        ignored: bool,
        /// The page in front since then.
        page: Option<NaiveDateTime>,
        every_minute: bool,
    }

    impl Sim {
        fn new(every_minute: bool) -> Self {
            let now = ndt("10:00:00");
            let shared = shared_mem();
            shared.hold_pages();
            Self { shared, engine: Engine::new(), now, input: now, sound: false, ignored: false, page: Some(now), every_minute }
        }

        fn send(&mut self, end: NaiveDateTime) {
            let start = self.page.expect("a page");
            self.page = Some(end);
            self.shared.add_page(Page {
                browser: Some("chrome".into()),
                url: "https://a.com/".into(),
                title: String::new(),
                icon: String::new(),
                start,
                seconds: (end - start).num_seconds(),
            });
        }

        fn tick(&mut self) {
            let idle_ms = (self.now - self.input).num_milliseconds() as u64;
            self.shared.saw_in_front(self.now, "chrome");
            self.engine.tick(&Observation {
                now: self.now,
                foreground: Some(Observed { process: "chrome".into(), exe_path: "x".into(), trackable: !self.ignored, title: None }),
                idle_ms,
                locked: false,
                audio_playing: self.sound && idle_ms >= 60_000,
                sleep_watch: true,
                paused: false,
                fullscreen: false,
                presence_absent: false,
            });
            self.shared.update_web_gate(self.now, self.engine.asleep_since(), self.engine.last_gap());
            self.shared.write_settled_pages(self.now, self.engine.settled());
        }

        fn until(&mut self, to: &str, input: bool) -> i64 {
            while self.now < ndt(to) {
                self.now += Duration::seconds(1);
                if input {
                    self.input = self.now;
                }
                if self.every_minute && (self.now - self.page.unwrap()).num_seconds() >= 60 {
                    self.send(self.now);
                }
                self.tick();
            }
            self.stored()
        }

        fn stored(&self) -> i64 {
            let d = NaiveDate::from_ymd_opt(2026, 1, 5).unwrap();
            self.shared.db.web_totals(d, d.succ_opt().unwrap()).unwrap().0
        }
    }

    /// Nobody touches the PC from 10:02 on. Tai notices at 10:07; the minutes in between never count, however often the
    /// extension sends its records.
    #[test]
    fn minutes_before_an_absence_do_not_count() {
        for every_minute in [true, false] {
            let mut s = Sim::new(every_minute);
            s.until("10:02:00", true);
            assert!(s.until("10:06:59", false) <= 120, "nothing beyond the last input is written ahead of time");
            s.until("10:20:00", false);
            s.send(s.now);
            s.tick();
            assert_eq!(s.stored(), 120, "every minute: {every_minute}");
        }
    }

    #[test]
    fn reading_without_input_counts_once_there_is_input_again() {
        let mut s = Sim::new(true);
        s.until("10:01:00", true);
        assert_eq!(s.until("10:04:30", false), 60);
        assert_eq!(s.until("10:05:00", true), 300);
    }

    #[test]
    fn a_video_is_written_while_it_plays() {
        for ignored in [false, true] {
            let mut s = Sim::new(true);
            (s.sound, s.ignored) = (true, ignored);
            let n = s.until("10:30:00", false);
            assert!((1620..=1800).contains(&n), "{n}, ignored: {ignored}");
            // it ends and nobody is there
            s.sound = false;
            let n = s.until("10:40:00", false);
            assert!((1740..=1800).contains(&n), "{n}, ignored: {ignored}");
        }
    }

    /// The computer sleeps with the page in front. Its record can come in before the first tick after that.
    #[test]
    fn a_night_asleep_does_not_count() {
        for every_minute in [true, false] {
            let mut s = Sim::new(every_minute);
            s.until("10:02:30", true);
            s.now = ndt("18:00:00");
            s.input = s.now;
            s.send(s.now);
            assert!(s.stored() <= 150);
            s.tick();
            assert_eq!(s.stored(), 150, "every minute: {every_minute}");
            assert_eq!(s.until("18:01:00", true), if every_minute { 210 } else { 150 });
        }
    }

    #[test]
    fn records_wait_for_the_tracker_only() {
        let s = shared_mem();
        let page = |from: &str, seconds| Page { browser: None, url: "https://a.com/".into(), title: String::new(), icon: String::new(), start: ndt(from), seconds };
        let stored = || s.db.web_totals(ndt("00:00:00").date(), ndt("00:00:00").date()).unwrap().0;
        s.add_page(page("10:00:00", 10));
        assert_eq!(stored(), 10, "without a tracker nobody would settle it");
        s.hold_pages();
        s.add_page(page("10:01:00", 10));
        s.write_settled_pages(ndt("10:01:10"), ndt("10:01:09"));
        assert_eq!(stored(), 10);
        s.write_settled_pages(ndt("10:01:11"), ndt("10:01:10"));
        assert_eq!(stored(), 20);
        // from before the clock was set back by an hour
        s.add_page(page("11:01:00", 10));
        s.write_settled_pages(ndt("10:01:12"), ndt("10:01:12"));
        assert_eq!(stored(), 30);
        s.add_page(page("10:01:20", 10));
        s.write_all_pages();
        assert_eq!(stored(), 40);
        s.hold_pages();
        for _ in 0..MAX_HELD + 3 {
            s.add_page(page("10:30:00", 1));
        }
        assert_eq!(stored(), 43, "not without end");
    }

    /// End of summer time: 02:00 to 03:00 comes twice. What was in front the first time says nothing about the second.
    #[test]
    fn an_hour_that_comes_twice() {
        let s = shared_mem();
        let see = |from: &str, secs: i64, app: &str| (0..secs).for_each(|i| s.saw_in_front(ndt(from) + Duration::seconds(i), app));
        see("01:40:00", 600, "msedge");
        see("01:50:00", 600, "chrome");
        see("02:00:00", 3600, "msedge");
        s.update_web_gate(ndt("02:59:59"), Some(ndt("02:59:00")), None);
        see("02:00:00", 1, "chrome");
        s.update_web_gate(ndt("02:00:00"), None, None);
        see("02:00:01", 1200, "chrome");
        assert_eq!(s.web_parts(Some("chrome"), ndt("02:05:00"), 600), [(ndt("02:05:00"), 600)]);
        assert_eq!(s.web_parts(Some("msedge"), ndt("02:05:00"), 600), [], "only the first time");
        assert_eq!(s.web_parts(Some("chrome"), ndt("01:55:00"), 60), [(ndt("01:55:00"), 60)]);
    }
}
