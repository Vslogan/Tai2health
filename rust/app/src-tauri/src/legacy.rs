//! 导入数据, from a 1.x folder or a backup file: IPC commands around `tai_core::legacy` (discovery, merging and
//! replacing, marker, 1.x autostart).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Serialize;
use serde_json::json;
use tai_core::config::Config;
use tai_core::legacy::{self, Env, ImportError, ImportMode, LegacyCandidate, LegacyStatus, PickError, Source, TaskOff};
use tai_core::reminders;
use tai_core::tracker::Tracker;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::err::coded;
use crate::{is_sandbox, AppState};

type R<T> = Result<T, String>;

const CMD: &str = "legacy_import";

static IMPORTING: AtomicBool = AtomicBool::new(false);

/// One import or merge of apps at a time: while it lives, [`Importing::begin`] gives no other.
pub struct Importing(());

impl Importing {
    pub fn begin() -> Option<Self> {
        // Not `then_some`: it makes the value in any case, and dropping it would end the one that is running.
        (!IMPORTING.swap(true, Ordering::SeqCst)).then(|| Self(()))
    }
}

impl Drop for Importing {
    fn drop(&mut self) {
        IMPORTING.store(false, Ordering::SeqCst);
    }
}

fn root(st: &State<AppState>) -> PathBuf {
    st.shared.data_dir.clone()
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> R<T> + Send + 'static) -> R<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(crate::diagnostics::ipc_err("legacy (blocking task)"))?
}

/// Marker state, whether 2.0 is a fresh install (no records older than 7 days) and whether it has any records.
#[tauri::command]
pub fn legacy_status(st: State<AppState>) -> R<LegacyStatus> {
    legacy::status(&st.shared.db, &root(&st)).map_err(crate::diagnostics::ipc_err("legacy_status"))
}

/// Every 1.x folder found on this machine, most days first (none in a sandbox without `TAI_LEGACY_DIRS`).
#[tauri::command]
pub async fn legacy_scan(st: State<'_, AppState>) -> R<Vec<LegacyCandidate>> {
    let root = root(&st);
    blocking(move || Ok(legacy::scan(&root, is_sandbox()))).await
}

fn pick_error(cmd: &'static str) -> impl Fn(PickError) -> String {
    move |e| {
        let code = match e {
            PickError::NotTai => "notTai",
            PickError::OwnData => "ownData",
        };
        coded(cmd, code, json!({}))
    }
}

/// Validate what the user picked: the 1.x folder or its `Data` folder, or a database file.
#[tauri::command]
pub async fn legacy_inspect(st: State<'_, AppState>, dir: String) -> R<LegacyCandidate> {
    let root = root(&st);
    blocking(move || legacy::inspect_picked(Path::new(&dir), &root).map_err(pick_error("legacy_inspect"))).await
}

#[tauri::command]
pub fn legacy_dismiss(st: State<AppState>) -> R<()> {
    legacy::write_marker(&root(&st), "dismissed", None).map_err(crate::diagnostics::ipc_err("legacy_dismiss"))
}

/// 1.x still starts with Windows. Never in a sandbox.
#[tauri::command]
pub async fn legacy_autostart() -> R<bool> {
    blocking(|| Ok(!is_sandbox() && legacy::autostart_on())).await
}

/// Turn off the 1.x autostart task; Windows may ask the user for administrator rights. A sandbox leaves it alone.
#[tauri::command]
pub async fn legacy_disable_autostart(app: AppHandle) -> R<TaskOff> {
    if is_sandbox() {
        log::info!("sandbox: skip disabling the 1.x autostart task");
        return Ok(TaskOff::Failed);
    }
    #[cfg(windows)]
    let owner = app.get_webview_window("main").and_then(|w| w.hwnd().ok()).map_or(0, |h| h.0 as isize);
    #[cfg(not(windows))]
    let owner = app.webview_windows().len() as isize;
    blocking(move || {
        let r = legacy::disable_autostart(owner);
        log::info!("disable 1.x autostart task: {r:?}");
        Ok(r)
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportSummary {
    #[serde(flatten)]
    report: legacy::ImportReport,
    /// The 1.x autostart task still starts the imported folder.
    autostart: bool,
    config_imported: bool,
    /// Reminders removed because their app, website or category is not in the new content.
    reminders_lost: usize,
}

/// Import `dir`, off the main thread. A 1.x folder: database content, missing icons, settings (a merge takes them only
/// for a fresh 2.0). A database file: the content only.
#[tauri::command]
pub async fn legacy_import(app: AppHandle, dir: String, mode: ImportMode) -> R<ImportSummary> {
    let Some(_one) = Importing::begin() else { return Err(coded(CMD, "busy", json!({}))) };
    let h = app.clone();
    let r = tauri::async_runtime::spawn_blocking(move || import(&h, Path::new(&dir), mode)).await.map_err(crate::diagnostics::ipc_err("legacy_import (task)"))?;
    if r.is_ok() {
        let _ = app.emit(crate::CHANGED_EVENT, ());
        let _ = app.emit("tai://updated", ());
    }
    r
}

fn restore_failed(backup: Option<&str>) -> String {
    match backup {
        Some(b) => coded(CMD, "importRestoreFailed", json!({ "backup": b })),
        None => coded(CMD, "importRestoreFailedNoBackup", json!({})),
    }
}

fn import(app: &AppHandle, dir: &Path, mode: ImportMode) -> R<ImportSummary> {
    let st = app.state::<AppState>();
    let shared = st.shared.clone();
    let root = shared.data_dir.clone();
    let source = legacy::resolve_source(dir, &root).map_err(pick_error(CMD))?;
    // The 1.x folder; None = a file.
    let folder = match &source {
        Source::Folder(d) => Some(d.as_path()),
        Source::File(_) => None,
    };
    if folder.is_some_and(|d| Env::current().running_in(d)) {
        return Err(coded(CMD, "legacyRunning", json!({})));
    }
    let merge = mode == ImportMode::Merge;
    log::info!("import started ({}), from a {}", if merge { "merge" } else { "replace" }, if folder.is_some() { "folder" } else { "file" });
    // Until the end: a backup in between would keep half of it.
    let _no_backup = st.backup.hold();

    // Stop writers: the web server first, then the tracker (flushes the open session).
    let web = st.web.lock().take();
    if web.is_some_and(|mut w| !w.stop_and_wait(Duration::from_secs(3))) {
        log::warn!("legacy import: a browser extension is still connected");
    }
    if let Some(mut t) = st.tracker.lock().take() {
        t.stop();
    }
    let restart = |web: bool| {
        *st.tracker.lock() = Some(Tracker::start(shared.clone()));
        crate::apply_web_server(app, web && !is_sandbox());
    };

    let current = shared.config.read().clone();
    // Asked before there are more records.
    let with_settings = !merge || legacy::status(&shared.db, &root).is_ok_and(|s| s.fresh);
    // Reminders name their targets by id: remember what those are called.
    let targets = match reminders::target_keys(&shared.db, &current.reminders) {
        Ok(k) => k,
        Err(e) => {
            log::error!("legacy import: reminders: {e:#}");
            restart(current.general.is_web_enabled);
            return Err(coded(CMD, "importUnchanged", json!({})));
        }
    };

    let r = if merge { legacy::merge_data(&shared.db, &root, &source) } else { legacy::import_data(&shared.db, &root, &source) };
    let report = match r {
        Ok(r) => r,
        Err(e) => {
            log::error!("legacy import: {e}");
            restart(shared.config.read().general.is_web_enabled);
            return Err(match e {
                ImportError::NoSpace { need } => coded(CMD, "diskFull", json!({ "size": crate::backup::size_text(need) })),
                ImportError::Unchanged(_) => coded(CMD, "importUnchanged", json!({})),
                ImportError::Restored(_) => coded(CMD, "importRestored", json!({})),
                ImportError::RestoreFailed { backup, .. } => restore_failed(backup.as_deref()),
            });
        }
    };

    // Settings: what 1.x has comes from its file, everything else stays; the reminders follow their targets.
    let old_config = folder.filter(|_| with_settings).and_then(|d| legacy::merged_config(d, &current));
    let mut config_imported = old_config.is_some();
    let mut cfg = old_config.unwrap_or_else(|| current.clone());
    let mut reminders_lost = 0;
    // A merge keeps the ids, except of apps that turned out to be another one here.
    if report.merge.as_ref().is_none_or(|m| m.joined > 0) {
        (cfg.reminders, reminders_lost) = reminders::remap(&shared.db, current.reminders.clone(), &targets).unwrap_or_else(|e| {
            log::error!("legacy import: reminders: {e:#}");
            (vec![], current.reminders.len())
        });
    }
    if config_imported || cfg.reminders != current.reminders {
        let saved = {
            let _w = st.config_write.lock();
            // the tray and the question about updates can have switched them meanwhile
            cfg.keep_switches(&shared.config.read());
            cfg.save(&st.config_path).map(|()| shared.set_config(cfg.clone()))
        };
        match saved {
            Ok(()) => crate::diagnostics::apply_level(&cfg),
            // The merged records are right without the old settings.
            Err(e) if merge => {
                log::error!("legacy import: save config: {e:#}");
                config_imported = false;
                let mut kept = Config { reminders: cfg.reminders.clone(), ..current.clone() };
                kept.keep_switches(&shared.config.read());
                shared.set_config(kept);
            }
            Err(e) => {
                log::error!("legacy import: save config: {e:#}");
                let back = legacy::restore(&shared.db, report.backup.as_deref().map(Path::new));
                restart(current.general.is_web_enabled);
                return Err(match back {
                    Ok(()) => coded(CMD, "importRestored", json!({})),
                    Err(re) => {
                        log::error!("legacy import: restore failed: {re:#}");
                        restore_failed(report.backup.as_deref())
                    }
                });
            }
        }
    }

    if !merge {
        // They belong to the records that were replaced.
        shared.drop_waiting();
    }
    restart(shared.config.read().general.is_web_enabled);
    if let Some(d) = folder {
        if let Err(e) = legacy::write_marker(&root, "imported", Some(&legacy::display_path(d))) {
            log::error!("legacy import: marker: {e:#}");
        }
    }
    if let Some(m) = &report.merge {
        log::info!("merged: {m:?}");
    }
    log::info!(
        "legacy import done: {} days, {} apps, {} icons, {reminders_lost} reminder(s) without a target",
        report.days,
        report.apps,
        report.icons_copied
    );
    Ok(ImportSummary { autostart: folder.is_some_and(|d| Env::current().autostart_in(d)), config_imported, reminders_lost, report })
}
