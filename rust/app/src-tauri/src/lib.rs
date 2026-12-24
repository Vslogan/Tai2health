//! Tauri shell around `tai-core`: window, tray, single instance, autostart,
//! background tracker + browser websocket server, and IPC commands.

mod backup;
mod commands;
mod detail;
mod diagnostics;
mod err;
mod insight_app;
mod insight_web;
mod lang;
mod legacy;
#[cfg(windows)]
mod live;
#[cfg(not(windows))]
mod live {
    pub fn apply(_: &tauri::AppHandle) {}
    pub fn restyle() {}
    pub fn quit() {}
}
mod notify;
mod page;
mod tray;
mod update;
mod zoom;
// 我们自己的两个模块：摄像头在座检测 + 健康提醒的外壳层。
// 注意：健康提醒在 core 里叫 `health`（`tai_core::reminders` 是主仓库的使用时长提醒，别混）。
mod presence;
mod health;

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use parking_lot::Mutex;
use tai_core::i18n::tr;
use tai_core::session::State as TrackState;
use tai_core::health::Fired;
use tai_core::tracker::{Shared, Status, Tracker};
use tai_core::webserver::WebServer;
use tai_core::config::{Live, LivePatch};
use tai_core::{diag, Config, Db};
use tauri::http::{Request, Response, StatusCode};
use tauri::menu::{CheckMenuItem, Menu, MenuItem};
use tauri::Wry;
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, RunEvent, WindowEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};

pub const SELF_START_ARG: &str = "--selfStart";

pub struct AppState {
    pub shared: Arc<Shared>,
    pub config_path: PathBuf,
    /// Held from reading the settings to storing the changed ones: several threads change them. Never wait for the main
    /// thread (tray, window) with it.
    pub config_write: Mutex<()>,
    pub tracker: Mutex<Option<Tracker>>,
    pub web: Mutex<Option<WebServer>>,
    pub tray_items: Mutex<Option<TrayItems>>,
    /// Last known main-window geometry, kept up to date from resize events (#392), so it can still be saved at
    /// `RunEvent::Exit` / system shutdown when the window can no longer be asked.
    pub geometry: Mutex<WindowGeometry>,
    /// Why the extension server is not running: None = running / switched off. Shown in Settings › 网站统计.
    pub web_error: Mutex<Option<WebError>>,
    pub tray: Mutex<tray::TrayState>,
    /// Start time of the previous run when it did not exit cleanly (crash, killed, power loss).
    pub unclean_exit: OnceLock<String>,
    pub backup: backup::Job,
    /// 摄像头在座检测线程（`Presence.IsEnabled` 开着才有）。
    pub presence: Mutex<Option<tai_core::presence::Watcher>>,
    /// 健康提醒的显示线程（总开关关掉时窗口会收掉，但线程一直在，开销可忽略）。
    pub health: Mutex<Option<health::HealthHost>>,
    /// 低级键盘钩子（只有「连续打字」规则用；规则关了立刻摘掉）。
    pub keys: Mutex<health::KeyWatchGuard>,
    /// 闹钟状态机（外壳每秒推一次；设置页也要读写它，所以放在共享里）。
    pub alarms: Arc<Mutex<tai_core::alarms::Engine>>,
}

/// The entries of the tray menu, which change with the pause state and the language.
#[derive(Clone)]
pub struct TrayItems {
    open: MenuItem<Wry>,
    pause: MenuItem<Wry>,
    quiet: MenuItem<Wry>,
    strip: CheckMenuItem<Wry>,
    panel: CheckMenuItem<Wry>,
    quit: MenuItem<Wry>,
}

/// Why the extension server could not start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WebError {
    /// Port 8908 on 127.0.0.1 is taken by another program (WSAEADDRINUSE).
    PortInUse,
    /// The port is reserved by Windows (Hyper-V / WSL / WinNAT excluded port ranges) or access is denied
    /// (WSAEACCES).
    PortReserved,
    /// Any other start error (see the log).
    Other,
}

impl WebError {
    pub fn code(self) -> &'static str {
        match self {
            WebError::PortInUse => "inUse",
            WebError::PortReserved => "reserved",
            WebError::Other => "other",
        }
    }
}

/// `size` = logical size of the restored (not maximized / minimized) window; None until known.
#[derive(Clone, Copy, Default)]
pub struct WindowGeometry {
    pub size: Option<(f64, f64)>,
    pub maximized: bool,
}

pub const STATUS_EVENT: &str = "tai://status";
/// Apps were merged or records imported: past days, categories and settings are not what the page has read.
pub const CHANGED_EVENT: &str = "tai://changed";
/// Payload: whether the main window can be seen (false = in the tray or minimized). lib/store.ts stops refreshing
/// while it cannot (#335).
const VISIBLE_EVENT: &str = "tai://visible";

/// What the page was told last; a new one starts shown.
static PAGE_SHOWN: AtomicBool = AtomicBool::new(true);

/// Tell the page whether the window can be seen, and stop drawing it while it cannot: WebView2 does not notice that its
/// window was hidden or minimized and would keep rendering (#335).
fn set_page_shown(app: &AppHandle, shown: bool) {
    if PAGE_SHOWN.swap(shown, Ordering::Relaxed) == shown {
        return;
    }
    let Some(w) = app.get_webview_window("main") else { return };
    let page: &tauri::Webview = w.as_ref();
    if let Err(e) = if shown { page.show() } else { page.hide() } {
        log::warn!("page shown {shown}: {e}");
    }
    let _ = app.emit(VISIBLE_EVENT, shown);
    if !shown {
        // Off the main thread: it waits for a running query.
        let shared = app.state::<AppState>().shared.clone();
        std::thread::spawn(move || shared.db.release_memory());
    }
}

fn pause_label(paused: bool) -> &'static str {
    tr(if paused { "rs.tray.resume" } else { "rs.tray.pause" })
}

/// Give the tray menu and the tooltip the texts for the current pause state and language. Safe from any thread.
fn sync_tray(app: &AppHandle) {
    let st = app.state::<AppState>();
    // set_text waits for the main thread, which may want the lock: work on a copy.
    let items = st.tray_items.lock().clone();
    if let Some(i) = items {
        let _ = i.open.set_text(tr("rs.tray.open"));
        let _ = i.pause.set_text(pause_label(st.shared.is_paused()));
        let _ = i.strip.set_text(tr("rs.tray.strip"));
        let _ = i.panel.set_text(tr("rs.tray.panel"));
        let _ = i.quit.set_text(tr("rs.tray.quit"));
    }
    tray::refresh_tooltip(app);
}

/// Speak the language of the settings from now on. The page asks for it itself (lib/store.ts).
pub fn apply_language(app: &AppHandle, config: &Config) {
    if tai_core::i18n::set_lang(lang::pick(&config.general.language)) {
        live::restyle();
        // Off the main thread: the tooltip reads the database.
        let h = app.clone();
        std::thread::spawn(move || sync_tray(&h));
    }
}

/// Payload: [`Live`].
const LIVE_EVENT: &str = "tai://live";

/// Change the switches of the live displays, from the settings page, the tray or a display's own menu.
pub fn update_live(app: &AppHandle, patch: &LivePatch) -> anyhow::Result<Live> {
    let st = app.state::<AppState>();
    let (old, new) = {
        let _w = st.config_write.lock();
        let old = st.shared.config.read().clone();
        let new = Config { live: old.live.patched(patch), ..old.clone() };
        new.save(&st.config_path)?;
        st.shared.set_config(new.clone());
        (old, new)
    };
    let diff = new.switch_diff(&old);
    if !diff.is_empty() {
        log::info!("settings saved: {}", diff.join(", "));
    }
    let _ = app.emit(LIVE_EVENT, &new.live);
    live::apply(app);
    mark_tray(app);
    Ok(new.live)
}

/// Give the tray entries of the live displays the marks of the settings. Waits for the main thread.
fn mark_tray(app: &AppHandle) {
    let st = app.state::<AppState>();
    let items = st.tray_items.lock().clone();
    if let Some(i) = items {
        let now = st.shared.config.read().live.clone();
        let _ = i.strip.set_checked(now.strip);
        let _ = i.panel.set_checked(now.panel);
    }
}

/// Pause/resume recording (runtime only). Waits until the tracker thread has applied it,
/// so the returned [`Status`] already shows `paused` (or the resumed state).
pub fn apply_paused(app: &AppHandle, paused: bool) -> Status {
    let shared = app.state::<AppState>().shared.clone();
    if shared.set_paused(paused) {
        log::info!("recording {}", if paused { "paused" } else { "resumed" });
        sync_tray(app);
    }
    // The tracker wakes within ~100 ms of the toggle; allow up to 2 s.
    for _ in 0..40 {
        let st = shared.status();
        if (st.state == TrackState::Paused) == paused {
            return st;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let st = shared.status();
    if paused { Status { state: TrackState::Paused, process: None } } else { st }
}

/// `set_paused(paused)`: pause (true) or resume (false) recording; returns the new status.
/// The status is also broadcast as `tai://status`.
#[tauri::command]
async fn set_paused(app: AppHandle, paused: bool) -> Status {
    let h = app.clone();
    tauri::async_runtime::spawn_blocking(move || apply_paused(&h, paused))
        .await
        .unwrap_or_else(|_| app.state::<AppState>().shared.status())
}

/// Root folder holding `Data/`, `AppIcons/`, `WebFavicons/`, `Log/`.
///
/// Same layout as the C# version: everything lives next to the executable, so an
/// old install can be migrated by copying those folders. `TAI_ROOT` overrides it
/// (useful in development).
fn root_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("TAI_ROOT") {
        return PathBuf::from(p);
    }
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn show_main_window(app: &AppHandle) {
    let window = app.get_webview_window("main");
    if window.is_none() {
        page::open_again(app);
    }
    if let Some(w) = window {
        page::revive(&w);
        // Before the window, so it does not open empty; and again after it, in case a resize on the way hid the page.
        set_page_shown(app, true);
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        set_page_shown(app, true);
    }
}

/// `TAI_ROOT` marks a dev/test instance: it must never touch the OS autostart entry
/// (it would register the test exe at login) and never takes the extension port from a real install.
pub fn is_sandbox() -> bool {
    std::env::var_os("TAI_ROOT").is_some()
}

pub fn set_autostart(app: &AppHandle, on: bool) {
    if is_sandbox() {
        log::info!("sandbox: skip autostart {on}");
        return;
    }
    let al = app.autolaunch();
    let r = if on { al.enable() } else { al.disable() };
    match r {
        Ok(()) => log::info!("autostart {} in the system", if on { "enabled" } else { "disabled" }),
        Err(e) => log::error!("autostart {on}: {e}"),
    }
}

/// Start/stop the browser extension websocket server. A sandbox (`TAI_ROOT`) never starts it.
pub fn apply_web_server(app: &AppHandle, on: bool) {
    let on = on && !is_sandbox();
    let st = app.state::<AppState>();
    let mut web = st.web.lock();
    if on && web.is_none() {
        match WebServer::start(st.shared.clone()) {
            Ok(s) => {
                *web = Some(s);
                *st.web_error.lock() = None;
            }
            Err(e) => {
                // 1.x (websocket-sharp) listens on 0.0.0.0:8908 without exclusive use, so binding 127.0.0.1:8908
                // still succeeds while it runs: a failure here is another program on the loopback port (AddrInUse)
                // or a port Windows reserves (WSAEACCES: Hyper-V / WSL excluded port ranges).
                let port = tai_core::webserver::PORT;
                let why = match e.kind() {
                    std::io::ErrorKind::AddrInUse => WebError::PortInUse,
                    std::io::ErrorKind::PermissionDenied => WebError::PortReserved,
                    _ => WebError::Other,
                };
                match why {
                    WebError::PortInUse => log::error!("web server start failed: port {port} is in use by another program: {e}"),
                    WebError::PortReserved => log::error!(
                        "web server start failed: port {port} is reserved by Windows or access is denied \
                         (see `netsh int ipv4 show excludedportrange protocol=tcp`): {e}"
                    ),
                    WebError::Other => log::error!("web server start failed: {e}"),
                }
                *st.web_error.lock() = Some(why);
            }
        }
    } else if !on {
        *st.web_error.lock() = None;
        if let Some(mut s) = web.take() {
            s.stop();
        }
    } else {
        log::debug!("web server already running");
    }
}

/// `taiicon://localhost/<relative path>` serves icons from the data root only.
/// On Windows the webview URL form is `http://taiicon.localhost/<path>`.
fn icon_protocol(root: &Path, req: &Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    // CORS: lib/iconColor.ts draws icons on a canvas with crossOrigin="anonymous" to read their dominant colour.
    let not_found = || {
        Response::builder()
            .status(StatusCode::NOT_FOUND)
            .header("Access-Control-Allow-Origin", "*")
            .body(Cow::Borrowed(&[][..]))
            .unwrap()
    };
    let raw = req.uri().path().trim_start_matches('/');
    let rel = percent_decode(raw).replace('\\', "/");
    let ok_prefix = rel.starts_with("AppIcons/") || rel.starts_with("WebFavicons/") || rel.starts_with("Presence/");
    if !ok_prefix || rel.split('/').any(|c| c == ".." || c.contains(':')) {
        return not_found();
    }
    let mut path = root.join(&rel);
    let mut bytes = std::fs::read(&path).unwrap_or_default();
    if bytes.is_empty() {
        // a 0-byte or missing `NameYYYYMM.ext` favicon: serve the newest non-empty `NameYYYYMM.ext` beside it
        match newest_sibling(&path) {
            Some((p, b)) => (path, bytes) = (p, b),
            None => return not_found(),
        }
    }
    let mime = match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("png") => "image/png",
        Some("ico") => "image/x-icon",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("svg") => "image/svg+xml",
        Some("gif") => "image/gif",
        _ => "application/octet-stream",
    };
    // 标定快照会被同名覆盖，必须每次回源（其余图标可以放心缓存）。
    let cache = if rel.starts_with("Presence/") { "no-store" } else { "max-age=3600" };
    Response::builder()
        .header("Content-Type", mime)
        .header("Access-Control-Allow-Origin", "*")
        .header("Cache-Control", cache)
        .body(Cow::Owned(bytes))
        .unwrap()
}

/// `Dir/NameYYYYMM.ext` → the newest non-empty `Dir/NameYYYYMM.ext` (same name and extension, other month).
fn newest_sibling(path: &Path) -> Option<(std::path::PathBuf, Vec<u8>)> {
    let stem = path.file_stem()?.to_str()?;
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let base = stamp_base(stem)?;
    let mut cands: Vec<(String, std::path::PathBuf)> = std::fs::read_dir(path.parent()?)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let s = p.file_stem()?.to_str()?.to_string();
            let same_ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").eq_ignore_ascii_case(ext);
            (same_ext && stamp_base(&s) == Some(base) && p != path).then_some((s, p))
        })
        .collect();
    cands.sort_by(|a, b| b.0.cmp(&a.0));
    cands.into_iter().find_map(|(_, p)| {
        let b = std::fs::read(&p).ok()?;
        (!b.is_empty()).then_some((p, b))
    })
}

/// `Linux202609` → `Linux` (a name followed by a 6-digit YYYYMM stamp); None without the stamp.
fn stamp_base(stem: &str) -> Option<&str> {
    let n = stem.len();
    if n <= 6 || !stem.is_char_boundary(n - 6) {
        return None;
    }
    let (base, tail) = stem.split_at(n - 6);
    tail.bytes().all(|b| b.is_ascii_digit()).then_some(base)
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("");
            if let Ok(v) = u8::from_str_radix(hex, 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let root = root_dir();
    diagnostics::init_log(&root);
    log::info!("Tai {} starting, root {}", env!("CARGO_PKG_VERSION"), root.display());
    diagnostics::enable_crash_restart();
    notify::init();

    let config_path = root.join("Data").join("AppConfig.json");
    let loaded = Config::load(&config_path);
    let config_ok = loaded.is_ok();
    let config = loaded.unwrap_or_else(|e| {
        log::error!("config load: {e:#}");
        Config::default()
    });
    // Before the database: a failure to open it is shown to the user.
    tai_core::i18n::set_lang(lang::pick(&config.general.language));
    diagnostics::apply_level(&config);
    let self_start = std::env::args().any(|a| a == SELF_START_ARG);
    diagnostics::log_startup(&config, self_start);
    // Tauri would only panic: it makes the window when it is running already.
    if let Err(e) = tauri::webview_version() {
        let err = format!("{e}\n\nWebView2: https://go.microsoft.com/fwlink/p/?LinkId=2124703");
        diagnostics::fatal(&root, "no WebView2", "rs.fatal.window", &err);
    }
    let db_path = root.join("Data").join("data.db");
    let db = match Db::open(&db_path) {
        Ok(db) => Arc::new(db),
        // L10: a message box with the reason and the log folder instead of a silent exit.
        Err(e) => diagnostics::fatal(&root, "cannot open the database", "rs.fatal.db", &format!("{e:#}")),
    };
    let shared = Shared::new(db, root.clone(), config);
    let icon_root = root.clone();

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main_window(app)))
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec![SELF_START_ARG])))
        .plugin(tauri_plugin_dialog::init())
        .register_uri_scheme_protocol("taiicon", move |_ctx, req| icon_protocol(&icon_root, &req))
        .manage(AppState {
            shared: shared.clone(),
            config_path,
            config_write: Mutex::new(()),
            tracker: Mutex::new(None),
            web: Mutex::new(None),
            tray_items: Mutex::new(None),
            geometry: Mutex::new(WindowGeometry::default()),
            web_error: Mutex::new(None),
            tray: Mutex::default(),
            unclean_exit: OnceLock::new(),
            backup: backup::Job::new(&root),
            presence: Mutex::new(None),
            health: Mutex::new(None),
            keys: Mutex::new(health::KeyWatchGuard::default()),
            alarms: Arc::new(Mutex::new(tai_core::alarms::Engine::default())),
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            // Here and not earlier: a second instance has already exited, it must not touch the marker.
            diagnostics::mark_running(&handle);

            // Push "data changed" to the UI (throttled by the tracker's write cadence).
            let h2 = handle.clone();
            *shared.on_update.lock() = Some(Box::new(move || {
                let _ = h2.emit("tai://updated", ());
                tray::refresh_tooltip(&h2);
            }));
            // Push tracker status changes (state / foreground app / paused) to the UI.
            let h3 = handle.clone();
            *shared.on_status.lock() = Some(Box::new(move |st: &Status| {
                let _ = h3.emit(STATUS_EVENT, st);
            }));
            // Away / locked / paused / asleep -> "sleep", back -> "wake" to the browser extensions (#326), so they stop
            // counting the page in front while nobody is there. broadcast() only queues, it never blocks this thread.
            let h4 = handle.clone();
            *shared.on_web.lock() = Some(Box::new(move |msg: &'static str| {
                if let Some(w) = h4.state::<AppState>().web.lock().as_ref() {
                    w.broadcast(msg);
                }
            }));
            let h5 = handle.clone();
            *shared.on_reminder.lock() = Some(Box::new(move |n| notify::show(&h5, n)));

            let cfg = shared.config.read().clone();
            // Before anything is recorded.
            shared.db.set_host(&tai_core::ledger::host_id(&shared.data_dir));
            tai_core::legacy::clean_tmp(&shared.data_dir);
            if let Err(e) = shared.db.ensure_segment(chrono::Local::now().date_naive(), false) {
                log::error!("record sources: {e:#}");
            }
            *app.state::<AppState>().tracker.lock() = Some(Tracker::start(shared.clone()));
            apply_web_server(&handle, cfg.general.is_web_enabled && !is_sandbox());
            presence::apply(&handle, cfg.presence.is_enabled);

            // 健康提醒：core 觉得该说了，就交给这条线程去显示（只是塞队列，跟踪线程一秒都不卡）。
            let host = health::HealthHost::start(&handle);
            let h5 = host.clone();
            *shared.on_health.lock() = Some(Box::new(move |f: &Fired| h5.show(f.clone())));
            *app.state::<AppState>().health.lock() = Some(host);
            // 「连续打字」开着才装键盘钩子，关掉立刻摘。
            health::apply_keys(&handle, cfg.health.wants_keys());

            // Keep the OS autostart entry in sync with the setting (logged either way). Not with stand-in defaults: they
            // are not the user's choice, and following Task Manager would save them over the unread file.
            if config_ok {
                diagnostics::check_autostart(&handle, cfg.general.is_startatboot);
            } else {
                log::warn!("autostart: settings were not loaded; not checked");
            }
            diagnostics::start_tracker_watchdog(handle.clone());
            page::watch(&handle);

            // Tray.
            let paused = shared.is_paused();
            let open_i = MenuItem::with_id(app, "open", tr("rs.tray.open"), true, None::<&str>)?;
            let pause_i = MenuItem::with_id(app, "pause", pause_label(paused), true, None::<&str>)?;
            let quiet_i = MenuItem::with_id(app, "quiet", "安静 10 分钟", true, None::<&str>)?;
            let strip_i = CheckMenuItem::with_id(app, "strip", tr("rs.tray.strip"), true, cfg.live.strip, None::<&str>)?;
            let panel_i = CheckMenuItem::with_id(app, "panel", tr("rs.tray.panel"), true, cfg.live.panel, None::<&str>)?;
            let quit_i = MenuItem::with_id(app, "quit", tr("rs.tray.quit"), true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open_i, &pause_i, &quiet_i, &strip_i, &panel_i, &quit_i])?;
            *app.state::<AppState>().tray_items.lock() = Some(TrayItems { open: open_i, pause: pause_i, quiet: quiet_i, strip: strip_i, panel: panel_i, quit: quit_i });
            TrayIconBuilder::with_id(tray::TRAY_ID)
                .icon(tray::first_icon(&handle))
                .tooltip("Tai")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, ev| match ev.id().as_ref() {
                    "open" => show_main_window(app),
                    "pause" => {
                        // Off the main thread: apply_paused waits for the tracker to apply it.
                        let h = app.clone();
                        let paused = !app.state::<AppState>().shared.is_paused();
                        std::thread::spawn(move || {
                            apply_paused(&h, paused);
                        });
                    }
                    "quiet" => {
                        // 所有规则一起闭嘴十分钟：开会、赶 deadline 时用得上，不影响之后的计时。
                        let st = app.state::<AppState>();
                        let t = chrono::Local::now().naive_local();
                        let shared = st.shared.clone();
                        // 先把句柄取出来再放开 `st`：`if let` 的临时量会活到整个分支结束，
                        // 直接把 `st.health.lock().clone()` 写进 `if let` 会让借用的守卫活过 `st` 本身（E0597）。
                        let host = st.health.lock().clone();
                        drop(st);
                        shared.health.lock().hush_all(t, 10);
                        if let Some(h) = host {
                            h.hide();
                        }
                    }
                    id @ ("strip" | "panel") => {
                        // Off the main thread: it writes a file, and setting the mark waits for the main thread.
                        let (h, strip) = (app.clone(), id == "strip");
                        std::thread::spawn(move || {
                            let on = h.state::<AppState>().shared.config.read().live.clone();
                            let patch = if strip {
                                LivePatch { strip: Some(!on.strip), ..Default::default() }
                            } else {
                                LivePatch { panel: Some(!on.panel), ..Default::default() }
                            };
                            if let Err(e) = update_live(&h, &patch) {
                                log::error!("live display: {e:#}");
                                // the click has already changed the mark
                                mark_tray(&h);
                            }
                        });
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, ev| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                        show_main_window(tray.app_handle());
                    }
                })
                .build(app)?;
            tray::refresh_tooltip(&handle);
            if !cfg.general.show_tray_icon {
                tray::set_visible(&handle, false);
            }
            tray::start_watch(handle.clone());
            update::start(handle.clone());
            backup::start(handle.clone());
            live::apply(&handle);

            if let Some(w) = app.get_webview_window("main") {
                // Before the size is restored: the minimum applies to it.
                if cfg.general.zoom_percent() != 100 {
                    zoom::apply(&handle);
                }
                if let Some((size, maximized)) = cfg.general.window_to_restore() {
                    if let Some((width, height)) = size {
                        let _ = w.set_size(tauri::LogicalSize::new(width, height));
                        let _ = w.center();
                    }
                    // Last: a resize while hidden clears the maximized flag. The window is still hidden here, so it
                    // only marks it; it opens maximized on the first show.
                    if maximized {
                        let _ = w.maximize();
                    }
                    *app.state::<AppState>().geometry.lock() = WindowGeometry { size, maximized };
                }
                // Without a tray icon a start by hand has to show something.
                if !self_start && (cfg.general.is_startup_show_main_window || !cfg.general.show_tray_icon) {
                    show_main_window(&handle);
                } else {
                    set_page_shown(&handle, false);
                }
            }
            Ok(())
        })
        .on_window_event(|window, ev| {
            if window.label() != "main" {
                return;
            }
            match ev {
                WindowEvent::CloseRequested { api, .. } => {
                    // Closing the window keeps tracking in the tray.
                    api.prevent_close();
                    track_geometry(window);
                    let _ = window.hide();
                    set_page_shown(window.app_handle(), false);
                    save_geometry(window.app_handle());
                }
                WindowEvent::Resized(_) => {
                    track_geometry(window);
                    zoom::fit_min_size(window);
                    // Minimized or restored.
                    let shown = window.is_visible().unwrap_or(true) && !window.is_minimized().unwrap_or(false);
                    set_page_shown(window.app_handle(), shown);
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_status,
            set_paused,
            presence::presence_state,
            presence::presence_devices,
            presence::presence_snapshot,
            presence::presence_shot,
            presence::presence_check,
            health::health_status,
            health::health_current,
            health::health_log,
            health::health_snooze,
            health::health_ack,
            health::health_hide,
            health::health_preview,
            health::alarm_status,
            health::alarm_hint,
            health::alarm_close,
            health::alarm_preview,
            commands::get_config,
            commands::save_config,
            commands::set_live,
            commands::reminder_state,
            commands::app_info,
            commands::app_usage,
            commands::app_usage_in_hour,
            commands::app_summary,
            commands::app_series,
            commands::category_series,
            commands::category_totals,
            commands::all_apps,
            commands::get_app,
            commands::apps_by_category,
            commands::set_app_category,
            commands::site_app_categories,
            commands::set_app_category_members,
            commands::set_app_alias,
            commands::clear_app_preview,
            commands::clear_app,
            commands::app_merge_preview,
            commands::merge_app,
            commands::app_ignore_state,
            commands::apps_ignored,
            commands::set_list_entry,
            commands::add_to_link,
            commands::categories,
            commands::category_rules,
            commands::rule_preview,
            commands::save_category,
            commands::delete_category,
            commands::site_usage,
            commands::site_usage_in_hour,
            commands::web_summary,
            commands::web_series,
            commands::web_category_series,
            commands::web_category_totals,
            commands::get_site,
            commands::page_visits,
            commands::all_sites,
            commands::sites_by_category,
            commands::set_site_category,
            commands::set_site_alias,
            commands::clear_site_preview,
            commands::clear_site,
            commands::url_ignore_state,
            commands::web_categories,
            commands::save_web_category,
            commands::delete_web_category,
            commands::clear_range,
            commands::title_notice_shown,
            commands::app_windows,
            commands::delete_window,
            commands::window_rules,
            commands::window_rule_preview,
            commands::set_window_category,
            commands::save_window_rule,
            commands::delete_window_rule,
            commands::window_usage,
            commands::title_count,
            commands::clear_titles,
            commands::ignored_data,
            commands::clear_ignored,
            commands::export_data,
            commands::usage_table,
            commands::export_categories,
            commands::import_categories,
            commands::read_text_file,
            commands::write_text_file,
            commands::open_path,
            commands::reveal_in_folder,
            commands::open_url,
            commands::show_main,
            commands::quit,
            update::check_update,
            update::known_update,
            update::update_told,
            update::skip_update,
            update::ask_update_check,
            update::set_update_check,
            lang::ui_language,
            diagnostics::log_frontend,
            diagnostics::diagnostics_text,
            backup::backup_status,
            backup::backup_now,
            legacy::legacy_status,
            legacy::legacy_scan,
            legacy::legacy_inspect,
            legacy::legacy_import,
            legacy::legacy_dismiss,
            legacy::legacy_autostart,
            legacy::legacy_disable_autostart,
            // @insight-app commands (backend-app agent adds entries below this line)
            insight_app::insight_punchcard,
            insight_app::insight_daily_rhythm,
            insight_app::insight_app_trends,
            insight_app::insight_period_compare,
            insight_app::insight_app_streak,
            insight_app::insight_top_streaks,
            insight_app::insight_new_apps,
            insight_app::insight_year_calendar,
            insight_app::insight_hour_profile,
            insight_app::insight_focus_blocks,
            insight_app::insight_category_apps,
            insight_app::insight_hour_tops,
            insight_app::app_catalog,
            insight_app::app_catalog_shared,
            insight_app::site_app_usage,
            insight_app::site_catalog,
            insight_app::catalog_sparks,
            insight_app::insight_hour_profiles,
            insight_app::insight_co_use,
            insight_app::insight_lifelines,
            insight_app::insight_stopped,
            detail::app_detail,
            detail::site_detail,
            insight_app::app_hour_cells,
            insight_app::category_timeline,
            insight_app::category_year,
            insight_app::uncategorized_hints,
            insight_app::category_hours,
            insight_app::category_near,
            insight_app::category_changes,
            // @insight-web commands (backend-web agent adds entries below this line)
            insight_web::insight_web_hours,
            insight_web::insight_web_duration_hist,
            insight_web::insight_top_pages,
            insight_web::insight_web_coverage,
            insight_web::insight_site_trends,
            insight_web::insight_web_punchcard,
            insight_web::insight_web_history,
            insight_web::insight_site_hour_matrix,
            insight_web::insight_web_daily_by_site,
        ])
        .build(tauri::generate_context!())
        .unwrap_or_else(|e| diagnostics::fatal(&root, "cannot create the window", "rs.fatal.window", &e));

    app.run(|handle, ev| match ev {
        // The last window is gone (`page.rs`): Tai lives in the tray and goes on.
        RunEvent::ExitRequested { code: None, api, .. } => api.prevent_exit(),
        // Tray 退出 / Settings 退出 (app.exit): the window still exists, read it once more (#392).
        RunEvent::ExitRequested { .. } => {
            diagnostics::disable_crash_restart();
            if let Some(w) = handle.get_webview_window("main") {
                track_geometry(&w.as_ref().window());
            }
            save_geometry(handle);
        }
        RunEvent::Exit => {
            diagnostics::disable_crash_restart();
            // Also reached on system shutdown / restart (WM_ENDSESSION), which skips ExitRequested: save the geometry
            // last seen by the resize events.
            save_geometry(handle);
            live::quit();
            let st = handle.state::<AppState>();
            st.backup.close();
            presence::shutdown(handle);
            if let Some(h) = st.health.lock().take() {
                h.shutdown();
            }
            st.keys.lock().set(false);
            if let Some(mut w) = st.web.lock().take() {
                w.stop();
            }
            // Flushes the open session to the database.
            if let Some(mut t) = st.tracker.lock().take() {
                t.stop();
            }
            st.shared.drop_waiting();
            diag::mark_stopped(&st.shared.data_dir);
            log::info!("Tai exited");
        }
        _ => {}
    });
}

/// Record the main window's geometry: maximized or not, and the size when it is a normal window. Minimized and hidden
/// windows are skipped: a minimized one reports 0x0 and not maximized, a hidden one (in the tray, or not shown yet
/// after an autostart) keeps what was recorded while it was visible.
pub fn track_geometry(window: &tauri::Window) {
    if window.is_minimized().unwrap_or(false) || !window.is_visible().unwrap_or(false) {
        return;
    }
    let maximized = window.is_maximized().unwrap_or(false);
    let size = if maximized {
        None
    } else {
        match (window.inner_size(), window.scale_factor()) {
            (Ok(s), Ok(scale)) => {
                let l = s.to_logical::<f64>(scale);
                Some((l.width, l.height))
            }
            _ => None,
        }
    };
    let st = window.state::<AppState>();
    let mut g = st.geometry.lock();
    g.maximized = maximized;
    if size.is_some() {
        g.size = size;
    }
}

/// Write the tracked geometry to `AppConfig.json` when `IsSaveWindowSize` is on and it changed (#392).
fn save_geometry(app: &AppHandle) {
    let st = app.state::<AppState>();
    let g = *st.geometry.lock();
    let _w = st.config_write.lock();
    let mut cfg = st.shared.config.read().clone();
    if !cfg.general.is_save_window_size || !cfg.general.set_window(g.size, g.maximized) {
        return;
    }
    match cfg.save(&st.config_path) {
        Ok(()) => {
            log::debug!("window geometry saved: {:?}, maximized {}", g.size, g.maximized);
            st.shared.set_config(cfg);
        }
        Err(e) => log::warn!("window geometry save failed: {e:#}"),
    }
}
