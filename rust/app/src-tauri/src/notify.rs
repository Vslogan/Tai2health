//! Windows notifications for the usage reminders (#416). They are sent under an AppUserModelID of our own, registered
//! in the registry, so the portable and Scoop builds can show them too (no start menu shortcut needed).

use tai_core::reminders::Notice;
use tauri::AppHandle;

/// The bundle identifier: the installer puts it on the start menu shortcut, so both belong together.
const APP_ID: &str = "io.github.woijfwefw.tai";
/// A test instance keeps off the entry of a real install.
const SANDBOX_ID: &str = "io.github.woijfwefw.tai.sandbox";
/// `IconUri` takes an image file, not an exe.
#[cfg(windows)]
const ICON: &[u8] = include_bytes!("../icons/128x128.png");

fn app_id() -> &'static str {
    if crate::is_sandbox() {
        SANDBOX_ID
    } else {
        APP_ID
    }
}

/// Before any window exists.
pub fn init() {
    #[cfg(windows)]
    if let Err(e) = tai_core::win::set_app_id(app_id()) {
        log::warn!("app id: {e}");
    }
}

/// Register the id with the name and icon Windows shows. Once per run, and only when reminders are used.
#[cfg(windows)]
fn register(app: &AppHandle) {
    use tauri::Manager;
    static DONE: std::sync::Once = std::sync::Once::new();
    DONE.call_once(|| {
        let icon = app.state::<crate::AppState>().shared.data_dir.join("Data").join("notify-icon.png");
        if std::fs::read(&icon).ok().as_deref() != Some(ICON) {
            if let Err(e) = std::fs::write(&icon, ICON) {
                log::warn!("notification icon: {e}");
            }
        }
        if let Err(e) = tai_core::win::register_app_id(app_id(), "Tai", &icon) {
            log::warn!("notification id not registered: {e}");
        }
    });
}

/// Show a reminder on a thread of its own: the caller is the tracker or an extension connection.
pub fn show(app: &AppHandle, n: Notice) {
    #[cfg(windows)]
    {
        let app = app.clone();
        std::thread::spawn(move || {
            register(&app);
            if let Err(e) = tai_core::win::show_toast(app_id(), &n.title, &n.body) {
                log::warn!("reminder notification failed: {e}");
            } else if tai_core::win::toasts_blocked(app_id()) {
                log::warn!("reminder notification not shown: switched off in the Windows settings");
            }
        });
    }
    #[cfg(not(windows))]
    let _ = (app, n);
}

/// Windows would not show our notifications (switched off for Tai or for everything).
pub fn blocked(app: &AppHandle) -> bool {
    #[cfg(windows)]
    {
        register(app);
        tai_core::win::toasts_blocked(app_id())
    }
    #[cfg(not(windows))]
    {
        let _ = app;
        false
    }
}
