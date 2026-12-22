//! Logging setup and diagnostics for the shell: log file + level, panic hook, startup info, the IPC error mapper used
//! by every command module, the `log_frontend` command (frontend errors into the log) and `diagnostics_text`
//! (设置 › 关于 › 复制诊断信息).
//!
//! Privacy: never log full URLs, page titles or list contents; process names are fine (see `tai_core::diag`).

use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use log::LevelFilter;
use parking_lot::Mutex;
use tai_core::diag::{self, Throttle};
use tai_core::Config;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_autostart::ManagerExt;

use crate::AppState;

/// Level when neither `TAI_LOG` nor `General.LogLevel` says otherwise.
const DEFAULT_LEVEL: LevelFilter = LevelFilter::Info;
/// Longest frontend message kept (characters).
const FRONTEND_MAX: usize = 2000;
/// Log lines in the diagnostics text.
const DIAG_LINES: usize = 200;

/// Log to `<root>/Log/yyyy-MM-dd.log` (new file each day, files older than 30 days deleted) at the `TAI_LOG` level
/// (Info until the config is read, see [`apply_level`]); dev builds also echo to stderr. Installs the panic hook.
pub fn init_log(root: &Path) {
    let dir = diag::log_dir(root);
    let _ = std::fs::create_dir_all(&dir);
    let pruned = diag::prune_logs(&dir, chrono::Local::now().date_naive(), diag::KEEP_DAYS);
    let level = diag::resolve_level(env_level().as_deref(), "", DEFAULT_LEVEL);
    diag::DiagLogger::new(dir, cfg!(debug_assertions)).install(level);
    diag::install_panic_hook();
    if pruned > 0 {
        log::info!("deleted {pruned} log file(s) older than {} days", diag::KEEP_DAYS);
    }
}

fn env_level() -> Option<String> {
    std::env::var(diag::LEVEL_ENV).ok()
}

/// Apply the level from `TAI_LOG` / `General.LogLevel` (startup and every config save).
pub fn apply_level(cfg: &Config) {
    let level = diag::resolve_level(env_level().as_deref(), &cfg.general.log_level, DEFAULT_LEVEL);
    if log::max_level() != level {
        log::set_max_level(level);
        log::info!("log level {level}");
    }
}

/// WebView2 runtime version, or why it is unknown.
pub fn webview_version() -> String {
    tauri::webview_version().unwrap_or_else(|e| format!("unknown ({e})"))
}

pub fn os_version() -> String {
    #[cfg(windows)]
    return tai_core::win::os_version();
    #[cfg(not(windows))]
    return std::env::consts::OS.to_string();
}

/// The startup info line (L11).
pub fn log_startup(cfg: &Config, self_start: bool) {
    log::info!(
        "system: {}; WebView2 {}; self-start {}; sandbox {}; {}",
        os_version(),
        webview_version(),
        self_start,
        crate::is_sandbox(),
        cfg.summary()
    );
}

/// The database could not be opened (L10): log, show a message box with the reason and the log folder, exit.
pub fn fatal(root: &Path, what: &str, err: &dyn std::fmt::Display) -> ! {
    log::error!("{what}: {err:#}");
    log::logger().flush();
    let text = format!(
        "{what}：\n{err:#}\n\n日志在：{}\n\n可以把日志贴到 github.com/woijfwefw/Tai/issues 反馈。",
        diag::log_dir(root).display()
    );
    #[cfg(windows)]
    tai_core::win::error_box("Tai 无法启动", &text);
    #[cfg(not(windows))]
    eprintln!("{text}");
    std::process::exit(1);
}

// ------------------------------------------------------------------ IPC errors (L7)

fn throttle() -> &'static Mutex<Throttle> {
    static T: OnceLock<Mutex<Throttle>> = OnceLock::new();
    T.get_or_init(|| Mutex::new(Throttle::new(Duration::from_secs(60), 30)))
}

/// Log a failed IPC command at warn (throttled: the UI polls) and return the message for the frontend.
pub fn ipc_fail(cmd: &str, msg: String) -> String {
    let key = format!("{cmd}\u{1}{msg}");
    if let Some(n) = throttle().lock().check(&key, Instant::now()) {
        let more = if n > 0 { format!(" ({n} more error log(s) suppressed)") } else { String::new() };
        log::warn!("command {cmd} failed: {}{more}", diag::clip(&diag::scrub_urls(&msg), 600));
    }
    msg
}

/// Error mapper for `map_err`: `.map_err(ipc_err("app_usage"))` turns any error into the frontend string and logs it.
pub fn ipc_err<E: std::fmt::Display>(cmd: &'static str) -> impl FnOnce(E) -> String {
    move |err| ipc_fail(cmd, format!("{err:#}"))
}

// ------------------------------------------------------------------ frontend errors (L8)

fn frontend_throttle() -> &'static Mutex<Throttle> {
    static T: OnceLock<Mutex<Throttle>> = OnceLock::new();
    T.get_or_init(|| Mutex::new(Throttle::new(Duration::from_secs(60), 20)))
}

/// `log_frontend(level, message)`: an error or warning from the UI (uncaught errors, rejected promises, boot
/// failure). Clipped, URLs cut to the host (Tai's own pages kept), the same message at most once a minute and at
/// most 20 a minute.
#[tauri::command]
pub fn log_frontend(level: String, message: String) {
    let msg = diag::clip(&diag::scrub_urls(&message), FRONTEND_MAX);
    let Some(n) = frontend_throttle().lock().check(&msg, Instant::now()) else { return };
    let more = if n > 0 { format!(" ({n} more suppressed)") } else { String::new() };
    match level.as_str() {
        "error" => log::error!("frontend: {msg}{more}"),
        "warn" => log::warn!("frontend: {msg}{more}"),
        "debug" => log::debug!("frontend: {msg}{more}"),
        _ => log::info!("frontend: {msg}{more}"),
    }
}

// ------------------------------------------------------------------ diagnostics text (L9)

/// `diagnostics_text()`: version, system, WebView2, data folder, key switches (counts only, never names), tracker
/// and extension state, then the last 200 log lines. For 复制诊断信息; may contain process names, site domains and file
/// paths (the user-profile folder is replaced with `%USERPROFILE%`).
#[tauri::command]
pub fn diagnostics_text(app: AppHandle, st: State<AppState>) -> String {
    let cfg = st.shared.config.read().clone();
    let status = st.shared.status();
    let (web_running, clients) = st.web.lock().as_ref().map(|w| (true, w.client_count())).unwrap_or((false, 0));
    let autostart_os = if crate::is_sandbox() {
        "sandbox (not checked)".to_string()
    } else {
        match app.autolaunch().is_enabled() {
            Ok(v) => v.to_string(),
            Err(e) => format!("unknown ({e})"),
        }
    };
    let tracker_alive = st.tracker.lock().as_ref().map(|t| t.is_alive());
    let root = &st.shared.data_dir;
    let mut out = String::new();
    let mut line = |k: &str, v: String| out.push_str(&format!("{k}: {v}\n"));
    line("Tai", format!("{} (Rust + Tauri)", app.package_info().version));
    line("System", os_version());
    line("WebView2", webview_version());
    line("Data folder", root.display().to_string());
    line("Sandbox", crate::is_sandbox().to_string());
    line("Tracker", format!("{:?}{}", status.state, match tracker_alive {
        Some(true) => "",
        Some(false) => " (thread ended)",
        None => " (stopped)",
    }));
    line("Recording paused", st.shared.is_paused().to_string());
    line("Web server", if web_running { format!("running, {clients} extension(s) connected") } else { "not running".into() });
    line("Presence", tai_core::presence::summary(&st.shared.presence.snap(&cfg.presence)));
    line("Autostart (system)", autostart_os);
    line("Log level", log::max_level().to_string());
    line("Settings", cfg.summary());
    out.push_str(&format!("\n--- last {DIAG_LINES} log lines ---\n"));
    for l in diag::tail_lines(&diag::log_dir(root), DIAG_LINES) {
        out.push_str(&l);
        out.push('\n');
    }
    // exe paths and the data folder often sit under C:\Users\<name>: keep the account name out of a public issue
    match std::env::var("USERPROFILE") {
        Ok(home) => diag::mask_user_profile(&out, &home),
        Err(_) => out,
    }
}

/// Startup check that the OS autostart entry matches the setting (fixes it when not). Logged either way.
pub fn check_autostart(app: &AppHandle, want: bool) {
    if crate::is_sandbox() {
        log::info!("autostart: setting {want}; sandbox, system entry not checked");
        return;
    }
    match app.autolaunch().is_enabled() {
        Ok(have) if have == want => log::info!("autostart: setting {want}, system entry {have} (consistent)"),
        Ok(have) => {
            log::info!("autostart: setting {want}, system entry {have}; fixing");
            crate::set_autostart(app, want);
        }
        Err(e) => {
            log::warn!("autostart: cannot read the system entry ({e}); applying setting {want}");
            crate::set_autostart(app, want);
        }
    }
}

/// Restart the tracker if its thread ended on its own (a panic outside a tick). Checked every 10 s; a tracker taken
/// out on purpose (legacy import, exit) is `None` and left alone. While it is dead the status is Error (the top bar
/// says 出错了, not 记录中); restarts back off (`RestartBackoff`: at once, 1 min, then every 5 min) and are logged
/// with a count.
pub fn start_tracker_watchdog(app: AppHandle) {
    let _ = std::thread::Builder::new().name("tai-watchdog".into()).spawn(move || {
        let mut backoff = tai_core::tracker::RestartBackoff::default();
        let mut dead_logged = false;
        loop {
            std::thread::sleep(Duration::from_secs(10));
            let st = app.state::<AppState>();
            let mut slot = st.tracker.lock();
            let now = Instant::now();
            match slot.as_ref().map(|t| t.is_alive()) {
                Some(false) => {
                    st.shared.mark_tracker_dead();
                    if backoff.should_restart(now) {
                        log::error!("tracker thread ended unexpectedly; restarting it (restart {} in a row)", backoff.restarts);
                        dead_logged = false;
                        if let Some(mut dead) = slot.take() {
                            dead.stop();
                        }
                        *slot = Some(tai_core::tracker::Tracker::start(st.shared.clone()));
                    } else if !dead_logged {
                        log::error!("tracker thread ended again; next restart later (backing off)");
                        dead_logged = true;
                    }
                }
                Some(true) => backoff.alive(now),
                None => {}
            }
        }
    });
}
