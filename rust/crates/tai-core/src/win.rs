//! Win32 queries used by the tracker. Everything here is a thin, panic-free wrapper:
//! failures return `None`/defaults so a weird window never stops tracking.

#![allow(clippy::upper_case_acronyms)]

use std::ffi::c_void;
use std::path::Path;

use windows::core::{BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, MAX_PATH};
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
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, EnumChildWindows, GetClassNameW, GetForegroundWindow, GetIconInfo, GetWindowTextLengthW,
    GetWindowThreadProcessId, PrivateExtractIconsW, HICON, ICONINFO,
};

/// The app owning the foreground window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForegroundApp {
    pub pid: u32,
    /// Process name without `.exe` (C#: `Process.ProcessName`).
    pub process: String,
    pub exe_path: String,
    /// Shell components (desktop, taskbar, start menu...) are not tracked.
    pub is_system: bool,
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

pub fn foreground_app() -> Option<ForegroundApp> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let mut exe = process_path(pid)?;
        let mut proc_name = stem(&exe);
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

        let is_system = if proc_name.eq_ignore_ascii_case("explorer") {
            let class = class_name(hwnd);
            if class.is_empty() {
                GetWindowTextLengthW(hwnd) <= 0
            } else {
                SYS_CLASSES.contains(&class.as_str())
            }
        } else {
            SYS_PROCESSES.iter().any(|s| s.eq_ignore_ascii_case(&proc_name))
        };

        Some(ForegroundApp { pid: real_pid, process: proc_name, exe_path: exe, is_system })
    }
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
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ};
    let key: Vec<u16> = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\0".encode_utf16().collect();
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

/// A modal error box (works before any window exists).
pub fn error_box(title: &str, text: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK, MB_SETFOREGROUND};
    let t: Vec<u16> = format!("{text}\0").encode_utf16().collect();
    let c: Vec<u16> = format!("{title}\0").encode_utf16().collect();
    unsafe {
        MessageBoxW(None, PCWSTR(t.as_ptr()), PCWSTR(c.as_ptr()), MB_OK | MB_ICONERROR | MB_SETFOREGROUND);
    }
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

/// 一台已打开的摄像头。只在创建它的线程里使用（COM 对象不跨线程传递）。
///
/// 走 Media Foundation 的 `IMFSourceReader`：系统自带的解码/转换管线，绝大多数 UVC 摄像头都能直接给出 RGB32。
/// 驱动或摄像头不支持时返回错误，由 [`crate::presence`] 退回原有的 5 分钟规则，绝不影响统计。
pub struct Camera {
    reader: windows::Win32::Media::MediaFoundation::IMFSourceReader,
    device: String,
    width: u32,
    height: u32,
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

/// 摄像头名称列表（下标与 [`Camera::open`] 的参数一致）。
pub fn camera_names() -> Vec<String> {
    use windows::Win32::Media::MediaFoundation::MFEnumDeviceSources;
    unsafe {
        mf_init();
        let Ok(attrs) = video_source_attrs() else { return Vec::new() };
        let mut devs: *mut Option<windows::Win32::Media::MediaFoundation::IMFActivate> = std::ptr::null_mut();
        let mut n = 0u32;
        if MFEnumDeviceSources(&attrs, &mut devs, &mut n).is_err() || devs.is_null() {
            return Vec::new();
        }
        let list = std::slice::from_raw_parts(devs, n as usize);
        let mut out = Vec::new();
        for d in list.iter().flatten() {
            out.push(activate_name(d));
        }
        windows::Win32::System::Com::CoTaskMemFree(Some(devs as *const core::ffi::c_void));
        out
    }
}

/// 设备友好名（读不到返回空字符串，由调用方兜底）。
fn activate_name(activate: &windows::Win32::Media::MediaFoundation::IMFActivate) -> String {
    use windows::Win32::Media::MediaFoundation::{IMFAttributes, MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME};
    use windows::core::Interface;
    unsafe {
        // IMFActivate 继承 IMFAttributes，但 windows-rs 只给派生接口生成自己的方法，属性要转成基接口读。
        let Ok(attrs) = activate.cast::<IMFAttributes>() else { return String::new() };
        let mut ptr = windows::core::PWSTR::null();
        let mut len = 0u32;
        if attrs.GetAllocatedString(&MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME as *const _, &mut ptr, &mut len).is_err() || ptr.is_null() {
            return String::new();
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(ptr.0 as *const u16, len as usize)).trim().to_string();
        windows::Win32::System::Com::CoTaskMemFree(Some(ptr.0 as *const core::ffi::c_void));
        s
    }
}

impl Camera {
    /// 打开第 `index` 个摄像头（0 = 默认）。失败返回可直接展示给用户的短中文原因。
    pub fn open(index: usize) -> Result<Self, String> {
        use windows::core::Interface;
        use windows::Win32::Media::MediaFoundation::{
            MFCreateAttributes, MFCreateMediaType, MFCreateSourceReaderFromMediaSource, MFEnumDeviceSources, MFMediaType_Video,
            MFVideoFormat_RGB32, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, IMFActivate, IMFAttributes,
        };
        mf_init();
        unsafe {
            let attrs = video_source_attrs().map_err(|_| "无法初始化摄像头枚举".to_string())?;
            let mut devs: *mut Option<IMFActivate> = std::ptr::null_mut();
            let mut n = 0u32;
            MFEnumDeviceSources(&attrs, &mut devs, &mut n).map_err(|_| "没有可用的摄像头".to_string())?;
            if devs.is_null() || n == 0 {
                return Err("没有可用的摄像头".into());
            }
            let list = std::slice::from_raw_parts(devs, n as usize);
            let Some(Some(activate)) = list.get(index).or_else(|| list.first()).cloned() else {
                windows::Win32::System::Com::CoTaskMemFree(Some(devs as *const core::ffi::c_void));
                return Err("没有可用的摄像头".into());
            };
            let device = activate_name(&activate);
            let r = (|| -> windows::core::Result<Camera> {
                let src = activate.ActivateObject::<windows::Win32::Media::MediaFoundation::IMFMediaSource>()?;
                // 传一个空的属性集（等价于文档里的 NULL 用法，但 `Param` 只收接口引用）：源读取器走默认行为。
                let mut attrs0: Option<IMFAttributes> = None;
                MFCreateAttributes(&mut attrs0, 0)?;
                let attrs0 = attrs0.ok_or_else(windows::core::Error::from_win32)?;
                let reader = MFCreateSourceReaderFromMediaSource(&src, &attrs0)?;
                reader.SetStreamSelection(FIRST_VIDEO_STREAM, true)?;
                // 要求 RGB32 输出：转换由系统内建解码器完成，省掉自己处理 NV12/YUY2。
                let ty = MFCreateMediaType()?;
                let ta: IMFAttributes = ty.cast()?;
                ta.SetGUID(&MF_MT_MAJOR_TYPE as *const _, &MFMediaType_Video as *const _)?;
                ta.SetGUID(&MF_MT_SUBTYPE as *const _, &MFVideoFormat_RGB32 as *const _)?;
                reader.SetCurrentMediaType(FIRST_VIDEO_STREAM, None, &ty)?;
                let cur = reader.GetCurrentMediaType(FIRST_VIDEO_STREAM)?;
                let ca: IMFAttributes = cur.cast()?;
                let size = ca.GetUINT64(&MF_MT_FRAME_SIZE as *const _)?;
                let (w, h) = ((size >> 32) as u32, (size & 0xffff_ffff) as u32);
                if w == 0 || h == 0 || w > 4096 || h > 4096 {
                    return Err(windows::core::Error::from_win32());
                }
                Ok(Camera { reader, device, width: w, height: h })
            })();
            windows::Win32::System::Com::CoTaskMemFree(Some(devs as *const core::ffi::c_void));
            r.map_err(|e| format!("摄像头打开失败：{e}"))
        }
    }

    /// 设备名（可能为空）。
    pub fn device(&self) -> &str {
        &self.device
    }

    /// 抓一帧 RGBA。`Ok(None)` = 这次没有画面（超时 / 流结束），调用方可以稍后再试或关掉摄像头。
    pub fn frame(&mut self) -> Result<Option<crate::presence::Frame>, String> {
        use windows::core::Interface;
        use windows::Win32::Media::MediaFoundation::{IMF2DBuffer, IMFSample};
        unsafe {
            let mut flags = 0u32;
            let mut sample: Option<IMFSample> = None;
            if let Err(e) = self.reader.ReadSample(FIRST_VIDEO_STREAM, 0, None, Some(&mut flags), None, Some(&mut sample)) {
                return Err(format!("读取画面失败：{e}"));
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
            let out = copy_rgb32(ptr, pitch, self.width, self.height);
            let _ = buf2d.Unlock2D();
            drop(sample);
            Ok(out.and_then(|rgba| crate::presence::Frame::new(self.width, self.height, rgba)))
        }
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

#[cfg(test)]
mod tests {
    use super::*;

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

    /// 真机上应能列出摄像头；CI / 无摄像头时返回空表而不崩溃。
    #[test]
    fn camera_enumeration_never_panics() {
        let names = camera_names();
        log::info!("cameras: {names:?}");
        assert!(names.iter().all(|n| !n.contains('\u{0}')));
        if names.is_empty() {
            return;
        }
        match Camera::open(0) {
            Ok(mut c) => match c.frame() {
                Ok(Some(f)) => assert_eq!(f.rgba.len(), (f.width as usize) * (f.height as usize) * 4),
                Ok(None) => {}
                Err(e) => log::info!("camera frame: {e}"),
            },
            Err(e) => log::info!("camera open: {e}"),
        }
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
