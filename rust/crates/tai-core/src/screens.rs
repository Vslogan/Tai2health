//! What the live displays have to know about the screens: sizes, taskbars, and what is on top of each.

use std::cell::RefCell;
use std::collections::HashMap;

use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayDevicesW, EnumDisplayMonitors, GetMonitorInfoW, MonitorFromWindow, DISPLAY_DEVICEW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationCacheRequest, TreeScope_Descendants, UIA_BoundingRectanglePropertyId, UIA_ButtonControlTypeId,
    UIA_ControlTypePropertyId, UIA_EditControlTypeId, UIA_SplitButtonControlTypeId,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, FindWindowExW, FindWindowW, GetClassNameW, GetShellWindow, GetTopWindow, GetWindow, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible, IsZoomed,
    EDD_GET_DEVICE_INTERFACE_NAME, GWL_EXSTYLE, GWL_STYLE, GW_HWNDNEXT, MONITORINFOF_PRIMARY, WS_EX_TOPMOST, WS_THICKFRAME,
};

use crate::live_place::{bar_screen, judged, px, Bar, Rect4, Screen, TopWin};
use crate::win::{is_normal_target, window_traits};

/// Windows looked at from the top down. The desktop is the end; a PC with everything open had 1751 in front of it.
const MAX_WALK: usize = 4096;
/// The timer is that high (at 96 dpi).
pub const STRIP_HEIGHT: i32 = 40;

fn rect4(r: RECT) -> Rect4 {
    (r.left, r.top, r.right, r.bottom)
}

fn window_rect(h: HWND) -> Option<Rect4> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(h, &mut r) }.is_ok().then(|| rect4(r))
}

fn monitors() -> Vec<HMONITOR> {
    unsafe extern "system" fn add(m: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        (*(list.0 as *mut Vec<HMONITOR>)).push(m);
        true.into()
    }
    let mut v: Vec<HMONITOR> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

/// The name that stays the same when the monitor is unplugged and comes back.
fn interface_name(device: &[u16; 32]) -> String {
    let mut d = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
    if unsafe { EnumDisplayDevicesW(PCWSTR(device.as_ptr()), 0, &mut d, EDD_GET_DEVICE_INTERFACE_NAME) }.as_bool() {
        let n = d.DeviceID.iter().position(|&c| c == 0).unwrap_or(d.DeviceID.len());
        return String::from_utf16_lossy(&d.DeviceID[..n]);
    }
    String::new()
}

/// The taskbars. Only the main one has tray icons as a window of their own.
fn bars() -> Vec<Bar> {
    let mut v = Vec::new();
    unsafe {
        if let Ok(h) = FindWindowW(w!("Shell_TrayWnd"), None) {
            let tray = FindWindowExW(Some(h), None, w!("TrayNotifyWnd"), None).ok().and_then(window_rect);
            if let (Some(rect), Some(tray)) = (window_rect(h), tray) {
                v.push(Bar { rect, tray: tray.0, hwnd: h.0 as isize, taken: Vec::new() });
            }
        }
        let mut after = None;
        while let Ok(h) = FindWindowExW(None, after, w!("Shell_SecondaryTrayWnd"), None) {
            if let Some(rect) = window_rect(h) {
                v.push(Bar { rect, tray: rect.2, hwnd: h.0 as isize, taken: Vec::new() });
            }
            after = Some(h);
        }
    }
    v
}

/// Asks what is on a taskbar. Explorer answers, so a caller waits when Explorer hangs: not for a thread with windows.
pub struct BarItems {
    ui: IUIAutomation,
    what: IUIAutomationCacheRequest,
}

impl BarItems {
    /// For the calling thread, which this makes one without windows of its own (COM: multithreaded).
    pub fn new() -> windows::core::Result<Self> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let ui: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let what = ui.CreateCacheRequest()?;
            what.AddProperty(UIA_ControlTypePropertyId)?;
            what.AddProperty(UIA_BoundingRectanglePropertyId)?;
            Ok(Self { ui, what })
        }
    }

    /// Left and right edges of the buttons and boxes, and of the windows other programs put there.
    pub fn taken(&self, bar: isize) -> windows::core::Result<Vec<(i32, i32)>> {
        unsafe extern "system" fn add(h: HWND, list: LPARAM) -> BOOL {
            let v = &mut *(list.0 as *mut (u32, Vec<(i32, i32)>));
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid != v.0 && IsWindowVisible(h).as_bool() {
                v.1.extend(window_rect(h).map(|r| (r.0, r.2)));
            }
            true.into()
        }
        let h = HWND(bar as *mut _);
        let mut found: (u32, Vec<(i32, i32)>) = (0, Vec::new());
        unsafe {
            GetWindowThreadProcessId(h, Some(&mut found.0));
            let _ = EnumChildWindows(Some(h), Some(add), LPARAM(&mut found as *mut _ as isize));
            let all = self.ui.ElementFromHandle(h)?.FindAllBuildCache(TreeScope_Descendants, &self.ui.CreateTrueCondition()?, &self.what)?;
            for i in 0..all.Length()? {
                let e = all.GetElement(i)?;
                if [UIA_ButtonControlTypeId, UIA_EditControlTypeId, UIA_SplitButtonControlTypeId].contains(&e.CachedControlType()?) {
                    let r = e.CachedBoundingRectangle()?;
                    found.1.push((r.left, r.right));
                }
            }
        }
        found.1.retain(|(l, r)| r > l);
        Ok(found.1)
    }
}

/// A taskbar lies above this window: it comes to the front when it is clicked.
pub fn bar_above(h: HWND) -> bool {
    unsafe {
        let bar = FindWindowW(w!("Shell_TrayWnd"), None).ok();
        let mut next = GetTopWindow(None);
        for _ in 0..MAX_WALK {
            let Ok(w) = next else { break };
            if w == h {
                return false;
            }
            let mut name = [0u16; 32];
            let n = GetClassNameW(w, &mut name).max(0) as usize;
            if Some(w) == bar || String::from_utf16_lossy(&name[..n]) == "Shell_SecondaryTrayWnd" {
                return true;
            }
            next = GetWindow(w, GW_HWNDNEXT);
        }
    }
    false
}

/// What to do with a window that belongs on the desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeskMove {
    /// Show desktop (Win+D) has put the desktop itself over it: only a window that stays on top is seen there.
    Raise,
    /// Back behind all windows.
    Lower,
}

/// A window from the top down, as far as [`desk_move`] has to know it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Layer {
    Me,
    Desktop,
    Normal,
}

fn desk_move(from_top: impl Iterator<Item = Layer>, raised: bool) -> Option<DeskMove> {
    let (mut me, mut desktop, mut behind) = (false, false, false);
    for l in from_top {
        match l {
            Layer::Me => me = true,
            Layer::Desktop => desktop = true,
            // a window that can be used: what is below the desktop cannot
            Layer::Normal if !desktop => {
                if raised || me {
                    return Some(DeskMove::Lower);
                }
                behind = true;
            }
            Layer::Normal => {}
        }
        if me && desktop {
            break;
        }
        if desktop && !me {
            return (!behind).then_some(DeskMove::Raise);
        }
    }
    None
}

/// The windows from the top down.
fn from_top() -> impl Iterator<Item = HWND> {
    let mut next = unsafe { GetTopWindow(None) }.ok();
    std::iter::from_fn(move || {
        let w = next?;
        next = unsafe { GetWindow(w, GW_HWNDNEXT) }.ok();
        Some(w)
    })
    .take(MAX_WALK)
}

fn is_on_top(h: HWND) -> bool {
    unsafe { GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 }
}

/// Explorer's windows with the desktop in them.
fn is_desktop(h: HWND) -> bool {
    let mut name = [0u16; 32];
    let n = unsafe { GetClassNameW(h, &mut name) }.max(0) as usize;
    matches!(String::from_utf16_lossy(&name[..n]).as_str(), "Progman" | "WorkerW")
}

/// The lowest of the windows that stay on top, without `h`.
pub fn last_on_top(h: HWND) -> Option<HWND> {
    from_top()
        .filter(|&w| w != h && unsafe { IsWindowVisible(w) }.as_bool())
        .take_while(|&w| !is_desktop(w))
        .filter(|&w| is_on_top(w))
        .last()
}

/// Whether a window that belongs on the desktop is in the wrong place.
pub fn desk_place(h: HWND) -> Option<DeskMove> {
    let (l, t, r, b) = window_rect(h)?;
    let (x, y) = ((l + r) / 2, (t + b) / 2);
    let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = unsafe { GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut i) };
    let (mon, work) = (rect4(i.rcMonitor), rect4(i.rcWork));
    let layer = |w: HWND| {
        if w == h {
            return Some(Layer::Me);
        }
        if !unsafe { IsWindowVisible(w) }.as_bool() {
            return None;
        }
        if is_desktop(w) {
            // Explorer has other windows of that class: only one that covers this window counts
            let covers = window_rect(w).is_some_and(|r| r.0 <= x && x < r.2 && r.1 <= y && y < r.3);
            return covers.then_some(Layer::Desktop);
        }
        // a small one that stays on top does so while the desktop is shown too: it says nothing
        if is_on_top(w) && !window_rect(w).is_some_and(|r| judged(r, mon, work, true)) {
            return None;
        }
        is_normal_target(&window_traits(w)).then_some(Layer::Normal)
    };
    desk_move(from_top().filter_map(layer), is_on_top(h))
}

thread_local! {
    /// Taskbar window → the screen it was on, see [`bar_screen`].
    static BAR_ON: RefCell<HashMap<isize, Rect4>> = RefCell::default();
}

/// All screens. Sizes are real pixels only for a thread that is aware of the scaling of each screen.
pub fn screens() -> Vec<Screen> {
    let mut all: Vec<Screen> = monitors()
        .into_iter()
        .filter_map(|m| {
            let mut i = MONITORINFOEXW::default();
            i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            let (mut dpi, mut y) = (96, 96);
            unsafe {
                if !GetMonitorInfoW(m, &mut i as *mut _ as *mut MONITORINFO).as_bool() {
                    return None;
                }
                let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dpi, &mut y);
            }
            Some(Screen {
                id: interface_name(&i.szDevice),
                rect: rect4(i.monitorInfo.rcMonitor),
                work: rect4(i.monitorInfo.rcWork),
                dpi,
                primary: i.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
                bar: None,
            })
        })
        .collect();
    let rects: Vec<Rect4> = all.iter().map(|s| s.rect).collect();
    let before = BAR_ON.take();
    let mut now = HashMap::new();
    // the main one is the first
    for b in bars().into_iter().rev() {
        if let Some(k) = bar_screen(b.rect, &rects, before.get(&b.hwnd).copied()) {
            now.insert(b.hwnd, rects[k]);
            all[k].bar = Some(b);
        }
    }
    BAR_ON.set(now);
    for s in &mut all {
        let dpi = s.dpi;
        // upright, or too low for the timer
        s.bar = s.bar.take().filter(|b| b.rect.2 - b.rect.0 > b.rect.3 - b.rect.1 && b.rect.3 - b.rect.1 >= px(STRIP_HEIGHT, dpi));
    }
    all
}

/// The top ordinary window of each screen, see [`judged`].
pub fn top_windows(screens: &[Screen]) -> Vec<Option<TopWin>> {
    let mut out = vec![None; screens.len()];
    let mut left = screens.len();
    unsafe {
        let desktop = GetShellWindow();
        let mut h = GetTopWindow(None);
        for _ in 0..MAX_WALK {
            let Ok(w) = h else { break };
            if left == 0 || w == desktop {
                break;
            }
            h = GetWindow(w, GW_HWNDNEXT);
            if !IsWindowVisible(w).as_bool() || !is_normal_target(&window_traits(w)) {
                continue;
            }
            let Some(rect) = window_rect(w) else { continue };
            // the one with most of it, as Windows sees it
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            if !GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), &mut i).as_bool() {
                continue;
            }
            if !judged(rect, rect4(i.rcMonitor), rect4(i.rcWork), is_on_top(w)) {
                continue;
            }
            let Some(k) = screens.iter().position(|s| s.rect == rect4(i.rcMonitor)) else { continue };
            if out[k].is_none() {
                let thick_frame = GetWindowLongW(w, GWL_STYLE) as u32 & WS_THICKFRAME.0 != 0;
                out[k] = Some(TopWin { rect, zoomed: IsZoomed(w).as_bool(), thick_frame });
                left -= 1;
            }
        }
    }
    out
}

/// Windows is light: (the taskbar, the apps). Light when nothing is set, as Windows itself has it.
pub fn light_themes() -> (bool, bool) {
    let read = |name: PCWSTR| {
        let (mut v, mut len) = (1u32, size_of::<u32>() as u32);
        let key = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
        let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut _), Some(&mut len)) };
        r.is_err() || v != 0
    };
    (read(w!("SystemUsesLightTheme")), read(w!("AppsUseLightTheme")))
}

/// What Windows says about all screens together: something is full screen, a presentation runs.
pub fn notify_state() -> (bool, bool) {
    match unsafe { SHQueryUserNotificationState() } {
        Ok(s) => (s == QUNS_BUSY || s == QUNS_RUNNING_D3D_FULL_SCREEN, s == QUNS_PRESENTATION_MODE),
        Err(_) => (false, false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The real taskbar of this PC.
    #[test]
    #[ignore]
    fn real_bar() {
        let items = BarItems::new().unwrap();
        for b in bars() {
            for _ in 0..3 {
                let t = std::time::Instant::now();
                let v = items.taken(b.hwnd).unwrap();
                println!("{:?} tray {} taken {v:?} in {:?}", b.rect, b.tray, t.elapsed());
            }
        }
    }

    #[test]
    fn on_the_desktop() {
        use Layer::*;
        let go = |v: &[Layer], raised| desk_move(v.iter().copied(), raised);
        assert_eq!(go(&[Normal, Normal, Me, Desktop], false), None, "where it belongs");
        assert_eq!(go(&[Me, Desktop], false), None, "no window is open");
        // Win+D: the desktop comes up, the windows are below it or minimized
        assert_eq!(go(&[Desktop, Normal, Me], false), Some(DeskMove::Raise));
        assert_eq!(go(&[Desktop, Me, Desktop], false), Some(DeskMove::Raise));
        assert_eq!(go(&[Me, Desktop, Normal], true), None, "stays while the desktop is shown");
        // a window is opened, or all of them come back
        assert_eq!(go(&[Me, Normal, Desktop], true), Some(DeskMove::Lower));
        assert_eq!(go(&[Normal, Me, Desktop], true), Some(DeskMove::Lower));
        assert_eq!(go(&[Me, Normal, Desktop], false), Some(DeskMove::Lower), "it is in front of a window");
        // one window is above it, another one was sent to the back
        assert_eq!(go(&[Normal, Me, Normal, Desktop], false), Some(DeskMove::Lower));
        assert_eq!(go(&[Normal, Desktop, Normal, Me], false), None, "a window is open over the desktop");
        assert_eq!(go(&[], false), None);
    }

    /// The real screens of this PC (none on a server without a desktop).
    #[test]
    fn real_screens() {
        let v = screens();
        println!("{v:#?}\n{:?} {:?} {:?}", top_windows(&v), notify_state(), light_themes());
        assert_eq!(top_windows(&v).len(), v.len());
        for s in &v {
            assert!(s.rect.2 > s.rect.0 && s.work.3 <= s.rect.3 && s.dpi >= 96);
            if let Some(b) = &s.bar {
                assert!(b.tray > b.rect.0 && b.tray <= b.rect.2, "{b:?}");
            }
        }
        assert_eq!(v.iter().filter(|s| s.primary).count(), usize::from(!v.is_empty()));
    }
}
