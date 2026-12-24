//! 检查更新 (#294): the button in 设置 › 关于 and the optional check after starting. The request itself is in
//! `tai_core::update`, the dialog with the release notes in `lib/update.ts`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use chrono::Local;
use parking_lot::Mutex;
use tai_core::diag::scrub_urls;
use tai_core::update::{fetch_latest, State, Update, STATE_FILE};
use tauri::{AppHandle, Emitter, Manager};

use crate::diagnostics::{ipc_err, ipc_fail};
use crate::AppState;

/// Payload: the [`Update`] found by the check after starting.
const UPDATE_EVENT: &str = "tai://update";
/// Leaves the login rush and a slow network time to settle.
const START_DELAY: Duration = Duration::from_secs(30);

fn state_path(app: &AppHandle) -> PathBuf {
    app.state::<AppState>().shared.data_dir.join("Data").join(STATE_FILE)
}

fn check_on_start(app: &AppHandle) -> bool {
    app.state::<AppState>().shared.config.read().general.check_update_on_start
}

fn current(app: &AppHandle) -> String {
    app.package_info().version.to_string()
}

/// Change what is remembered. When it cannot be written, it is forgotten at the next start.
fn change(app: &AppHandle, f: impl FnOnce(&mut State)) -> State {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock();
    let path = state_path(app);
    let mut state = State::load(&path);
    f(&mut state);
    if let Err(e) = state.save(&path) {
        log::warn!("update check: {STATE_FILE} not written: {e:#}");
    }
    state
}

/// Ask GitHub and remember the answer. A failed check does not count as today's.
fn check(app: &AppHandle) -> anyhow::Result<State> {
    let latest = fetch_latest()?;
    log::info!("update check: latest release {}, running {}", latest.version, current(app));
    Ok(change(app, |s| {
        s.checked = Some(Local::now().date_naive());
        s.latest = Some(latest);
    }))
}

/// The newer release, also one that was skipped; None = up to date. Why a check failed goes to the log only.
#[tauri::command]
pub async fn check_update(app: AppHandle) -> Result<Option<Update>, String> {
    let checked = tauri::async_runtime::spawn_blocking(move || check(&app).map(|s| s.newer_than(&current(&app))))
        .await
        .map_err(ipc_err("check_update (task)"))?;
    checked.map_err(|e| {
        ipc_fail("check_update", format!("{e:#}"));
        crate::err::coded("check_update", "updateFailed", serde_json::json!({}))
    })
}

/// The newer release found by the last check, without asking again; None while 启动时检查更新 is off.
#[tauri::command]
pub fn known_update(app: AppHandle) -> Option<Update> {
    if !check_on_start(&app) {
        return None;
    }
    State::load(&state_path(&app)).to_tell(&current(&app))
}

/// The dialog about this version is open.
#[tauri::command]
pub fn update_told(app: AppHandle, version: String) {
    change(&app, |s| s.told = Some(version));
}

/// 跳过这个版本.
#[tauri::command]
pub fn skip_update(app: AppHandle, version: String) {
    log::info!("update {version} skipped");
    change(&app, |s| s.skipped = Some(version));
}

/// 启动时检查更新. `save_config` leaves it alone: the page may still be saving an older copy of the settings.
#[tauri::command]
pub fn set_update_check(app: AppHandle, on: bool) -> Result<(), String> {
    let st = app.state::<AppState>();
    {
        let _w = st.config_write.lock();
        let old = st.shared.config.read().clone();
        if old.general.check_update_on_start != on {
            let mut config = old.clone();
            config.general.check_update_on_start = on;
            config.save(&st.config_path).map_err(ipc_err("set_update_check"))?;
            log::info!("settings saved: {}", config.switch_diff(&old).join(", "));
            st.shared.set_config(config);
        }
    }
    // Whoever has used the switch is not asked about it.
    change(&app, |s| s.asked = true);
    Ok(())
}

/// The notice about window titles came at this start. One is enough, also when the page is loaded again.
static NOTICED: AtomicBool = AtomicBool::new(false);

pub fn ask_next_time() {
    NOTICED.store(true, Ordering::Relaxed);
}

/// Whether to ask now about 启动时检查更新, which is off by default. True only once.
#[tauri::command]
pub fn ask_update_check(app: AppHandle) -> bool {
    let mut ask = false;
    if !check_on_start(&app) && !NOTICED.load(Ordering::Relaxed) {
        change(&app, |s| ask = s.ask());
    }
    ask
}

/// Check once after starting when 启动时检查更新 is on, at most once a day.
pub fn start(app: AppHandle) {
    let _ = std::thread::Builder::new().name("tai-update".into()).spawn(move || {
        std::thread::sleep(START_DELAY);
        if !check_on_start(&app) || State::load(&state_path(&app)).checked == Some(Local::now().date_naive()) {
            return;
        }
        match check(&app) {
            Ok(state) => {
                if let Some(update) = state.to_tell(&current(&app)) {
                    let _ = app.emit(UPDATE_EVENT, update);
                }
            }
            Err(e) => log::warn!("update check failed: {}", scrub_urls(&format!("{e:#}"))),
        }
    });
}
