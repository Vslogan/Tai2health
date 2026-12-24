//! Win32 queries used by the tracker. Everything here is a thin, panic-free wrapper:
//! failures return `None`/defaults so a weird window never stops tracking.

#![allow(clippy::upper_case_acronyms)]

use std::ffi::c_void;
use std::path::Path;

use windows::core::{BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, MAX_PATH, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, SelectObject, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ,
};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::RemoteDesktop::{
    WTSFreeMemory, WTSQuerySessionInformationW, WTSSessionInfoEx, WTSINFOEXW, WTS_CURRENT_SESSION,
    WTS_SESSIONSTATE_LOCK,
};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, EnumChildWindows, GetAncestor, GetClassNameW, GetForegroundWindow, GetIconInfo, GetWindow, GetWindowLongW,
    GetWindowRect, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    PrivateExtractIconsW, GA_ROOTOWNER, GWL_EXSTYLE, GW_HWNDNEXT, HICON, ICONINFO, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};

use crate::filter::Filter;
use crate::session::PadState;

/// The app owning the foreground window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForegroundApp {
    pub pid: u32,
    /// Process name without `.exe` (C#: `Process.ProcessName`).
    pub process: String,
    pub exe_path: String,
    /// Shell components (desktop, taskbar, start menu...) and our own windows are not tracked.
    pub is_system: bool,
    /// The top-level window, for [`window_title`]; of a UWP app its frame.
    pub hwnd: isize,
}

const SYS_CLASSES: &[&str] = &[
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "XamlExplorerHostIslandWindow",
    "TopLevelWindowForOverflowXamlIsland",
    "Shell_InputSwitchTopLevelWindow",
    "LockScreenControllerProxyWindow",
    "ForegroundStaging",
    "DV2ControlHost",
    "Button",
];

const SYS_PROCESSES: &[&str] = &["ShellExperienceHost", "StartMenuExperienceHost", "SearchHost", "SearchApp", "LockApp"];

/// The app the foreground time belongs to. An overlay in front (invisible, DWM-cloaked, zero-size or click-through
/// window, or a process on the overlay list: frame generation, GPU driver overlays) passes the time on to the first
/// normal top-level window below it (discussions #368, #410); None when there is none.
pub fn foreground_app(filter: &Filter) -> Option<ForegroundApp> {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return None;
        }
        let app = app_of_window(fg)?;
        if !is_passthrough(&window_traits(fg), filter.is_overlay_process(&app.process)) {
            return Some(app);
        }
        let mut h = fg;
        for _ in 0..MAX_OVERLAY_WALK {
            h = GetWindow(h, GW_HWNDNEXT).ok()?;
            if !IsWindowVisible(h).as_bool() || !is_normal_target(&window_traits(h)) {
                continue;
            }
            let Some(below) = app_of_window(h) else { continue };
            // A normal window of the same process counts: the one in front may be the app's own hidden helper window.
            if filter.is_overlay_process(&below.process) {
                continue;
            }
            return Some(below);
        }
        None
    }
}

/// Top-level windows looked at below an overlay before giving up.
const MAX_OVERLAY_WALK: usize = 1024;

/// What decides whether a top-level window is an overlay or a normal window (see [`is_passthrough`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WinTraits {
    pub visible: bool,
    /// Hidden by DWM (`DWMWA_CLOAKED`: other virtual desktop, suspended UWP app, some overlays).
    pub cloaked: bool,
    /// Zero width or height.
    pub empty: bool,
    /// `WS_EX_TRANSPARENT | WS_EX_LAYERED`: mouse input goes through it.
    pub click_through: bool,
    pub tool: bool,
    pub minimized: bool,
}

/// The foreground window does not own its time: it is invisible, cloaked, empty, click-through, or belongs to an
/// overlay process.
pub fn is_passthrough(w: &WinTraits, overlay_process: bool) -> bool {
    overlay_process || !w.visible || w.cloaked || w.empty || w.click_through
}

/// A window below an overlay that can take its time: visible, on screen, takes input, not a tool window.
pub fn is_normal_target(w: &WinTraits) -> bool {
    w.visible && !w.cloaked && !w.empty && !w.click_through && !w.tool && !w.minimized
}

pub(crate) fn window_traits(hwnd: HWND) -> WinTraits {
    unsafe {
        let mut cloaked = 0u32;
        let cloaked = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut c_void, 4).is_ok() && cloaked != 0;
        let mut r = RECT::default();
        let empty = GetWindowRect(hwnd, &mut r).is_ok() && (r.right <= r.left || r.bottom <= r.top);
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let through = WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0;
        WinTraits {
            visible: IsWindowVisible(hwnd).as_bool(),
            cloaked,
            empty,
            click_through: ex & through == through,
            tool: ex & WS_EX_TOOLWINDOW.0 != 0,
            minimized: IsIconic(hwnd).as_bool(),
        }
    }
}

/// The app owning a top-level window (UWP frames resolved to the hosted app).
unsafe fn app_of_window(hwnd: HWND) -> Option<ForegroundApp> {
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 {
        return None;
    }
    let (mut proc_name, mut exe) = process_identity(pid)?;
    let mut real_pid = pid;

    // UWP apps are hosted by ApplicationFrameHost; the real app owns a child window.
    if proc_name.eq_ignore_ascii_case("ApplicationFrameHost") {
        if let Some(child) = uwp_child_pid(hwnd, pid) {
            if let Some(p) = process_path(child) {
                exe = p;
                proc_name = stem(&exe);
                real_pid = child;
            }
        }
    }

    let is_system = if pid == GetCurrentProcessId() {
        true
    } else if proc_name.eq_ignore_ascii_case("explorer") {
        let class = class_name(hwnd);
        if class.is_empty() {
            GetWindowTextLengthW(hwnd) <= 0
        } else {
            SYS_CLASSES.contains(&class.as_str())
        }
    } else {
        SYS_PROCESSES.iter().any(|s| s.eq_ignore_ascii_case(&proc_name))
    };

    Some(ForegroundApp { pid: real_pid, process: proc_name, exe_path: exe, is_system, hwnd: hwnd.0 as isize })
}

/// The title of a window; of a dialog or a window without a title that of the window it belongs to. Empty for our own
/// windows: reading those sends a message to our own main thread, which may be waiting for this one.
pub fn window_title(hwnd: isize) -> String {
    let h = HWND(hwnd as *mut c_void);
    unsafe {
        let pid = window_pid(h);
        if pid == 0 || pid == GetCurrentProcessId() {
            return String::new();
        }
        let title = window_text(h);
        if !title.is_empty() && class_name(h) != "#32770" {
            return title;
        }
        let owner = GetAncestor(h, GA_ROOTOWNER);
        if owner == h || !IsWindowVisible(owner).as_bool() || window_pid(owner) != pid {
            return title;
        }
        let above = window_text(owner);
        if above.trim().is_empty() { title } else { above }
    }
}

/// `GetWindowTextW` takes the text of other programs' windows from Windows itself, so a program that hangs does not
/// hold us up (`WM_GETTEXT` would).
fn window_text(hwnd: HWND) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn window_pid(hwnd: HWND) -> u32 {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

/// The browsers installed on this PC, as [`crate::filter::process_key`]s: those Windows can offer as the default one.
pub fn registered_browsers() -> std::collections::HashSet<String> {
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ,
    };
    let mut out = std::collections::HashSet::new();
    for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        let mut key = HKEY::default();
        unsafe {
            if RegOpenKeyExW(root, &HSTRING::from(r"SOFTWARE\Clients\StartMenuInternet"), None, KEY_READ, &mut key).is_err() {
                continue;
            }
            for i in 0..100 {
                let mut name = [0u16; 256];
                if RegEnumKeyW(key, i, Some(&mut name)).is_err() {
                    break;
                }
                let name = String::from_utf16_lossy(&name);
                let command = HSTRING::from(format!(r"{}\shell\open\command", name.trim_end_matches('\0')));
                let mut buf = [0u16; 1024];
                let mut size = std::mem::size_of_val(&buf) as u32;
                if RegGetValueW(key, &command, None, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut size)).is_ok() {
                    let text = String::from_utf16_lossy(&buf[..(size as usize / 2).min(buf.len())]);
                    out.extend(program_of(text.trim_end_matches('\0')));
                }
            }
            let _ = RegCloseKey(key);
        }
    }
    out
}

/// The program that is connected from its port `theirs` to the port `ours` on this PC (IPv4), as a
/// [`crate::filter::process_key`].
pub fn local_peer(ours: u16, theirs: u16) -> Option<String> {
    use windows::Win32::NetworkManagement::IpHelper::{GetExtendedTcpTable, TCP_TABLE_OWNER_PID_CONNECTIONS};
    const AF_INET: u32 = 2;
    // The number of rows, then six numbers for each: state, local address and port, remote address and port, process.
    let mut table = vec![0u32; 4096];
    let mut filled = false;
    for _ in 0..4 {
        let mut size = std::mem::size_of_val(&table[..]) as u32;
        let r = unsafe { GetExtendedTcpTable(Some(table.as_mut_ptr().cast()), &mut size, false, AF_INET, TCP_TABLE_OWNER_PID_CONNECTIONS, 0) };
        filled = r == 0;
        if filled {
            break;
        }
        // Too small: with some room for connections made meanwhile.
        table = vec![0; size as usize / 4 + 600];
    }
    let port = |v: u32| u16::from_be(v as u16);
    let (rows, table) = table.split_first().filter(|_| filled)?;
    let row = table.chunks_exact(6).take(*rows as usize).find(|r| port(r[2]) == theirs && port(r[4]) == ours && r[1] == r[3])?;
    Some(crate::filter::process_key(&process_identity(row[5])?.0))
}

/// The program a command line starts, as a [`crate::filter::process_key`].
fn program_of(command: &str) -> Option<String> {
    let c = command.trim();
    let path = match c.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?,
        None => c.split(" -").next()?.split(" /").next()?.trim(),
    };
    Some(crate::filter::process_key(&stem(path))).filter(|k| !k.is_empty())
}

/// `(name without .exe, full path)` of a process. When the process cannot be opened (elevated or anti-cheat
/// protected games, #99) the name comes from a process snapshot and the path is empty.
fn process_identity(pid: u32) -> Option<(String, String)> {
    if let Some(p) = process_path(pid) {
        return Some((stem(&p), p));
    }
    let name = snapshot_name(pid)?;
    Some((name, String::new()))
}

/// Snapshot names of unreadable processes, cached per pid for a minute (the foreground game is asked every second).
fn snapshot_name(pid: u32) -> Option<String> {
    use std::cell::RefCell;
    thread_local! {
        static CACHE: RefCell<Option<(u32, String, u64)>> = const { RefCell::new(None) };
    }
    let now = tick_millis();
    if let Some(n) = CACHE.with_borrow(|c| c.as_ref().filter(|(p, _, at)| *p == pid && now.saturating_sub(*at) < 60_000).map(|(_, n, _)| n.clone())) {
        return Some(n);
    }
    let name = process_name_by_pid(pid)?;
    CACHE.with_borrow_mut(|c| *c = Some((pid, name.clone(), now)));
    Some(name)
}

/// Image name (without `.exe`) of a process from a Toolhelp32 snapshot: works when `OpenProcess` is denied.
pub fn process_name_by_pid(pid: u32) -> Option<String> {
    let mut found = None;
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap, &mut e).is_ok() {
            loop {
                if e.th32ProcessID == pid {
                    let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                    found = Some(stem(&String::from_utf16_lossy(&e.szExeFile[..n])));
                    break;
                }
                if Process32NextW(snap, &mut e).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    found.filter(|n| !n.is_empty())
}

fn stem(path: &str) -> String {
    Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Full image path of a process (works for elevated processes with limited rights).
pub fn process_path(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; 32_768];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        if !ok || len == 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

struct ChildSearch {
    owner: u32,
    found: u32,
}

unsafe extern "system" fn enum_child(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let s = &mut *(lparam.0 as *mut ChildSearch);
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid != 0 && pid != s.owner {
        s.found = pid;
        return BOOL(0);
    }
    BOOL(1)
}

fn uwp_child_pid(hwnd: HWND, owner: u32) -> Option<u32> {
    let mut s = ChildSearch { owner, found: 0 };
    unsafe {
        let _ = EnumChildWindows(Some(hwnd), Some(enum_child), LPARAM(&mut s as *mut _ as isize));
    }
    (s.found != 0).then_some(s.found)
}

/// `FileDescription` from the executable's version resource (C#: `FileVersionInfo.FileDescription`).
pub fn file_description(path: &str) -> String {
    unsafe {
        let wide = to_wide(path);
        let size = GetFileVersionInfoSizeW(PCWSTR(wide.as_ptr()), None);
        if size == 0 {
            return String::new();
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(PCWSTR(wide.as_ptr()), None, size, data.as_mut_ptr() as *mut c_void).is_err() {
            return String::new();
        }
        // Read the first language/codepage pair, then fall back to common ones.
        let mut langs: Vec<(u16, u16)> = Vec::new();
        let mut ptr: *mut c_void = std::ptr::null_mut();
        let mut len = 0u32;
        let q = to_wide(r"\VarFileInfo\Translation");
        if VerQueryValueW(data.as_ptr() as *const c_void, PCWSTR(q.as_ptr()), &mut ptr, &mut len).as_bool() && len >= 4 {
            let pairs = std::slice::from_raw_parts(ptr as *const u16, (len / 2) as usize);
            for c in pairs.chunks_exact(2) {
                langs.push((c[0], c[1]));
            }
        }
        langs.extend([(0x0409, 0x04B0), (0x0409, 0x04E4), (0x0804, 0x04B0), (0x0000, 0x04B0)]);
        for (lang, cp) in langs {
            let key = to_wide(&format!(r"\StringFileInfo\{lang:04x}{cp:04x}\FileDescription"));
            let mut p: *mut c_void = std::ptr::null_mut();
            let mut l = 0u32;
            if VerQueryValueW(data.as_ptr() as *const c_void, PCWSTR(key.as_ptr()), &mut p, &mut l).as_bool() && l > 1 {
                let s = std::slice::from_raw_parts(p as *const u16, l as usize);
                let s = String::from_utf16_lossy(s);
                let s = s.trim_end_matches('\0').trim().to_string();
                if !s.is_empty() {
                    return s;
                }
            }
        }
        String::new()
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Names (without `.exe`) of all running processes.
pub fn running_process_names() -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return out;
        };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap, &mut e).is_ok() {
            loop {
                let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                out.push(stem(&String::from_utf16_lossy(&e.szExeFile[..n])));
                if Process32NextW(snap, &mut e).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    out
}

/// `(pid, full exe path)` of every running process whose image file name is `exe_name` (e.g. `Tai.exe`,
/// case-insensitive). Processes whose path cannot be read are skipped.
pub fn processes_named(exe_name: &str) -> Vec<(u32, String)> {
    let mut pids = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return Vec::new();
        };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap, &mut e).is_ok() {
            loop {
                let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                if String::from_utf16_lossy(&e.szExeFile[..n]).eq_ignore_ascii_case(exe_name) {
                    pids.push(e.th32ProcessID);
                }
                if Process32NextW(snap, &mut e).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    pids.into_iter().filter_map(|pid| process_path(pid).map(|p| (pid, p))).collect()
}

/// UI language of Windows for this user, as a language id (0x0804 = Chinese, simplified).
pub fn ui_langid() -> u16 {
    unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() }
}

/// Decode bytes in the console's OEM code page (what console tools write to a pipe). Lossy on failure.
pub fn decode_oem(bytes: &[u8]) -> String {
    use windows::Win32::Globalization::{MultiByteToWideChar, CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS};
    if bytes.is_empty() || bytes.len() > i32::MAX as usize {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    unsafe {
        let n = MultiByteToWideChar(CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), bytes, None);
        if n <= 0 {
            return String::from_utf8_lossy(bytes).into_owned();
        }
        let mut buf = vec![0u16; n as usize];
        let m = MultiByteToWideChar(CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), bytes, Some(&mut buf));
        String::from_utf16_lossy(&buf[..m.max(0) as usize])
    }
}

/// Root paths (`C:\`) of the fixed (local hard disk) drives.
pub fn fixed_drives() -> Vec<String> {
    use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    const DRIVE_FIXED: u32 = 3;
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| format!("{}:\\", (b'A' + i) as char))
        .filter(|root| {
            let w = to_wide(root);
            unsafe { GetDriveTypeW(PCWSTR(w.as_ptr())) == DRIVE_FIXED }
        })
        .collect()
}

/// Milliseconds since the last keyboard/mouse input in this session.
pub fn idle_millis() -> u64 {
    unsafe {
        let mut li = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        if !GetLastInputInfo(&mut li).as_bool() {
            return 0;
        }
        // dwTime is a 32-bit tick count; compare in the 32-bit domain to survive wrap-around.
        let now = GetTickCount64() as u32;
        now.wrapping_sub(li.dwTime) as u64
    }
}

/// Milliseconds since boot (monotonic), for [`crate::session::PadWatch`].
pub fn tick_millis() -> u64 {
    unsafe { GetTickCount64() }
}

/// XInput state of a controller slot (0–3), None when no controller is connected there.
pub fn gamepad_state(slot: u32) -> Option<PadState> {
    use windows::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE};
    let mut st = XINPUT_STATE::default();
    // ERROR_SUCCESS = 0; ERROR_DEVICE_NOT_CONNECTED otherwise.
    let ok = unsafe { XInputGetState(slot, &mut st) } == 0;
    let g = st.Gamepad;
    ok.then_some(PadState {
        buttons: g.wButtons.0,
        triggers: [g.bLeftTrigger, g.bRightTrigger],
        sticks: [(g.sThumbLX, g.sThumbLY), (g.sThumbRX, g.sThumbRY)],
    })
}

/// True while a Direct3D exclusive full-screen app (a game) runs. Only `QUNS_RUNNING_D3D_FULL_SCREEN`: the broader
/// `QUNS_BUSY` (any full-screen window, presentations) would keep away detection off far too often.
pub fn is_d3d_fullscreen() -> bool {
    use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN};
    unsafe { SHQueryUserNotificationState() }.is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN)
}

/// True when the current session shows the lock screen.
pub fn is_session_locked() -> bool {
    unsafe {
        let mut buf = PWSTR::null();
        let mut bytes = 0u32;
        if WTSQuerySessionInformationW(None, WTS_CURRENT_SESSION, WTSSessionInfoEx, &mut buf, &mut bytes).is_err()
            || buf.is_null()
        {
            return false;
        }
        let info = &*(buf.0 as *const WTSINFOEXW);
        let locked = info.Level == 1 && info.Data.WTSInfoExLevel1.SessionFlags == WTS_SESSIONSTATE_LOCK as i32;
        WTSFreeMemory(buf.0 as *mut c_void);
        locked
    }
}

/// Audio output peak meter for "is something playing" checks (video, music).
pub struct AudioMeter {
    meter: Option<windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation>,
}

impl AudioMeter {
    /// Must be created on a thread that called [`com_init`].
    pub fn new() -> Self {
        Self { meter: Self::open().ok() }
    }

    fn open() -> windows::core::Result<windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation> {
        use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
        use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
        unsafe {
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let dev = en.GetDefaultAudioEndpoint(eRender, eConsole)?;
            dev.Activate(CLSCTX_ALL, None)
        }
    }

    pub fn is_playing(&mut self) -> bool {
        if self.meter.is_none() {
            self.meter = Self::open().ok();
        }
        let Some(m) = &self.meter else { return false };
        match unsafe { m.GetPeakValue() } {
            Ok(v) => v > 0.0001,
            Err(_) => {
                // Default device changed or went away; reopen next time.
                self.meter = None;
                false
            }
        }
    }
}

impl Default for AudioMeter {
    fn default() -> Self {
        Self::new()
    }
}

/// A `REG_SZ` / `REG_DWORD` value under `HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows NT\CurrentVersion`.
fn nt_version_value(name: &str) -> Option<String> {
    machine_value("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", name)
}

/// The id Windows got when it was installed; "" when it cannot be read.
pub fn machine_guid() -> String {
    machine_value("SOFTWARE\\Microsoft\\Cryptography", "MachineGuid").unwrap_or_default()
}

/// The name of this computer; "" when Windows does not tell.
pub fn computer_name() -> String {
    use windows::Win32::System::SystemInformation::{ComputerNamePhysicalDnsHostname, GetComputerNameExW};
    let mut buf = [0u16; 256];
    let mut len = buf.len() as u32;
    match unsafe { GetComputerNameExW(ComputerNamePhysicalDnsHostname, Some(PWSTR(buf.as_mut_ptr())), &mut len) } {
        Ok(()) => String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())]),
        Err(_) => String::new(),
    }
}

/// Free space for this user on the drive of the folder `dir`.
pub fn free_bytes(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let w: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0u64;
    unsafe { GetDiskFreeSpaceExW(PCWSTR(w.as_ptr()), Some(&mut free), None, None) }.ok()?;
    Some(free)
}

/// A `REG_SZ` / `REG_DWORD` value under `HKEY_LOCAL_MACHINE`.
fn machine_value(key: &str, name: &str) -> Option<String> {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ};
    let key: Vec<u16> = format!("{key}\0").encode_utf16().collect();
    let val: Vec<u16> = format!("{name}\0").encode_utf16().collect();
    unsafe {
        let mut buf = [0u16; 256];
        let mut len = (buf.len() * 2) as u32;
        if RegGetValueW(HKEY_LOCAL_MACHINE, PCWSTR(key.as_ptr()), PCWSTR(val.as_ptr()), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut c_void), Some(&mut len)).is_ok() {
            let n = (len as usize / 2).min(buf.len());
            return Some(String::from_utf16_lossy(&buf[..n]).trim_end_matches('\0').to_string());
        }
        let mut dw = 0u32;
        let mut len = 4u32;
        if RegGetValueW(HKEY_LOCAL_MACHINE, PCWSTR(key.as_ptr()), PCWSTR(val.as_ptr()), RRF_RT_REG_DWORD, None, Some(&mut dw as *mut u32 as *mut c_void), Some(&mut len)).is_ok() {
            return Some(dw.to_string());
        }
    }
    None
}

/// `Windows 11 Home China 24H2 (build 26100.4061)`. The registry still says "Windows 10" on Windows 11; the build
/// number (>= 22000) decides.
pub fn os_version() -> String {
    let product = nt_version_value("ProductName").unwrap_or_else(|| "Windows".into());
    let build = nt_version_value("CurrentBuildNumber").or_else(|| nt_version_value("CurrentBuild")).unwrap_or_default();
    let product = if build.parse::<u32>().is_ok_and(|b| b >= 22000) { product.replacen("Windows 10", "Windows 11", 1) } else { product };
    let display = nt_version_value("DisplayVersion").or_else(|| nt_version_value("ReleaseId")).unwrap_or_default();
    let ubr = nt_version_value("UBR").map(|u| format!(".{u}")).unwrap_or_default();
    let arch = std::env::consts::ARCH;
    format!("{product} {display} (build {build}{ubr}, {arch})").replace("  ", " ")
}

/// Ask Windows to start Tai again (with `args`) after a crash or a hang it ended; Windows only does so for a process
/// that ran for 60 s. Not after an update or a reboot: that is the autostart entry's job.
pub fn register_restart(args: &str) -> windows::core::Result<()> {
    use windows::Win32::System::Recovery::{RegisterApplicationRestart, RESTART_NO_PATCH, RESTART_NO_REBOOT};
    unsafe { RegisterApplicationRestart(&windows::core::HSTRING::from(args), RESTART_NO_PATCH | RESTART_NO_REBOOT) }
}

/// How a program started by [`run_as_admin`] went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdminRun {
    /// It ended with this exit code.
    Exit(u32),
    /// The user said no, or closed the question of Windows.
    Declined,
    /// It did not start, or did not end in time.
    Failed,
}

/// Start a program of the Windows system folder without a window, as administrator: Windows asks the user, over the
/// window `owner`. Waits for its end, at most `max`. Call it on a thread of its own.
pub fn run_as_admin(owner: isize, program: &str, args: &str, max: std::time::Duration) -> AdminRun {
    use windows::core::{w, HSTRING};
    use windows::Win32::Foundation::{ERROR_CANCELLED, WAIT_OBJECT_0};
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
    use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
    let mut dir = [0u16; MAX_PATH as usize];
    let n = unsafe { GetSystemDirectoryW(Some(&mut dir)) } as usize;
    if n == 0 || n >= dir.len() {
        return AdminRun::Failed;
    }
    // The full path: a program with the same name in another folder must never get these rights.
    let file = HSTRING::from(format!(r"{}\{program}", String::from_utf16_lossy(&dir[..n])));
    let args = HSTRING::from(args);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        hwnd: HWND(owner as *mut c_void),
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // ShellExecuteEx can hand the start over to shell extensions, which need COM.
    let started = unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok();
        let r = ShellExecuteExW(&mut info);
        if com {
            CoUninitialize();
        }
        r
    };
    if let Err(e) = started {
        if e.code() == ERROR_CANCELLED.to_hresult() {
            return AdminRun::Declined;
        }
        log::warn!("{program} as administrator: {e}");
        return AdminRun::Failed;
    }
    if info.hProcess.is_invalid() {
        return AdminRun::Failed;
    }
    let mut code = 0;
    let ended = unsafe {
        let ended = WaitForSingleObject(info.hProcess, max.as_millis() as u32) == WAIT_OBJECT_0
            && GetExitCodeProcess(info.hProcess, &mut code).is_ok();
        let _ = CloseHandle(info.hProcess);
        ended
    };
    if ended { AdminRun::Exit(code) } else { AdminRun::Failed }
}

/// Whether this window is the one the user works in.
pub fn is_in_front(window: isize) -> bool {
    unsafe { GetForegroundWindow().0 as isize == window }
}

/// Windows is shutting down, or the user is signing out.
pub fn shutting_down() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SHUTTINGDOWN};
    unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 }
}

/// Undo [`register_restart`] before a deliberate exit.
pub fn unregister_restart() {
    let _ = unsafe { windows::Win32::System::Recovery::UnregisterApplicationRestart() };
}

/// Where the tray icon is drawn. Any change (scaling, resolution, Explorer restarted) means the icon has to be set
/// again, or Windows keeps showing a stretched copy (#206).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaskbarDisplay {
    taskbar: isize,
    dpi: u32,
    screen: (i32, i32),
}

impl TaskbarDisplay {
    /// None while there is no taskbar (Explorer not started yet, or restarting).
    pub fn current() -> Option<Self> {
        use windows::Win32::UI::HiDpi::GetDpiForWindow;
        use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
        unsafe {
            let taskbar = FindWindowW(windows::core::w!("Shell_TrayWnd"), None).ok()?;
            let dpi = GetDpiForWindow(taskbar);
            (dpi > 0).then(|| Self { taskbar: taskbar.0 as isize, dpi, screen: (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) })
        }
    }

    /// Side of the small icon at the taskbar's scaling, in pixels (16 at 100 %, 32 at 200 %).
    pub fn icon_size(&self) -> u32 {
        small_icon_size(self.dpi)
    }
}

fn small_icon_size(dpi: u32) -> u32 {
    use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
    use windows::Win32::UI::WindowsAndMessaging::SM_CXSMICON;
    unsafe { GetSystemMetricsForDpi(SM_CXSMICON, dpi) }.max(16) as u32
}

/// A modal error box (works before any window exists).
pub fn error_box(title: &str, text: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK, MB_SETFOREGROUND};
    let t: Vec<u16> = format!("{text}\0").encode_utf16().collect();
    let c: Vec<u16> = format!("{title}\0").encode_utf16().collect();
    unsafe {
        MessageBoxW(None, PCWSTR(t.as_ptr()), PCWSTR(c.as_ptr()), MB_OK | MB_ICONERROR | MB_SETFOREGROUND);
    }
}

/// Give this process an explicit AppUserModelID, the one its notifications are sent under. Call before any window.
pub fn set_app_id(id: &str) -> windows::core::Result<()> {
    use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
    unsafe { SetCurrentProcessExplicitAppUserModelID(&windows::core::HSTRING::from(id)) }
}

fn app_id_key(id: &str) -> windows::core::HSTRING {
    format!(r"Software\Classes\AppUserModelId\{id}").into()
}

/// Register the name and icon shown on this AppUserModelID's notifications (HKCU). Windows drops notifications of an
/// unknown id, and without the installer (portable, Scoop) no start menu shortcut makes it known.
pub fn register_app_id(id: &str, name: &str, icon: &Path) -> windows::core::Result<()> {
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
    let key = app_id_key(id);
    for (value, text) in [("DisplayName", HSTRING::from(name)), ("IconUri", HSTRING::from(icon.as_os_str()))] {
        // The size includes the terminating NUL.
        let size = (text.len() as u32 + 1) * 2;
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &key, &HSTRING::from(value), REG_SZ.0, Some(text.as_ptr().cast()), size).ok()? };
    }
    Ok(())
}

fn toast(title: &str, body: &str) -> windows::core::Result<windows::UI::Notifications::ToastNotification> {
    use windows::core::{h, HSTRING};
    use windows::UI::Notifications::{ToastNotification, ToastNotificationManager, ToastTemplateType};
    let xml = ToastNotificationManager::GetTemplateContent(ToastTemplateType::ToastText02)?;
    let slots = xml.GetElementsByTagName(h!("text"))?;
    for (i, text) in [title, body].into_iter().enumerate() {
        slots.Item(i as u32)?.AppendChild(&xml.CreateTextNode(&HSTRING::from(text))?)?;
    }
    ToastNotification::CreateToastNotification(&xml)
}

/// Show a Windows notification under a registered AppUserModelID. Windows drops it without an error when notifications
/// are switched off, see [`toasts_blocked`].
pub fn show_toast(id: &str, title: &str, body: &str) -> windows::core::Result<()> {
    use windows::UI::Notifications::ToastNotificationManager;
    com_init();
    ToastNotificationManager::CreateToastNotifierWithId(&windows::core::HSTRING::from(id))?.Show(&toast(title, body)?)
}

/// Notifications are switched off in the Windows settings, for everything or for this registered AppUserModelID.
/// false when Windows does not say.
pub fn toasts_blocked(id: &str) -> bool {
    use windows::UI::Notifications::{NotificationSetting, ToastNotificationManager};
    com_init();
    ToastNotificationManager::CreateToastNotifierWithId(&windows::core::HSTRING::from(id))
        .and_then(|n| n.Setting())
        .is_ok_and(|s| s != NotificationSetting::Enabled)
}

/// Initialize COM (multithreaded) for the current thread.
pub fn com_init() {
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

/// Extract the executable's icon as a 64x64 RGBA PNG. Returns false when there is no icon.
pub fn extract_icon_png(exe_path: &str, out: &Path) -> bool {
    unsafe {
        let mut name = [0u16; MAX_PATH as usize];
        let w: Vec<u16> = exe_path.encode_utf16().collect();
        if w.len() >= name.len() {
            return false;
        }
        name[..w.len()].copy_from_slice(&w);
        let mut icons = [HICON::default(); 1];
        let n = PrivateExtractIconsW(&name, 0, 64, 64, Some(&mut icons), None, 0);
        if n == 0 || n == u32::MAX || icons[0].is_invalid() {
            return false;
        }
        let ok = icon_to_png(icons[0], out);
        let _ = DestroyIcon(icons[0]);
        ok
    }
}

unsafe fn icon_to_png(icon: HICON, out: &Path) -> bool {
    let mut ii = ICONINFO::default();
    if GetIconInfo(icon, &mut ii).is_err() {
        return false;
    }
    let result = (|| {
        if ii.hbmColor.is_invalid() {
            return None;
        }
        let mut bm = BITMAP::default();
        if GetObjectW(HGDIOBJ(ii.hbmColor.0), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut c_void)) == 0 {
            return None;
        }
        let (w, h) = (bm.bmWidth, bm.bmHeight);
        if w <= 0 || h <= 0 {
            return None;
        }
        let dc = CreateCompatibleDC(None);
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut px = vec![0u8; (w * h * 4) as usize];
        let old = SelectObject(dc, HGDIOBJ(ii.hbmColor.0));
        let lines = GetDIBits(dc, ii.hbmColor, 0, h as u32, Some(px.as_mut_ptr() as *mut c_void), &mut bmi, DIB_RGB_COLORS);
        SelectObject(dc, old);
        let _ = DeleteDC(dc);
        if lines == 0 {
            return None;
        }
        // BGRA -> RGBA. Icons without alpha (all zero) are made opaque.
        let has_alpha = px.chunks_exact(4).any(|p| p[3] != 0);
        for p in px.chunks_exact_mut(4) {
            p.swap(0, 2);
            if !has_alpha {
                p[3] = 255;
            }
        }
        Some((w as u32, h as u32, px))
    })();
    let _ = DeleteObject(HGDIOBJ(ii.hbmColor.0));
    let _ = DeleteObject(HGDIOBJ(ii.hbmMask.0));
    let Some((w, h, px)) = result else { return false };
    write_png(out, w, h, &px).is_ok()
}

fn write_png(path: &Path, w: u32, h: u32, rgba: &[u8]) -> anyhow::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let f = std::fs::File::create(path)?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(rgba)?;
    Ok(())
}

#[allow(dead_code)]
fn _assert_handle_send(_: HANDLE) {}

// ------------------------------------------------------------------ 系统托盘气泡（"通知"形式的提醒）

/// 一条 Windows 系统通知：`Shell_NotifyIconW` 的 info 气泡（Win10/11 会渲染成 toast 并进通知中心）。
///
/// 为了弹它需要注册一个托盘图标，所以这里注册的是**不带图标、不带回调消息**的匿名条目（用 GUID 标识），
/// `Drop` 时立刻注销 —— 任务栏不会多出可见图标。注册失败（组策略禁用通知、shell 还没起来）返回 `None`，
/// 调用方应退回自己的置顶横幅，绝不影响统计。
pub struct Balloon {
    hwnd: windows::Win32::Foundation::HWND,
    guid: windows::core::GUID,
}

// SAFETY: 这里的 `HWND` 只是一个标识值（我们从不解引用它，只把它填进 `NOTIFYICONDATAW.hWnd`），
// 而 `Shell_NotifyIconW` 本身允许从任意线程调用。整个进程里只有提醒工作线程持有它，
// `Drop`（注销条目）也只发生在那条线程上，所以把它 move 进线程是安全的。
unsafe impl Send for Balloon {}

/// 把字符串按 UTF-16 写进定长缓冲区（留好结尾的 0，超长就截断）。
fn utf16_into(src: &str, dst: &mut [u16]) {
    let mut it = src.encode_utf16();
    for d in dst.iter_mut() {
        match it.next() {
            Some(c) => *d = c,
            None => break,
        }
    }
}

impl Balloon {
    /// `hwnd` = 宿主窗口句柄（`WebviewWindow::hwnd()` 的值），`guid` = 本进程内固定的 16 字节。
    pub fn register(hwnd: isize, guid: [u8; 16]) -> Option<Self> {
        use windows::Win32::UI::Shell::{
            NIF_GUID, NIF_TIP, NOTIFYICONDATAW, NOTIFYICON_VERSION_4, NIM_ADD, Shell_NotifyIconW,
        };
        let h = windows::Win32::Foundation::HWND(hwnd as *mut c_void);
        let guid = windows::core::GUID::from_u128(u128::from_le_bytes(guid));
        let mut d = NOTIFYICONDATAW::default();
        d.cbSize = core::mem::size_of::<NOTIFYICONDATAW>() as u32;
        d.hWnd = h;
        d.guidItem = guid;
        d.uFlags = NIF_GUID | NIF_TIP;
        utf16_into("Tai", &mut d.szTip);
        d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        if !unsafe { Shell_NotifyIconW(NIM_ADD, &d) }.as_bool() {
            log::debug!("balloon: register failed (notifications disabled?)");
            return None;
        }
        Some(Self { hwnd: h, guid })
    }

    /// 发出气泡。`false` = 系统没接（未注册成功 / 通知被关闭），调用方退回横幅。
    pub fn show(&self, title: &str, body: &str) -> bool {
        use windows::Win32::UI::Shell::{
            NIF_GUID, NIF_INFO, NIIF_INFO, NOTIFYICONDATAW, NOTIFYICON_VERSION_4, NIM_MODIFY, Shell_NotifyIconW,
        };
        let mut d = NOTIFYICONDATAW::default();
        d.cbSize = core::mem::size_of::<NOTIFYICONDATAW>() as u32;
        d.hWnd = self.hwnd;
        d.guidItem = self.guid;
        d.uFlags = NIF_GUID | NIF_INFO;
        utf16_into(title, &mut d.szInfoTitle);
        utf16_into(body, &mut d.szInfo);
        d.dwInfoFlags = NIIF_INFO;
        d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        let ok = unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) }.as_bool();
        if !ok {
            log::debug!("balloon: Shell_NotifyIconW(NIM_MODIFY) refused");
        }
        ok
    }
}

impl Drop for Balloon {
    fn drop(&mut self) {
        use windows::Win32::UI::Shell::{NIF_GUID, NOTIFYICONDATAW, NIM_DELETE, Shell_NotifyIconW};
        let mut d = NOTIFYICONDATAW::default();
        d.cbSize = core::mem::size_of::<NOTIFYICONDATAW>() as u32;
        d.hWnd = self.hwnd;
        d.guidItem = self.guid;
        d.uFlags = NIF_GUID;
        let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &d) }.as_bool();
    }
}

// ------------------------------------------------------------------ 键盘节奏（连续打字提醒用）

/// 连续打字提醒需要的全部信息：**上次按键的时刻**和**按了多少次**。
///
/// 低级钩子回调里只看 `WM_KEYDOWN` 的消息号和"是不是松键"标志位，**不读 `vkCode`** ——
/// 也就是说程序自始至终不知道用户按了哪个键，只数节奏。
#[derive(Debug, Default)]
pub struct KeyStats {
    /// `GetTickCount64` 毫秒；0 = 这条线程还没见过按键。
    last_key: std::sync::atomic::AtomicU64,
    keys: std::sync::atomic::AtomicU64,
    /// 钩子是否真的挂上了（没挂上时提醒逻辑必须放弃"打字"这条规则，而不是当成一直闲着）。
    watching: std::sync::atomic::AtomicBool,
}

impl KeyStats {
    fn note(&self, ms: u64) {
        use std::sync::atomic::Ordering::Relaxed;
        self.last_key.store(ms, Relaxed);
        self.keys.fetch_add(1, Relaxed);
    }
    /// 最近一次按键的 `GetTickCount64` 毫秒（0 = 从没按过 / 钩子刚挂上）。
    pub fn last_key_ms(&self) -> u64 {
        use std::sync::atomic::Ordering::Relaxed;
        self.last_key.load(Relaxed)
    }
    /// 累计按键次数（只增不减，调用方自己算差值）。
    pub fn keys(&self) -> u64 {
        use std::sync::atomic::Ordering::Relaxed;
        self.keys.load(Relaxed)
    }
    pub fn is_watching(&self) -> bool {
        use std::sync::atomic::Ordering::Relaxed;
        self.watching.load(Relaxed)
    }
}

/// 进程内唯一的一份按键计数：钩子线程写，跟踪线程读（`SetWindowsHookEx` 传不了用户参数，只能走静态）。
pub fn key_stats() -> &'static KeyStats {
    use std::sync::OnceLock;
    static S: OnceLock<KeyStats> = OnceLock::new();
    S.get_or_init(KeyStats::default)
}

unsafe extern "system" fn key_proc(
    code: i32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::{CallNextHookEx, WM_KEYDOWN, WM_SYSKEYDOWN};
    if code >= 0 {
        let msg = wparam.0 as u32;
        // nCode>=0 时 lParam 一定指向 KBDLLHOOKSTRUCT；这里只确认指针有效，绝不读 vkCode —— 我们只要节奏，不想知道按了什么键。
        let valid = !(lparam.0 as *const core::ffi::c_void).is_null();
        if valid && (msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN) {
            key_stats().note(GetTickCount64());
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

/// 挂/摘 `WH_KEYBOARD_LL` 的线程。开着"连续打字"这条提醒才启动，关掉就摘钩子。
pub struct KeyWatch {
    tid: u32,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl KeyWatch {
    /// 启动失败（安全软件拦钩子、桌面切换中、非 Windows）返回 `None`，"连续打字"这条规则会自动停用。
    pub fn start() -> Option<Self> {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = stop.clone();
        let (tx, rx) = std::sync::mpsc::channel::<(u32, bool)>();
        let thread = std::thread::Builder::new()
            .name("tai-keys".into())
            .spawn(move || {
                let tid = unsafe { windows::Win32::System::Threading::GetCurrentThreadId() };
                let ok = unsafe {
                    use windows::Win32::UI::WindowsAndMessaging::{
                        GetMessageW, SetWindowsHookExW, UnhookWindowsHookEx, HOOKPROC, MSG, WH_KEYBOARD_LL,
                    };
                    let proc: HOOKPROC = Some(key_proc);
                    match SetWindowsHookExW(WH_KEYBOARD_LL, proc, None, 0) {
                        Ok(hook) => {
                            key_stats().watching.store(true, Ordering::Relaxed);
                            let _ = tx.send((tid, true));
                            log::info!("typing hook installed");
                            let mut msg = MSG::default();
                            // WM_QUIT（stop() 发来）或出错时 GetMessageW 返回 0，循环结束。
                            while !stop2.load(Ordering::Relaxed) && GetMessageW(&mut msg, None, 0, 0).as_bool() {}
                            key_stats().watching.store(false, Ordering::Relaxed);
                            let _ = UnhookWindowsHookEx(hook);
                            log::info!("typing hook removed");
                            true
                        }
                        Err(e) => {
                            log::warn!("keyboard hook refused: {e}");
                            false
                        }
                    }
                };
                if !ok {
                    let _ = tx.send((tid, false));
                }
            })
            .ok()?;
        let (tid, hooked) = rx.recv().ok()?;
        if !hooked {
            let _ = thread.join();
            return None;
        }
        Some(Self { tid, stop, thread: Some(thread) })
    }

    pub fn stop(&mut self) {
        use std::sync::atomic::Ordering;
        self.stop.store(true, Ordering::SeqCst);
        unsafe {
            use windows::Win32::Foundation::{LPARAM, WPARAM};
            use windows::Win32::UI::WindowsAndMessaging::WM_QUIT;
            let _ = windows::Win32::UI::WindowsAndMessaging::PostThreadMessageW(self.tid, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }
}

impl Drop for KeyWatch {
    fn drop(&mut self) {
        self.stop();
    }
}

/// 系统启动以来的毫秒数（和按键时间戳同一时基，差值就是间隔）。
pub fn tick_ms() -> u64 {
    unsafe { GetTickCount64() }
}

/// 鼠标当前位置（物理像素）；取不到时返回 `None`（跟随鼠标的提醒退回锚点定位）。
pub fn cursor_pos() -> Option<(i32, i32)> {
    unsafe {
        use windows::Win32::Foundation::POINT;
        use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
        let mut p = POINT::default();
        GetCursorPos(&mut p).ok().map(|_| (p.x, p.y))
    }
}

/// 主显示器工作区（已扣掉任务栏），物理像素 `(left, top, right, bottom)`。
pub fn work_area() -> Option<(i32, i32, i32, i32)> {
    unsafe {
        use windows::Win32::Foundation::RECT;
        use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};
        let mut r = RECT::default();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut r as *mut _ as *mut c_void), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).ok()?;
        if r.right <= r.left || r.bottom <= r.top {
            None
        } else {
            Some((r.left, r.top, r.right, r.bottom))
        }
    }
}

/// 横幅窗口不该抢焦点：加上 `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW`（后者让它不进任务栏/Alt-Tab），
/// 并按 `SW_SHOWNOACTIVATE` 显示。`on = false` 时把 NOACTIVATE 摘掉（遮罩要能接键盘）。
pub fn no_activate(hwnd: isize, on: bool) {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, ShowWindow, GWL_EXSTYLE, SW_SHOWNOACTIVATE, SW_SHOW, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW,
    };
    if hwnd == 0 {
        return;
    }
    let h = HWND(hwnd as *mut c_void);
    unsafe {
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        let want = if on { ex | (WS_EX_NOACTIVATE.0 as isize) | (WS_EX_TOOLWINDOW.0 as isize) } else { ex & !(WS_EX_NOACTIVATE.0 as isize) };
        if want != ex {
            SetWindowLongPtrW(h, GWL_EXSTYLE, want);
        }
        let _ = ShowWindow(h, if on { SW_SHOWNOACTIVATE } else { SW_SHOW });
    }
}

/// 响一声。`sound` = `chime` / `soft` / `custom`（`file` 存在时用文件，否则退回 chime），其它值静音。
/// `PlaySoundW` 本身是异步 + 失败无害，声音放不出来也不影响提醒显示。
pub fn ring(sound: &str, file: &str) {
    use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_FILENAME};
    let custom = sound == "custom" && !file.is_empty() && Path::new(file).is_file();
    let name: Vec<u16> = if custom {
        file.encode_utf16().chain(std::iter::once(0)).collect()
    } else if sound == "soft" {
        "SystemAsterisk".encode_utf16().chain(std::iter::once(0)).collect()
    } else if sound == "chime" {
        "SystemExclamation".encode_utf16().chain(std::iter::once(0)).collect()
    } else {
        return;
    };
    let flags = if custom { SND_FILENAME | SND_ASYNC } else { SND_ALIAS | SND_ASYNC };
    unsafe {
        let _ = PlaySoundW(PCWSTR(name.as_ptr()), None, flags);
    }
}

// ------------------------------------------------------------------ 摄像头（在座检测）
//
// 走 Media Foundation 的 `IMFSourceReader`：系统自带 MJPG/H264 解码与颜色转换，是这台机器上唯一
// 不需要第三方依赖的路子。
//
// 关于 `0xC00D36B4`（`MF_E_INVALIDMEDIATYPE`，「为此媒体类型指定的数据无效、不一致或不受此对象的支持」）：
// 只填了 `MF_MT_MAJOR_TYPE` + `MF_MT_SUBTYPE` 的「裸类型」在不少 UVC 驱动上会被直接打回——它们要求
// 完整的类型（帧尺寸、stride、交织方式都在里面）。所以这里的顺序是：
// 先把设备自己报的**原生类型**原样设上去（属性齐全，几乎不会被打回），再以它为模板换掉 subtype 请求 RGB32，
// 让源读取器自己去挂转换器；如果系统真的转不出 RGB32（比如只有 H264 的 Windows Hello 摄像头），
// 就干脆按原生格式取帧，在本模块里自己转成 RGBA。三步都不行才报错，并且把试过的格式和 HRESULT 一起说出来。

/// 一种像素格式（设备的原生类型，或用户强制指定的目标格式）。
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Format {
    pub width: u32,
    pub height: u32,
    /// 四字码，如 `MJPG` / `NV12` / `YUY2` / `RGB32`。认不出来的用 GUID 十六进制表示。
    pub fourcc: String,
}

impl Format {
    pub fn label(&self) -> String {
        format!("{}×{} {}", self.width, self.height, self.fourcc)
    }
}

/// 一台摄像头。`link` 是它在系统里的稳定标识（拔掉别的摄像头时，`index` 会变，link 不会）。
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub index: usize,
    pub name: String,
    pub link: String,
    /// 支持的格式。`camera_devices(false)` 时为空（不开设备，快）。
    pub formats: Vec<Format>,
}

/// 打开哪一台、要什么格式：全部来自配置，纯数据，方便复现与测试。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Target {
    /// symbolic link；空 = 按 `index` 取。
    pub link: String,
    /// 第几个设备（0 = 系统默认）。
    pub index: i32,
    /// 强制像素格式（如 `NV12`）；空 = 自动挑。
    pub format: String,
    /// 自动挑选时宽度不超过这个值（0 = 不限）。
    pub max_w: u32,
}

/// 我们自己能读的像素族。
#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Rgb32,
    Rgb24,
    Yuy2,
    Uyvy,
    Nv12,
    Nv21,
    Other,
}

impl Kind {
    fn of(fourcc: &str) -> Option<Self> {
        Some(match fourcc.to_ascii_uppercase().as_str() {
            "RGB32" | "XRGB" => Kind::Rgb32,
            "RGB24" => Kind::Rgb24,
            "YUY2" | "YUYV" => Kind::Yuy2,
            "UYVY" => Kind::Uyvy,
            "NV12" => Kind::Nv12,
            "NV21" => Kind::Nv21,
            _ => return None,
        })
    }

    /// 挑格式时的代价排序：能直接读的优先，压缩格式要靠系统解码器所以往后放。
    fn cost(self) -> u8 {
        match self {
            Kind::Rgb32 => 0,
            Kind::Rgb24 => 1,
            Kind::Nv12 | Kind::Nv21 => 2,
            Kind::Yuy2 | Kind::Uyvy => 3,
            Kind::Other => 6,
        }
    }

    fn of_fourcc(fourcc: &str) -> u8 {
        match Self::of(fourcc) {
            Some(k) => k.cost(),
            None => match fourcc.to_ascii_uppercase().as_str() {
                "MJPG" => 4,
                "H264" | "H265" | "HEVC" => 5,
                _ => 7,
            },
        }
    }
}

/// 一台已打开的摄像头。只在创建它的线程里使用（COM 对象不跨线程传递）。
pub struct Camera {
    reader: windows::Win32::Media::MediaFoundation::IMFSourceReader,
    // 源必须跟着 reader 一起活着，所以存下来（Drop 时 Shutdown）。
    source: windows::Win32::Media::MediaFoundation::IMFMediaSource,
    device: String,
    /// 一句话说清现在是怎么取到画面的，设置页直接显示。
    mode: String,
    width: u32,
    height: u32,
    kind: Kind,
}

/// Media Foundation 只需在进程里初始化一次。
fn mf_init() {
    use std::sync::Once;
    static ON: Once = Once::new();
    ON.call_once(|| unsafe {
        use windows::Win32::Media::MediaFoundation::{MFStartup, MF_VERSION};
        if let Err(e) = MFStartup(MF_VERSION, 0) {
            log::warn!("MFStartup failed: {e}");
        }
    });
}

/// 视频流的固定索引（`MF_SOURCE_READER_FIRST_VIDEO_STREAM` = -4，按 DWORD 传参）。
const FIRST_VIDEO_STREAM: u32 = windows::Win32::Media::MediaFoundation::MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

/// 设备枚举用的属性集：只列视频捕获设备。
fn video_source_attrs() -> windows::core::Result<windows::Win32::Media::MediaFoundation::IMFAttributes> {
    use windows::Win32::Media::MediaFoundation::{
        MFCreateAttributes, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID, IMFAttributes,
    };
    unsafe {
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 1)?;
        let attrs = attrs.ok_or_else(|| windows::core::Error::from_win32())?;
        attrs.SetGUID(
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE as *const _,
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID as *const _,
        )?;
        Ok(attrs)
    }
}

/// HRESULT 的十六进制写法（用户会照着它去搜，必须原样出现在错误里）。
fn hex(e: &windows::core::Error) -> String {
    format!("{:#010X}", e.code().0 as u32)
}

/// 常见错误码 → 该做什么。宁可少说，也不要编一个不相干的解释。
fn hint_of(e: &windows::core::Error) -> &'static str {
    match e.code().0 as u32 {
        0xC00D_36B4 => "驱动或解码器不接受这个像素类型（多半是要求的格式它给不出）",
        0xC00D_36B5 => "设备此刻不肯改格式（正被别的程序用着）",
        0xC00D_36B9 => "设备没有报告任何可用媒体类型",
        0xC00D_36B0 => "Media Foundation 没初始化",
        0xC00D_36B6 => "还没设过格式就在读画面",
        0x8007_0005 => "被别的程序占用，或系统「隐私和安全 › 摄像头」里没允许桌面应用访问",
        0x8007_0490 => "设备已经不在了（拔掉了？）",
        _ => "",
    }
}

/// 统一成「在哪一步失败 + 原始错误码 + 一句该怎么办」。
fn fail(step: &str, e: windows::core::Error) -> String {
    let h = hint_of(&e);
    if h.is_empty() {
        format!("{step}失败：{e}（{code}）", code = hex(&e))
    } else {
        format!("{step}失败：{e}（{code}：{h}）", code = hex(&e))
    }
}

/// 常用 subtype 的 GUID → 四字码。`RGB32` / `RGB24` 沿用旧 `MEDIASUBTYPE_*` 的编号（`data1 = 0x16`），
/// 根本读不出四字码，必须按 GUID 认；否则会被当成未知格式而白白放弃。
fn known_guid(fourcc: &str) -> Option<windows::core::GUID> {
    use windows::Win32::Media::MediaFoundation as mf;
    Some(match fourcc {
        "RGB32" => mf::MFVideoFormat_RGB32,
        "RGB24" => mf::MFVideoFormat_RGB24,
        "NV12" => mf::MFVideoFormat_NV12,
        "NV21" => mf::MFVideoFormat_NV21,
        "YUY2" => mf::MFVideoFormat_YUY2,
        "UYVY" => mf::MFVideoFormat_UYVY,
        "I420" => mf::MFVideoFormat_I420,
        "MJPG" => mf::MFVideoFormat_MJPG,
        "H264" => mf::MFVideoFormat_H264,
        "HEVC" => mf::MFVideoFormat_HEVC,
        _ => return None,
    })
}

const KNOWN: [&str; 10] = ["RGB32", "RGB24", "NV12", "NV21", "YUY2", "UYVY", "I420", "MJPG", "H264", "HEVC"];

/// MF 的视频 subtype 大多把四字码直接编在 GUID 的 `data1` 里（小端）；认不出来就回十六进制。
fn fourcc_of(g: &windows::core::GUID) -> String {
    for n in KNOWN {
        if known_guid(n).map_or(false, |k| &k == g) {
            return n.to_string();
        }
    }
    let d = g.data1.to_le_bytes();
    if d.iter().all(|c| c.is_ascii_graphic()) {
        String::from_utf8_lossy(&d).to_ascii_uppercase()
    } else {
        format!("{:08X}", g.data1)
    }
}

/// 一个原生媒体类型的可读信息 + 句柄。
struct Native {
    ty: windows::Win32::Media::MediaFoundation::IMFMediaType,
    info: Format,
}

/// 列出系统里的摄像头。`formats = true` 时会临时打开每台设备读它支持的格式（指示灯可能闪一下）。
pub fn camera_devices(formats: bool) -> Vec<Device> {
    com_init();
    mf_init();
    {
        let Ok(attrs) = video_source_attrs() else { return Vec::new() };
        let Some(list) = activate_list(&attrs) else { return Vec::new() };
        let mut out = Vec::new();
        for (index, a) in list.iter().enumerate() {
            let Some(a) = a else { continue };
            out.push(Device {
                index,
                name: activate_str(a, &windows::Win32::Media::MediaFoundation::MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME),
                link: activate_str(a, &windows::Win32::Media::MediaFoundation::MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK),
                formats: if formats { probe_formats(a) } else { Vec::new() },
            });
        }
        out
    }
}

/// 摄像头名称列表（下标与旧配置的 `DeviceIndex` 一致）。
pub fn camera_names() -> Vec<String> {
    camera_devices(false).into_iter().map(|d| d.name).collect()
}

/// `MFEnumDeviceSources` 的返回（调用方负责 `CoTaskMemFree`，所以包一层返回 Vec 时先复制引用计数）。
fn activate_list(
    attrs: &windows::Win32::Media::MediaFoundation::IMFAttributes,
) -> Option<Vec<Option<windows::Win32::Media::MediaFoundation::IMFActivate>>> {
    use windows::Win32::Media::MediaFoundation::MFEnumDeviceSources;
    unsafe {
        let mut devs: *mut Option<windows::Win32::Media::MediaFoundation::IMFActivate> = std::ptr::null_mut();
        let mut n = 0u32;
        if MFEnumDeviceSources(attrs, &mut devs, &mut n).is_err() || devs.is_null() {
            return None;
        }
        let out = std::slice::from_raw_parts(devs, n as usize).to_vec();
        windows::Win32::System::Com::CoTaskMemFree(Some(devs as *const core::ffi::c_void));
        Some(out)
    }
}

/// 读设备上的一个字符串属性（`IMFActivate` 继承 `IMFAttributes`，windows-rs 不给派生接口生成基类方法，要转一下）。
fn activate_str(activate: &windows::Win32::Media::MediaFoundation::IMFActivate, key: &windows::core::GUID) -> String {
    use windows::core::Interface;
    use windows::Win32::Media::MediaFoundation::IMFAttributes;
    unsafe {
        let Ok(attrs) = activate.cast::<IMFAttributes>() else { return String::new() };
        let mut ptr = PWSTR::null();
        let mut len = 0u32;
        if attrs.GetAllocatedString(key as *const _, &mut ptr, &mut len).is_err() || ptr.is_null() {
            return String::new();
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(ptr.0 as *const u16, len as usize)).trim().to_string();
        windows::Win32::System::Com::CoTaskMemFree(Some(ptr.0 as *const core::ffi::c_void));
        s
    }
}

/// 临时开一下设备只为读原生类型，读完立刻 `Shutdown`：不这样就没法在设置页列出「这台支持哪些格式」。
fn probe_formats(activate: &windows::Win32::Media::MediaFoundation::IMFActivate) -> Vec<Format> {
    use windows::Win32::Media::MediaFoundation::{
        MFCreateAttributes, MFCreateSourceReaderFromMediaSource, IMFAttributes, IMFMediaSource,
        MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING,
    };
    unsafe {
        let Ok(src) = activate.ActivateObject::<IMFMediaSource>() else { return Vec::new() };
        let r = (|| -> windows::core::Result<Vec<Format>> {
            let mut ra: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut ra, 1)?;
            let ra = ra.ok_or_else(windows::core::Error::from_win32)?;
            let _ = ra.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING as *const _, 1);
            let reader = MFCreateSourceReaderFromMediaSource(&src, &ra)?;
            reader.SetStreamSelection(FIRST_VIDEO_STREAM, true)?;
            Ok(natives(&reader).into_iter().map(|n| n.info).collect())
        })();
        let _ = src.Shutdown();
        r.unwrap_or_default()
    }
}

/// 该原生类型的可读描述（拿不到宽高就丢掉）。
fn natives(reader: &windows::Win32::Media::MediaFoundation::IMFSourceReader) -> Vec<Native> {
    use windows::core::Interface;
    use windows::Win32::Media::MediaFoundation::{
        MFMediaType_Video, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, IMFAttributes,
    };
    unsafe {
        let mut out = Vec::new();
        for i in 0..64u32 {
            let Ok(ty) = reader.GetNativeMediaType(FIRST_VIDEO_STREAM, i) else { break };
            let Ok(a) = ty.cast::<IMFAttributes>() else { break };
            let Ok(major) = a.GetGUID(&MF_MT_MAJOR_TYPE as *const _) else { continue };
            if major != MFMediaType_Video {
                continue;
            }
            let Ok(sub) = a.GetGUID(&MF_MT_SUBTYPE as *const _) else { continue };
            let size = a.GetUINT64(&MF_MT_FRAME_SIZE as *const _).unwrap_or(0);
            let (w, h) = ((size >> 32) as u32, (size & 0xffff_ffff) as u32);
            if w == 0 || h == 0 {
                continue;
            }
            out.push(Native { ty, info: Format { width: w, height: h, fourcc: fourcc_of(&sub) } });
        }
        out
    }
}

/// 自动挑格式的顺序：用户点名的最前，然后是装得下的尺寸、便宜的像素格式、接近 640×480 的。
/// 宽度限制排在代价之前：说了「不超过 640」就不该去开 4K。纯函数，CI 里直接测。
fn rank(list: &[Format], t: &Target) -> Vec<usize> {
    let want = t.format.trim().to_ascii_uppercase();
    let mut keyed: Vec<(u8, u8, u8, u8, u32, usize)> = list
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let forced = if want.is_empty() {
                1
            } else if f.fourcc.eq_ignore_ascii_case(&want) {
                0
            } else {
                3
            };
            let fits = if t.max_w == 0 || f.width <= t.max_w { 0 } else { 1 };
            let enough = if f.width >= 320 && f.height >= 240 { 0 } else { 1 };
            let near = (f.width as i64 - 640).unsigned_abs() as u32 + (f.height as i64 - 480).unsigned_abs() as u32;
            (forced, fits, Kind::of_fourcc(&f.fourcc), enough, near, i)
        })
        .collect();
    keyed.sort_unstable();
    keyed.into_iter().map(|k| k.5).collect()
}

impl Camera {
    /// 按 [`Target`] 打开一台摄像头。失败返回可以直接展示给用户的短中文原因（含 HRESULT）。
    pub fn open(t: &Target) -> Result<Self, String> {
        use windows::Win32::Media::MediaFoundation::{
            MFCreateAttributes, MFCreateSourceReaderFromMediaSource, MF_LOW_LATENCY,
            MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, IMFAttributes,
        };
        com_init();
        mf_init();
        let attrs = video_source_attrs().map_err(|e| fail("枚举摄像头", e))?;
        let devs = activate_list(&attrs).ok_or_else(|| "没有可用的摄像头（系统里一个视频捕获设备都没有）".to_string())?;
        if devs.is_empty() {
            return Err("没有可用的摄像头（系统里一个视频捕获设备都没有）".into());
        }
        // 先按 link 找，再按序号，都没有就退回第一台：设备被拔掉时不该干脆不工作。
        let link = t.link.trim();
        let by_link = if link.is_empty() {
            None
        } else {
            devs.iter().position(|a| {
                a.as_ref().map_or(false, |a| activate_str(a, &windows::Win32::Media::MediaFoundation::MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK).trim() == link)
            })
        };
        let idx = by_link.unwrap_or_else(|| {
            let i = t.index.max(0) as usize;
            if i < devs.len() {
                i
            } else {
                0
            }
        });
        let Some(Some(activate)) = devs.get(idx).cloned() else {
            return Err("摄像头已经不在了，请重新扫描设备".into());
        };
        let name = activate_name(&activate);
        unsafe {
            let src: windows::Win32::Media::MediaFoundation::IMFMediaSource =
                activate.ActivateObject().map_err(|e| fail("打开摄像头设备", e))?;
            let mut ra: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut ra, 2).map_err(|e| fail("创建源读取器属性", e))?;
            let ra = ra.ok_or_else(|| "创建源读取器属性失败".to_string())?;
            // 关键的一步：不打开高级视频处理，系统就不会给压缩摄像头挂解码器，
            // 于是请求 RGB32 时得到 MF_E_INVALIDMEDIATYPE。
            let _ = ra.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING as *const _, 1);
            let _ = ra.SetUINT32(&MF_LOW_LATENCY as *const _, 1);
            let reader = MFCreateSourceReaderFromMediaSource(&src, &ra).map_err(|e| fail("创建源读取器", e))?;
            reader.SetStreamSelection(FIRST_VIDEO_STREAM, true).map_err(|e| fail("选择视频流", e))?;
            match negotiate(&reader, &src, &name, t) {
                Ok(c) => Ok(c),
                Err(e) => {
                    let _ = src.Shutdown();
                    Err(e)
                }
            }
        }
    }

    /// 设备名（可能为空）。
    pub fn device(&self) -> &str {
        &self.device
    }

    /// 现在是怎么拿到画面的，如 `640×480 NV12 → 自己转` / `1280×720 MJPG → RGB32（系统转换）`。
    pub fn mode(&self) -> &str {
        &self.mode
    }

    /// 抓一帧 RGBA。`Ok(None)` = 这次没有画面（超时 / 流结束），调用方可以稍后再试或关掉摄像头。
    pub fn frame(&mut self) -> Result<Option<crate::presence::Frame>, String> {
        use windows::core::Interface;
        use windows::Win32::Media::MediaFoundation::{IMF2DBuffer, IMFSample};
        unsafe {
            let mut flags = 0u32;
            let mut sample: Option<IMFSample> = None;
            if let Err(e) = self.reader.ReadSample(FIRST_VIDEO_STREAM, 0, None, Some(&mut flags), None, Some(&mut sample)) {
                return Err(fail("读取画面", e));
            }
            // MF_SOURCE_READERF_ERROR = 1：流坏了，需要重建 reader。
            if flags & 1 != 0 {
                return Err("视频流出错".into());
            }
            let Some(sample) = sample else { return Ok(None) };
            let buffer = sample.ConvertToContiguousBuffer().map_err(|e| format!("无法取到画面缓冲：{e}"))?;
            let Ok(buf2d) = buffer.clone().cast::<IMF2DBuffer>() else { return Err("画面不是可线性读取的缓冲".into()) };
            let mut ptr: *mut u8 = std::ptr::null_mut();
            let mut pitch = 0i32;
            buf2d.Lock2D(&mut ptr, &mut pitch).map_err(|e| format!("锁定画面失败：{e}"))?;
            let out = match self.kind {
                Kind::Rgb32 => copy_rgb32(ptr, pitch, self.width, self.height),
                Kind::Rgb24 => copy_rgb24(ptr, pitch, self.width, self.height),
                Kind::Yuy2 => yuy2_to_rgba(ptr, pitch, self.width, self.height, false),
                Kind::Uyvy => yuy2_to_rgba(ptr, pitch, self.width, self.height, true),
                Kind::Nv12 => nv12_to_rgba(ptr, pitch, self.width, self.height, false),
                Kind::Nv21 => nv12_to_rgba(ptr, pitch, self.width, self.height, true),
                Kind::Other => None,
            };
            let _ = buf2d.Unlock2D();
            drop(sample);
            let rgba = out.ok_or_else(|| format!("{} 的像素读不出来（行距或尺寸不对）", self.mode))?;
            Ok(crate::presence::Frame::new(self.width, self.height, rgba))
        }
    }
}

/// 设备友好名（读不到返回空字符串，由调用方兜底）。
fn activate_name(activate: &windows::Win32::Media::MediaFoundation::IMFActivate) -> String {
    activate_str(activate, &windows::Win32::Media::MediaFoundation::MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME)
}

/// 把「设哪个格式、能不能转成 RGB32」这套尝试走完，成功返回打开好的 [`Camera`]。
fn negotiate(
    reader: &windows::Win32::Media::MediaFoundation::IMFSourceReader,
    src: &windows::Win32::Media::MediaFoundation::IMFMediaSource,
    name: &str,
    t: &Target,
) -> Result<Camera, String> {
    let list = natives(reader);
    if list.is_empty() {
        return Err("这台摄像头没有报告任何可用的视频格式（可能被别的程序占用，或驱动没起来）".into());
    }
    let order = rank(&list.iter().map(|n| n.info.clone()).collect::<Vec<_>>(), t);
    let mut last = String::new();
    for &i in order.iter().take(8) {
        let nat = &list[i];
        // 1) 先原样设上原生类型（属性齐全，一般不会被打回）
        if let Err(e) = unsafe { reader.SetCurrentMediaType(FIRST_VIDEO_STREAM, None, &nat.ty) } {
            last = fail(&format!("选用 {}", nat.info.label()), e);
            continue;
        }
        // 2) 以它为模板请求 RGB32，让源读取器自己挂转换器
        if let Some((w, h, kind, got)) = try_rgb(reader, &nat.ty) {
            let mode = format!("{} → {got}（系统转换）", nat.info.label());
            return Ok(Camera { reader: reader.clone(), source: src.clone(), device: name.into(), mode, width: w, height: h, kind });
        }
        // 3) 转不动就自己按原生格式解（宽高直接用原生值，不必再读回来）
        if let Some(kind) = Kind::of(&nat.info.fourcc) {
            let (w, h) = (nat.info.width, nat.info.height);
            if w > 4096 || h > 4096 {
                last = format!("{} 的尺寸不合理", nat.info.label());
                continue;
            }
            let mode = format!("{} → 自己转（{}）", nat.info.label(), nat.info.fourcc);
            return Ok(Camera { reader: reader.clone(), source: src.clone(), device: name.into(), mode, width: w, height: h, kind });
        }
        last = format!("{} 既转不成 RGB32，本程序也还不能自己解这种格式", nat.info.label());
    }
    let heads: Vec<String> = list.iter().take(6).map(|n| n.info.fourcc.clone()).collect();
    Err(format!(
        "摄像头打不开：试了 {} 种格式都不行（可用格式 {}/…）。{last}",
        order.len().min(8),
        heads.join(" / "),
    ))
}

/// 以原生类型为模板请求 RGB32（`CopyAllItems` 把宽高、stride、交织方式都带过去，只换 subtype）。
fn try_rgb(
    reader: &windows::Win32::Media::MediaFoundation::IMFSourceReader,
    native: &windows::Win32::Media::MediaFoundation::IMFMediaType,
) -> Option<(u32, u32, Kind, String)> {
    use windows::core::Interface;
    use windows::Win32::Media::MediaFoundation::{
        MFCreateMediaType, MFVideoFormat_RGB32, MF_MT_FRAME_SIZE, MF_MT_SUBTYPE, IMFAttributes,
    };
    unsafe {
        let copy = MFCreateMediaType().ok()?;
        // `IMFMediaType` 不暴露 `IMFAttributes` 的方法（windows-rs 不给派生接口生成基类方法），先转接口。
        let na: IMFAttributes = native.cast().ok()?;
        let ca: IMFAttributes = copy.cast().ok()?;
        na.CopyAllItems(&ca).ok()?;
        ca.SetGUID(&MF_MT_SUBTYPE as *const _, &MFVideoFormat_RGB32 as *const _).ok()?;
        reader.SetCurrentMediaType(FIRST_VIDEO_STREAM, None, &copy).ok()?;
        let cur = reader.GetCurrentMediaType(FIRST_VIDEO_STREAM).ok()?;
        let a: IMFAttributes = cur.cast().ok()?;
        let sub = a.GetGUID(&MF_MT_SUBTYPE as *const _).ok()?;
        let got = fourcc_of(&sub);
        let kind = Kind::of(&got)?;
        let size = a.GetUINT64(&MF_MT_FRAME_SIZE as *const _).ok()?;
        let (w, h) = ((size >> 32) as u32, (size & 0xffff_ffff) as u32);
        if w == 0 || h == 0 || w > 4096 || h > 4096 {
            return None;
        }
        Some((w, h, kind, got))
    }
}

/// RGB32（内存里是 B G R A）→ RGBA。`pitch` 为负表示位图自下而上，需要倒着取行。
fn copy_rgb32(src: *const u8, pitch: i32, w: u32, h: u32) -> Option<Vec<u8>> {
    if src.is_null() || pitch == 0 {
        return None;
    }
    let (pitch, bottom_up) = (pitch.unsigned_abs() as usize, pitch < 0);
    if pitch / 4 < w as usize {
        return None;
    }
    let mut out = vec![0u8; w as usize * h as usize * 4];
    for y in 0..h as usize {
        let row = if bottom_up { h as usize - 1 - y } else { y };
        let s = unsafe { std::slice::from_raw_parts(src.add(row * pitch), w as usize * 4) };
        let d = &mut out[y * w as usize * 4..(y + 1) * w as usize * 4];
        for (dst, px) in d.chunks_exact_mut(4).zip(s.chunks_exact(4)) {
            dst[0] = px[2];
            dst[1] = px[1];
            dst[2] = px[0];
            dst[3] = 255;
        }
    }
    Some(out)
}

/// RGB24（B G R，每行补到 4 的倍数不是必须的，这里按实际行距走）→ RGBA。
fn copy_rgb24(src: *const u8, pitch: i32, w: u32, h: u32) -> Option<Vec<u8>> {
    if src.is_null() || pitch == 0 {
        return None;
    }
    let (pitch, bottom_up) = (pitch.unsigned_abs() as usize, pitch < 0);
    if pitch / 3 < w as usize {
        return None;
    }
    let mut out = vec![0u8; w as usize * h as usize * 4];
    for y in 0..h as usize {
        let row = if bottom_up { h as usize - 1 - y } else { y };
        let s = unsafe { std::slice::from_raw_parts(src.add(row * pitch), w as usize * 3) };
        let d = &mut out[y * w as usize * 4..(y + 1) * w as usize * 4];
        for (dst, px) in d.chunks_exact_mut(4).zip(s.chunks_exact(3)) {
            dst[0] = px[2];
            dst[1] = px[1];
            dst[2] = px[0];
            dst[3] = 255;
        }
    }
    Some(out)
}

/// BT.601 有限范围的 YUV→RGB（摄像头给的都是有限范围），结果写进四个字节。
fn put_yuv(dst: &mut [u8], y: u8, u: u8, v: u8) {
    let c = y as i32 - 16;
    let d = u as i32 - 128;
    let e = v as i32 - 128;
    let r = (298 * c + 409 * e + 128) >> 8;
    let g = (298 * c - 100 * d - 204 * e + 128) >> 8;
    let b = (298 * c + 516 * d + 128) >> 8;
    dst[0] = r.clamp(0, 255) as u8;
    dst[1] = g.clamp(0, 255) as u8;
    dst[2] = b.clamp(0, 255) as u8;
    dst[3] = 255;
}

/// 打包 4:2:2 → RGBA。`uyvy = false` 是 `Y0 U Y1 V`，`true` 是 `U Y0 V Y1`。
fn yuy2_to_rgba(src: *const u8, pitch: i32, w: u32, h: u32, uyvy: bool) -> Option<Vec<u8>> {
    if src.is_null() || pitch == 0 || w == 0 || h == 0 {
        return None;
    }
    let (pitch, bottom_up) = (pitch.unsigned_abs() as usize, pitch < 0);
    if pitch / 2 < w as usize {
        return None;
    }
    let mut out = vec![0u8; w as usize * h as usize * 4];
    for y in 0..h as usize {
        let row = if bottom_up { h as usize - 1 - y } else { y };
        let s = unsafe { std::slice::from_raw_parts(src.add(row * pitch), w as usize * 2) };
        let d = &mut out[y * w as usize * 4..(y + 1) * w as usize * 4];
        for (dst, pair) in d.chunks_exact_mut(8).zip(s.chunks_exact(4)) {
            let (u, y0, v, y1) = if uyvy { (pair[0], pair[1], pair[2], pair[3]) } else { (pair[1], pair[0], pair[3], pair[2]) };
            let (lo, hi) = dst.split_at_mut(4);
            put_yuv(lo, y0, u, v);
            put_yuv(hi, y1, u, v);
        }
    }
    Some(out)
}

/// 平面 4:2:0（`NV12` = UV 交错，`NV21` = VU 交错）→ RGBA。Y 平面 `pitch × h`，紧跟着 UV 平面。
fn nv12_to_rgba(src: *const u8, pitch: i32, w: u32, h: u32, swapped: bool) -> Option<Vec<u8>> {
    if src.is_null() || pitch == 0 || w == 0 || h == 0 {
        return None;
    }
    let pitch = pitch.unsigned_abs() as usize;
    if pitch < w as usize {
        return None;
    }
    let mut out = vec![0u8; w as usize * h as usize * 4];
    for y in 0..h as usize {
        let yrow = unsafe { std::slice::from_raw_parts(src.add(y * pitch), w as usize) };
        let uvrow = unsafe { std::slice::from_raw_parts(src.add(pitch * h as usize + (y / 2) * pitch), w as usize) };
        let d = &mut out[y * w as usize * 4..(y + 1) * w as usize * 4];
        for (x, dst) in d.chunks_exact_mut(4).enumerate() {
            let (u, v) = if swapped { (uvrow[x / 2 * 2 + 1], uvrow[x / 2 * 2]) } else { (uvrow[x / 2 * 2], uvrow[x / 2 * 2 + 1]) };
            put_yuv(dst, yrow[x], u, v);
        }
    }
    Some(out)
}

impl Drop for Camera {
    fn drop(&mut self) {
        // 关掉源：不这样摄像头会一直被占用，指示灯也不熄。
        unsafe {
            let _ = self.source.Shutdown();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_program_at_the_other_end() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let c = std::net::TcpStream::connect(l.local_addr().unwrap()).unwrap();
        let (ours, theirs) = (l.local_addr().unwrap().port(), c.local_addr().unwrap().port());
        let me = crate::filter::process_key(&stem(&process_path(std::process::id()).unwrap()));
        assert_eq!(local_peer(ours, theirs), Some(me));
        drop((c, l));
        assert_eq!(local_peer(1, 1), None);
    }

    #[test]
    fn reads_own_exe_info() {
        let exe = std::env::current_exe().unwrap();
        let p = process_path(std::process::id()).unwrap();
        assert!(p.eq_ignore_ascii_case(exe.to_str().unwrap()));
        let names = running_process_names();
        assert!(names.iter().any(|n| n.eq_ignore_ascii_case(&stem(&p))));
        let file = Path::new(&p).file_name().unwrap().to_str().unwrap().to_string();
        assert!(processes_named(&file).iter().any(|(pid, path)| *pid == std::process::id() && path.eq_ignore_ascii_case(&p)));
        assert!(fixed_drives().iter().any(|d| p.to_ascii_uppercase().starts_with(&d.to_ascii_uppercase())));
        assert_eq!(decode_oem(b"abc"), "abc");
    }

    /// RGB32 → RGBA：通道交换、自下而上的位图要翻回来、行距不足时放弃。
    #[test]
    fn rgb32_frame_conversion() {
        // 2x1 帧：像素 (B,G,R,A) = (40,160,200,0) → RGBA (200,160,40,255)
        let src: Vec<u8> = vec![40, 160, 200, 0, 10, 20, 30, 255];
        let out = copy_rgb32(src.as_ptr(), 8, 2, 1).unwrap();
        assert_eq!(out, vec![200, 160, 40, 255, 30, 20, 10, 255]);
        // 负行距 = 自下而上：两行要换过来
        let src2: Vec<u8> = vec![0, 0, 0, 0, 255, 255, 255, 255];
        let out2 = copy_rgb32(src2.as_ptr(), -4, 1, 2).unwrap();
        assert_eq!(out2, vec![255, 255, 255, 255, 0, 0, 0, 255]);
        // 行距比宽度还小 / 空指针 → None
        assert!(copy_rgb32(src.as_ptr(), 4, 2, 1).is_none());
        assert!(copy_rgb32(std::ptr::null(), 8, 2, 1).is_none());
        assert!(copy_rgb32(src.as_ptr(), 0, 2, 1).is_none());
    }

    /// 真机上应能列出摄像头并说清每台支持什么；CI / 无摄像头时返回空表而不崩溃。
    #[test]
    fn camera_enumeration_never_panics() {
        let devs = camera_devices(true);
        log::info!("cameras: {devs:?}");
        assert!(devs.iter().all(|d| !d.name.contains('\u{0}') && d.formats.iter().all(|f| f.width > 0 && f.height > 0)));
        let Some(first) = devs.first() else { return };
        // 没有 link 的旧配置也要能按序号开起来
        let t = Target { index: first.index as i32, max_w: 1280, ..Target::default() };
        match Camera::open(&t) {
            Ok(mut c) => {
                log::info!("camera open: {} via {}", c.device(), c.mode());
                match c.frame() {
                    Ok(Some(f)) => assert_eq!(f.rgba.len(), (f.width as usize) * (f.height as usize) * 4),
                    Ok(None) => {}
                    Err(e) => log::info!("camera frame: {e}"),
                }
            }
            Err(e) => log::info!("camera open: {e}"),
        }
    }

    /// 强制格式与 link 都要生效；空 link 时退回序号（这台机器上可能根本没有摄像头，只验证不崩）。
    #[test]
    fn target_with_forced_format_is_accepted_or_explained() {
        let devs = camera_devices(false);
        let Some(first) = devs.first() else { return };
        let t = Target { link: first.link.clone(), index: 0, format: "NOPE".into(), max_w: 0 };
        match Camera::open(&t) {
            Ok(c) => log::info!("forced junk format still opened via {}", c.mode()),
            Err(e) => assert!(e.contains("摄像头") || e.contains("格式"), "{e}"),
        }
    }

    /// RGB32 这类 GUID 里没有四字码，必须靠表认出来；否则会被当成未知格式。
    #[test]
    fn fourcc_recognises_known_guids_and_packed_ones() {
        use windows::Win32::Media::MediaFoundation as mf;
        assert_eq!(fourcc_of(&mf::MFVideoFormat_RGB32), "RGB32");
        assert_eq!(fourcc_of(&mf::MFVideoFormat_NV12), "NV12");
        assert_eq!(fourcc_of(&mf::MFVideoFormat_YUY2), "YUY2");
        assert_eq!(fourcc_of(&mf::MFVideoFormat_MJPG), "MJPG");
        // 完全陌生的 GUID：回十六进制，不 panic
        assert_eq!(fourcc_of(&windows::core::GUID::from_u128(0x1234_5678_0000_0010_8000_00aa00389b71)), "12345678");
        assert_eq!(Kind::of("rgb32"), Some(Kind::Rgb32));
        assert_eq!(Kind::of("I420"), None, "I420 还没自己解，先让它走系统转换");
        assert!(Kind::of_fourcc("H264") > Kind::of_fourcc("NV12"), "压缩格式排在后面");
    }

    /// 挑格式的顺序：用户指定的最前，然后便宜的像素格式、装得下的、接近 640×480 的。
    #[test]
    fn rank_orders_forced_then_cheap_then_close() {
        let f = |w: u32, h: u32, c: &str| Format { width: w, height: h, fourcc: c.into() };
        let list = vec![
            f(1920, 1080, "MJPG"),
            f(640, 480, "NV12"),
            f(320, 240, "YUY2"),
            f(1280, 720, "H264"),
        ];
        let auto = rank(&list, &Target::default());
        assert_eq!(auto[0], 1, "默认先要装得下的便宜格式");
        assert_eq!(auto[1], 2, "320×240 太小，排在 640×480 之后");
        let forced = rank(&list, &Target { format: "MJPG".into(), ..Target::default() });
        assert_eq!(forced[0], 0, "用户点名 MJPG 就它第一");
        let big = rank(&list, &Target { max_w: 400, ..Target::default() });
        assert_eq!(big[0], 2, "限宽 400 时只有 320 那条装得下");
        let none = rank(&[], &Target::default());
        assert!(none.is_empty());
    }

    /// YUY2 / UYVY / NV12 / NV21 自己转：通道顺序、行距、奇数宽度。
    #[test]
    fn self_converted_pixel_formats() {
        // 2×1 的 YUY2：一个色度对两个亮度
        let src: Vec<u8> = vec![120, 128, 200, 128, 0, 0, 0, 0];
        let a = yuy2_to_rgba(src.as_ptr(), 4, 2, 1, false).unwrap();
        let b = yuy2_to_rgba(src.as_ptr(), 4, 2, 1, true).unwrap();
        assert_eq!(a.len(), 8);
        assert_eq!(a[3], 255);
        assert_eq!(b[3], 255);
        assert_ne!(a, b, "YUY2 与 UYVY 的字节顺序不同");
        // 中性灰：Y=128 U=128 V=128 → 三个通道都接近 128
        let gray: Vec<u8> = vec![128, 128, 128, 128];
        let g = yuy2_to_rgba(gray.as_ptr(), 4, 2, 1, false).unwrap();
        for px in g.chunks_exact(4) {
            assert!((px[0] as i32 - px[1] as i32).abs() <= 2 && (px[1] as i32 - px[2] as i32).abs() <= 2, "{g:?}");
            assert!(px[0] > 110 && px[0] < 145, "{px:?}");
        }
        // 2×2 的 NV12：Y 平面 4 字节 + UV 平面 2 字节
        let planar: Vec<u8> = vec![128, 128, 128, 128, 128, 128];
        let n1 = nv12_to_rgba(planar.as_ptr(), 2, 2, 2, false).unwrap();
        let n2 = nv12_to_rgba(planar.as_ptr(), 2, 2, 2, true).unwrap();
        assert_eq!(n1.len(), 16);
        for px in n1.chunks_exact(4) {
            assert!(px[2] > 110 && px[2] < 145 && px[3] == 255, "{px:?}");
        }
        assert_eq!(n1, n2, "U=V=128 时 NV12 与 NV21 结果相同");
        // 行距不够 / 空指针 → None
        assert!(nv12_to_rgba(planar.as_ptr(), 1, 2, 2, false).is_none());
        assert!(yuy2_to_rgba(std::ptr::null(), 4, 2, 1, false).is_none());
    }

    #[test]
    fn snapshot_names_processes() {
        let me = process_name_by_pid(std::process::id()).unwrap();
        assert!(me.eq_ignore_ascii_case(&stem(&process_path(std::process::id()).unwrap())), "{me}");
        assert_eq!(process_identity(std::process::id()).map(|(n, _)| n), Some(me));
        assert_eq!(process_name_by_pid(u32::MAX - 2), None);
        // the probes never panic
        let _ = (is_d3d_fullscreen(), gamepad_state(0), gamepad_state(9));
    }

    #[test]
    fn programs_of_command_lines() {
        for (command, want) in [
            (r#""C:\Program Files\Google\Chrome\Application\chrome.exe""#, Some("chrome")),
            (r#""C:\Program Files (x86)\My Browser\Browser.EXE" --start "x""#, Some("browser")),
            (r"C:\Program Files\Some Browser\some.exe -url", Some("some")),
            (r"C:\b\some.exe", Some("some")),
            ("", None),
            (r#""""#, None),
        ] {
            assert_eq!(program_of(command).as_deref(), want, "{command}");
        }
        assert!(registered_browsers().iter().all(|b| !b.is_empty() && *b == b.to_lowercase() && !b.ends_with(".exe")));
    }

    /// Any window of another program will do; its title is not looked at.
    #[test]
    fn reading_titles_never_fails() {
        assert_eq!(window_title(0), "");
        if let Some(f) = foreground_app(&Filter::new(&Default::default())) {
            assert_ne!(f.hwnd, 0);
            let _ = window_title(f.hwnd);
        }
    }

    /// Discussions #368 / #410: which foreground windows pass their time on, and which windows can take it.
    #[test]
    fn overlay_rules() {
        let normal = WinTraits { visible: true, ..Default::default() };
        assert!(!is_passthrough(&normal, false) && is_normal_target(&normal));
        assert!(is_passthrough(&normal, true), "overlay process");
        for w in [
            WinTraits { visible: false, ..normal },
            WinTraits { cloaked: true, ..normal },
            WinTraits { empty: true, ..normal },
            WinTraits { click_through: true, ..normal },
        ] {
            assert!(is_passthrough(&w, false), "{w:?}");
            assert!(!is_normal_target(&w), "{w:?}");
        }
        // a tool or minimized window in front keeps its time, but is skipped as a target below an overlay
        for w in [WinTraits { tool: true, ..normal }, WinTraits { minimized: true, ..normal }] {
            assert!(!is_passthrough(&w, false) && !is_normal_target(&w), "{w:?}");
        }
    }

    /// A registered id is enough for Windows to take a notification (no start menu shortcut). Silent: it goes straight
    /// to the notification centre and is removed again. Needs notifications switched on in the Windows settings.
    /// `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn registered_id_can_show_a_toast() {
        use windows::core::HSTRING;
        use windows::Win32::System::Registry::{RegDeleteTreeW, HKEY_CURRENT_USER};
        use windows::UI::Notifications::ToastNotificationManager;
        com_init();
        let id = "io.github.woijfwefw.tai.unittest";
        let hid = HSTRING::from(id);
        register_app_id(id, "Tai test", Path::new(r"C:\nowhere\icon.png")).unwrap();
        let blocked = toasts_blocked(id);
        let shown = (|| {
            let t = toast("A & B <c>", "text")?;
            t.SetSuppressPopup(true)?;
            ToastNotificationManager::CreateToastNotifierWithId(&hid)?.Show(&t)?;
            std::thread::sleep(std::time::Duration::from_secs(2));
            let history = ToastNotificationManager::History()?;
            let list = history.GetHistoryWithId(&hid)?;
            let found = (list.Size()?, list.GetAt(0)?.Content()?.GetXml()?.to_string());
            history.ClearWithId(&hid)?;
            windows::core::Result::Ok(found)
        })();
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &app_id_key(id)).ok().unwrap() };
        assert!(!blocked, "notifications are switched off in the Windows settings");
        let (n, xml) = shown.unwrap();
        assert_eq!(n, 1);
        assert!(xml.contains("A &amp; B &lt;c&gt;"), "{xml}");
    }

    #[test]
    fn small_icon_follows_the_scaling() {
        assert_eq!([96, 120, 144, 192].map(small_icon_size), [16, 20, 24, 32]);
    }

    #[test]
    fn reads_description_and_icon_of_system_exe() {
        let notepad = r"C:\Windows\System32\notepad.exe";
        if !Path::new(notepad).exists() {
            return;
        }
        assert!(!file_description(notepad).is_empty());
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("n.png");
        assert!(extract_icon_png(notepad, &out));
        assert!(std::fs::metadata(&out).unwrap().len() > 100);
    }
}
