//! The page of the main window lives in processes of WebView2. When one of them ends on its own, the window stays white
//! and nothing says why: it is logged here, and the page is loaded again. Without the browser process the window needs a
//! new webview, so it is made again. Recording does not depend on any of this and goes on.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use tai_core::diag::{self, Throttle};
use tai_core::i18n::{tr, trf};
use tauri::{AppHandle, LogicalSize, Manager, PhysicalPosition, WebviewWindow, WebviewWindowBuilder};

use crate::AppState;

/// The page ended too often to be loaded again at once: it waits until the window is opened.
static GIVEN_UP: AtomicBool = AtomicBool::new(false);
/// The window is being made again.
static BUILDING: AtomicBool = AtomicBool::new(false);

/// The window is about to be shown: load the page again if it was given up.
pub fn revive(w: &WebviewWindow) {
    if GIVEN_UP.swap(false, Ordering::Relaxed) {
        log::info!("loading the page again for the window");
        if let Err(e) = w.reload() {
            log::warn!("page not loaded: {e}");
        }
    }
}

/// Look after the processes behind the page of the main window. Once for every window that is made.
#[cfg(windows)]
pub fn watch(app: &AppHandle) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_PROCESS_FAILED_KIND, COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED, COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE,
    };
    let Some(w) = app.get_webview_window("main") else { return };
    let h = app.clone();
    // A page that dies again and again is left alone after a few times.
    let reloads = Mutex::new(Throttle::new(Duration::from_secs(600), 3));
    let slow = Mutex::new(Throttle::new(Duration::from_secs(600), 1));
    let r = w.with_webview(move |page| {
        let mut count = 0;
        let failed = webview2_com::ProcessFailedEventHandler::create(Box::new(move |core, args| {
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            if let Some(a) = &args {
                unsafe { a.ProcessFailedKind(&mut kind)? };
            }
            match kind {
                COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED => {
                    count += 1;
                    if reloads.lock().check(&count.to_string(), Instant::now()).is_none() {
                        log::error!("the page process ended again; not loading it before the window is opened");
                        GIVEN_UP.store(true, Ordering::Relaxed);
                        return Ok(());
                    }
                    log::error!("the page process ended on its own; loading the page again");
                    match core {
                        Some(c) => unsafe { c.Reload() },
                        None => Ok(()),
                    }
                }
                // the end of the session, not a crash
                COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED if tai_core::win::shutting_down() => Ok(()),
                COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED => {
                    let h = h.clone();
                    std::thread::spawn(move || lost(&h));
                    Ok(())
                }
                COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE => {
                    if slow.lock().check("", Instant::now()).is_some() {
                        log::warn!("the page does not respond");
                    }
                    Ok(())
                }
                // the GPU process and helpers: WebView2 starts them again itself
                k => {
                    log::warn!("a WebView2 process ended (kind {})", k.0);
                    Ok(())
                }
            }
        }));
        let mut token = 0;
        let added = unsafe { page.controller().CoreWebView2().and_then(|c| c.add_ProcessFailed(&failed, &mut token)) };
        if let Err(e) = added {
            log::warn!("page process not watched: {e}");
        }
    });
    if let Err(e) = r {
        log::warn!("page process not watched: {e}");
    }
}

#[cfg(not(windows))]
pub fn watch(_: &AppHandle) {}

/// WebView2 is gone, and with it the page. The window goes too: it could only stay white, and every message to its page
/// would fail. An open one comes back at once, a hidden one when it is opened. Not on the main thread.
fn lost(app: &AppHandle) {
    static TIMES: Mutex<Vec<Instant>> = Mutex::new(Vec::new());
    let Some(w) = app.get_webview_window("main") else { return };
    let open = w.is_visible().unwrap_or(false);
    // `is_focused` can say no while the page has the focus.
    #[cfg(windows)]
    let front = w.hwnd().is_ok_and(|h| tai_core::win::is_in_front(h.0 as isize));
    #[cfg(not(windows))]
    let front = w.is_focused().unwrap_or(false);
    let how = if w.is_minimized().unwrap_or(false) {
        Show::Minimized
    } else if front {
        Show::InFront
    } else {
        Show::Behind
    };
    let at = w.outer_position().ok().filter(|_| open && how != Show::Minimized);
    log::error!("WebView2 ended on its own; the window {}", if open { "is made again" } else { "waits until it is opened" });
    if let Err(e) = w.destroy() {
        log::error!("the window without a page stays: {e}");
        return;
    }
    if !open {
        return;
    }
    let often = {
        let mut t = TIMES.lock();
        let now = Instant::now();
        t.retain(|x| now.duration_since(*x) < Duration::from_secs(600));
        t.push(now);
        t.len() > 3
    };
    if often {
        log::error!("WebView2 ended four times within ten minutes");
        return failed(app, tr("rs.window.often"));
    }
    make(app, at, how);
}

#[derive(Clone, Copy, PartialEq)]
enum Show {
    InFront,
    /// Without taking the focus from the program in use.
    Behind,
    Minimized,
}

/// Open the window although there is none, see [`lost`].
pub fn open_again(app: &AppHandle) {
    let h = app.clone();
    // Never on the main thread: making a webview there waits for itself.
    std::thread::spawn(move || make(&h, None, Show::InFront));
}

fn make(app: &AppHandle, at: Option<PhysicalPosition<i32>>, how: Show) {
    if BUILDING.swap(true, Ordering::SeqCst) {
        return;
    }
    let r = build(app, at);
    BUILDING.store(false, Ordering::SeqCst);
    match r {
        Ok(w) => {
            log::info!("the window is there again");
            match how {
                Show::InFront => crate::show_main_window(app),
                Show::Behind => {
                    let _ = w.show();
                }
                Show::Minimized => {
                    // Without `show` it is missing in the taskbar. That opens a maximized one, so once more.
                    let _ = w.minimize();
                    let _ = w.show();
                    let _ = w.minimize();
                }
            }
            // Its size was set while it was hidden, and that can have hidden the page. The answers come after all that.
            let seen = w.is_visible().unwrap_or(true) && !w.is_minimized().unwrap_or(false);
            crate::PAGE_SHOWN.store(!seen, Ordering::Relaxed);
            crate::set_page_shown(app, seen);
        }
        Err(e) => failed(app, &format!("{e:#}")),
    }
}

fn build(app: &AppHandle, at: Option<PhysicalPosition<i32>>) -> anyhow::Result<WebviewWindow> {
    // Its name is free once the old one is really gone.
    for _ in 0..100 {
        if app.get_webview_window("main").is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let conf = app.config().app.windows.iter().find(|w| w.label == "main").cloned();
    let conf = conf.ok_or_else(|| anyhow::anyhow!("no main window in the configuration"))?;
    let w = WebviewWindowBuilder::from_config(app, &conf)?.build()?;
    watch(app);
    GIVEN_UP.store(false, Ordering::Relaxed);
    crate::PAGE_SHOWN.store(true, Ordering::Relaxed);
    let st = app.state::<AppState>();
    if st.shared.config.read().general.zoom_percent() != 100 {
        crate::zoom::apply(app);
    }
    let g = *st.geometry.lock();
    if let Some((width, height)) = g.size {
        let _ = w.set_size(LogicalSize::new(width, height));
        let _ = w.center();
    }
    if let Some(p) = at {
        let _ = w.set_position(p);
    }
    if g.maximized {
        // On the screen it was on, and in its middle once it is not maximized any more.
        let _ = w.center();
        let _ = w.maximize();
    }
    Ok(w)
}

fn failed(app: &AppHandle, err: &str) {
    static ASKING: AtomicBool = AtomicBool::new(false);
    log::error!("the window cannot be opened: {err}");
    // One message at a time, however often the icon is clicked.
    if ASKING.swap(true, Ordering::SeqCst) {
        return;
    }
    #[cfg(windows)]
    tai_core::win::error_box(tr("rs.window.title"), &trf("rs.window.text", &[("err", &err), ("log", &diag::log_dir(&app.state::<AppState>().shared.data_dir).display())]));
    ASKING.store(false, Ordering::SeqCst);
}
