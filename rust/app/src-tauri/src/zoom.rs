//! 界面缩放 (#115): the page zoom, and the window minimum that goes with it.

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{AppHandle, LogicalSize, Manager, Window};

use crate::AppState;

/// The minimum size still has to be set for the current zoom.
static MIN_SIZE_DUE: AtomicBool = AtomicBool::new(false);

/// Zoom the page as set in `General.UiZoom` and fit the window minimum to it.
pub fn apply(app: &AppHandle) {
    let Some(w) = app.get_webview_window("main") else { return };
    let zoom = app.state::<AppState>().shared.config.read().general.zoom_percent();
    if let Err(e) = w.set_zoom(f64::from(zoom) / 100.0) {
        log::warn!("page zoom {zoom}%: {e}");
    }
    MIN_SIZE_DUE.store(true, Ordering::Relaxed);
    fit_min_size(&w.as_ref().window());
}

/// Set the window minimum if that is due. It un-maximizes the window (tao sets the size again), so a maximized or
/// minimized one gets it when it is restored (called on every resize).
pub fn fit_min_size(window: &Window) {
    if !MIN_SIZE_DUE.load(Ordering::Relaxed) || window.is_maximized().unwrap_or(false) || window.is_minimized().unwrap_or(false) {
        return;
    }
    // Before the call: it can resize the window.
    MIN_SIZE_DUE.store(false, Ordering::Relaxed);
    let screen = window.current_monitor().ok().flatten().map(|m| {
        let s = m.work_area().size.to_logical::<f64>(m.scale_factor());
        (s.width, s.height)
    });
    let (width, height) = window.state::<AppState>().shared.config.read().general.min_window_size(screen);
    if let Err(e) = window.set_min_size(Some(LogicalSize::new(width, height))) {
        log::warn!("window minimum: {e}");
    }
}
