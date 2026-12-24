//! Writing recorded time, and keeping what could not be written.
//!
//! A write can fail for a while: the disk is full, an I/O error, another program holds the file. The time waits here
//! then and is written later. Kept in memory only: what still waits when Tai exits is lost (and logged).
//!
//! When only some writes fail (a damaged spot in the file), the others go on, and those few are given up after a while.

use std::collections::{HashSet, VecDeque};
use std::time::{Duration, Instant};

use anyhow::Result;
use chrono::NaiveDateTime;
use rusqlite::ErrorCode;

use crate::diag::{clip, scrub_urls, Throttle};
use crate::session::{Segment, TitleSpan};
use crate::tracker::Shared;

/// Recorded time on its way to the database.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Write {
    App(Segment),
    /// Time of an app that is linked to the one in front.
    Link { process: String, start: NaiveDateTime, seconds: i64 },
    /// After the time of their apps, which limits them.
    Titles(Vec<TitleSpan>),
    Page { url: String, title: String, start: NaiveDateTime, seconds: i64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    App,
    Link,
    Titles,
    Page,
}

impl Write {
    fn kind(&self) -> Kind {
        match self {
            Write::App(_) => Kind::App,
            Write::Link { .. } => Kind::Link,
            Write::Titles(_) => Kind::Titles,
            Write::Page { .. } => Kind::Page,
        }
    }

    /// For the log: no title and no full address.
    fn what(&self) -> String {
        match self {
            Write::App(s) => s.process.clone(),
            Write::Link { process, .. } => format!("link {process}"),
            Write::Titles(_) => "window titles".into(),
            Write::Page { url, .. } => format!("web {}", crate::url::domain(url)),
        }
    }

    /// Seconds of use that are lost without it.
    fn seconds(&self) -> i64 {
        match self {
            Write::App(s) => s.seconds,
            Write::Page { seconds, .. } => *seconds,
            Write::Link { .. } | Write::Titles(_) => 0,
        }
    }
}

/// The oldest go first when there are more.
const MAX_WAITING: usize = 5000;
/// Wait after the first, second, … failed try in a row. Always longer than one try takes while another program has the
/// database (10 s): the next access in the same tick would wait as long again.
const WAIT: [Duration; 3] = [Duration::from_secs(15), Duration::from_secs(30), Duration::from_secs(60)];
/// Failing for this long counts as an error the user should see.
const TELL_AFTER: Duration = Duration::from_secs(60);
/// A failure that goes on is logged again after this long.
const LOG_EVERY: Duration = Duration::from_secs(600);
/// A write is given up after this many failed tries that count, see [`Waiting::alone`].
const GIVE_UP: u32 = 10;
/// Longest time for one round: a tick must not take too long.
const ROUND: Duration = Duration::from_secs(5);
/// When Tai exits, failed tries may take this long in all: on a dying disk each can take seconds.
const LAST_ROUND: Duration = Duration::from_secs(10);

#[derive(Debug)]
struct Waiting {
    /// Counts up, the queue is in this order.
    id: u64,
    write: Write,
    /// The first failed try.
    since: Option<Instant>,
    tries: usize,
    /// Failed tries that count: something else was written since the one before, so the fault lies with this write.
    alone: u32,
    /// [`Pending::written`] at the last try.
    seen: u64,
    /// Not before.
    next: Option<Instant>,
}

pub(crate) struct Pending {
    queue: VecDeque<Waiting>,
    last_id: u64,
    /// How many writes have changed the database.
    written: u64,
    /// By [`Kind`]: when one of them did last.
    worked: [Option<Instant>; 4],
    trouble: Option<Trouble>,
    /// The log says since then that something waits.
    told: Option<Instant>,
    /// Something new came since the last round.
    fresh: bool,
    round: Duration,
    log: Throttle,
}

impl Default for Pending {
    fn default() -> Self {
        Self {
            queue: VecDeque::new(),
            last_id: 0,
            written: 0,
            worked: [None; 4],
            trouble: None,
            told: None,
            fresh: false,
            round: ROUND,
            log: Throttle::new(LOG_EVERY, 6),
        }
    }
}

/// Nothing can be written for now.
#[derive(Debug)]
struct Trouble {
    since: Instant,
    tries: usize,
    next: Instant,
    /// The last error was about the whole file, see [`hits_all`].
    all: bool,
    logged: Instant,
}

fn code(e: &anyhow::Error) -> Option<ErrorCode> {
    e.chain().find_map(|c| c.downcast_ref::<rusqlite::Error>()).and_then(|e| e.sqlite_error_code())
}

/// Whether the same write can work later. Not for errors that are about the data itself.
fn can_wait(e: &anyhow::Error) -> bool {
    code(e).is_some_and(|c| {
        !matches!(
            c,
            ErrorCode::ConstraintViolation
                | ErrorCode::TypeMismatch
                | ErrorCode::TooBig
                | ErrorCode::ParameterOutOfRange
                | ErrorCode::ApiMisuse
                | ErrorCode::NotFound
                | ErrorCode::Unknown
        )
    })
}

/// The error is about the whole file: no other access would do better, and trying can take ten seconds each.
pub(crate) fn hits_all(e: &anyhow::Error) -> bool {
    code(e).is_some_and(|c| {
        matches!(
            c,
            ErrorCode::DatabaseBusy
                | ErrorCode::DatabaseLocked
                | ErrorCode::DiskFull
                | ErrorCode::ReadOnly
                | ErrorCode::CannotOpen
                | ErrorCode::PermissionDenied
                | ErrorCode::OutOfMemory
                | ErrorCode::NotADatabase
                | ErrorCode::FileLockingProtocolFailed
        )
    })
}

fn text(e: &anyhow::Error) -> String {
    clip(&scrub_urls(&format!("{e:#}")), 300)
}

impl Pending {
    /// One round: write what waits. After a round that showed that nothing can be written, nothing is tried until the wait
    /// is over. `last`: Tai exits, so try everything, whatever the waits. True when something was written and the database
    /// is not stuck: only then is it worth asking it for more.
    fn drain(&mut self, now: Instant, last: bool, mut write: impl FnMut(&Write) -> Result<bool>) -> bool {
        // Something new can tell at once whether only some writes fail.
        let fresh = std::mem::take(&mut self.fresh);
        if !last && self.trouble.as_ref().is_some_and(|t| now < t.next && (t.all || !fresh)) {
            return false;
        }
        let started = Instant::now();
        let mut wasted = Duration::ZERO;
        let (before, mut all, mut caught_up) = (self.written, false, false);
        // What failed in this round.
        let mut bad = HashSet::new();
        // The last error that is not known to be the fault of one write.
        let mut unsure = None;
        let mut todo = self.order(now, last);
        while let Some((id, again)) = todo.pop_front() {
            let over = if last { wasted > LAST_ROUND } else { started.elapsed() > self.round };
            if all || over {
                break;
            }
            let Ok(i) = self.queue.binary_search_by_key(&id, |w| w.id) else { continue };
            let what = self.queue[i].write.what();
            let early = self.app_waits(i);
            if early || bad.contains(&what) {
                if !again {
                    // After all the others.
                    todo.push_back((id, true));
                    continue;
                }
                // While nothing works, more failures of the same say nothing new.
                if !last && (early || self.written == before) {
                    continue;
                }
            }
            // Taken out for the try: a write that panics is lost, not tried again and again.
            let Some(mut w) = self.queue.remove(i) else { continue };
            let tried = Instant::now();
            match write(&w.write) {
                Ok(changed) => {
                    if changed {
                        self.written += 1;
                        self.worked[w.write.kind() as usize] = Some(now);
                    }
                    caught_up |= w.since.is_some();
                }
                Err(e) if can_wait(&e) => {
                    wasted += tried.elapsed();
                    all = hits_all(&e);
                    let counts = !all && self.written > w.seen;
                    w.since.get_or_insert(now);
                    w.seen = self.written;
                    w.next = Some(now + WAIT[w.tries.min(WAIT.len() - 1)]);
                    w.tries += 1;
                    w.alone += u32::from(counts);
                    if w.alone >= GIVE_UP {
                        self.log(now, format!("record {what}: {}; given up, {} s are lost", text(&e), w.write.seconds()));
                        self.told = None;
                    } else {
                        if counts && w.alone == 1 {
                            self.tell(now, &what, &e);
                        }
                        if all || w.alone == 0 {
                            unsure = Some((what.clone(), e));
                        }
                        self.queue.insert(i, w);
                    }
                    bad.insert(what);
                }
                Err(e) => {
                    self.log(now, format!("record {what}: {}", text(&e)));
                }
            }
        }
        let some = self.written > before;
        if some || self.queue.is_empty() {
            self.trouble = None;
        }
        if self.queue.iter().all(|w| w.since.is_none()) {
            if let Some(t) = self.told.take().filter(|_| caught_up) {
                log::info!("what could not be written is stored now, after {} s", now.duration_since(t).as_secs());
            }
        }
        if let Some((what, e)) = unsure.filter(|_| all || !some) {
            self.stuck(now, &what, &e, all);
        }
        some && !all
    }

    /// The ids of what is due, each with `false` = not put off yet. What can be expected to work comes first: when one
    /// write failed, others for the same app or website can fail as well, and must not hold up the rest.
    fn order(&self, now: Instant, last: bool) -> VecDeque<(u64, bool)> {
        let bad: HashSet<String> = self.queue.iter().filter(|w| w.since.is_some()).map(|w| w.write.what()).collect();
        let due = self.queue.iter().filter(|w| last || w.next.is_none_or(|t| t <= now));
        let mut due: Vec<_> = due.map(|w| (bad.contains(&w.write.what()), w.next, w.id)).collect();
        due.sort_unstable();
        due.into_iter().map(|(_, _, id)| (id, false)).collect()
    }

    /// At `i` are window titles, and time of their app still waits. That time limits them, so it has to be there first.
    fn app_waits(&self, i: usize) -> bool {
        let Write::Titles(spans) = &self.queue[i].write else { return false };
        self.queue.iter().take(i).any(|w| matches!(&w.write, Write::App(s) if spans.iter().any(|t| t.process == s.process)))
    }

    /// Since when recorded time may get lost: a write failed, and none of its kind has worked since.
    fn failing_since(&self) -> Option<Instant> {
        let lost = |w: &Waiting| w.since.filter(|t| self.worked[w.write.kind() as usize].is_none_or(|ok| ok < *t));
        self.queue.iter().filter_map(lost).min()
    }

    /// False when it was left out: the same line, or many of them, a short time ago.
    fn log(&mut self, now: Instant, line: String) -> bool {
        let Some(n) = self.log.check(&line, now) else { return false };
        log::error!("{line}{}", if n > 0 { format!(" ({n} more like this)") } else { String::new() });
        true
    }

    fn tell(&mut self, now: Instant, what: &str, e: &anyhow::Error) {
        if self.log(now, format!("record {what}: {}; kept, trying again", text(e))) {
            self.told.get_or_insert(now);
        }
    }

    /// Nothing can be written for now, as `what` showed.
    fn stuck(&mut self, now: Instant, what: &str, e: &anyhow::Error, all: bool) {
        if self.trouble.is_none() {
            self.tell(now, what, e);
            self.trouble = Some(Trouble { since: now, tries: 0, next: now, all, logged: now });
        }
        let Some(t) = &mut self.trouble else { return };
        t.next = now + WAIT[t.tries.min(WAIT.len() - 1)];
        t.tries += 1;
        t.all = all;
        if now.duration_since(t.logged) >= LOG_EVERY {
            t.logged = now;
            self.told.get_or_insert(t.since);
            let (secs, n) = (now.duration_since(t.since).as_secs(), self.queue.len());
            log::error!("still cannot write to the database ({secs} s, {n} record(s) wait): {}", text(e));
        }
    }

    fn add(&mut self, writes: Vec<Write>) {
        self.fresh |= !writes.is_empty();
        for write in writes {
            self.last_id += 1;
            self.queue.push_back(Waiting { id: self.last_id, write, since: None, tries: 0, alone: 0, seen: self.written, next: None });
        }
        let over = self.queue.len().saturating_sub(MAX_WAITING);
        if over > 0 {
            let lost: i64 = self.queue.drain(..over).map(|w| w.write.seconds()).sum();
            log::error!("too much waits for the database: {over} record(s) dropped, {lost} s");
        }
    }
}

impl Shared {
    /// Write recorded time, after what still waits from before. True when something was written and the database is not
    /// stuck.
    pub(crate) fn write_time(&self, writes: Vec<Write>) -> bool {
        self.write_time_at(writes, Instant::now(), false)
    }

    /// Try once more to write what waits, whatever the waits: the tracker ends. What still fails stays.
    pub(crate) fn write_waiting(&self) {
        self.write_time_at(Vec::new(), Instant::now(), true);
    }

    /// Forget what still waits: Tai exits, or the records were replaced.
    pub fn drop_waiting(&self) {
        let left = std::mem::take(&mut *self.pending.lock()).queue;
        *self.failing_since.lock() = None;
        if !left.is_empty() {
            log::error!("{} record(s) could not be written, {} s are lost", left.len(), left.iter().map(|w| w.write.seconds()).sum::<i64>());
        }
    }

    pub(crate) fn write_time_at(&self, writes: Vec<Write>, now: Instant, last: bool) -> bool {
        // Held while writing: the tracker and the extension threads both get here, and nothing may be written twice.
        let mut p = self.pending.lock();
        p.add(writes);
        let some = p.drain(now, last, |w| self.write_one(w));
        *self.failing_since.lock() = p.failing_since();
        some
    }

    /// Whether the database was changed. A write can work without that and says nothing about the file then: an app that
    /// is not known, time that was cleared since.
    fn write_one(&self, w: &Write) -> Result<bool> {
        let db = &self.db;
        let before = db.conn().total_changes();
        match w {
            Write::App(s) => {
                // The app is not known when storing it failed as well.
                if !db.record_app_duration(&s.process, s.seconds, s.start)? && !s.process.is_empty() && s.seconds > 0 {
                    db.ensure_app(&s.process, "", &s.exe_path, "")?;
                    db.record_app_duration(&s.process, s.seconds, s.start)?;
                }
            }
            Write::Link { process, start, seconds } => {
                db.record_link_duration(process, *seconds, *start)?;
            }
            Write::Titles(spans) => db.record_title_spans(spans)?,
            Write::Page { url, title, start, seconds } => db.record_web_duration(url, title, *seconds, *start)?,
        }
        Ok(db.conn().total_changes() != before)
    }

    /// Something still has to be written. False while another thread is at it: a tick must not wait for that.
    pub(crate) fn has_pending(&self) -> bool {
        self.pending.try_lock().is_some_and(|p| !p.queue.is_empty())
    }

    /// Writing has failed for a while: what is recorded now may get lost.
    pub fn writes_failing(&self) -> bool {
        self.writes_failing_at(Instant::now())
    }

    pub(crate) fn writes_failing_at(&self, now: Instant) -> bool {
        self.failing_since.lock().is_some_and(|t| now.duration_since(t) >= TELL_AFTER)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::config::Config;
    use crate::db::Db;
    use crate::diag::testlog::capture;

    fn at(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(&format!("2026-01-05 {s}"), "%Y-%m-%d %H:%M:%S").unwrap()
    }

    fn shared() -> Arc<Shared> {
        Shared::new(Arc::new(Db::open_in_memory().unwrap()), std::env::temp_dir(), Config::default())
    }

    fn app(process: &str, start: &str, seconds: i64) -> Write {
        Write::App(Segment { process: process.into(), exe_path: format!(r"C:\{process}.exe"), start: at(start), seconds })
    }

    fn page(url: &str, start: &str, seconds: i64) -> Write {
        Write::Page { url: url.into(), title: "Secret title".into(), start: at(start), seconds }
    }

    fn titles(process: &str) -> Write {
        Write::Titles(vec![TitleSpan { process: process.into(), start: at("10:00:00"), seconds: 60, title: None }])
    }

    fn read_only(s: &Shared, on: bool) {
        s.db.conn().pragma_update(None, "query_only", on).unwrap();
    }

    fn day(s: &Shared) -> (i64, i64) {
        let d = at("00:00:00").date();
        (s.db.total_seconds(d, d).unwrap(), s.db.web_totals(d, d).unwrap().0)
    }

    #[test]
    fn what_fails_is_written_later_and_once() {
        let s = shared();
        let t0 = Instant::now();
        let after = |secs: u64| t0 + Duration::from_secs(secs);
        assert!(s.write_time_at(vec![app("code", "10:00:00", 60)], t0, false));
        assert_eq!(day(&s), (60, 0), "an app nobody stored before is stored now");
        assert!(!s.has_pending());

        read_only(&s, true);
        let logs = capture(|| {
            let writes = vec![app("code", "10:01:00", 60), page("https://mail.example.com/secret?x=1", "10:01:00", 30)];
            assert!(!s.write_time_at(writes, after(60), false));
            assert!(!s.write_time_at(vec![app("term", "10:02:00", 60)], after(61), false));
            assert!(!s.write_time_at(vec![], after(75), false));
        });
        assert_eq!(day(&s), (60, 0));
        assert_eq!(logs.len(), 1, "{logs:?}");
        assert!(logs[0].starts_with("ERROR record code: ") && logs[0].ends_with("kept, trying again"), "{logs:?}");
        assert!(!s.writes_failing_at(after(100)));
        assert!(s.writes_failing_at(after(120)));

        read_only(&s, false);
        let logs = capture(|| assert!(!s.write_time_at(vec![], after(104), false)));
        assert!(logs.is_empty() && s.has_pending(), "the second try failed at 75 s: nothing before 105 s");
        let logs = capture(|| assert!(s.write_time_at(vec![], after(105), false)));
        assert_eq!(logs, ["INFO what could not be written is stored now, after 45 s"]);
        assert_eq!(day(&s), (180, 30));
        assert!(!s.has_pending() && !s.writes_failing_at(after(1000)));
        s.write_time_at(vec![], after(200), false);
        assert_eq!(day(&s), (180, 30), "nothing twice");
    }

    #[test]
    fn a_full_disk_loses_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let s = Shared::new(Arc::new(Db::open(&dir.path().join("data.db")).unwrap()), dir.path().into(), Config::default());
        let t0 = Instant::now();
        let limit = |n: i64| s.db.conn().query_row(&format!("PRAGMA max_page_count={n}"), [], |r| r.get::<_, i64>(0)).unwrap();
        let used: i64 = s.db.conn().query_row("PRAGMA page_count", [], |r| r.get(0)).unwrap();
        limit(used);
        for i in 0..200u64 {
            let url = format!("https://example.com/{i}/{}", "x".repeat(400));
            s.write_time_at(vec![page(&url, "10:00:00", 1)], t0 + Duration::from_secs(i * 60), false);
        }
        assert!(s.has_pending(), "the disk is full");
        assert!(day(&s).1 < 200);
        limit(1_000_000);
        // A slow disk needs more than one round.
        for i in (0..200).take_while(|_| s.has_pending()) {
            s.write_time_at(vec![], t0 + Duration::from_secs(20_000 + i), false);
        }
        assert_eq!(day(&s).1, 200);
    }

    /// A write the database refuses for its content does not hold up the others.
    #[test]
    fn bad_data_is_dropped() {
        let s = shared();
        s.db.ensure_app("bad", "", "", "").unwrap();
        s.db.conn()
            .execute_batch("CREATE TRIGGER t BEFORE INSERT ON HoursLogModels WHEN NEW.AppModelID=1 BEGIN SELECT RAISE(ABORT, 'no'); END")
            .unwrap();
        let logs = capture(|| assert!(s.write_time(vec![app("bad", "10:00:00", 60), app("good", "10:00:00", 60)])));
        assert_eq!(day(&s).0, 60);
        assert!(!s.has_pending());
        assert_eq!(logs.len(), 1, "{logs:?}");
        assert!(logs[0].starts_with("ERROR record bad: no") && !logs[0].contains("kept"), "{logs:?}");
    }

    #[test]
    fn a_write_that_panics_does_not_come_back() {
        let mut p = Pending::default();
        p.add(vec![app("bad", "10:00:00", 60), app("good", "10:00:00", 60)]);
        let mut seen = Vec::new();
        let mut write = |w: &Write| {
            assert_ne!(w.what(), "bad");
            seen.push(w.what());
            Ok(true)
        };
        let now = Instant::now();
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| p.drain(now, false, &mut write))).is_err());
        p.drain(now, false, &mut write);
        assert_eq!(seen, ["good"]);
    }

    fn sqlite(code: i32) -> anyhow::Error {
        rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(code), None).into()
    }

    const DAMAGED: i32 = rusqlite::ffi::SQLITE_CORRUPT;
    const NO_DISK: i32 = rusqlite::ffi::SQLITE_IOERR;

    /// A damaged spot: one write never works, all the others do.
    #[test]
    fn one_write_that_never_works_does_not_hold_up_the_others() {
        let mut p = Pending::default();
        let t0 = Instant::now();
        let mut written = Vec::new();
        let mut last = 0;
        p.add(vec![page("https://bad.com/", "10:00:00", 30)]);
        let logs = capture(|| {
            for s in 0..1200u64 {
                if s % 60 == 0 {
                    p.add(vec![app("code", "10:00:00", 60), titles("code"), page("https://good.com/", "10:00:00", 60)]);
                }
                p.drain(t0 + Duration::from_secs(s), false, |w| {
                    if w.what() == "web bad.com" {
                        last = s;
                        return Err(sqlite(DAMAGED));
                    }
                    written.push((s, w.what()));
                    Ok(true)
                });
                assert!(p.trouble.is_none(), "the database works");
            }
        });
        assert_eq!(written.len(), 60);
        assert!(written.iter().all(|(s, _)| s % 60 == 0), "nobody waits: {written:?}");
        assert!((500..700).contains(&last), "tried for about ten minutes, not {last} s");
        assert!(p.queue.is_empty());
        assert_eq!(p.failing_since(), None);
        assert_eq!(logs.len(), 2, "{logs:?}");
        assert!(logs[0].starts_with("ERROR record web bad.com: ") && logs[0].ends_with("; kept, trying again"), "{logs:?}");
        assert!(logs[1].ends_with("; given up, 30 s are lost"), "{logs:?}");
    }

    /// The same for all the time of one app, when nothing but apps is recorded.
    #[test]
    fn an_app_that_never_works_does_not_hold_up_the_others() {
        let mut p = Pending::default();
        let t0 = Instant::now();
        let after = |secs: u64| t0 + Duration::from_secs(secs);
        let mut late = Vec::new();
        let (mut lost, mut told) = (0, 0);
        let logs = capture(|| {
            for s in 0..3600u64 {
                if s % 60 == 0 {
                    p.add(vec![app(if s < 1200 { "bad" } else { "good" }, "10:00:00", s as i64)]);
                }
                p.drain(after(s), false, |w| match w {
                    Write::App(a) if a.process == "good" => {
                        late.push(s as i64 - a.seconds);
                        Ok(true)
                    }
                    _ => Err(sqlite(DAMAGED)),
                });
                if s < 1200 {
                    assert_eq!(p.queue.len() as u64, s / 60 + 1, "nothing works, so nothing is given up");
                }
                lost = lost.max(p.queue.len());
                told += u32::from(p.failing_since().is_some_and(|t| after(s) - t >= TELL_AFTER));
            }
        });
        assert_eq!(late, [0; 40], "at once, with {lost} others waiting");
        assert!(p.queue.is_empty(), "given up in the end");
        assert_eq!(told, 1200 - 60, "the error is shown until another app can be written");
        assert!(logs.len() < 12, "{logs:?}");

        // Tai exits: many that never worked are in front.
        p.add((0..30).map(|i| app("bad", "10:00:00", i)).collect());
        for s in 3600..3700 {
            p.drain(after(s), false, |_| Err(sqlite(DAMAGED)));
        }
        p.add(vec![app("good", "10:00:00", 60)]);
        let mut good = 0;
        p.drain(after(3700), true, |w| match w.what().as_str() {
            "good" => {
                good += 1;
                Ok(true)
            }
            _ => Err(sqlite(DAMAGED)),
        });
        assert_eq!((good, p.queue.len()), (1, 30));
    }

    /// A disk can try a bad sector for longer than a round may take.
    #[test]
    fn a_slow_failure_does_not_hold_up_the_others() {
        let mut p = Pending { round: Duration::from_millis(5), ..Default::default() };
        let t0 = Instant::now();
        p.add(vec![app("bad", "10:00:00", 60), app("good", "10:00:00", 60), page("https://good.com/", "10:00:00", 60)]);
        let mut good = Vec::new();
        for s in 0..120 {
            p.drain(t0 + Duration::from_secs(s), false, |w| {
                if w.what() == "bad" {
                    std::thread::sleep(Duration::from_millis(10));
                    return Err(sqlite(DAMAGED));
                }
                good.push(s);
                Ok(true)
            });
        }
        // After the first wait. A busy computer can need a round for each.
        assert!(good.len() == 2 && good.iter().all(|s| (15..30).contains(s)), "{good:?}");
        assert_eq!(p.queue.len(), 1);
    }

    #[test]
    fn nothing_is_given_up_while_nothing_works() {
        for (code, per_round) in [(NO_DISK, 2), (rusqlite::ffi::SQLITE_BUSY, 1)] {
            let mut p = Pending::default();
            let t0 = Instant::now();
            for i in 0..10 {
                p.add(vec![app("code", "10:00:00", i), page("https://a.com/", "10:00:00", i)]);
            }
            let mut rounds = Vec::new();
            for s in 0..7200u64 {
                let mut n = 0;
                p.drain(t0 + Duration::from_secs(s), false, |_| {
                    n += 1;
                    Err(sqlite(code))
                });
                if n > 0 {
                    rounds.push(n);
                }
            }
            assert!(rounds.iter().all(|n| *n == per_round), "{rounds:?}");
            assert!((100..150).contains(&rounds.len()), "{}", rounds.len());
            assert!(p.trouble.is_some());
            let mut stored = Vec::new();
            p.drain(t0 + Duration::from_secs(9000), false, |w| {
                stored.push((w.kind() == Kind::Page, w.seconds()));
                Ok(true)
            });
            stored.sort_unstable();
            assert_eq!(stored, (0..20).map(|i| (i >= 10, i % 10)).collect::<Vec<_>>(), "each of them once");
        }
    }

    /// What was written before the disk went away says nothing about what fails after, nor does a write that has nothing
    /// to do: the time of a linked app that is not known.
    #[test]
    fn a_disk_that_goes_away_in_a_round_loses_nothing() {
        let mut p = Pending::default();
        let t0 = Instant::now();
        let mut stored = 0;
        p.add(vec![app("code", "10:00:00", 60), app("term", "10:00:00", 60)]);
        p.drain(t0, false, |w| {
            if w.what() == "term" {
                return Err(sqlite(NO_DISK));
            }
            stored += w.seconds();
            Ok(true)
        });
        for s in 1..3600u64 {
            if s % 60 == 0 {
                p.add(vec![app("term", "10:00:00", 60), Write::Link { process: "other".into(), start: at("10:00:00"), seconds: 60 }]);
            }
            p.drain(t0 + Duration::from_secs(s), false, |w| if w.kind() == Kind::Link { Ok(false) } else { Err(sqlite(NO_DISK)) });
        }
        assert_eq!(p.queue.len(), 60);
        assert_eq!(p.failing_since(), Some(t0 + Duration::from_secs(60)), "one worked in the round of the first failure");
        p.drain(t0 + Duration::from_secs(3700), false, |w| {
            stored += w.seconds();
            Ok(true)
        });
        assert_eq!(stored, 61 * 60);
    }

    /// The same, and nothing arrives together: pages that never work must not delay the apps nor fill the log.
    #[test]
    fn apps_do_not_wait_for_pages_that_never_work() {
        let mut p = Pending::default();
        let t0 = Instant::now();
        let after = |secs: u64| t0 + Duration::from_secs(secs);
        let mut late = Vec::new();
        let logs = capture(|| {
            for s in 0..7200u64 {
                if s % 60 == 10 {
                    p.add(vec![page(&format!("https://{s}.com/"), "10:00:00", 60)]);
                }
                if s % 60 == 50 {
                    p.add(vec![app("code", "10:00:00", s as i64)]);
                }
                p.drain(after(s), false, |w| match w {
                    Write::App(a) => {
                        late.push(s as i64 - a.seconds);
                        Ok(true)
                    }
                    _ => Err(sqlite(DAMAGED)),
                });
                assert!(p.trouble.as_ref().is_none_or(|t| after(s) - t.since < Duration::from_secs(60)), "not stuck at {s}");
            }
        });
        assert_eq!(late, [0; 120]);
        assert!(p.queue.len() <= 12, "{}", p.queue.len());
        assert!(p.failing_since().is_some_and(|t| after(7200) - t >= TELL_AFTER), "the user has to know");
        assert!(logs.len() <= 12 * 8, "{} lines in two hours", logs.len());
        // No more websites: the error goes away with the last one that waits.
        for s in 7200..9000 {
            if s % 60 == 50 {
                p.add(vec![app("code", "10:00:00", 60)]);
            }
            p.drain(after(s), false, |w| if w.kind() == Kind::App { Ok(true) } else { Err(sqlite(DAMAGED)) });
        }
        assert_eq!((p.queue.len(), p.failing_since()), (0, None));
    }

    /// Titles are limited by the time of their app, so they wait for it, but only for that.
    #[test]
    fn titles_wait_for_their_app() {
        let mut p = Pending::default();
        let t0 = Instant::now();
        p.add(vec![app("code", "10:00:00", 60), titles("code"), titles("term"), page("https://a.com/", "10:00:00", 1)]);
        let mut works = false;
        let mut seen = Vec::new();
        for s in 0..60 {
            works |= s == 10;
            p.drain(t0 + Duration::from_secs(s), false, |w| {
                if w.kind() == Kind::App && !works {
                    return Err(sqlite(DAMAGED));
                }
                seen.push((s, w.what()));
                Ok(true)
            });
        }
        let seen: Vec<_> = seen.iter().map(|(s, w)| (*s, w.as_str())).collect();
        assert_eq!(seen, [(0, "window titles"), (0, "web a.com"), (15, "code"), (15, "window titles")]);
    }

    /// Catching up is spread over the ticks: one long tick would look like a sleeping computer.
    #[test]
    fn a_round_has_an_end() {
        let mut p = Pending { round: Duration::from_millis(100), ..Default::default() };
        p.add((0..40).map(|_| app("code", "10:00:00", 1)).collect());
        let (now, mut n) = (Instant::now(), 0);
        let mut slow = |_: &Write| {
            n += 1;
            std::thread::sleep(Duration::from_millis(10));
            Ok(true)
        };
        p.drain(now, false, &mut slow);
        let left = p.queue.len();
        assert!((20..40).contains(&left), "{left}");
        p.drain(now, true, &mut slow);
        assert_eq!((p.queue.len(), n), (0, 40), "not before the end of Tai");
    }

    /// The table of the websites is damaged in the file itself: the apps are still recorded.
    #[test]
    fn a_damaged_table_costs_only_its_own_records() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.db");
        let (root, size): (i64, i64) = {
            let db = Db::open(&path).unwrap();
            let c = db.conn();
            (
                c.query_row("SELECT rootpage FROM sqlite_master WHERE name='WebBrowseLogModels'", [], |r| r.get(0)).unwrap(),
                c.query_row("PRAGMA page_size", [], |r| r.get(0)).unwrap(),
            )
        };
        let mut bytes = std::fs::read(&path).unwrap();
        let at = ((root - 1) * size) as usize;
        bytes[at..at + size as usize].fill(0x5a);
        std::fs::write(&path, bytes).unwrap();

        let s = Shared::new(Arc::new(Db::open(&path).unwrap()), dir.path().into(), Config::default());
        let t0 = Instant::now();
        let logs = capture(|| {
            for i in 0..30u64 {
                let writes = vec![page("https://a.com/", "10:00:00", 1), page("https://b.com/", "10:00:00", 1), page("https://c.com/", "10:00:00", 1), page("https://d.com/", "10:00:00", 1), app("code", "10:00:00", 60)];
                assert!(s.write_time_at(writes, t0 + Duration::from_secs(i * 60), false));
            }
        });
        let d = at_day();
        assert_eq!(s.db.total_seconds(d, d).unwrap(), 1800);
        assert!(s.writes_failing_at(t0 + Duration::from_secs(1800)), "the user has to know that websites get lost");
        assert!(logs.iter().any(|l| l.contains("malformed")), "{logs:?}");
        assert!(logs.len() <= 24, "{} lines", logs.len());
    }

    fn at_day() -> chrono::NaiveDate {
        at("00:00:00").date()
    }

    #[test]
    fn the_last_chance_and_the_limit() {
        let s = shared();
        let t0 = Instant::now();
        read_only(&s, true);
        s.write_time_at(vec![app("code", "10:00:00", 60)], t0, false);
        read_only(&s, false);
        s.write_waiting();
        assert_eq!(day(&s).0, 60, "tried at once, whatever the wait");

        read_only(&s, true);
        s.write_time_at(vec![app("code", "10:01:00", 7), page("https://a.com/", "10:01:00", 5)], t0, false);
        s.write_waiting();
        assert!(s.has_pending(), "an import that fails goes on with them");
        let logs = capture(|| s.drop_waiting());
        assert_eq!(logs, ["ERROR 2 record(s) could not be written, 12 s are lost"]);
        assert!(!s.has_pending());
        assert!(capture(|| s.drop_waiting()).is_empty());

        let logs = capture(|| {
            s.write_time_at((0..MAX_WAITING + 2).map(|_| app("code", "10:02:00", 1)).collect(), t0 + Duration::from_secs(3600), false);
        });
        assert_eq!(logs[0], "ERROR too much waits for the database: 2 record(s) dropped, 2 s");
        read_only(&s, false);
        s.write_waiting();
        assert_eq!(day(&s).0, 60 + MAX_WAITING as i64);
    }

    /// Only a write that changed the file shows that it can be written.
    #[test]
    fn a_write_can_have_nothing_to_do() {
        let s = shared();
        let link = |p: &str| Write::Link { process: p.into(), start: at("10:00:00"), seconds: 60 };
        assert!(!s.write_time(vec![link("other")]), "an app that is not known");
        assert!(!s.has_pending());
        assert!(s.write_time(vec![app("other", "10:00:00", 60)]));
        assert!(s.write_time(vec![link("other")]));
    }
}
