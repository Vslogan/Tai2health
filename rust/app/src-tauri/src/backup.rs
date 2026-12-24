//! Automatic backup (#221), shell part: the thread that makes the due ones, 立即备份, and what 设置 › 数据 shows. The
//! backup itself is in `tai_core::backup`.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{Local, NaiveDateTime};
use parking_lot::{Mutex, MutexGuard};
use serde::Serialize;
use serde_json::json;
use tai_core::backup::{self, BackupError, BackupState, Done, LastError};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::err::coded;
use crate::{is_sandbox, AppState};

/// Payload: [`BackupStatus`], when a backup starts and when it ends.
const EVENT: &str = "tai://backup";
/// Leaves the login rush alone, and a network drive or cloud app time to appear.
const START_DELAY: Duration = Duration::from_secs(2 * 60);
const CHECK_EVERY: Duration = Duration::from_secs(60);
/// On exit: time for a stopped backup to remove its half-written file.
const EXIT_WAIT: Duration = Duration::from_secs(2);

pub struct Job {
    /// Held by a backup, and by an import for its whole length.
    busy: Mutex<()>,
    /// Stops the running backup; None = none is running. Every backup gets a new one: stopping one must not stop the next.
    cancel: Mutex<Option<Arc<AtomicBool>>>,
    state: Mutex<BackupState>,
    poke: Mutex<Option<Sender<()>>>,
}

impl Job {
    pub fn new(root: &Path) -> Self {
        Self { busy: Mutex::new(()), cancel: Mutex::new(None), state: Mutex::new(BackupState::load(root)), poke: Mutex::new(None) }
    }

    fn stop(&self) {
        if let Some(c) = self.cancel.lock().as_ref() {
            c.store(true, Ordering::Relaxed);
        }
    }

    /// For an import: stop a running backup, and let none start while the guard lives.
    pub fn hold(&self) -> MutexGuard<'_, ()> {
        loop {
            self.stop();
            if let Some(g) = self.busy.try_lock_for(Duration::from_millis(100)) {
                return g;
            }
        }
    }

    /// Tai is closing: stop a running backup and start no other.
    pub fn close(&self) {
        *self.poke.lock() = None;
        self.stop();
        if let Some(g) = self.busy.try_lock_for(EXIT_WAIT) {
            std::mem::forget(g);
        }
    }

    /// The backup settings were changed: check now, and forget how often it failed.
    pub fn poke(&self) {
        if let Some(tx) = self.poke.lock().as_ref() {
            let _ = tx.send(());
        }
    }

    /// One line for 复制诊断信息, without the folder.
    pub fn summary(&self) -> String {
        let st = self.state.lock();
        let ok = st.last_ok.map_or("never".into(), |t| t.format("%Y-%m-%d %H:%M").to_string());
        match &st.last_error {
            Some(e) => format!("last ok {ok}, last error {} ({})", e.code, e.at.format("%Y-%m-%d %H:%M")),
            None => format!("last ok {ok}"),
        }
    }
}

/// A backup is running, until this is dropped.
struct Running<'a> {
    job: &'a Job,
    cancel: Arc<AtomicBool>,
    _busy: MutexGuard<'a, ()>,
}

impl<'a> Running<'a> {
    /// None while another backup or an import is running.
    fn begin(job: &'a Job) -> Option<Self> {
        let _busy = job.busy.try_lock()?;
        let cancel = Arc::new(AtomicBool::new(false));
        *job.cancel.lock() = Some(cancel.clone());
        Some(Self { job, cancel, _busy })
    }
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        *self.job.cancel.lock() = None;
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupStatus {
    running: bool,
    last_ok: Option<NaiveDateTime>,
    last_bytes: Option<u64>,
    /// Since the last one that worked.
    error: Option<LastError>,
    /// Backups in the folder.
    count: usize,
    db_bytes: u64,
}

fn status(st: &AppState) -> BackupStatus {
    let running = st.backup.cancel.lock().is_some();
    let cfg = st.shared.config.read().backup.clone();
    let s = st.backup.state.lock();
    BackupStatus {
        running,
        last_ok: s.last_ok,
        last_bytes: s.files.last().map(|f| f.bytes),
        error: s.last_error.clone(),
        count: backup::folder_of(&cfg).map_or(0, |f| s.in_folder(f).count()),
        db_bytes: std::fs::metadata(st.shared.db.path()).map(|m| m.len()).unwrap_or(0),
    }
}

fn tell(app: &AppHandle) {
    let _ = app.emit(EVENT, status(&app.state::<AppState>()));
}

/// Make one backup now; None while another backup or an import is running.
fn run(app: &AppHandle, how: &str) -> Option<Result<Done, BackupError>> {
    let st = app.state::<AppState>();
    let running = Running::begin(&st.backup)?;
    tell(app);
    let root = &st.shared.data_dir;
    let cfg = st.shared.config.read().backup.clone();
    // A copy: the page asks for the status meanwhile.
    let mut state = st.backup.state.lock().clone();
    let started = Instant::now();
    let r = match backup::folder_of(&cfg) {
        Some(f) if is_sandbox() && !backup::inside(f, root) => Err(BackupError::Sandbox),
        _ => backup::run(&st.shared.db, root, &cfg, &mut state, Local::now().naive_local(), &running.cancel),
    };
    match &r {
        Ok(d) => log::info!(
            "backup ok ({how}): {:.1} MB in {:.1} s, kept {}, deleted {}",
            d.file.bytes as f64 / (1u64 << 20) as f64,
            started.elapsed().as_secs_f64(),
            d.kept,
            d.deleted
        ),
        Err(e) if e.is_failure() => {
            log::warn!("backup failed ({how}): {}: {e}", e.code());
            state.note(root, Local::now().naive_local(), e);
        }
        Err(BackupError::Cancelled) => log::info!("backup stopped ({how})"),
        Err(_) => {}
    }
    *st.backup.state.lock() = state;
    drop(running);
    tell(app);
    Some(r)
}

fn is_due(app: &AppHandle) -> bool {
    let st = app.state::<AppState>();
    let cfg = st.shared.config.read().backup.clone();
    let state = st.backup.state.lock();
    backup::is_due(&cfg, &state, Local::now().naive_local())
}

/// Make the due backups for as long as Tai runs.
pub fn start(app: AppHandle) {
    let (tx, rx) = channel();
    *app.state::<AppState>().backup.poke.lock() = Some(tx);
    let _ = std::thread::Builder::new().name("tai-backup".into()).spawn(move || {
        let mut wait = START_DELAY;
        let mut fails = 0;
        let mut failed_at: Option<Instant> = None;
        loop {
            match rx.recv_timeout(wait) {
                Ok(()) => {
                    while rx.try_recv().is_ok() {}
                    (fails, failed_at) = (0, None);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            wait = CHECK_EVERY;
            if failed_at.is_some_and(|t| t.elapsed() < backup::retry_wait(fails)) {
                continue;
            }
            if !is_due(&app) {
                continue;
            }
            match run(&app, "auto") {
                Some(Err(e)) if e.is_failure() => {
                    fails += 1;
                    failed_at = Some(Instant::now());
                }
                Some(Ok(_)) => (fails, failed_at) = (0, None),
                _ => {}
            }
        }
    });
}

/// Does not touch the database, which may be busy.
#[tauri::command(async)]
pub fn backup_status(st: State<AppState>) -> BackupStatus {
    status(&st)
}

/// For the texts of errors.
pub fn size_text(bytes: u64) -> String {
    let mb = bytes as f64 / (1u64 << 20) as f64;
    if mb < 1000.0 { format!("{:.0} MB", mb.max(1.0)) } else { format!("{:.1} GB", mb / 1024.0) }
}

/// 立即备份, also while the automatic backup is off.
#[tauri::command]
pub async fn backup_now(app: AppHandle) -> Result<BackupStatus, String> {
    const CMD: &str = "backup_now";
    let h = app.clone();
    let r = tauri::async_runtime::spawn_blocking(move || run(&h, "manual")).await.map_err(crate::diagnostics::ipc_err("backup_now (task)"))?;
    match r {
        None => Err(coded(CMD, "busy", json!({}))),
        Some(Ok(_)) => Ok(status(&app.state::<AppState>())),
        Some(Err(BackupError::DiskFull { need })) => Err(coded(CMD, "diskFull", json!({ "size": size_text(need) }))),
        Some(Err(e)) => Err(coded(CMD, e.code(), json!({}))),
    }
}
