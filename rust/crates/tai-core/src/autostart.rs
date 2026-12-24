//! The Windows startup entry (`...\CurrentVersion\Run`) compared with the 开机自启动 setting (#167): a missing entry or
//! one that starts another exe (moved portable folder, Scoop update) is rewritten; what the user switched in Task
//! Manager wins over the setting. There can be two entries: the autostart plugin writes HKLM when Tai runs elevated and
//! HKCU otherwise, and leaves the other one alone. Reading only: the plugin writes and removes the entries.

use std::path::Path;

use crate::legacy::path_key;

/// One `Run` value and its Task Manager switch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunEntry {
    /// The command line, e.g. `"D:\Tai\tai-app.exe" --selfStart`.
    pub command: String,
    /// First byte of the `StartupApproved\Run` value (Task Manager › 启动应用): odd = switched off. None = no value.
    pub approval: Option<u8>,
    /// Found under HKLM (written by an elevated Tai) instead of HKCU.
    pub machine: bool,
}

impl RunEntry {
    /// Switched off in Task Manager / Windows settings.
    pub fn is_disabled(&self) -> bool {
        self.approval.is_some_and(|b| b & 1 == 1)
    }

    /// Whether the entry starts `exe` (case-insensitive, links and `\\?\` resolved).
    pub fn starts(&self, exe: &Path) -> bool {
        command_exe(&self.command).is_some_and(|p| path_key(Path::new(p)) == path_key(exe))
    }
}

/// What to do at startup so that the setting and the system agree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fix {
    /// They agree.
    Keep,
    /// Write the entry for this exe (missing, or it starts another one).
    Write,
    /// The setting is off: remove the entry.
    Remove,
    /// Every entry is switched off in Task Manager: turn the setting off, leave the system alone.
    SettingOff,
    /// Switched on again in Task Manager after [`Fix::SettingOff`]: turn the setting on.
    SettingOn,
}

/// `entries`: what [`read_entries`] found.
pub fn plan(want: bool, entries: &[RunEntry], exe: &Path) -> Fix {
    let enabled: Vec<&RunEntry> = entries.iter().filter(|e| !e.is_disabled()).collect();
    match (want, enabled.is_empty()) {
        (true, true) if entries.is_empty() => Fix::Write,
        (true, true) => Fix::SettingOff,
        (true, false) if enabled.iter().any(|e| e.starts(exe)) => Fix::Keep,
        (true, false) => Fix::Write,
        (false, true) => Fix::Keep,
        // Turning the setting off removes the entry, so an enabled one of our own was switched on outside Tai.
        (false, false) if enabled.iter().any(|e| !e.machine && e.approval.is_some() && e.starts(exe)) => Fix::SettingOn,
        (false, false) => Fix::Remove,
    }
}

/// The exe of a `Run` command line: the quoted part, else everything up to `.exe` (older versions wrote paths with
/// spaces unquoted), else the first word.
fn command_exe(command: &str) -> Option<&str> {
    let s = command.trim();
    if let Some(rest) = s.strip_prefix('"') {
        return rest.split('"').next().filter(|p| !p.is_empty());
    }
    let lower = s.to_ascii_lowercase(); // same byte offsets as `s`
    let end = lower.match_indices(".exe").map(|(i, m)| i + m.len()).find(|&e| s[e..].chars().next().is_none_or(char::is_whitespace));
    match end {
        Some(e) => Some(&s[..e]),
        None => s.split_whitespace().next(),
    }
}

/// The `Run` values `name`: HKCU first, then HKLM; empty when neither has it.
#[cfg(windows)]
pub fn read_entries(name: &str) -> std::io::Result<Vec<RunEntry>> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_BINARY, RRF_RT_REG_SZ};
    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
    let mut out = Vec::new();
    for (root, machine) in [(HKEY_CURRENT_USER, false), (HKEY_LOCAL_MACHINE, true)] {
        if let Some(raw) = reg_value(root, RUN, name, RRF_RT_REG_SZ)? {
            let wide: Vec<u16> = raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            let command = String::from_utf16_lossy(&wide).trim_end_matches('\0').to_string();
            let approval = reg_value(root, APPROVED, name, RRF_RT_REG_BINARY)?.and_then(|b| b.first().copied());
            out.push(RunEntry { command, approval, machine });
        }
    }
    Ok(out)
}

#[cfg(not(windows))]
pub fn read_entries(_name: &str) -> std::io::Result<Vec<RunEntry>> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// The raw bytes of a registry value; Ok(None) when the key or the value does not exist.
#[cfg(windows)]
fn reg_value(
    root: windows::Win32::System::Registry::HKEY,
    key: &str,
    name: &str,
    kind: windows::Win32::System::Registry::REG_ROUTINE_FLAGS,
) -> std::io::Result<Option<Vec<u8>>> {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_SUCCESS};
    use windows::Win32::System::Registry::RegGetValueW;
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let mut buf = vec![0u8; 2048];
    loop {
        let mut len = buf.len() as u32;
        let r = unsafe { RegGetValueW(root, &key, &name, kind, None, Some(buf.as_mut_ptr().cast()), Some(&mut len)) };
        match r {
            ERROR_SUCCESS => {
                buf.truncate(len as usize);
                return Ok(Some(buf));
            }
            ERROR_FILE_NOT_FOUND => return Ok(None),
            ERROR_MORE_DATA if buf.len() < 128 * 1024 => buf = vec![0u8; buf.len() * 4],
            e => return Err(std::io::Error::from_raw_os_error(e.0 as i32)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(command: &str, approval: Option<u8>) -> RunEntry {
        RunEntry { command: command.into(), approval, machine: false }
    }

    #[test]
    fn exe_of_a_command_line() {
        assert_eq!(command_exe(r#""C:\My Apps\Tai\tai-app.exe" --selfStart"#), Some(r"C:\My Apps\Tai\tai-app.exe"));
        assert_eq!(command_exe(r"C:\My Apps\Tai\Tai.EXE --selfStart"), Some(r"C:\My Apps\Tai\Tai.EXE"));
        assert_eq!(command_exe(r"D:\a.exe.old\软件\tai.exe"), Some(r"D:\a.exe.old\软件\tai.exe"));
        assert_eq!(command_exe("tai --selfStart"), Some("tai"));
        assert_eq!(command_exe("  "), None);
        assert_eq!(command_exe("\"\""), None);
    }

    /// #167: a moved exe is rewritten, the same exe in other letter case is not.
    #[test]
    fn setting_on() {
        let exe = Path::new(r"Q:\Tai\tai-app.exe");
        assert_eq!(plan(true, &[], exe), Fix::Write);
        assert_eq!(plan(true, &[entry(r#""q:\TAI\Tai-App.exe" --selfStart"#, None)], exe), Fix::Keep);
        assert_eq!(plan(true, &[entry(r#""q:\tai\tai-app.exe" --selfStart"#, Some(2))], exe), Fix::Keep);
        assert_eq!(plan(true, &[entry(r#""Q:\old\tai-app.exe" --selfStart"#, Some(2))], exe), Fix::Write);
        assert_eq!(plan(true, &[entry("", None)], exe), Fix::Write);
    }

    /// Task Manager wins: off there turns the setting off (even for a moved exe), on again turns it back on.
    #[test]
    fn task_manager_wins() {
        let exe = Path::new(r"Q:\Tai\tai-app.exe");
        let ours = r#""Q:\Tai\tai-app.exe" --selfStart"#;
        for off in [3, 7] {
            assert_eq!(plan(true, &[entry(ours, Some(off))], exe), Fix::SettingOff);
            assert_eq!(plan(true, &[entry(r#""Q:\old\tai-app.exe""#, Some(off))], exe), Fix::SettingOff);
            assert_eq!(plan(false, &[entry(ours, Some(off))], exe), Fix::Keep, "left there, so it can be switched on again");
        }
        assert_eq!(plan(false, &[entry(ours, Some(2))], exe), Fix::SettingOn);
        assert_eq!(plan(false, &[entry(ours, Some(6))], exe), Fix::SettingOn);
    }

    /// Switched off under HKCU, then switched on by an elevated Tai (HKLM): it starts at login, so it is on.
    #[test]
    fn two_entries() {
        let exe = Path::new(r"Q:\Tai\tai-app.exe");
        let ours = r#""Q:\Tai\tai-app.exe" --selfStart"#;
        let user = |a| entry(ours, Some(a));
        let machine = |a| RunEntry { machine: true, ..entry(ours, Some(a)) };
        assert_eq!(plan(true, &[user(3), machine(2)], exe), Fix::Keep);
        assert_eq!(plan(true, &[user(2), machine(3)], exe), Fix::Keep);
        assert_eq!(plan(true, &[user(3), machine(3)], exe), Fix::SettingOff);
        assert_eq!(plan(true, &[user(3), RunEntry { machine: true, ..entry(r#""Q:\old\tai-app.exe""#, Some(2)) }], exe), Fix::Write);
        assert_eq!(plan(false, &[user(3), machine(2)], exe), Fix::Remove);
        assert_eq!(plan(false, &[user(3), machine(3)], exe), Fix::Keep);
        assert_eq!(plan(false, &[user(2), machine(3)], exe), Fix::SettingOn);
    }

    #[test]
    fn setting_off() {
        let exe = Path::new(r"Q:\Tai\tai-app.exe");
        assert_eq!(plan(false, &[], exe), Fix::Keep);
        assert_eq!(plan(false, &[entry(r#""Q:\Tai\tai-app.exe""#, None)], exe), Fix::Remove);
        assert_eq!(plan(false, &[entry(r#""Q:\old\tai-app.exe""#, Some(2))], exe), Fix::Remove);
        let machine = RunEntry { machine: true, ..entry(r#""Q:\Tai\tai-app.exe""#, Some(2)) };
        assert_eq!(plan(false, &[machine], exe), Fix::Remove);
    }

    #[cfg(windows)]
    #[test]
    fn reads_the_registry() {
        use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
        let nt = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
        let build = reg_value(HKEY_LOCAL_MACHINE, nt, "CurrentBuildNumber", RRF_RT_REG_SZ).unwrap().unwrap();
        assert!(build.len() >= 10 && build[0].is_ascii_digit());
        assert!(reg_value(HKEY_LOCAL_MACHINE, nt, "TaiNoSuchValue", RRF_RT_REG_SZ).unwrap().is_none());
        assert_eq!(read_entries("TaiNoSuchStartupEntry").unwrap(), []);
    }
}
