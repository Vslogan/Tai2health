//! The windows of the live displays: how they are made, and which message goes where.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU32, Ordering};

use tai_core::live_place::Kind;
use tai_core::screens::{last_on_top, DeskMove};
use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW, GetWindowLongW, GetWindowRect, LoadCursorW, PostMessageW, PostQuitMessage, RegisterClassExW,
    RegisterWindowMessageW, SetWindowLongW, SetWindowPos, CS_DBLCLKS, GWL_EXSTYLE, HWND_BOTTOM, HWND_TOPMOST, IDC_ARROW, MA_NOACTIVATE,
    MSGFLT_ALLOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WINDOW_EX_STYLE, WM_APP, WM_CAPTURECHANGED, WM_CLOSE, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE,
    WM_RBUTTONUP, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSEXW, WNDPROC, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

use super::{menu, with};

/// To the control window: look at the settings, the screens and the numbers again.
pub const MSG_LOOK: u32 = WM_APP + 1;
pub const MSG_QUIT: u32 = WM_APP + 2;
/// Another window is in front.
pub const MSG_FRONT: u32 = WM_APP + 3;

/// Explorer says with it that there is a new taskbar.
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

const CONTROL: PCWSTR = w!("TaiLiveControl");
const DISPLAY: PCWSTR = w!("TaiLive");

fn register(name: PCWSTR, proc: WNDPROC) -> Result<()> {
    unsafe {
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: proc,
            hInstance: GetModuleHandleW(None)?.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: name,
            ..Default::default()
        };
        if RegisterClassExW(&class) == 0 {
            return Err(windows::core::Error::from_win32());
        }
    }
    Ok(())
}

/// A hidden window that gets the timer, the messages of the other threads and what Windows tells all windows (one that
/// only takes messages would not get those).
pub fn control() -> Result<HWND> {
    register(CONTROL, Some(control_proc))?;
    register(DISPLAY, Some(display_proc))?;
    unsafe {
        let h = CreateWindowExW(WS_EX_TOOLWINDOW, CONTROL, None, WS_POPUP, 0, 0, 0, 0, None, None, Some(GetModuleHandleW(None)?.into()), None)?;
        let msg = RegisterWindowMessageW(w!("TaskbarCreated"));
        TASKBAR_CREATED.store(msg, Ordering::Relaxed);
        // Explorer runs with fewer rights than an elevated Tai
        let _ = ChangeWindowMessageFilterEx(h, msg, MSGFLT_ALLOW, None);
        Ok(h)
    }
}

/// Not shown yet, without a picture.
pub fn display(kind: Kind) -> Result<HWND> {
    let mut ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    if kind == Kind::Strip {
        ex |= WS_EX_TOPMOST;
    }
    unsafe { CreateWindowExW(ex, DISPLAY, None, WS_POPUP, 0, 0, 0, 0, None, None, Some(GetModuleHandleW(None)?.into()), None) }
}

/// Behind all other windows, on the desktop, or over the desktop that is shown.
pub fn put_on_desktop(h: HWND, to: DeskMove) {
    let put = |after: HWND| unsafe {
        let _ = SetWindowPos(h, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    };
    match to {
        DeskMove::Lower => put(HWND_BOTTOM),
        DeskMove::Raise => {
            put(HWND_TOPMOST);
            // what the user keeps on top stays over it
            if let Some(w) = last_on_top(h) {
                put(w);
            }
        }
    }
}

/// Where it really is: Windows moves windows itself when another screen becomes the main one.
pub fn pos(h: HWND) -> Option<(i32, i32)> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(h, &mut r) }.is_ok().then_some((r.left, r.top))
}

/// Let the mouse through to what is behind, or not.
pub fn set_locked(h: HWND, locked: bool) {
    unsafe {
        let ex = WINDOW_EX_STYLE(GetWindowLongW(h, GWL_EXSTYLE) as u32);
        let ex = if locked { ex | WS_EX_TRANSPARENT } else { ex & !WS_EX_TRANSPARENT };
        SetWindowLongW(h, GWL_EXSTYLE, ex.0 as i32);
    }
}

/// A panic must not leave a window procedure: it would end Tai, and the recording with it.
fn guarded(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, f: impl FnOnce() -> Option<isize>) -> LRESULT {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Some(r)) => LRESULT(r),
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

unsafe extern "system" fn control_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    guarded(h, msg, wp, lp, || {
        match msg {
            MSG_LOOK | WM_TIMER => {
                with(|l| l.look());
            }
            MSG_FRONT => {
                with(|l| l.front());
            }
            MSG_QUIT => {
                with(|l| l.close_all());
                PostQuitMessage(0);
            }
            // Who sent it to all windows waits for this one: look later.
            WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
                let _ = PostMessageW(Some(h), MSG_LOOK, WPARAM(0), LPARAM(0));
            }
            m if m != 0 && m == TASKBAR_CREATED.load(Ordering::Relaxed) => {
                let _ = PostMessageW(Some(h), MSG_LOOK, WPARAM(0), LPARAM(0));
            }
            // Only this program ends its windows: nothing would make them again.
            WM_CLOSE => {}
            _ => return None,
        }
        Some(0)
    })
}

unsafe extern "system" fn display_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    guarded(h, msg, wp, lp, || {
        match msg {
            WM_MOUSEACTIVATE => return Some(MA_NOACTIVATE as isize),
            WM_LBUTTONDOWN => {
                SetCapture(h);
                with(|l| l.press(h));
            }
            WM_MOUSEMOVE => {
                with(|l| l.drag(h));
            }
            WM_LBUTTONUP => {
                // before the capture ends, which would put it back
                with(|l| l.drop_at(h));
                let _ = ReleaseCapture();
            }
            WM_CAPTURECHANGED => {
                with(|l| l.put_back(h));
            }
            WM_LBUTTONDBLCLK => {
                with(|l| l.open_tai());
            }
            // The menu has its own message loop: nothing is borrowed while it is open.
            WM_RBUTTONUP => menu::show(h),
            // The size follows the screen in look().
            WM_DPICHANGED | WM_CLOSE => {}
            _ => return None,
        }
        Some(0)
    })
}
