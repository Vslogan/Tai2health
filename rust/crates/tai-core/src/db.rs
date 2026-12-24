//! SQLite storage, schema-compatible with the C# version's `Data/data.db`.
//!
//! Dates are stored as TEXT `yyyy-MM-dd HH:mm:ss` (local time), exactly like
//! System.Data.SQLite wrote them, so an existing database keeps working and the
//! old C# build can still read what we write.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use chrono::NaiveDateTime;
use parking_lot::{Mutex, MutexGuard};
use rusqlite::{Connection, OpenFlags};

pub const DATETIME_FMT: &str = "%Y-%m-%d %H:%M:%S";

/// Format a local date-time the way the C# app stored it.
pub fn fmt_dt(dt: NaiveDateTime) -> String {
    dt.format(DATETIME_FMT).to_string()
}

/// Parse a stored date-time. Accepts the C# format plus a few tolerated variants
/// (fractional seconds, `T` separator, date only).
pub fn parse_dt(s: &str) -> Option<NaiveDateTime> {
    let s = s.trim();
    for f in [DATETIME_FMT, "%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%dT%H:%M:%S%.f"] {
        if let Ok(v) = NaiveDateTime::parse_from_str(s, f) {
            return Some(v);
        }
    }
    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .ok()
        .and_then(|d| d.and_hms_opt(0, 0, 0))
}

/// Tables as created by the C# `SQLiteBuilder`. `IF NOT EXISTS` keeps existing data.
const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS "AppModels" ([ID] INTEGER PRIMARY KEY,[Name] nvarchar NULL DEFAULT '',[Alias] nvarchar NULL DEFAULT '',[Description] nvarchar NULL DEFAULT '',[File] nvarchar NULL DEFAULT '',[CategoryID] int NULL DEFAULT 0,[IconFile] nvarchar NULL DEFAULT '',[TotalTime] int NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS "CategoryModels" ([ID] INTEGER PRIMARY KEY,[Name] nvarchar NULL DEFAULT '',[IconFile] nvarchar NULL DEFAULT '',[Color] nvarchar NULL DEFAULT '',[IsDirectoryMath] INTEGER DEFAULT 0,[Directories] nvarchar NULL DEFAULT '');
CREATE TABLE IF NOT EXISTS "DailyLogModels" ([ID] INTEGER PRIMARY KEY,[Date] datetime NULL DEFAULT '',[Time] int NULL DEFAULT 0,[AppModelID] int NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS "HoursLogModels" ([ID] INTEGER PRIMARY KEY,[DataTime] datetime NULL DEFAULT '',[Time] int NULL DEFAULT 0,[AppModelID] int NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS "WebBrowseLogModels" ([ID] INTEGER PRIMARY KEY,[UrlId] int NULL DEFAULT 0,[LogTime] datetime NULL DEFAULT '',[Duration] int NULL DEFAULT 0,[SiteId] int NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS "WebSiteModels" ([ID] INTEGER PRIMARY KEY,[Title] nvarchar NULL DEFAULT '',[Domain] nvarchar NULL DEFAULT '',[Alias] nvarchar NULL DEFAULT '',[CategoryID] int NULL DEFAULT 0,[IconFile] nvarchar NULL DEFAULT '',[Duration] int NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS "WebSiteCategoryModels" ([ID] INTEGER PRIMARY KEY,[Name] nvarchar NULL DEFAULT '',[IconFile] nvarchar NULL DEFAULT '',[Color] nvarchar NULL DEFAULT '');
CREATE TABLE IF NOT EXISTS "WebUrlModels" ([ID] INTEGER PRIMARY KEY,[Title] nvarchar NULL DEFAULT '',[Url] nvarchar NULL DEFAULT '',[IconFile] nvarchar NULL DEFAULT '');
"#;

/// Tables only the Rust version uses. 1.x never reads them (it only touches its own tables), so adding them keeps the
/// file openable by 1.x.
///
/// `LinkLogModels`: time credited to apps through a 关联 group while another app of the group was in the foreground
/// (same shape as `HoursLogModels`, one row per app per clock hour, capped at 3600 s). It is kept out of
/// `HoursLogModels` / `DailyLogModels` so it never adds to screen time, hourly / daily bars, category totals or
/// rankings; only the linked app's own detail page shows it (issues #323 / #407).
///
/// `CategoryRuleModels`: rules that put a new app (`Kind` 'app') or website ('site') into a category, or windows of the
/// app `Process` ('title', see `window_rules.rs`).
/// `SiteAppCategoryModels`: websites whose time counts for an app category.
/// `ImportSourceModels`, `ImportSlotModels`: where recorded time comes from, see `ledger.rs`.
/// `WindowTitleModels`, `TitleHourLogModels`: window titles and their share of an app's hour, see `title_store.rs`.
/// `AppAliasModels`: process names of apps that were merged into another one, see `app_names.rs`.
///
/// The names end in `s` like all others: 1.x derives table names from its class names that way.
const RUST_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS "LinkLogModels" ([ID] INTEGER PRIMARY KEY,[DataTime] datetime NULL DEFAULT '',[Time] int NULL DEFAULT 0,[AppModelID] int NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS idx_link_app_time ON LinkLogModels(AppModelID, DataTime, Time);
CREATE TABLE IF NOT EXISTS "CategoryRuleModels" ([ID] INTEGER PRIMARY KEY,[Kind] nvarchar NOT NULL DEFAULT 'app',[CategoryID] int NOT NULL DEFAULT 0,[Pattern] nvarchar NOT NULL DEFAULT '',[Process] nvarchar NOT NULL DEFAULT '');
CREATE TABLE IF NOT EXISTS "SiteAppCategoryModels" ([SiteID] INTEGER PRIMARY KEY,[CategoryID] int NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS "ImportSourceModels" ([ID] INTEGER PRIMARY KEY,[Key] nvarchar NOT NULL,[SinceDay] INTEGER NULL,[Host] nvarchar NOT NULL DEFAULT '',[SharedUntil] INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS "ImportSlotModels" ([Kind] INTEGER NOT NULL,[ItemID] INTEGER NOT NULL,[Slot] INTEGER NOT NULL,[SourceID] INTEGER NOT NULL,[Seen] INTEGER NOT NULL DEFAULT 0,[Given] INTEGER NOT NULL DEFAULT 0,PRIMARY KEY (Kind,ItemID,Slot,SourceID)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS "WindowTitleModels" ([ID] INTEGER PRIMARY KEY,[AppModelID] INTEGER NOT NULL,[Title] nvarchar NOT NULL,UNIQUE (AppModelID,Title));
CREATE TABLE IF NOT EXISTS "TitleHourLogModels" ([AppModelID] INTEGER NOT NULL,[Hour] INTEGER NOT NULL,[TitleID] INTEGER NOT NULL,[Time] INTEGER NOT NULL,PRIMARY KEY (AppModelID,Hour,TitleID)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS "AppAliasModels" ([ID] INTEGER PRIMARY KEY,[Name] nvarchar NOT NULL UNIQUE,[AppID] INTEGER NOT NULL);
"#;

/// The tables of [`RUST_SCHEMA`].
pub const RUST_TABLES: &[&str] = &[
    "LinkLogModels",
    "CategoryRuleModels",
    "SiteAppCategoryModels",
    "ImportSourceModels",
    "ImportSlotModels",
    "WindowTitleModels",
    "TitleHourLogModels",
    "AppAliasModels",
];

/// Columns added to [`RUST_SCHEMA`] later.
const RUST_LATE_COLUMNS: &[(&str, &str, &str)] = &[("CategoryRuleModels", "Process", "nvarchar NOT NULL DEFAULT ''")];

/// Rules and websites of categories that are gone (deleted by 1.x, which does not know these tables), and merged names
/// whose app is gone: its id is given out again. Rules of a kind this version does not know are left alone.
const DROP_OWNERLESS: &str = "
DELETE FROM CategoryRuleModels WHERE (Kind='app' AND CategoryID NOT IN (SELECT ID FROM CategoryModels))
  OR (Kind='title' AND CategoryID<>0 AND CategoryID NOT IN (SELECT ID FROM CategoryModels))
  OR (Kind='site' AND CategoryID NOT IN (SELECT ID FROM WebSiteCategoryModels));
DELETE FROM SiteAppCategoryModels WHERE CategoryID NOT IN (SELECT ID FROM CategoryModels) OR SiteID NOT IN (SELECT ID FROM WebSiteModels);
DELETE FROM AppAliasModels WHERE AppID NOT IN (SELECT ID FROM AppModels);
";

/// Indexes the C# version never had. Plain indexes are invisible to the old app,
/// so adding them keeps the file backward compatible while making range queries fast.
const INDEXES: &str = r#"
CREATE INDEX IF NOT EXISTS idx_daily_date_app ON DailyLogModels(Date, AppModelID);
CREATE INDEX IF NOT EXISTS idx_hours_time_app ON HoursLogModels(DataTime, AppModelID);
CREATE INDEX IF NOT EXISTS idx_hours_app ON HoursLogModels(AppModelID);
CREATE INDEX IF NOT EXISTS idx_daily_app ON DailyLogModels(AppModelID);
CREATE INDEX IF NOT EXISTS idx_app_name ON AppModels(Name);
CREATE INDEX IF NOT EXISTS idx_weblog_time ON WebBrowseLogModels(LogTime);
CREATE INDEX IF NOT EXISTS idx_weblog_site ON WebBrowseLogModels(SiteId);
CREATE INDEX IF NOT EXISTS idx_weblog_url_time ON WebBrowseLogModels(UrlId, LogTime);
CREATE INDEX IF NOT EXISTS idx_site_domain ON WebSiteModels(Domain);
CREATE INDEX IF NOT EXISTS idx_url_url ON WebUrlModels(Url);
-- Covering indexes: every range aggregate below reads only index pages (no table lookups).
-- Measured on a 2.5-year real database (299k web rows, 90k hour rows).
CREATE INDEX IF NOT EXISTS idx_weblog_time_cover ON WebBrowseLogModels(LogTime, UrlId, SiteId, Duration);
CREATE INDEX IF NOT EXISTS idx_weblog_site_time ON WebBrowseLogModels(SiteId, LogTime, Duration, UrlId);
CREATE INDEX IF NOT EXISTS idx_hours_time_cover ON HoursLogModels(DataTime, AppModelID, Time);
CREATE INDEX IF NOT EXISTS idx_hours_app_time ON HoursLogModels(AppModelID, DataTime, Time);
CREATE INDEX IF NOT EXISTS idx_daily_date_cover ON DailyLogModels(Date, AppModelID, Time);
CREATE INDEX IF NOT EXISTS idx_daily_app_date ON DailyLogModels(AppModelID, Date, Time);
"#;

/// Columns added by later C# versions. Older databases may lack them.
const LATE_COLUMNS: &[(&str, &str, &str)] = &[
    ("AppModels", "Alias", "nvarchar NULL DEFAULT ''"),
    ("CategoryModels", "IsDirectoryMath", "INTEGER DEFAULT 0"),
    ("CategoryModels", "Directories", "nvarchar NULL DEFAULT ''"),
    ("WebSiteModels", "Alias", "nvarchar NULL DEFAULT ''"),
];

/// One serialized connection. All tracking writes are tiny, and the UI reads are
/// short aggregate queries, so a single mutex-guarded connection removes every
/// "database is locked" race the old reader/writer juggling had.
pub struct Db {
    path: PathBuf,
    conn: Mutex<Connection>,
    /// Memo of the all-time site day rows (categories.rs), keyed by the data version; see `categories::site_days_memo`.
    pub(crate) site_days: Mutex<Option<crate::categories::SiteDaysMemo>>,
    /// Memo of the hours with websites in app categories ([`crate::site_share`]); its key says when it is out of date.
    pub(crate) share_web: Mutex<Option<crate::site_share::ShareMemo>>,
    /// Bumped by every write to the browse log on this connection (the `site_days` key; app writes leave it alone).
    pub(crate) web_gen: std::sync::atomic::AtomicU64,
    /// Memo of the time that windows of days before today move ([`crate::window_rules`]).
    pub(crate) title_moves: Mutex<Option<crate::window_rules::TitleMemo>>,
    /// Bumped when window titles of days before today change, by hand or by a late record, and with every change of the
    /// rules about them.
    pub(crate) title_gen: std::sync::atomic::AtomicU64,
    /// Bumped when the whole content is replaced ([`Db::replace_from`]) and when browse rows are deleted; part of every
    /// path-keyed cache key.
    pub(crate) epoch: std::sync::atomic::AtomicU64,
    /// Apps left out of statistics (`General.HideIgnoredInStats` + the ignore list); None = nothing is left out.
    /// Set by [`Db::set_stats_filter`] (the tracker's `Shared::set_config`).
    pub(crate) stats_rule: parking_lot::RwLock<Option<std::sync::Arc<crate::filter::Filter>>>,
    /// Bumped when the rule or the app rows it is matched against change (key of `stats_memo` and `names`).
    pub(crate) stats_gen: std::sync::atomic::AtomicU64,
    /// `((stats_gen, epoch), hidden app ids)`, see `store.rs` `stats_hidden`.
    pub(crate) stats_memo: Mutex<Option<crate::store::StatsMemo>>,
    /// Memo of [`Db::names`]. Locked after the connection.
    pub(crate) names: Mutex<crate::app_names::NamesMemo>,
    /// What was cleared since the start ([`crate::cleared`]). Locked after the connection.
    pub(crate) cleared: Mutex<crate::cleared::Marks>,
    /// See [`Db::set_host`].
    pub(crate) host: std::sync::OnceLock<String>,
    /// An import is running ([`Db::begin_import`]). Only changed while the connection is locked.
    importing: std::sync::atomic::AtomicBool,
    /// Held while the database is copied ([`Db::snapshot_to`]) or its content replaced: SQLite refuses to do both.
    /// Locked before the connection.
    snapshot: Mutex<()>,
}

/// Something was written between [`Db::begin_import`] and the replacement of the content, which was not started.
#[derive(Debug, thiserror::Error)]
#[error("records were written while the import was prepared")]
pub(crate) struct Written;

/// [`Db::snapshot_to`] was told to stop.
#[derive(Debug, thiserror::Error)]
#[error("cancelled")]
pub struct Cancelled;

/// Pages (of 4 KB) copied by [`Db::snapshot_to`] before others get the connection.
const SLICE_PAGES: i32 = 512;

/// See [`Db::begin_import`].
pub(crate) struct ImportHold<'a> {
    db: &'a Db,
    /// Rows changed on the connection so far.
    pub changes: u64,
}

impl Drop for ImportHold<'_> {
    fn drop(&mut self) {
        let _c = self.db.conn();
        self.db.importing.store(false, std::sync::atomic::Ordering::Relaxed);
    }
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        let t0 = Instant::now();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
        }
        let existed = path.exists();
        let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
        )
        .with_context(|| format!("open {}", path.display()))?;
        conn.busy_timeout(Duration::from_secs(10))?;
        // KiB. The default 2 MB is less than one page refresh reads, so each refresh read the file again (#335).
        conn.pragma_update(None, "cache_size", -16 * 1024)?;
        let opened = t0.elapsed();
        let report = migrate(&conn).context("migrate")?;
        log::info!(
            "database {} ({}, {:.1} MB): opened in {} ms; {}",
            path.display(),
            if existed { "existing" } else { "new" },
            size as f64 / 1_048_576.0,
            opened.as_millis(),
            report
        );
        Ok(Self::with_conn(path.to_path_buf(), conn))
    }

    /// Give the page cache back; it fills again with the next queries. For when nobody looks at the pages.
    pub fn release_memory(&self) {
        if let Err(e) = self.conn.lock().execute_batch("PRAGMA shrink_memory") {
            log::debug!("shrink_memory: {e}");
        }
    }

    fn with_conn(path: PathBuf, conn: Connection) -> Self {
        Self {
            path,
            conn: Mutex::new(conn),
            site_days: Mutex::new(None),
            share_web: Mutex::new(None),
            title_moves: Mutex::new(None),
            web_gen: Default::default(),
            title_gen: Default::default(),
            epoch: Default::default(),
            stats_rule: Default::default(),
            stats_gen: Default::default(),
            stats_memo: Mutex::new(None),
            names: Default::default(),
            cleared: Default::default(),
            host: Default::default(),
            importing: Default::default(),
            snapshot: Default::default(),
        }
    }

    /// In-memory database for tests.
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        conn.execute_batch(INDEXES)?;
        conn.execute_batch(RUST_SCHEMA)?;
        Ok(Self::with_conn(PathBuf::from(":memory:"), conn))
    }

    /// Mark the browse log as changed (invalidates the all-time site memo of categories.rs).
    pub(crate) fn web_changed(&self) {
        self.web_gen.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    /// Browse rows were deleted. More than [`Db::web_changed`]: some caches only look at the number of pages or
    /// websites, which is the same again after one is gone and another came.
    pub(crate) fn web_deleted(&self) {
        self.web_changed();
        self.epoch.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock()
    }

    /// [`Db::conn`] for somebody who can do without: None when it is busy for longer than `d`.
    pub(crate) fn conn_within(&self, d: Duration) -> Option<MutexGuard<'_, Connection>> {
        self.conn.try_lock_for(d)
    }

    /// Key for process-wide caches of query results: the file plus the content epoch, so a cache filled before
    /// [`Db::replace_from`] is never served afterwards.
    pub(crate) fn cache_key(&self) -> (PathBuf, u64) {
        (self.path.clone(), self.epoch.load(std::sync::atomic::Ordering::Relaxed))
    }

    /// An import begins: until the returned value is dropped, late writers that nobody can stop (website icons) stay
    /// away. Its `changes` go to [`Db::replace_from_conn`], which refuses when anything was written since.
    pub(crate) fn begin_import(&self) -> ImportHold<'_> {
        let c = self.conn();
        self.importing.store(true, std::sync::atomic::Ordering::Relaxed);
        ImportHold { db: self, changes: c.total_changes() }
    }

    /// Ask with the connection locked.
    pub(crate) fn is_importing(&self) -> bool {
        self.importing.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// True when any app, daily or browse row or a category exists.
    pub fn has_rows(&self) -> Result<bool> {
        let c = self.conn();
        Ok(c.query_row(
            "SELECT EXISTS(SELECT 1 FROM AppModels) OR EXISTS(SELECT 1 FROM DailyLogModels) OR EXISTS(SELECT 1 FROM WebBrowseLogModels) \
             OR EXISTS(SELECT 1 FROM CategoryModels) OR EXISTS(SELECT 1 FROM WebSiteCategoryModels)",
            [],
            |r| r.get::<_, bool>(0),
        )?)
    }

    /// Copy the live database to the new file `dst`. It appears under that name when it is complete.
    pub fn backup_to(&self, dst: &Path) -> Result<()> {
        if let Some(dir) = dst.parent() {
            std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
        }
        let mut part = dst.as_os_str().to_owned();
        part.push(".part");
        let part = PathBuf::from(part);
        self.snapshot_to(&part, &AtomicBool::new(false))?;
        std::fs::rename(&part, dst).with_context(|| format!("backup to {}", dst.display()))
    }

    /// Copy the live database to the file `dst` (replaced when there) with the online backup API: a consistent copy that
    /// includes what is written meanwhile. The connection is free again after every slice, so recording goes on; copying
    /// a large database in one go would hold it for seconds. `cancel` stops it with [`Cancelled`]. An error leaves no
    /// file.
    pub fn snapshot_to(&self, dst: &Path, cancel: &AtomicBool) -> Result<()> {
        self.snapshot_slices(dst, cancel, SLICE_PAGES, || std::thread::sleep(Duration::from_millis(2)))
    }

    /// `between` runs after every slice, with the connection free.
    fn snapshot_slices(&self, dst: &Path, cancel: &AtomicBool, pages: i32, between: impl FnMut()) -> Result<()> {
        let _one = self.snapshot.lock();
        let _ = std::fs::remove_file(dst);
        let r = self.copy_slices(dst, cancel, pages, between).with_context(|| format!("copy the database to {}", dst.display()));
        if r.is_err() {
            let _ = std::fs::remove_file(dst);
        }
        r
    }

    fn copy_slices(&self, dst: &Path, cancel: &AtomicBool, pages: i32, mut between: impl FnMut()) -> Result<()> {
        use rusqlite::ffi;
        let fail = |rc: i32| rusqlite::Error::SqliteFailure(ffi::Error::new(rc), None);
        let out = Connection::open(dst)?;
        out.execute_batch("PRAGMA journal_mode=OFF; PRAGMA synchronous=OFF;")?;
        if cancel.load(Ordering::Relaxed) {
            return Err(Cancelled.into());
        }
        let until = Instant::now() + Duration::from_secs(600);
        let mut waits = 0;
        let mut c = self.conn();
        // rusqlite's own `Backup` borrows the connection until it is done, so it could not be given back in between.
        // SAFETY: both connections outlive the backup, which is finished below on every way out of the loop; `out` is
        // used by nothing else meanwhile, and the live connection only while its lock is held.
        let b = unsafe { ffi::sqlite3_backup_init(out.handle(), c"main".as_ptr(), c.handle(), c"main".as_ptr()) };
        if b.is_null() {
            // SAFETY: `out` is open.
            return Err(fail(unsafe { ffi::sqlite3_errcode(out.handle()) }).into());
        }
        let r: Result<()> = loop {
            // SAFETY: see above.
            let rc = unsafe { ffi::sqlite3_backup_step(b, pages) };
            let busy = matches!(rc, ffi::SQLITE_BUSY | ffi::SQLITE_LOCKED);
            match rc {
                ffi::SQLITE_DONE => break Ok(()),
                ffi::SQLITE_OK => {}
                _ if busy && waits < 50 => waits += 1,
                rc => break Err(fail(rc).into()),
            }
            // Fair: somebody who waits for the connection gets it now.
            MutexGuard::unlock_fair(c);
            if busy {
                std::thread::sleep(Duration::from_millis(100));
            }
            between();
            c = self.conn();
            if cancel.load(Ordering::Relaxed) {
                break Err(Cancelled.into());
            }
            if Instant::now() > until {
                break Err(anyhow::anyhow!("took longer than ten minutes"));
            }
        };
        // SAFETY: see above; `b` is not used again.
        let rc = unsafe { ffi::sqlite3_backup_finish(b) };
        drop(c);
        r?;
        if rc != ffi::SQLITE_OK {
            return Err(fail(rc).into());
        }
        out.close().map_err(|(_, e)| e)?;
        std::fs::OpenOptions::new().write(true).open(dst)?.sync_all()?;
        Ok(())
    }

    /// Replace the whole content of the live database with the database file `src`, in place: the file is opened
    /// read-only and copied page by page into this connection (SQLite online backup API) while the connection lock is
    /// held, then the schema/indexes are re-applied and checked. Nothing is renamed and no restart is needed.
    /// The source must look like a Tai database (`AppModels` + `DailyLogModels`).
    pub fn replace_from(&self, src: &Path) -> Result<()> {
        self.replace_from_conn(&open_tai_source(src)?, None, false)
    }

    /// Replace the content with an empty Tai database (schema only).
    pub fn replace_with_empty(&self) -> Result<()> {
        let empty = Connection::open_in_memory()?;
        empty.execute_batch(SCHEMA)?;
        self.replace_from_conn(&empty, None, false)
    }

    /// [`Db::replace_from`] with an already opened source (see [`open_tai_source`]). With `expect`, the row changes
    /// counted by [`Db::begin_import`], it fails with [`Written`] before touching anything when there were more.
    /// `same_ids`: `source` is this database with more in it, so what is known about its apps and pages stays true.
    pub(crate) fn replace_from_conn(&self, source: &Connection, expect: Option<u64>, same_ids: bool) -> Result<()> {
        let _one = self.snapshot.lock();
        let result = (|| -> Result<()> {
            let mut c = self.conn();
            if expect.is_some_and(|n| n != c.total_changes()) {
                return Err(Written.into());
            }
            copy_content(source, &mut c)?;
            if !same_ids {
                self.cleared.lock().forget();
            }
            let report = migrate(&c)?;
            log::info!("database content replaced; {report}");
            quick_check(&c)
        })();
        // Whatever happened, cached results may describe the old content.
        *self.site_days.lock() = None;
        *self.share_web.lock() = None;
        *self.title_moves.lock() = None;
        *self.stats_memo.lock() = None;
        self.web_changed();
        self.titles_changed();
        self.epoch.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        result
    }
}

/// Copy everything in `from` over what is in `to`.
pub(crate) fn copy_content(from: &Connection, to: &mut Connection) -> Result<()> {
    use rusqlite::backup::{Backup, StepResult};
    let b = Backup::new(from, to)?;
    let mut waits = 0;
    loop {
        match b.step(-1)? {
            StepResult::Done => return Ok(()),
            StepResult::More => {}
            _ if waits < 50 => {
                waits += 1;
                std::thread::sleep(Duration::from_millis(100));
            }
            _ => anyhow::bail!("source database is busy"),
        }
    }
}

/// An error when the database file is damaged.
pub(crate) fn quick_check(c: &Connection) -> Result<()> {
    let r: String = c.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
    if r != "ok" {
        anyhow::bail!("integrity check failed: {r}");
    }
    Ok(())
}

/// Open the database file `src` read-only for [`Db::replace_from`] and check that it looks like a Tai database
/// (`AppModels` + `DailyLogModels`).
pub(crate) fn open_tai_source(src: &Path) -> Result<Connection> {
    let source = Connection::open_with_flags(src, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)
        .with_context(|| format!("open {}", src.display()))?;
    source.busy_timeout(Duration::from_secs(2))?;
    let tables: i64 = source
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name IN ('AppModels','DailyLogModels')",
            [],
            |r| r.get(0),
        )
        .with_context(|| format!("read {}", src.display()))?;
    if tables < 2 {
        anyhow::bail!("{} is not a Tai database", src.display());
    }
    Ok(source)
}

/// What [`migrate`] did, for the log (issue #378: "migration stuck").
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MigrateReport {
    /// Tables that did not exist before.
    pub new_tables: Vec<String>,
    /// `Table.Column` added.
    pub new_columns: Vec<String>,
    /// Indexes that did not exist before.
    pub new_indexes: Vec<String>,
    pub tables_ms: u128,
    pub indexes_ms: u128,
}

impl std::fmt::Display for MigrateReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let list = |v: &[String]| if v.is_empty() { "none".to_string() } else { v.join(", ") };
        write!(
            f,
            "schema {} ms (new tables: {}; new columns: {}), indexes {} ms (new: {})",
            self.tables_ms,
            list(&self.new_tables),
            list(&self.new_columns),
            self.indexes_ms,
            list(&self.new_indexes)
        )
    }
}

fn names_of(conn: &Connection, kind: &str) -> Result<std::collections::HashSet<String>> {
    let mut s = conn.prepare("SELECT name FROM sqlite_master WHERE type=?1")?;
    let v = s.query_map([kind], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(v)
}

/// Create the tables and late columns that are missing, without the indexes: enough to read everything once.
pub(crate) fn complete_tables(conn: &Connection) -> Result<()> {
    let mut rep = MigrateReport::default();
    add_tables(conn, &mut rep)?;
    add_rust_tables(conn, &mut rep)
}

fn add_rust_tables(conn: &Connection, rep: &mut MigrateReport) -> Result<()> {
    conn.execute_batch(RUST_SCHEMA).context("create 2.0 tables")?;
    add_columns(conn, RUST_LATE_COLUMNS, rep)?;
    conn.execute_batch(DROP_OWNERLESS).context("drop rows without an owner")
}

fn add_tables(conn: &Connection, rep: &mut MigrateReport) -> Result<()> {
    conn.execute_batch(SCHEMA).context("create tables")?;
    add_columns(conn, LATE_COLUMNS, rep)
}

fn add_columns(conn: &Connection, columns: &[(&str, &str, &str)], rep: &mut MigrateReport) -> Result<()> {
    for (table, column, ty) in columns {
        if !has_column(conn, table, column)? {
            conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN [{column}] {ty}")).with_context(|| format!("add {table}.{column}"))?;
            rep.new_columns.push(format!("{table}.{column}"));
        }
    }
    Ok(())
}

/// Create missing tables, late columns and indexes (keeps existing data).
pub(crate) fn migrate(conn: &Connection) -> Result<MigrateReport> {
    let mut rep = MigrateReport::default();
    let t0 = Instant::now();
    let (tables0, indexes0) = (names_of(conn, "table")?, names_of(conn, "index")?);
    add_tables(conn, &mut rep)?;
    rep.tables_ms = t0.elapsed().as_millis();
    let t1 = Instant::now();
    conn.execute_batch(INDEXES).context("create indexes")?;
    add_rust_tables(conn, &mut rep)?;
    rep.indexes_ms = t1.elapsed().as_millis();
    let (tables1, indexes1) = (names_of(conn, "table")?, names_of(conn, "index")?);
    rep.new_tables = tables1.difference(&tables0).cloned().collect();
    rep.new_tables.sort();
    rep.new_indexes = indexes1.difference(&indexes0).filter(|n| !n.starts_with("sqlite_")).cloned().collect();
    rep.new_indexes.sort();
    Ok(rep)
}

fn has_column(conn: &Connection, table: &str, column: &str) -> Result<bool> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let names = stmt.query_map([], |r| r.get::<_, String>(1))?;
    for n in names {
        if n?.eq_ignore_ascii_case(column) {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_csharp_format() {
        let dt = parse_dt("2026-01-05 10:00:00").unwrap();
        assert_eq!(fmt_dt(dt), "2026-01-05 10:00:00");
        assert!(parse_dt("2026-01-05").is_some());
        assert!(parse_dt("2026-01-05 10:00:00.123").is_some());
    }

    #[test]
    fn adds_missing_late_columns() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("old.db");
        {
            let c = Connection::open(&p).unwrap();
            c.execute_batch(
                "CREATE TABLE AppModels ([ID] INTEGER PRIMARY KEY,[Name] nvarchar,[Description] nvarchar,[File] nvarchar,[CategoryID] int,[IconFile] nvarchar,[TotalTime] int);",
            )
            .unwrap();
        }
        let db = Db::open(&p).unwrap();
        assert!(has_column(&db.conn(), "AppModels", "Alias").unwrap());
    }

    /// The migration report names what was added (for the startup log), and nothing on a second run.
    #[test]
    fn migrate_reports_changes() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE AppModels ([ID] INTEGER PRIMARY KEY,[Name] nvarchar,[Description] nvarchar,[File] nvarchar,[CategoryID] int,[IconFile] nvarchar,[TotalTime] int);",
        )
        .unwrap();
        let r = migrate(&c).unwrap();
        assert_eq!(r.new_columns, ["AppModels.Alias"]);
        assert!(RUST_TABLES.iter().all(|t| r.new_tables.contains(&t.to_string())) && !r.new_tables.contains(&"AppModels".to_string()));
        assert!(r.new_indexes.contains(&"idx_hours_app_time".to_string()));
        let text = r.to_string();
        assert!(text.contains("new columns: AppModels.Alias"), "{text}");
        let again = migrate(&c).unwrap();
        assert!(again.new_tables.is_empty() && again.new_columns.is_empty() && again.new_indexes.is_empty());
        assert!(again.to_string().contains("new tables: none"));
    }

    #[test]
    fn rules_get_their_late_column() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE CategoryRuleModels ([ID] INTEGER PRIMARY KEY,[Kind] nvarchar NOT NULL DEFAULT 'app',[CategoryID] int NOT NULL DEFAULT 0,[Pattern] nvarchar NOT NULL DEFAULT '');
             CREATE TABLE CategoryModels ([ID] INTEGER PRIMARY KEY,[Name] nvarchar); INSERT INTO CategoryModels VALUES (1,'a');
             INSERT INTO CategoryRuleModels (Kind, CategoryID, Pattern) VALUES ('app',1,'x');",
        )
        .unwrap();
        assert!(migrate(&c).unwrap().new_columns.contains(&"CategoryRuleModels.Process".to_string()));
        assert_eq!(c.query_row("SELECT Pattern||Process FROM CategoryRuleModels", [], |r| r.get::<_, String>(0)).unwrap(), "x");
        assert!(migrate(&c).unwrap().new_columns.is_empty());
    }

    /// 1.x must be able to open the file afterwards: its eight tables keep their definition and rows, and the only
    /// new tables are the ones it never looks at.
    #[test]
    fn a_1x_database_keeps_its_tables() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(SCHEMA).unwrap();
        let tables = |c: &Connection| -> Vec<(String, String)> {
            let mut s = c.prepare("SELECT name, sql FROM sqlite_master WHERE type='table' ORDER BY name").unwrap();
            s.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect()
        };
        let before = tables(&c);
        assert_eq!(before.len(), 8);
        for (t, _) in &before {
            c.execute_batch(&format!("INSERT INTO {t} DEFAULT VALUES")).unwrap();
        }
        migrate(&c).unwrap();
        let (kept, new): (Vec<_>, Vec<_>) = tables(&c).into_iter().partition(|t| before.contains(t));
        assert_eq!(kept, before);
        let mut new: Vec<String> = new.into_iter().map(|t| t.0).collect();
        let mut ours: Vec<String> = RUST_TABLES.iter().map(|t| t.to_string()).collect();
        (new.sort(), ours.sort());
        assert_eq!(new, ours);
        for (t, _) in &before {
            assert_eq!(c.query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get::<_, i64>(0)).unwrap(), 1, "{t}");
        }
    }

    #[test]
    fn drops_rows_without_an_owner() {
        let c = Connection::open_in_memory().unwrap();
        migrate(&c).unwrap();
        c.execute_batch(
            "INSERT INTO CategoryModels (ID, Name) VALUES (1,'a'); INSERT INTO WebSiteCategoryModels (ID, Name) VALUES (2,'w');
             INSERT INTO WebSiteModels (ID, Domain) VALUES (1,'a.com'),(2,'b.com');
             INSERT INTO CategoryRuleModels (ID, Kind, CategoryID, Pattern) VALUES (1,'app',1,'x'),(2,'app',2,'x'),(3,'site',2,'x'),(4,'site',1,'x'),(5,'title',9,'x'),(6,'title',0,'x'),(7,'title',1,'x');
             INSERT INTO SiteAppCategoryModels VALUES (1,1),(2,7),(3,1);
             INSERT INTO AppModels (ID, Name) VALUES (1,'a'); INSERT INTO AppAliasModels (Name, AppID) VALUES ('b',1),('c',2);",
        )
        .unwrap();
        migrate(&c).unwrap();
        let list = |sql: &str| c.query_row(sql, [], |r| r.get::<_, String>(0)).unwrap();
        assert_eq!(list("SELECT group_concat(ID) FROM CategoryRuleModels"), "1,3,6,7");
        assert_eq!(list("SELECT group_concat(SiteID) FROM SiteAppCategoryModels"), "1");
        assert_eq!(list("SELECT group_concat(Name) FROM AppAliasModels"), "b", "the id of c's app is given out again");
    }

    /// Something written after an import began must not be lost: the content is not replaced.
    #[test]
    fn a_write_during_the_preparation_stops_the_replacement() {
        let db = Db::open_in_memory().unwrap();
        let empty = Connection::open_in_memory().unwrap();
        empty.execute_batch(SCHEMA).unwrap();
        db.ensure_app("one", "", "", "").unwrap();
        db.record_web_duration("https://a.com/x", "", 5, parse_dt("2026-01-05 10:00:00").unwrap()).unwrap();
        let hold = db.begin_import();
        db.set_web_icon("https://a.com/x", "late.ico").unwrap();
        assert_eq!(db.conn().total_changes(), hold.changes, "a late website icon is not written");
        db.ensure_app("two", "", "", "").unwrap();
        let e = db.replace_from_conn(&empty, Some(hold.changes), false).unwrap_err();
        assert!(e.is::<Written>());
        assert_eq!(db.all_apps().unwrap().len(), 2);
        drop(hold);
        db.set_web_icon("https://a.com/x", "now.ico").unwrap();
        assert_eq!(db.site_by_id(1).unwrap().unwrap().icon_file, "now.ico");
        let hold = db.begin_import();
        db.replace_from_conn(&empty, Some(hold.changes), false).unwrap();
        drop(hold);
        assert!(!db.has_rows().unwrap());
    }

    fn sum(c: &Connection) -> i64 {
        c.query_row("SELECT SUM(Time) FROM DailyLogModels", [], |r| r.get(0)).unwrap()
    }

    /// Recording goes on while the database is copied, and the copy has all of it.
    #[test]
    fn a_copy_has_what_is_written_meanwhile() {
        let tmp = tempfile::tempdir().unwrap();
        let db = Db::open(&tmp.path().join("data.db")).unwrap();
        db.ensure_app("a", "", "", "").unwrap();
        {
            let c = db.conn();
            let tx = c.unchecked_transaction().unwrap();
            for i in 0..5000 {
                tx.execute("INSERT INTO DailyLogModels (Date, Time, AppModelID) VALUES ('2020-01-01 00:00:00', 10, ?1)", [i + 1000]).unwrap();
            }
            tx.commit().unwrap();
        }
        let dst = tmp.path().join("copy.db");
        let mut slices = 0;
        db.snapshot_slices(&dst, &AtomicBool::new(false), 5, || {
            slices += 1;
            if slices % 5 == 0 && slices <= 15 {
                db.record_app_duration("a", 60, parse_dt("2026-01-05 10:00:00").unwrap() + chrono::Duration::hours(slices)).unwrap();
            }
        })
        .unwrap();
        assert!(slices > 20, "{slices}");
        let c = Connection::open(&dst).unwrap();
        quick_check(&c).unwrap();
        assert_eq!((sum(&c), sum(&db.conn())), (50_180, 50_180));
    }

    #[test]
    fn a_cancelled_copy_leaves_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let db = Db::open(&tmp.path().join("data.db")).unwrap();
        db.ensure_app("a", "", "", "").unwrap();
        let (dst, cancel) = (tmp.path().join("copy.db"), AtomicBool::new(false));
        let e = db.snapshot_slices(&dst, &cancel, 1, || cancel.store(true, Ordering::Relaxed)).unwrap_err();
        assert!(e.is::<Cancelled>());
        assert!(!dst.exists());
        // the next one has a flag of its own, like the backup an import makes
        db.snapshot_to(&dst, &AtomicBool::new(false)).unwrap();
        db.backup_to(&tmp.path().join("deep").join("b.db")).unwrap();
        assert!(!tmp.path().join("deep").join("b.db.part").exists());
        for p in [dst, tmp.path().join("deep").join("b.db")] {
            assert_eq!(Connection::open(p).unwrap().query_row("SELECT Name FROM AppModels", [], |r| r.get::<_, String>(0)).unwrap(), "a");
        }
        db.replace_with_empty().unwrap();
    }

    /// Only categories so far: an import still makes a backup first.
    #[test]
    fn categories_alone_count_as_content() {
        let db = Db::open_in_memory().unwrap();
        assert!(!db.has_rows().unwrap());
        db.create_category(&Default::default()).unwrap();
        assert!(db.has_rows().unwrap());
    }
}
