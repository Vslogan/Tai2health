//! Automatic backup (#221): a dated copy of the database in a folder the user chose, usually one a cloud app keeps in
//! step. Only records and categories: no window titles, no settings and no icons. `legacy.rs` reads such a file back.
//!
//! One backup ([`run`]): copy the live database to `Data/backup/~tai-stage.part` a slice at a time, write it without the
//! titles to `~tai-stage2.part`, check that file, then move it to the folder. The database is locked for a few
//! milliseconds per slice only, however slow the folder is.
//!
//! What is deleted later is limited to files this program wrote: they are listed in `Data/backup-state.json`, with
//! their size. Anything else in the folder is never touched.

use std::collections::BTreeMap;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::NaiveDateTime;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};

use crate::config::Backup;
use crate::db::{Cancelled, Db};

/// Under `Data/`.
pub const STATE_FILE: &str = "backup-state.json";
const STAGE_FILE: &str = "~tai-stage.part";
const STAGE2_FILE: &str = "~tai-stage2.part";
const PREFIX: &str = "Tai-backup-";
const STAMP: &str = "%Y%m%d-%H%M%S";
/// Listed files, newest last. More than the largest `KeepCount`.
const FILES_MAX: usize = 200;
const MB: u64 = 1 << 20;
/// Room left on the drive of Tai's own data, and in the folder.
const SPARE_DATA: u64 = 200 * MB;
const SPARE_TARGET: u64 = 20 * MB;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupFile {
    pub path: String,
    pub at: NaiveDateTime,
    pub bytes: u64,
    pub day_rows: i64,
    pub web_rows: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LastError {
    pub at: NaiveDateTime,
    pub code: String,
    /// Bytes that were needed, with the code `diskFull`.
    #[serde(default)]
    pub need: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BackupState {
    pub last_ok: Option<NaiveDateTime>,
    /// The folder of the last successful backup.
    pub last_folder: String,
    /// Since the last successful one.
    pub last_error: Option<LastError>,
    /// A half-written file in the folder, to be removed when Tai was stopped in the middle.
    pub pending: Option<String>,
    pub files: Vec<BackupFile>,
}

impl BackupState {
    pub fn load(root: &Path) -> Self {
        let p = root.join("Data").join(STATE_FILE);
        let Ok(text) = std::fs::read_to_string(&p) else { return Self::default() };
        serde_json::from_str(&text).unwrap_or_else(|e| {
            log::warn!("{STATE_FILE} unreadable ({e}); starting a new list");
            Self::default()
        })
    }

    pub fn save(&self, root: &Path) -> Result<()> {
        let p = root.join("Data").join(STATE_FILE);
        let tmp = p.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        std::fs::rename(&tmp, &p).with_context(|| format!("write {}", p.display()))
    }

    fn save_or_log(&self, root: &Path) {
        if let Err(e) = self.save(root) {
            log::error!("backup: {e:#}");
        }
    }

    /// The files in `folder`, oldest first.
    pub fn in_folder<'a>(&'a self, folder: &'a Path) -> impl Iterator<Item = &'a BackupFile> {
        self.files.iter().filter(move |f| lies_in(f, folder))
    }

    /// Remember a failure for the settings page. Nothing to back up and being cancelled are none.
    pub fn note(&mut self, root: &Path, now: NaiveDateTime, e: &BackupError) {
        let need = if let BackupError::DiskFull { need } = e { Some(*need) } else { None };
        self.last_error = Some(LastError { at: now, code: e.code().into(), need });
        self.save_or_log(root);
    }
}

/// Why there is no backup. [`BackupError::code`] is the `err.<code>` text for the user, the rest is for the log.
#[derive(Debug, thiserror::Error)]
pub enum BackupError {
    #[error("no folder chosen")]
    NoFolder,
    #[error("the folder is not there")]
    FolderMissing,
    #[error("no permission")]
    NoAccess,
    #[error("not enough disk space, {need} bytes needed")]
    DiskFull { need: u64 },
    #[error("the check of the copy failed: {0}")]
    Damaged(String),
    #[error("no records yet")]
    Empty,
    #[error("cancelled")]
    Cancelled,
    #[error("a test instance may write only below its own folder")]
    Sandbox,
    #[error("{0:#}")]
    Failed(anyhow::Error),
}

impl BackupError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoFolder => "noFolder",
            Self::FolderMissing => "folderMissing",
            Self::NoAccess => "noAccess",
            Self::DiskFull { .. } => "diskFull",
            Self::Damaged(_) => "damaged",
            Self::Empty => "empty",
            Self::Cancelled => "busy",
            Self::Sandbox => "sandbox",
            Self::Failed(_) => "failed",
        }
    }

    /// Worth showing until the next backup works.
    pub fn is_failure(&self) -> bool {
        !matches!(self, Self::NoFolder | Self::Empty | Self::Cancelled)
    }

    fn io(e: std::io::Error, need: u64) -> Self {
        match e.kind() {
            ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => Self::NoAccess,
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => Self::DiskFull { need },
            _ => Self::Failed(e.into()),
        }
    }

    fn db(e: anyhow::Error, need: u64) -> Self {
        if e.is::<Cancelled>() {
            return Self::Cancelled;
        }
        match e.downcast_ref::<rusqlite::Error>() {
            Some(rusqlite::Error::SqliteFailure(f, _)) if f.code == rusqlite::ErrorCode::DiskFull => Self::DiskFull { need },
            Some(rusqlite::Error::SqliteFailure(f, _)) if f.code == rusqlite::ErrorCode::DatabaseCorrupt => Self::Damaged(format!("{e:#}")),
            _ => Self::Failed(e),
        }
    }
}

/// A finished backup.
#[derive(Debug, Clone, PartialEq)]
pub struct Done {
    pub file: BackupFile,
    /// Files in the folder now, and deleted this time.
    pub kept: usize,
    pub deleted: usize,
}

/// The folder in the settings; None = not chosen.
pub fn folder_of(cfg: &Backup) -> Option<&Path> {
    Some(cfg.folder.trim()).filter(|s| !s.is_empty()).map(Path::new)
}

fn folder_key(p: &Path) -> String {
    p.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase()
}

fn lies_in(f: &BackupFile, folder: &Path) -> bool {
    Path::new(&f.path).parent().is_some_and(|p| folder_key(p) == folder_key(folder))
}

/// `folder` is `root` or below it. A test instance may write nowhere else.
pub fn inside(folder: &Path, root: &Path) -> bool {
    let (f, r) = (crate::legacy::path_key(folder), crate::legacy::path_key(root));
    f == r || f.strip_prefix(&r).is_some_and(|rest| rest.starts_with(['\\', '/']))
}

/// Switched on, and never done, done elsewhere, or `EveryDays` calendar days ago. A missed one is not made up for: there
/// is one backup, not several. After the clock was wrong (the last one lies in the future) it is due as well.
pub fn is_due(cfg: &Backup, st: &BackupState, now: NaiveDateTime) -> bool {
    let Some(folder) = folder_of(cfg).filter(|_| cfg.is_enabled) else { return false };
    let Some(last) = st.last_ok else { return true };
    folder_key(Path::new(&st.last_folder)) != folder_key(folder)
        || last > now
        || (now.date() - last.date()).num_days() >= cfg.days() as i64
}

/// How long to wait after `fails` failures in a row.
pub fn retry_wait(fails: u32) -> Duration {
    Duration::from_secs(match fails {
        0 => 0,
        1 => 10 * 60,
        _ => 60 * 60,
    })
}

/// The computer's name as it goes into file names.
pub fn pc_name(raw: &str) -> String {
    let s: String = raw.chars().filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_')).take(15).collect();
    if s.is_empty() { "PC".into() } else { s }
}

fn this_pc() -> String {
    #[cfg(windows)]
    return pc_name(&crate::win::computer_name());
    #[cfg(not(windows))]
    pc_name("")
}

/// The same in every language: the name is how a file is recognised later.
pub fn file_name(pc: &str, at: NaiveDateTime, n: u32) -> String {
    let more = if n > 1 { format!("-{n}") } else { String::new() };
    format!("{PREFIX}{pc}-{}{more}.db", at.format(STAMP))
}

/// The time in a name made by [`file_name`] on this computer; None for any other name.
pub fn parse_name(name: &str, pc: &str) -> Option<NaiveDateTime> {
    parse_stamp(name.strip_prefix(PREFIX)?.strip_prefix(pc)?.strip_prefix('-')?).map(|(at, _)| at)
}

/// `20261222-090012.db` or `20261222-090012-2.db`.
pub(crate) fn parse_stamp(s: &str) -> Option<(NaiveDateTime, u32)> {
    let s = s.strip_suffix(".db")?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let (stamp, n) = (s.get(..15)?, s.get(15..)?);
    if !(digits(&stamp[..8]) && &stamp[8..9] == "-" && digits(&stamp[9..])) {
        return None;
    }
    let n = match n.strip_prefix('-') {
        Some(n) if digits(n) => n.parse().ok()?,
        None if n.is_empty() => 1,
        _ => return None,
    };
    NaiveDateTime::parse_from_str(stamp, STAMP).ok().map(|at| (at, n))
}

/// Which of `files` in `folder` can go: of each day only the last one stays, of the days the last `keep`.
///
/// When the newest file has clearly fewer rows than the fullest one, records were lost (cleared by mistake, a broken
/// database): the fullest one stays, or the copies made since would push out the only good one.
pub fn to_delete(files: &[BackupFile], folder: &Path, keep: usize) -> Vec<usize> {
    let here: Vec<usize> = (0..files.len()).filter(|&i| lies_in(&files[i], folder)).collect();
    let Some(&newest) = here.last() else { return vec![] };
    let mut days: BTreeMap<chrono::NaiveDate, usize> = BTreeMap::new();
    for &i in &here {
        let best = days.entry(files[i].at.date()).or_insert(i);
        if files[i].at >= files[*best].at {
            *best = i;
        }
    }
    let mut stay: Vec<usize> = days.into_values().rev().take(keep.max(1)).collect();
    stay.push(newest);
    for rows in [|f: &BackupFile| f.day_rows, |f: &BackupFile| f.web_rows] {
        let fullest = here.iter().copied().max_by_key(|&i| (rows(&files[i]), i)).unwrap_or(newest);
        if rows(&files[newest]) * 10 < rows(&files[fullest]) * 9 {
            stay.push(fullest);
        }
    }
    here.into_iter().filter(|i| !stay.contains(i)).collect()
}

/// Make one backup now. `st` is updated and saved; on an error only what [`BackupState::note`] adds is left to the
/// caller. Every backup made before stays when this one fails.
pub fn run(db: &Db, root: &Path, cfg: &Backup, st: &mut BackupState, now: NaiveDateTime, cancel: &AtomicBool) -> Result<Done, BackupError> {
    let folder = folder_of(cfg).ok_or(BackupError::NoFolder)?;
    // Never created: a missing drive would get a folder of that name on another one.
    if !folder.is_dir() {
        return Err(BackupError::FolderMissing);
    }
    if !db.has_rows().map_err(BackupError::Failed)? {
        return Err(BackupError::Empty);
    }
    let pc = this_pc();
    let own = root.join("Data").join("backup");
    std::fs::create_dir_all(&own).map_err(|e| BackupError::io(e, 0))?;
    let (stage, stage2) = (own.join(STAGE_FILE), own.join(STAGE2_FILE));
    remove_leftovers(&[&stage, &stage2], st, &pc);

    let size = std::fs::metadata(db.path()).map(|m| m.len()).unwrap_or(0);
    for (dir, need) in [(own.as_path(), 2 * size + SPARE_DATA), (folder, size + SPARE_TARGET)] {
        if free_bytes(dir).is_some_and(|free| free < need) {
            return Err(BackupError::DiskFull { need });
        }
    }

    let r = (|| -> Result<BackupFile, BackupError> {
        db.snapshot_to(&stage, cancel).map_err(|e| BackupError::db(e, size))?;
        without_titles(&stage, &stage2).map_err(|e| BackupError::db(e, size))?;
        let _ = std::fs::remove_file(&stage);
        let (day_rows, web_rows) = check(&stage2)?;
        let bytes = std::fs::metadata(&stage2).map_err(|e| BackupError::io(e, size))?.len();
        if cancel.load(Ordering::Relaxed) {
            return Err(BackupError::Cancelled);
        }
        let path = place(&stage2, folder, &pc, st, root, now, cancel, size)?;
        Ok(BackupFile { path: path.to_string_lossy().into_owned(), at: now, bytes, day_rows, web_rows })
    })();
    let file = match r {
        Ok(f) => f,
        Err(e) => {
            let _ = (std::fs::remove_file(&stage), std::fs::remove_file(&stage2));
            // The drive went away in the middle.
            return Err(if e.is_failure() && !folder.is_dir() { BackupError::FolderMissing } else { e });
        }
    };

    st.files.push(file.clone());
    if st.files.len() > FILES_MAX {
        st.files.drain(..st.files.len() - FILES_MAX);
    }
    st.last_ok = Some(now);
    st.last_folder = folder.to_string_lossy().into_owned();
    st.last_error = None;
    // Before anything is deleted: a file that is not listed would stay for ever.
    st.save_or_log(root);
    let deleted = clean(st, folder, cfg.keep(), &pc);
    st.save_or_log(root);
    let kept = st.in_folder(folder).count();
    Ok(Done { file, kept, deleted })
}

pub(crate) fn free_bytes(dir: &Path) -> Option<u64> {
    #[cfg(windows)]
    return crate::win::free_bytes(dir);
    #[cfg(not(windows))]
    {
        let _ = dir;
        None
    }
}

/// What a backup that was stopped in the middle left behind.
fn remove_leftovers(stages: &[&Path], st: &mut BackupState, pc: &str) {
    for p in stages {
        let _ = std::fs::remove_file(p);
    }
    let Some(p) = st.pending.take().map(PathBuf::from) else { return };
    let ours = p.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".part")).is_some_and(|n| parse_name(n, pc).is_some());
    if ours {
        let _ = std::fs::remove_file(&p);
    }
}

/// Write the copy `stage` to the new file `to`, without the window titles and the rules made of them: the folder often
/// belongs to a cloud app. A new file, because a deleted text stays readable in the free pages of the old one.
fn without_titles(stage: &Path, to: &Path) -> Result<()> {
    let c = Connection::open(stage)?;
    c.execute_batch(
        "PRAGMA journal_mode=OFF; PRAGMA synchronous=OFF;
         DELETE FROM TitleHourLogModels; DELETE FROM WindowTitleModels; DELETE FROM CategoryRuleModels WHERE Kind='title';",
    )
    .context("remove the window titles")?;
    c.execute("VACUUM INTO ?1", [to.to_string_lossy()]).context("write the backup")?;
    std::fs::OpenOptions::new().write(true).open(to)?.sync_all()?;
    Ok(())
}

/// `quick_check` of the copy, on a connection of its own, and its rows: `(days per app, page visits)`.
fn check(file: &Path) -> Result<(i64, i64), BackupError> {
    (|| -> Result<(i64, i64)> {
        let c = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        crate::db::quick_check(&c)?;
        let n = |t: &str| c.query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get::<_, i64>(0));
        Ok((n("DailyLogModels")?, n("WebBrowseLogModels")?))
    })()
    .map_err(|e| BackupError::Damaged(format!("{e:#}")))
}

/// Move the checked copy to a new name in the folder. On another drive it is copied to `<name>.part` first, so the
/// cloud app never sees half a file under the final name.
#[allow(clippy::too_many_arguments)]
fn place(stage: &Path, folder: &Path, pc: &str, st: &mut BackupState, root: &Path, now: NaiveDateTime, cancel: &AtomicBool, need: u64) -> Result<PathBuf, BackupError> {
    let dst = (1..).map(|n| folder.join(file_name(pc, now, n))).find(|p| !p.exists()).unwrap_or_default();
    if std::fs::rename(stage, &dst).is_ok() {
        return Ok(dst);
    }
    let mut part = dst.clone().into_os_string();
    part.push(".part");
    let part = PathBuf::from(part);
    st.pending = Some(part.to_string_lossy().into_owned());
    st.save_or_log(root);
    let r = copy(stage, &part, cancel, need).and_then(|()| rename(&part, &dst).map_err(|e| BackupError::io(e, need)));
    if r.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    if !part.exists() {
        st.pending = None;
    }
    if r.is_err() {
        st.save_or_log(root);
    }
    r?;
    let _ = std::fs::remove_file(stage);
    Ok(dst)
}

fn copy(from: &Path, to: &Path, cancel: &AtomicBool, need: u64) -> Result<(), BackupError> {
    let copied = (|| -> std::io::Result<Option<bool>> {
        let (mut a, mut b) = (std::fs::File::open(from)?, std::fs::File::create(to)?);
        let mut buf = vec![0u8; MB as usize];
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Ok(None);
            }
            match a.read(&mut buf)? {
                0 => break,
                n => b.write_all(&buf[..n])?,
            }
        }
        b.sync_all()?;
        Ok(Some(a.metadata()?.len() == std::fs::metadata(to)?.len()))
    })();
    match copied {
        Ok(Some(true)) => Ok(()),
        Ok(Some(false)) => Err(BackupError::Failed(anyhow::anyhow!("the copied file has another size"))),
        Ok(None) => Err(BackupError::Cancelled),
        Err(e) => Err(BackupError::io(e, need)),
    }
}

/// A virus scanner or the cloud app may have the new file open for a moment.
fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut tries = 0;
    loop {
        match std::fs::rename(from, to) {
            Err(_) if tries < 5 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(500));
            }
            r => return r,
        }
    }
}

/// Delete what [`to_delete`] names. A file that is gone, or is not the one that was written, is only forgotten; one that
/// is in use is tried again next time. Returns the number deleted.
fn clean(st: &mut BackupState, folder: &Path, keep: usize, pc: &str) -> usize {
    st.files.retain(|f| {
        if !lies_in(f, folder) {
            return true;
        }
        let p = Path::new(&f.path);
        let named = p.file_name().and_then(|n| n.to_str()).is_some_and(|n| parse_name(n, pc).is_some());
        named
            && match std::fs::metadata(p) {
                Ok(m) => m.is_file() && m.len() == f.bytes,
                Err(e) => e.kind() != ErrorKind::NotFound,
            }
    });
    let mut gone = Vec::new();
    for i in to_delete(&st.files, folder, keep) {
        match std::fs::remove_file(&st.files[i].path) {
            Ok(()) => gone.push(i),
            Err(e) => log::warn!("backup: an old file could not be deleted: {e}"),
        }
    }
    for &i in gone.iter().rev() {
        st.files.remove(i);
    }
    gone.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::parse_dt;

    fn at(s: &str) -> NaiveDateTime {
        parse_dt(s).unwrap()
    }

    fn cfg(folder: &Path) -> Backup {
        Backup { is_enabled: true, folder: folder.to_string_lossy().into_owned(), ..Default::default() }
    }

    fn file(folder: &str, when: &str, day_rows: i64, web_rows: i64) -> BackupFile {
        let at = at(when);
        BackupFile { path: format!("{folder}\\{}", file_name("DESK", at, 1)), at, bytes: 1, day_rows, web_rows }
    }

    /// `(root, folder, database with one record)`.
    fn setup(tmp: &Path) -> (PathBuf, PathBuf, Db) {
        let (root, folder) = (tmp.join("tai"), tmp.join("cloud"));
        std::fs::create_dir_all(&folder).unwrap();
        let db = Db::open(&root.join("Data").join("data.db")).unwrap();
        db.ensure_app("mine", "", "", "").unwrap();
        db.record_app_duration("mine", 100, at("2026-12-01 10:00:00")).unwrap();
        (root, folder, db)
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    #[test]
    fn due_by_calendar_days() {
        let mut c = cfg(Path::new(r"D:\cloud"));
        let mut st = BackupState { last_ok: Some(at("2026-12-21 23:50:00")), last_folder: r"d:\Cloud\".into(), ..Default::default() };
        assert!(is_due(&c, &st, at("2026-12-22 00:01:00")));
        st.last_ok = Some(at("2026-12-22 09:00:00"));
        assert!(!is_due(&c, &st, at("2026-12-22 23:59:00")));

        c.every_days = 7;
        st.last_ok = Some(at("2026-12-15 20:00:00"));
        assert!(!is_due(&c, &st, at("2026-12-21 23:00:00")));
        assert!(is_due(&c, &st, at("2026-12-22 08:00:00")));
        // ten days switched off: one backup, then not again
        c.every_days = 1;
        assert!(is_due(&c, &st, at("2026-12-25 08:00:00")));
        st.last_ok = Some(at("2026-12-25 08:00:00"));
        assert!(!is_due(&c, &st, at("2026-12-25 08:01:00")));
        // the clock was wrong
        st.last_ok = Some(at("2027-05-01 08:00:00"));
        assert!(is_due(&c, &st, at("2026-12-25 08:01:00")));

        st.last_ok = Some(at("2026-12-25 08:00:00"));
        c.folder = r"E:\other".into();
        assert!(is_due(&c, &st, at("2026-12-25 09:00:00")), "another folder");
        c.is_enabled = false;
        assert!(!is_due(&c, &st, at("2026-12-25 09:00:00")));
        c.is_enabled = true;
        c.folder = "  ".into();
        assert!(!is_due(&c, &BackupState::default(), at("2026-12-25 09:00:00")));
    }

    #[test]
    fn waits_longer_after_the_second_failure() {
        let min = |n| retry_wait(n).as_secs() / 60;
        assert_eq!((min(0), min(1), min(2), min(9)), (0, 10, 60, 60));
    }

    #[test]
    fn reads_only_its_own_names() {
        let t = at("2026-12-22 09:00:12");
        assert_eq!(file_name("DESK", t, 1), "Tai-backup-DESK-20261222-090012.db");
        assert_eq!(file_name("DESK", t, 2), "Tai-backup-DESK-20261222-090012-2.db");
        for n in [1, 2, 31] {
            assert_eq!(parse_name(&file_name("DESK", t, n), "DESK"), Some(t));
        }
        for other in [
            "Tai-backup-DESK-重要-20261222-090012.db",
            "Tai-backup-DESK-20261222-090012重要.db",
            "Tai-backup-DESK-20261222-090012 (1).db",
            "Tai-backup-LAPTOP-20261222-090012.db",
            "Tai-backup-DESK-20261332-090012.db",
            "Tai-backup-DESK-20261222-090012.db.part",
            "Tai-backup-DESK-20261222-0900.db",
            "Tai-backup-DESK-20261222-090012-.db",
            "data.db",
        ] {
            assert_eq!(parse_name(other, "DESK"), None, "{other}");
        }
        assert_eq!(pc_name("My PC (2)/x"), "MyPC2x");
        assert_eq!(pc_name("小明的电脑"), "小明的电脑");
        assert_eq!(pc_name("DESKTOP-ABCDEFGHIJ"), "DESKTOP-ABCDEFG");
        assert_eq!(pc_name(" ."), "PC");
    }

    #[test]
    fn keeps_one_file_per_day() {
        let d = r"D:\cloud";
        let mut files: Vec<BackupFile> = (15..=21).map(|n| file(d, &format!("2026-12-{n} 09:00:00"), 10, 10)).collect();
        files.push(file(r"E:\before", "2026-12-01 09:00:00", 10, 10));
        for n in 1..=6 {
            files.push(file(d, &format!("2026-12-21 15:0{n}:00"), 10, 10));
        }
        let gone = to_delete(&files, Path::new(r"d:\cloud\"), 7);
        assert_eq!(gone, [6, 8, 9, 10, 11, 12], "the earlier ones of the last day; nothing in another folder");
        assert_eq!(files.len() - 1 - gone.len(), 7);
        assert_eq!(to_delete(&files, Path::new(d), 3).len(), 10);
        assert!(to_delete(&files, Path::new(r"F:\"), 1).is_empty());
    }

    #[test]
    fn keeps_the_fullest_one_after_a_loss() {
        let d = r"D:\cloud";
        let with = |newest: (i64, i64)| {
            let mut v = vec![file(d, "2026-12-10 09:00:00", 40_000, 600_000), file(d, "2026-12-11 09:00:00", 39_000, 590_000)];
            v.push(file(d, "2026-12-12 09:00:00", newest.0, newest.1));
            to_delete(&v, Path::new(d), 1)
        };
        assert_eq!(with((35_900, 600_000)), [1]);
        assert_eq!(with((36_000, 600_000)), [0, 1]);
        assert_eq!(with((40_000, 0)), [1]);
    }

    #[test]
    fn a_backup_and_its_cleaning() {
        let tmp = tempfile::tempdir().unwrap();
        let (root, folder, db) = setup(tmp.path());
        std::fs::write(folder.join("mine.txt"), b"x").unwrap();
        std::fs::write(folder.join("Tai-backup-OTHER-20260101-000000.db"), b"x").unwrap();
        let (c, no) = (Backup { keep_count: 2, ..cfg(&folder) }, AtomicBool::new(false));
        let mut st = BackupState::default();
        let go = |st: &mut BackupState, s: &str| run(&db, &root, &c, st, at(s), &no).unwrap();
        let first = go(&mut st, "2026-12-20 09:00:00");
        assert_eq!((first.kept, first.deleted, first.file.day_rows, first.file.web_rows), (1, 0, 1, 0));
        assert_eq!(first.file.bytes, std::fs::metadata(&first.file.path).unwrap().len());
        let twin = go(&mut st, "2026-12-20 09:00:00");
        assert!(twin.file.path.ends_with("-2.db"));
        assert_eq!((twin.kept, twin.deleted), (1, 1), "of one day only the last");
        go(&mut st, "2026-12-21 09:00:00");
        let third = go(&mut st, "2026-12-22 09:00:00");
        assert_eq!((third.kept, third.deleted), (2, 1));
        assert_eq!(names(&folder).len(), 4, "two backups and the files that are not ours");
        assert_eq!(names(&root.join("Data").join("backup")), Vec::<String>::new());
        assert_eq!(BackupState::load(&root), st);
        assert_eq!((st.last_ok, st.pending.as_ref()), (Some(at("2026-12-22 09:00:00")), None));
        let total: i64 = Connection::open(&third.file.path).unwrap().query_row("SELECT SUM(Time) FROM DailyLogModels", [], |r| r.get(0)).unwrap();
        assert_eq!(total, 100);

        // another size than written: not ours any more. The file stays, the entry goes.
        std::fs::write(&st.files[0].path, b"changed").unwrap();
        let changed = st.files[0].path.clone();
        go(&mut st, "2026-12-23 09:00:00");
        assert!(Path::new(&changed).exists() && st.files.iter().all(|f| f.path != changed));
        // deleted by hand: forgotten as well
        std::fs::remove_file(&st.files[0].path).unwrap();
        assert_eq!(go(&mut st, "2026-12-24 09:00:00").kept, 2);
    }

    /// Titles name documents and people: none of it may be in the file, not even in its free pages.
    #[test]
    fn a_backup_holds_no_titles() {
        let tmp = tempfile::tempdir().unwrap();
        let (root, folder, db) = setup(tmp.path());
        let start = at("2026-12-01 10:00:00");
        let spans: Vec<_> = (0..50)
            .map(|i| crate::session::TitleSpan { process: "mine".into(), start, seconds: 2, title: Some(format!("Secret-Zebra {i}").as_str().into()) })
            .collect();
        db.record_title_spans(&spans).unwrap();
        db.conn()
            .execute_batch(
                "INSERT INTO CategoryModels (ID, Name) VALUES (1, 'Work');
                 INSERT INTO CategoryRuleModels (Kind, CategoryID, Pattern) VALUES ('title', 1, 'Secret-Zebra rule'), ('app', 1, 'mine*');",
            )
            .unwrap();
        let counts = |c: &Connection| -> BTreeMap<String, i64> {
            let mut s = c.prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'").unwrap();
            let names: Vec<String> = s.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
            names.into_iter().map(|t| (t.clone(), c.query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get(0)).unwrap())).collect()
        };
        let before = counts(&db.conn());
        assert_eq!((before["WindowTitleModels"], before["CategoryRuleModels"]), (50, 2));

        let done = run(&db, &root, &cfg(&folder), &mut BackupState::default(), at("2026-12-20 09:00:00"), &AtomicBool::new(false)).unwrap();
        let bytes = std::fs::read(&done.file.path).unwrap();
        let has = |b: &[u8], text: &str| b.windows(text.len()).any(|w| w == text.as_bytes());
        assert!(!has(&bytes, "Secret-Zebra") && has(&bytes, "mine*"));
        let mut want = before.clone();
        want.extend([("WindowTitleModels".into(), 0), ("TitleHourLogModels".into(), 0), ("CategoryRuleModels".into(), 1)]);
        assert_eq!(counts(&Connection::open(&done.file.path).unwrap()), want);
        assert_eq!(counts(&db.conn()), before, "the live database keeps them");
        assert_eq!(names(&root.join("Data").join("backup")), Vec::<String>::new());
    }

    #[cfg(windows)]
    #[test]
    fn a_file_in_use_is_deleted_next_time() {
        use std::os::windows::fs::OpenOptionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let (root, folder, db) = setup(tmp.path());
        let (c, no) = (Backup { keep_count: 1, ..cfg(&folder) }, AtomicBool::new(false));
        let mut st = BackupState::default();
        run(&db, &root, &c, &mut st, at("2026-12-20 09:00:00"), &no).unwrap();
        let open = std::fs::OpenOptions::new().read(true).share_mode(1).open(&st.files[0].path).unwrap();
        let d = run(&db, &root, &c, &mut st, at("2026-12-21 09:00:00"), &no).unwrap();
        assert_eq!((d.kept, d.deleted), (2, 0));
        drop(open);
        let d = run(&db, &root, &c, &mut st, at("2026-12-22 09:00:00"), &no).unwrap();
        assert_eq!((d.kept, d.deleted), (1, 2));
    }

    #[test]
    fn says_what_is_wrong() {
        let tmp = tempfile::tempdir().unwrap();
        let (root, folder, db) = setup(tmp.path());
        let no = AtomicBool::new(false);
        let now = at("2026-12-20 09:00:00");
        let mut st = BackupState::default();
        let missing = tmp.path().join("unplugged");
        let e = run(&db, &root, &cfg(&missing), &mut st, now, &no).unwrap_err();
        assert_eq!((e.code(), e.is_failure()), ("folderMissing", true));
        assert!(!missing.exists());
        assert_eq!(st, BackupState::default());
        assert_eq!(run(&db, &root, &Backup::default(), &mut st, now, &no).unwrap_err().code(), "noFolder");
        // cancelled: nothing is left, and the next one works
        let e = run(&db, &root, &cfg(&folder), &mut st, now, &AtomicBool::new(true)).unwrap_err();
        assert!(matches!(e, BackupError::Cancelled) && !e.is_failure());
        assert!(names(&folder).is_empty() && names(&root.join("Data").join("backup")).is_empty());
        run(&db, &root, &cfg(&folder), &mut st, now, &no).unwrap();

        let empty = Db::open(&tmp.path().join("new").join("Data").join("data.db")).unwrap();
        let e = run(&empty, &tmp.path().join("new"), &cfg(&folder), &mut st, now, &no).unwrap_err();
        assert_eq!((e.code(), e.is_failure()), ("empty", false));

        st.note(&root, now, &BackupError::DiskFull { need: 5 });
        assert_eq!(BackupState::load(&root).last_error, Some(LastError { at: now, code: "diskFull".into(), need: Some(5) }));
        run(&db, &root, &cfg(&folder), &mut st, now, &no).unwrap();
        assert_eq!(st.last_error, None);
    }

    #[test]
    fn copies_to_another_drive_and_removes_leftovers() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
        let bytes: Vec<u8> = (0..3 * MB as usize + 7).map(|i| i as u8).collect();
        std::fs::write(&a, &bytes).unwrap();
        copy(&a, &b, &AtomicBool::new(false), 0).unwrap();
        assert_eq!(std::fs::read(&b).unwrap(), bytes);
        assert!(matches!(copy(&a, &b, &AtomicBool::new(true), 0), Err(BackupError::Cancelled)));

        let t = at("2026-12-22 09:00:12");
        let ours = tmp.path().join(format!("{}.part", file_name("DESK", t, 1)));
        let other = tmp.path().join("work.part");
        for p in [&ours, &other] {
            std::fs::write(p, b"x").unwrap();
            let mut st = BackupState { pending: Some(p.to_string_lossy().into_owned()), ..Default::default() };
            remove_leftovers(&[&a, &b], &mut st, "DESK");
            assert_eq!(st.pending, None);
        }
        assert!(!ours.exists() && other.exists() && !a.exists() && !b.exists());
    }

    #[test]
    fn a_test_instance_stays_in_its_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("tai");
        for d in ["tai/backups", "tai-other"] {
            std::fs::create_dir_all(tmp.path().join(d)).unwrap();
        }
        assert!(inside(&root, &root) && inside(&root.join("backups"), &root) && inside(&root.join("BACKUPS"), &root));
        assert!(!inside(tmp.path(), &root) && !inside(&tmp.path().join("tai-other"), &root) && !inside(&root.join("..").join("tai-other"), &root));
    }
}
