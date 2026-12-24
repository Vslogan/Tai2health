//! Logging and diagnostics: the log file (`<root>/Log/yyyy-MM-dd.log`, a new file every day while the app keeps
//! running, files older than [`KEEP_DAYS`] deleted), the level rule (`TAI_LOG` / `General.LogLevel`), a throttle for
//! repeated messages, and helpers that keep private data (full URLs) out of the log.
//!
//! Privacy rule for every log line in Tai: process names are fine; full URLs, page titles and the contents of the
//! user's lists are not (use [`crate::url::domain`] or [`scrub_urls`]).

use std::collections::HashMap;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use chrono::{Local, NaiveDate};
use log::{Level, LevelFilter, Log, Metadata, Record};
use parking_lot::Mutex;

/// Log files older than this many days are deleted (at startup and when the day changes).
pub const KEEP_DAYS: i64 = 30;
/// Environment variable that overrides the level (`debug`, `info`, `warn`, ...).
pub const LEVEL_ENV: &str = "TAI_LOG";
const FILE_DATE: &str = "%Y-%m-%d";

/// `<root>/Log`.
pub fn log_dir(root: &Path) -> PathBuf {
    root.join("Log")
}

// ------------------------------------------------------------------ running marker

/// `Data/running.flag`: there while Tai runs, removed on a clean exit.
fn running_flag(root: &Path) -> PathBuf {
    root.join("Data").join("running.flag")
}

/// Leave the marker for this run. Returns the start time written by the previous run when that one never removed it
/// (crash, killed, power loss).
pub fn mark_running(root: &Path, now: &str) -> std::io::Result<Option<String>> {
    let p = running_flag(root);
    let left = std::fs::read(&p).ok().map(|b| clip(String::from_utf8_lossy(&b).trim(), 40));
    std::fs::write(&p, now)?;
    Ok(left)
}

/// Clean exit: remove the marker.
pub fn mark_stopped(root: &Path) {
    let _ = std::fs::remove_file(running_flag(root));
}

// ------------------------------------------------------------------ level

/// `debug` / `info` / `warn` / `error` / `trace` (any case) -> the level; anything else (empty included) -> None.
pub fn parse_level(s: &str) -> Option<LevelFilter> {
    match s.trim().to_ascii_lowercase().as_str() {
        "trace" => Some(LevelFilter::Trace),
        "debug" => Some(LevelFilter::Debug),
        "info" => Some(LevelFilter::Info),
        "warn" | "warning" => Some(LevelFilter::Warn),
        "error" => Some(LevelFilter::Error),
        _ => None,
    }
}

/// The level to use: the `TAI_LOG` value when valid, else the config value (`General.LogLevel`) when valid, else
/// `default` (Info in release builds).
pub fn resolve_level(env: Option<&str>, config: &str, default: LevelFilter) -> LevelFilter {
    env.and_then(parse_level).or_else(|| parse_level(config)).unwrap_or(default)
}

// ------------------------------------------------------------------ daily file

/// A `Write` that appends whole lines to `<dir>/<yyyy-MM-dd>.log` for the date at the moment each line is completed,
/// so a process running for days still writes each day's lines to that day's file. Partial writes are buffered until
/// the newline (or [`Write::flush`]), so one record never straddles two files.
pub struct DailyFile {
    dir: PathBuf,
    today: Box<dyn Fn() -> NaiveDate + Send>,
    day: Option<NaiveDate>,
    file: Option<File>,
    pending: Vec<u8>,
}

impl DailyFile {
    pub fn new(dir: PathBuf) -> Self {
        Self::with_clock(dir, Box::new(|| Local::now().date_naive()))
    }

    /// [`DailyFile::new`] with another clock (tests).
    pub fn with_clock(dir: PathBuf, today: Box<dyn Fn() -> NaiveDate + Send>) -> Self {
        Self { dir, today, day: None, file: None, pending: Vec::new() }
    }

    /// Path of the file for `day`.
    pub fn path_for(dir: &Path, day: NaiveDate) -> PathBuf {
        dir.join(format!("{}.log", day.format(FILE_DATE)))
    }

    fn write_line(&mut self, line: &[u8]) -> std::io::Result<()> {
        let today = (self.today)();
        if self.day != Some(today) || self.file.is_none() {
            let rolled = self.day.is_some() && self.day != Some(today);
            self.file = None;
            std::fs::create_dir_all(&self.dir)?;
            self.file = Some(std::fs::OpenOptions::new().create(true).append(true).open(Self::path_for(&self.dir, today))?);
            self.day = Some(today);
            if rolled {
                prune_logs(&self.dir, today, KEEP_DAYS);
            }
        }
        match self.file.as_mut() {
            Some(f) => f.write_all(line),
            None => Ok(()),
        }
    }
}

impl Write for DailyFile {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.pending.extend_from_slice(buf);
        while let Some(i) = self.pending.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.pending.drain(..=i).collect();
            self.write_line(&line)?;
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        if !self.pending.is_empty() {
            let line = std::mem::take(&mut self.pending);
            self.write_line(&line)?;
        }
        match self.file.as_mut() {
            Some(f) => f.flush(),
            None => Ok(()),
        }
    }
}

/// Delete `*.log` files in `dir` older than `keep_days` before `today`: by the `yyyy-MM-dd` in the name, or by the
/// modification time for other names. Returns how many were deleted.
pub fn prune_logs(dir: &Path, today: NaiveDate, keep_days: i64) -> usize {
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    let cut = today - chrono::Duration::days(keep_days);
    let mut n = 0;
    for e in rd.flatten() {
        let p = e.path();
        if !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("log")) || !p.is_file() {
            continue;
        }
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        let day = NaiveDate::parse_from_str(stem, FILE_DATE).ok().or_else(|| {
            let m = e.metadata().ok()?.modified().ok()?;
            Some(chrono::DateTime::<Local>::from(m).date_naive())
        });
        if day.is_some_and(|d| d < cut) && std::fs::remove_file(&p).is_ok() {
            n += 1;
        }
    }
    n
}

/// The last `n` lines over the `yyyy-MM-dd.log` files in `dir` (newest file last, oldest line first). Lines carry
/// only the time, so each file's lines start with a `--- yyyy-MM-dd ---` header (not counted in `n`).
pub fn tail_lines(dir: &Path, n: usize) -> Vec<String> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.extension().is_some_and(|x| x.eq_ignore_ascii_case("log"))
                        && p.file_stem().and_then(|s| s.to_str()).is_some_and(|s| NaiveDate::parse_from_str(s, FILE_DATE).is_ok())
                })
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    let mut out: Vec<String> = Vec::new();
    let mut have = 0;
    for f in files.iter().rev() {
        if have >= n {
            break;
        }
        let Ok(bytes) = std::fs::read(f) else { continue };
        let text = String::from_utf8_lossy(&bytes);
        let lines: Vec<&str> = text.lines().collect();
        let take = (n - have).min(lines.len());
        if take == 0 {
            continue;
        }
        let stem = f.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        let mut chunk: Vec<String> = vec![format!("--- {stem} ---")];
        chunk.extend(lines[lines.len() - take..].iter().map(|s| s.to_string()));
        chunk.append(&mut out);
        out = chunk;
        have += take;
    }
    out
}

// ------------------------------------------------------------------ logger

/// The process-wide logger: `HH:MM:SS [LEVEL] message` lines into a [`DailyFile`] (plus stderr in dev builds).
/// Records from other crates (tauri, wry, ureq, ...) are kept up to Info so `TAI_LOG=debug` stays readable.
pub struct DiagLogger {
    file: Mutex<DailyFile>,
    stderr: bool,
}

impl DiagLogger {
    pub fn new(dir: PathBuf, stderr: bool) -> Self {
        Self { file: Mutex::new(DailyFile::new(dir)), stderr }
    }

    /// Install as the global logger with `level` (later changes: [`log::set_max_level`]). False if a logger was
    /// already installed.
    pub fn install(self, level: LevelFilter) -> bool {
        let ok = log::set_logger(Box::leak(Box::new(self))).is_ok();
        if ok {
            log::set_max_level(level);
        }
        ok
    }
}

/// `HH:MM:SS [LEVEL] message` (the target is added for other crates' records).
pub fn format_line(time: &str, record: &Record) -> String {
    let own = is_own_target(record.target());
    if own {
        format!("{time} [{}] {}\n", record.level(), record.args())
    } else {
        format!("{time} [{}] ({}) {}\n", record.level(), record.target(), record.args())
    }
}

fn is_own_target(t: &str) -> bool {
    t.starts_with("tai")
}

impl Log for DiagLogger {
    fn enabled(&self, m: &Metadata) -> bool {
        m.level() <= log::max_level() && (is_own_target(m.target()) || m.level() <= Level::Info)
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format_line(&Local::now().format("%H:%M:%S").to_string(), record);
        let _ = self.file.lock().write_all(line.as_bytes());
        if self.stderr {
            eprint!("{line}");
        }
    }

    fn flush(&self) {
        let _ = self.file.lock().flush();
    }
}

// ------------------------------------------------------------------ throttle

/// Keeps floods out of the log: the same message is written at most once per `window`, and at most `per_window`
/// messages in total per `window`. Suppressed messages are counted and reported with the next one let through.
pub struct Throttle {
    window: Duration,
    per_window: u32,
    window_start: Option<Instant>,
    count: u32,
    suppressed: u32,
    seen: HashMap<String, Instant>,
}

impl Throttle {
    pub fn new(window: Duration, per_window: u32) -> Self {
        Self { window, per_window, window_start: None, count: 0, suppressed: 0, seen: HashMap::new() }
    }

    /// Whether `key` may be logged at `now`: `Some(n)` = yes, `n` messages were suppressed since the last one let
    /// through; None = drop it.
    pub fn check(&mut self, key: &str, now: Instant) -> Option<u32> {
        if self.window_start.is_none_or(|s| now.duration_since(s) >= self.window) {
            self.window_start = Some(now);
            self.count = 0;
        }
        if self.seen.len() > 256 {
            let w = self.window;
            self.seen.retain(|_, t| now.duration_since(*t) < w);
        }
        let repeated = self.seen.get(key).is_some_and(|t| now.duration_since(*t) < self.window);
        if repeated || self.count >= self.per_window {
            self.suppressed += 1;
            return None;
        }
        self.count += 1;
        self.seen.insert(key.to_string(), now);
        Some(std::mem::take(&mut self.suppressed))
    }
}

// ------------------------------------------------------------------ privacy and text helpers

/// At most `max` characters of `s` (on one line: newlines become ` ⏎ `), with the number of cut characters noted.
pub fn clip(s: &str, max: usize) -> String {
    let n = s.chars().count();
    let flat = |t: &str| t.replace("\r\n", " ⏎ ").replace(['\n', '\r'], " ⏎ ");
    if n <= max {
        return flat(s);
    }
    let head: String = s.chars().take(max).collect();
    format!("{}…(+{} chars)", flat(&head), n - max)
}

/// Hosts of Tai's own pages and protocols, kept as they are in [`scrub_urls`] (stack traces point at them).
const OWN_HOSTS: &[&str] = &["tauri.localhost", "ipc.localhost", "taiicon.localhost", "asset.localhost", "localhost", "127.0.0.1"];

/// Cut every URL in `s` down to its scheme and host (`https://example.com/…`), except Tai's own pages
/// (`http://tauri.localhost/assets/x.js:1:2` stays, it is where an error happened).
pub fn scrub_urls(s: &str) -> String {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    let re = RE.get_or_init(|| regex::Regex::new(r#"(?i)\b([a-z][a-z0-9+.-]*)://([^\s/?#"'<>()\]\[]*)([^\s"'<>()]*)"#).unwrap());
    re.replace_all(s, |c: &regex::Captures| {
        let (scheme, host, rest) = (&c[1], &c[2], &c[3]);
        let bare = host.rsplit('@').next().unwrap_or(host);
        let name = bare.split(':').next().unwrap_or(bare).to_ascii_lowercase();
        if OWN_HOSTS.contains(&name.as_str()) {
            c[0].to_string()
        } else if rest.is_empty() || rest == "/" {
            format!("{scheme}://{bare}")
        } else {
            format!("{scheme}://{bare}/…")
        }
    })
    .into_owned()
}

/// Replace the user-profile folder (`home`, e.g. `C:\\Users\\<name>`) in `s` with `%USERPROFILE%`, any case and
/// either slash, so copied diagnostics do not show the Windows account name. Only whole path segments: a longer
/// folder name (`C:\\Users\\<name>2`) is left alone. Empty / too-short `home` = unchanged.
pub fn mask_user_profile(s: &str, home: &str) -> String {
    let home = home.trim().trim_end_matches(['\\', '/']);
    if home.len() < 4 {
        return s.to_string();
    }
    let parts: Vec<String> = home.split(['\\', '/']).filter(|p| !p.is_empty()).map(regex::escape).collect();
    let pat = format!(r"(?i){}(?P<end>[\\/]|$|[^\w.-])", parts.join(r"[\\/]+"));
    let Ok(re) = regex::Regex::new(&pat) else { return s.to_string() };
    re.replace_all(s, "%USERPROFILE%$end").into_owned()
}

/// The message of a panic payload (`&str` / `String`), or a placeholder.
pub fn panic_text(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "(non-string panic payload)".into()
    }
}

/// What to write for one panic, see [`PanicBackoff`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanicNote {
    /// First panic at this place in this process: the full entry with a backtrace.
    Full,
    /// A repeat after the back-off: one line; `total` panics at this place so far.
    Repeat { total: u64 },
    /// A repeat inside the back-off: nothing.
    Skip,
}

/// Back-off for panics at one place: the first one in full (with a backtrace), then one line after 1 min, 10 min and
/// then every hour, each with the running count. A tick that panics every second all day writes one backtrace and
/// about 26 short lines instead of a backtrace a minute.
pub struct PanicBackoff {
    seen: HashMap<String, (u64, u32, Instant)>,
}

/// Wait before the next repeat line, by how many were already written.
const PANIC_STEPS: [Duration; 3] = [Duration::from_secs(60), Duration::from_secs(600), Duration::from_secs(3600)];

impl Default for PanicBackoff {
    fn default() -> Self {
        Self::new()
    }
}

impl PanicBackoff {
    pub fn new() -> Self {
        Self { seen: HashMap::new() }
    }

    pub fn check(&mut self, key: &str, now: Instant) -> PanicNote {
        if let Some((total, step, next)) = self.seen.get_mut(key) {
            *total += 1;
            if now < *next {
                return PanicNote::Skip;
            }
            *step += 1;
            *next = now + PANIC_STEPS[(*step as usize).min(PANIC_STEPS.len() - 1)];
            return PanicNote::Repeat { total: *total };
        }
        if self.seen.len() >= 256 {
            // Hundreds of distinct places: something is badly wrong; keep the log readable.
            return PanicNote::Repeat { total: 1 };
        }
        self.seen.insert(key.to_string(), (1, 0, now + PANIC_STEPS[0]));
        PanicNote::Full
    }
}

/// Install a panic hook that writes the thread name, location, message and a backtrace to the log (and flushes it)
/// before the previous hook runs. Release builds have no console, so without this a crash leaves no trace.
/// A panic repeating at the same place (a tick failing every second) gets the backtrace only once; repeats are one
/// line with a count, backing off (see [`PanicBackoff`]).
pub fn install_panic_hook() {
    let prev = std::panic::take_hook();
    let seen = Mutex::new(PanicBackoff::new());
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("unnamed");
        let at = info.location().map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column())).unwrap_or_else(|| "?".into());
        let msg = panic_text(info.payload());
        let note = seen.lock().check(&at, Instant::now());
        match note {
            PanicNote::Full => {
                let bt = std::backtrace::Backtrace::force_capture();
                log::error!("panic in thread '{name}' at {at}: {}\nbacktrace:\n{bt}", clip(&scrub_urls(&msg), 2000));
                log::logger().flush();
            }
            PanicNote::Repeat { total } => {
                log::error!("panic again in thread '{name}' at {at} ({total} so far): {}", clip(&scrub_urls(&msg), 300));
                log::logger().flush();
            }
            PanicNote::Skip => {}
        }
        prev(info);
    }));
}

#[cfg(test)]
pub(crate) mod testlog {
    //! Per-thread capture of log records for unit tests (other threads' records are ignored).
    use std::cell::RefCell;

    thread_local! {
        static BUF: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
    }

    struct Capture;

    impl log::Log for Capture {
        fn enabled(&self, _: &log::Metadata) -> bool {
            true
        }
        fn log(&self, r: &log::Record) {
            BUF.with(|b| {
                if let Some(v) = b.borrow_mut().as_mut() {
                    v.push(format!("{} {}", r.level(), r.args()));
                }
            });
        }
        fn flush(&self) {}
    }

    static INIT: std::sync::Once = std::sync::Once::new();

    /// Run `f` and return the log lines (`LEVEL message`) it produced on this thread.
    pub fn capture(f: impl FnOnce()) -> Vec<String> {
        INIT.call_once(|| {
            let _ = log::set_logger(&Capture);
            log::set_max_level(log::LevelFilter::Trace);
        });
        BUF.with(|b| *b.borrow_mut() = Some(Vec::new()));
        f();
        BUF.with(|b| b.borrow_mut().take().unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Arc;

    fn day(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn levels() {
        assert_eq!(parse_level("DEBUG"), Some(LevelFilter::Debug));
        assert_eq!(parse_level(" warn "), Some(LevelFilter::Warn));
        assert_eq!(parse_level(""), None);
        assert_eq!(parse_level("loud"), None);
        assert_eq!(resolve_level(None, "", LevelFilter::Info), LevelFilter::Info);
        assert_eq!(resolve_level(None, "debug", LevelFilter::Info), LevelFilter::Debug);
        assert_eq!(resolve_level(Some("warn"), "debug", LevelFilter::Info), LevelFilter::Warn, "env wins");
        assert_eq!(resolve_level(Some("nope"), "debug", LevelFilter::Info), LevelFilter::Debug, "bad env falls back");
    }

    /// L3: the file follows the date while running; a record is never split across two files.
    #[test]
    fn daily_file_rolls_over_at_midnight() {
        let dir = tempfile::tempdir().unwrap();
        let n = Arc::new(AtomicU32::new(5));
        let n2 = n.clone();
        let mut f = DailyFile::with_clock(dir.path().to_path_buf(), Box::new(move || day("2026-12-01") + chrono::Duration::days(n2.load(Ordering::SeqCst) as i64)));
        f.write_all(b"one\n").unwrap();
        f.write_all(b"two ").unwrap();
        n.store(6, Ordering::SeqCst); // midnight while a line is half written
        f.write_all(b"halves\n").unwrap();
        f.write_all(b"three\n").unwrap();
        let read = |d: &str| std::fs::read_to_string(DailyFile::path_for(dir.path(), day(d))).unwrap();
        assert_eq!(read("2026-12-06"), "one\n");
        assert_eq!(read("2026-12-07"), "two halves\nthree\n");
        f.write_all(b"tail").unwrap();
        f.flush().unwrap();
        assert_eq!(read("2026-12-07"), "two halves\nthree\ntail");
    }

    /// L4: files older than 30 days go, others (and non-log files) stay.
    #[test]
    fn prunes_old_logs() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["2026-10-01.log", "2026-11-21.log", "2026-12-15.log", "notes.txt"] {
            std::fs::write(dir.path().join(name), "x").unwrap();
        }
        assert_eq!(prune_logs(dir.path(), day("2026-12-21"), KEEP_DAYS), 1);
        let mut left: Vec<String> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, ["2026-11-21.log", "2026-12-15.log", "notes.txt"]);
    }

    #[test]
    fn running_marker_reports_an_unclean_exit() {
        let dir = tempfile::tempdir().unwrap();
        assert!(mark_running(dir.path(), "t0").is_err(), "no Data folder");
        std::fs::create_dir(dir.path().join("Data")).unwrap();
        assert_eq!(mark_running(dir.path(), "2026-12-20 09:00:00").unwrap(), None);
        mark_stopped(dir.path());
        assert_eq!(mark_running(dir.path(), "2026-12-21 09:00:00").unwrap(), None, "clean exit");
        assert_eq!(mark_running(dir.path(), "2026-12-22 09:00:00").unwrap().as_deref(), Some("2026-12-21 09:00:00"));
        mark_stopped(dir.path());
        mark_stopped(dir.path());
    }

    #[test]
    fn tail_spans_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("2026-12-19.log"), "a1\na2\na3\n").unwrap();
        std::fs::write(dir.path().join("2026-12-20.log"), "b1\nb2\n").unwrap();
        std::fs::write(dir.path().join("other.log"), "zzz\n").unwrap();
        assert_eq!(tail_lines(dir.path(), 3), ["--- 2026-12-19 ---", "a3", "--- 2026-12-20 ---", "b1", "b2"]);
        assert_eq!(tail_lines(dir.path(), 2), ["--- 2026-12-20 ---", "b1", "b2"]);
        assert_eq!(tail_lines(dir.path(), 10), ["--- 2026-12-19 ---", "a1", "a2", "a3", "--- 2026-12-20 ---", "b1", "b2"]);
        assert!(tail_lines(&dir.path().join("missing"), 5).is_empty());
        assert!(tail_lines(dir.path(), 0).is_empty());
    }

    #[test]
    fn masks_user_profile() {
        let home = r"C:\Users\Alice";
        assert_eq!(
            mask_user_profile(r"new app: x (C:\Users\alice\AppData\Local\x.exe); data c:/users/ALICE/Tai", home),
            r"new app: x (%USERPROFILE%\AppData\Local\x.exe); data %USERPROFILE%/Tai"
        );
        assert_eq!(mask_user_profile(r"folder C:\Users\Alice", home), "folder %USERPROFILE%");
        assert_eq!(mask_user_profile(r"C:\Users\Alice2\x", home), r"C:\Users\Alice2\x", "another account");
        assert_eq!(mask_user_profile(r"C:\Users\Alice\x", ""), r"C:\Users\Alice\x");
    }

    #[test]
    fn panic_backoff_full_once_then_sparse_lines() {
        let t0 = Instant::now();
        let mut b = PanicBackoff::new();
        let at = |s: u64| t0 + Duration::from_secs(s);
        assert_eq!(b.check("x.rs:1:1", at(0)), PanicNote::Full);
        assert_eq!(b.check("x.rs:1:1", at(1)), PanicNote::Skip);
        assert_eq!(b.check("y.rs:2:2", at(2)), PanicNote::Full, "another place gets its own backtrace");
        assert_eq!(b.check("x.rs:1:1", at(60)), PanicNote::Repeat { total: 3 });
        assert_eq!(b.check("x.rs:1:1", at(120)), PanicNote::Skip, "next line after 10 min");
        assert_eq!(b.check("x.rs:1:1", at(660)), PanicNote::Repeat { total: 5 });
        assert_eq!(b.check("x.rs:1:1", at(660 + 1800)), PanicNote::Skip, "then hourly");
        assert_eq!(b.check("x.rs:1:1", at(660 + 3600)), PanicNote::Repeat { total: 7 });
        assert_eq!(b.check("x.rs:1:1", at(660 + 7200)), PanicNote::Repeat { total: 8 });
    }

    #[test]
    fn throttle_drops_repeats_and_floods() {
        let t0 = Instant::now();
        let mut t = Throttle::new(Duration::from_secs(60), 3);
        assert_eq!(t.check("a", t0), Some(0));
        assert_eq!(t.check("a", t0 + Duration::from_secs(1)), None, "same message within the window");
        assert_eq!(t.check("b", t0 + Duration::from_secs(2)), Some(1));
        assert_eq!(t.check("c", t0 + Duration::from_secs(3)), Some(0));
        assert_eq!(t.check("d", t0 + Duration::from_secs(4)), None, "cap per window");
        assert_eq!(t.check("a", t0 + Duration::from_secs(61)), Some(1), "new window, the suppressed one reported");
    }

    #[test]
    fn privacy_helpers() {
        assert_eq!(
            scrub_urls("failed https://mail.example.com/inbox?id=42 and http://tauri.localhost/assets/a.js:1:2"),
            "failed https://mail.example.com/… and http://tauri.localhost/assets/a.js:1:2"
        );
        assert_eq!(scrub_urls("see https://github.com"), "see https://github.com");
        assert_eq!(scrub_urls("user https://u:p@site.org/x"), "user https://site.org/…");
        assert_eq!(scrub_urls("no url here"), "no url here");
        assert_eq!(clip("abc", 5), "abc");
        assert_eq!(clip("a\nb", 5), "a ⏎ b");
        assert_eq!(clip("abcdef", 3), "abc…(+3 chars)");
        let p: Box<dyn std::any::Any + Send> = Box::new("boom");
        assert_eq!(panic_text(p.as_ref()), "boom");
        let p: Box<dyn std::any::Any + Send> = Box::new(String::from("boom2"));
        assert_eq!(panic_text(p.as_ref()), "boom2");
    }

    /// L1: the hook logs thread, location, message (URLs cut) and a backtrace; repeats at one place are throttled.
    #[test]
    fn panic_hook_logs_and_throttles() {
        install_panic_hook();
        let boom = || {
            let _ = std::panic::catch_unwind(|| panic!("boom at https://secret.example.com/x?y=1"));
        };
        let logs = testlog::capture(|| {
            boom();
            boom();
        });
        assert_eq!(logs.len(), 1, "the repeat is throttled: {logs:?}");
        let l = &logs[0];
        assert!(l.starts_with("ERROR panic in thread '"), "{l}");
        assert!(l.contains("diag.rs:") && l.contains("boom at https://secret.example.com/…") && l.contains("backtrace:"), "{l}");
        assert!(!l.contains("y=1"));
    }

    #[test]
    fn line_format() {
        assert_eq!(
            format_line("10:00:00", &Record::builder().args(format_args!("hello")).level(Level::Warn).target("tai_core::x").build()),
            "10:00:00 [WARN] hello\n"
        );
        assert_eq!(
            format_line("10:00:00", &Record::builder().args(format_args!("x")).level(Level::Info).target("tauri::app").build()),
            "10:00:00 [INFO] (tauri::app) x\n"
        );
    }
}
