//! The right-click menu of the live displays.

use tai_core::config::LivePatch;
use tai_core::i18n::tr;
use tai_core::live_place::Kind;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, GetForegroundWindow, PostMessageW, SetForegroundWindow, TrackPopupMenuEx, MF_CHECKED,
    MF_SEPARATOR, MF_STRING, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_NULL,
};

use super::with;

const OPEN: usize = 1;
const SCREEN: usize = 2;
const LOCK: usize = 3;
const OFF: usize = 4;

/// Open the menu at the mouse and do what was picked.
pub fn show(h: HWND) {
    let Some((control, kind, screen_line)) = with(|l| l.menu_info(h)).flatten() else { return };
    let picked = unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let add = |id: usize, key: &'static str, on: bool| {
            let _ = AppendMenuW(m, if on { MF_STRING | MF_CHECKED } else { MF_STRING }, id, &HSTRING::from(tr(key)));
        };
        add(OPEN, "live.menu.open", false);
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        if kind == Kind::Strip {
            add(SCREEN, "live.menu.screen", screen_line);
        }
        add(LOCK, "live.menu.lock", false);
        add(OFF, if kind == Kind::Strip { "live.menu.stripOff" } else { "live.menu.panelOff" }, false);
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // A menu only closes on a click elsewhere when its window is in front. Give the front back afterwards.
        let before = GetForegroundWindow();
        let _ = SetForegroundWindow(control);
        let id = TrackPopupMenuEx(m, (TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON).0, p.x, p.y, control, None);
        let _ = PostMessageW(Some(control), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(m);
        if GetForegroundWindow() == control && !before.is_invalid() {
            let _ = SetForegroundWindow(before);
        }
        id.0 as usize
    };
    let patch = match picked {
        OPEN => return with(|l| l.open_tai()).unwrap_or(()),
        SCREEN => LivePatch { screen_line: Some(!screen_line), ..Default::default() },
        LOCK => LivePatch { locked: Some(true), ..Default::default() },
        OFF if kind == Kind::Strip => LivePatch { strip: Some(false), ..Default::default() },
        OFF => LivePatch { panel: Some(false), ..Default::default() },
        _ => return,
    };
    with(|l| l.change(patch));
}
