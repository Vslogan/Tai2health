//! Tray icon: the picture at the taskbar's scaling (#206), today's total in the tooltip (#364), shown or hidden (#389).
//! The tray setters wait for the main thread, so the tracker thread never calls them directly: the main thread joins
//! it on exit.

use std::time::Duration;

use chrono::{Local, NaiveDate};
use tai_core::i18n::tray_tooltip;
use tauri::image::Image;
use tauri::{AppHandle, Manager};

use crate::AppState;

pub const TRAY_ID: &str = "tai";

/// What the tray shows now, to skip updates that change nothing.
#[derive(Default)]
pub struct TrayState {
    #[cfg(windows)]
    display: Option<tai_core::win::TaskbarDisplay>,
    tooltip: String,
    /// The day the tooltip's total belongs to.
    day: Option<NaiveDate>,
}

/// The icon to create the tray with: the exe's icon at the taskbar's small icon size, else the window icon.
pub fn first_icon(app: &AppHandle) -> Image<'static> {
    #[cfg(windows)]
    if let Some(d) = tai_core::win::TaskbarDisplay::current() {
        match Image::from_app_icon_resource(d.icon_size()) {
            Ok(img) => {
                app.state::<AppState>().tray.lock().display = Some(d);
                return img;
            }
            Err(e) => log::warn!("tray icon at {} px failed: {e}", d.icon_size()),
        }
    }
    app.default_window_icon().cloned().expect("window icon").to_owned()
}

/// Set the icon again when the scaling, the resolution or the taskbar changed.
#[cfg(windows)]
fn refresh_icon(app: &AppHandle) {
    let Some(now) = tai_core::win::TaskbarDisplay::current() else { return };
    let st = app.state::<AppState>();
    if st.tray.lock().display == Some(now) {
        return;
    }
    let Some(tray) = app.tray_by_id(TRAY_ID) else { return };
    let size = now.icon_size();
    // On failure `display` stays as it was, so the next round tries again.
    match Image::from_app_icon_resource(size).and_then(|img| tray.set_icon(Some(img))) {
        Ok(()) => {
            st.tray.lock().display = Some(now);
            log::info!("tray icon set again at {size} px");
        }
        Err(e) => log::debug!("tray icon at {size} px failed: {e}"),
    }
}

/// Today's total (the same as on the overview page) and the pause state. Safe from any thread, never waits.
pub fn refresh_tooltip(app: &AppHandle) {
    let st = app.state::<AppState>();
    let today = Local::now().date_naive();
    let total = st.shared.db.total_seconds(today, today).map_err(crate::diagnostics::ipc_err("(tray tooltip)")).ok();
    let text = tray_tooltip(st.shared.is_paused(), total);
    {
        let mut t = st.tray.lock();
        t.day = Some(today);
        if t.tooltip == text {
            return;
        }
        t.tooltip.clone_from(&text);
    }
    let h = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(tray) = h.tray_by_id(TRAY_ID) else { return };
        if tray.set_tooltip(Some(&text)).is_err() {
            // No taskbar right now: forget the text so the next refresh sets it.
            h.state::<AppState>().tray.lock().tooltip.clear();
        }
    });
}

pub fn set_visible(app: &AppHandle, visible: bool) {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        if let Err(e) = tray.set_visible(visible) {
            log::warn!("tray icon visible {visible}: {e}");
        }
    }
}

/// Every 10 s: follow the display, and start the tooltip over at midnight (nothing is written while nobody is there).
/// A comparison instead of window messages: it also catches Explorer updating its taskbar late.
pub fn start_watch(app: AppHandle) {
    let _ = std::thread::Builder::new().name("tai-tray".into()).spawn(move || loop {
        std::thread::sleep(Duration::from_secs(10));
        #[cfg(windows)]
        refresh_icon(&app);
        let day = app.state::<AppState>().tray.lock().day;
        if day != Some(Local::now().date_naive()) {
            refresh_tooltip(&app);
        }
    });
}
