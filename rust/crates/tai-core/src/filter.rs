//! Which apps and URLs get tracked (ignore lists, whitelist, built-in exclusions).

use std::collections::HashSet;

use regex::{Regex, RegexBuilder};

use crate::config::Behavior;
use crate::url;

/// Processes never tracked (system shell components and Tai itself).
pub const DEFAULT_IGNORE_PROCESS: &[&str] = &[
    "Tai",
    "tai",
    "tai-app",
    "SearchHost",
    "Taskmgr",
    "ApplicationFrameHost",
    "StartMenuExperienceHost",
    "ShellExperienceHost",
    "OpenWith",
    "Updater",
    "LockApp",
    "dwm",
    "SystemSettingsAdminFlows",
];

const DEFAULT_IGNORE_URL: &[&str] = &["^chrome://(.*)", "^edge://(.*)", "^view-source:(.*)", "^about:(.*)", "^moz-extension://(.*)"];

/// An entry is treated as a regex if it contains regex metacharacters (C# rule).
fn looks_like_process_regex(s: &str) -> bool {
    s.chars().any(|c| matches!(c, '.' | '*' | '?' | '{' | '\\' | '[' | '^' | '|'))
}

fn looks_like_url_regex(s: &str) -> bool {
    s.chars().any(|c| matches!(c, '*' | '$' | '!' | '(' | ')' | '{' | '\\' | '[' | '^' | '|'))
}

/// `*.github.com` in a website list: the domain itself and everything below it, on any port.
fn wild_host(e: &str) -> Option<String> {
    let host = e.strip_prefix("*.").filter(|h| !h.is_empty() && !h.contains('/') && !looks_like_url_regex(h))?;
    Some(format!(r"^(?:[a-z][a-z0-9+.-]*://)?(?:[^/?#]+\.)?{}(?::\d+)?(?:/|$)", regex::escape(host)))
}

/// A plain entry of the website allowlist: a pasted address stands for its domain.
pub fn url_entry(e: &str) -> String {
    url::domain(&e.trim().to_lowercase())
}

/// What the entries of a list are compared with.
#[derive(Clone, Copy, PartialEq)]
enum ListKind {
    /// Lower-cased, regexes without regard to case: Windows file names are case-insensitive, so `Excel` must match
    /// `EXCEL` (#387).
    Process,
    /// Exact domains.
    Url,
    /// Like `Url`, plain entries through [`url_entry`]. Not for the ignore list: an entry with a path has never matched
    /// anything there, and must not suddenly ignore (and clear) a whole website.
    UrlWhite,
}

/// Plain entries and regexes of a list. `name` is for the log, which must not show the entries.
fn compile(name: &str, list: &[String], kind: ListKind) -> (HashSet<String>, Vec<Regex>) {
    let mut names = HashSet::new();
    let mut regs = Vec::new();
    let is_regex = if kind == ListKind::Process { looks_like_process_regex } else { looks_like_url_regex };
    for (i, e) in list.iter().enumerate() {
        let e = e.trim();
        if e.is_empty() {
            continue;
        }
        let wild = if kind == ListKind::Process { None } else { wild_host(e) };
        if wild.is_some() || is_regex(e) {
            let fold = wild.is_some() || kind == ListKind::Process;
            match RegexBuilder::new(wild.as_deref().unwrap_or(e)).case_insensitive(fold).build() {
                Ok(r) => regs.push(r),
                Err(_) => log::warn!("{name}: entry {} is not a valid regex", i + 1),
            }
        } else {
            names.insert(match kind {
                ListKind::Process => e.to_lowercase(),
                ListKind::Url => e.to_string(),
                ListKind::UrlWhite => url_entry(e),
            });
        }
    }
    names.remove("");
    (names, regs)
}

/// Whether a process regex matches the name or the path. Without a path (the process cannot be opened) `<name>.exe`
/// stands in for it, so entries like `game.exe` still work.
fn regex_matches_app(regs: &[Regex], process: &str, exe_path: &str) -> bool {
    let file;
    let path = if exe_path.is_empty() {
        file = format!("{process}.exe");
        file.as_str()
    } else {
        exe_path
    };
    regs.iter().any(|r| r.is_match(process) || r.is_match(path))
}

/// Overlay processes known to take the foreground over a game (frame generation, GPU driver overlays): their time
/// goes to the window below them (discussions #368, #410). Matched like [`Filter::is_overlay_process`].
pub const BUILTIN_OVERLAY_PROCESS: &[&str] =
    &["LosslessScaling", "RadeonSoftware", "AMDRSServ", "AMDRSSrcExt", "NVIDIA Overlay", "NVIDIA Share"];

/// Programs whose window titles are never recorded, as [`process_key`]s: password managers (titles can be account
/// names), sign-in windows, and a browser that is not in [`crate::web_insights::BROWSER_PROCESSES`] because its
/// websites are not known either.
const TITLE_PRIVATE: &[&str] = &[
    "sunbrowser",
    "keepass",
    "keepassxc",
    "1password",
    "bitwarden",
    "lastpass",
    "dashlane",
    "enpass",
    "roboform",
    "nordpass",
    "proton pass",
    "credentialuibroker",
    "consent",
    "logonui",
];

/// A process name for comparing: lower-cased, without a trailing `.exe`.
pub fn process_key(name: &str) -> String {
    let n = name.trim().to_lowercase();
    n.strip_suffix(".exe").map(str::to_string).unwrap_or(n)
}

/// Compiled filter rules; rebuild with [`Filter::new`] whenever the config changes.
pub struct Filter {
    ignore_names: HashSet<String>,
    ignore_regs: Vec<Regex>,
    white_enabled: bool,
    white_names: HashSet<String>,
    white_regs: Vec<Regex>,
    url_domains: HashSet<String>,
    /// The user's URL regexes first, then the built-in ones ([`DEFAULT_IGNORE_URL`]).
    url_regs: Vec<Regex>,
    /// How many of `url_regs` come from the user's list.
    url_user_regs: usize,
    url_white_enabled: bool,
    url_white_domains: HashSet<String>,
    url_white_regs: Vec<Regex>,
    /// [`BUILTIN_OVERLAY_PROCESS`] plus the user's `OverlayProcessList`, as [`process_key`]s.
    overlays: HashSet<String>,
    /// Window titles are recorded, see [`Behavior::records_titles`].
    titles: bool,
    /// The user's `TitleIgnoreProcessList`, as [`process_key`]s.
    title_ignore: HashSet<String>,
}

impl Filter {
    pub fn new(b: &Behavior) -> Self {
        let (ignore_names, ignore_regs) = compile("ignored apps", &b.ignore_process_list, ListKind::Process);
        let (white_names, white_regs) = compile("whitelist", &b.process_white_list, ListKind::Process);
        let (url_domains, mut url_regs) = compile("ignored urls", &b.ignore_url_list, ListKind::Url);
        let (url_white_domains, url_white_regs) = compile("url whitelist", &b.url_white_list, ListKind::UrlWhite);
        let url_user_regs = url_regs.len();
        url_regs.extend(DEFAULT_IGNORE_URL.iter().map(|r| Regex::new(r).expect("builtin regex")));
        Self {
            ignore_names,
            ignore_regs,
            // Without a usable entry a white list would stop everything: it does nothing then.
            white_enabled: b.is_white_list && !(white_names.is_empty() && white_regs.is_empty()),
            white_names,
            white_regs,
            url_domains,
            url_regs,
            url_user_regs,
            url_white_enabled: b.is_url_white_list && !(url_white_domains.is_empty() && url_white_regs.is_empty()),
            url_white_domains,
            url_white_regs,
            overlays: BUILTIN_OVERLAY_PROCESS
                .iter()
                .copied()
                .chain(b.overlay_process_list.iter().map(String::as_str))
                .map(process_key)
                .filter(|k| !k.is_empty())
                .collect(),
            titles: b.records_titles(),
            title_ignore: b.title_ignore_process_list.iter().map(|p| process_key(p)).collect(),
        }
    }

    /// Whether `process` (name without `.exe`) is an overlay whose foreground time belongs to the window below it.
    /// Case-insensitive; list entries may carry `.exe`.
    pub fn is_overlay_process(&self, process: &str) -> bool {
        self.overlays.contains(&process_key(process))
    }

    /// Whether the window titles of this program are recorded. Browsers never: websites have their own statistics.
    pub fn records_title(&self, process: &str) -> bool {
        self.titles && !self.title_ignore.contains(&process_key(process)) && can_record_title(process)
    }

    /// Whether this process (by name and executable path) should be tracked. `exe_path` is empty when the process
    /// cannot be opened (elevated / anti-cheat protected games, #99): name and file name rules still apply, rules on
    /// the folder cannot.
    pub fn should_track_app(&self, process: &str, exe_path: &str) -> bool {
        self.counts(process, exe_path, None)
    }

    /// [`Filter::should_track_app`] for a process whose time goes to another app, `to` with name and path
    /// ([`crate::db::Db::leads_to`]): neither may be ignored; on the whitelist one of them is enough.
    pub fn counts(&self, process: &str, exe_path: &str, to: Option<(&str, &str)>) -> bool {
        if process.is_empty() || DEFAULT_IGNORE_PROCESS.iter().any(|p| p.eq_ignore_ascii_case(process)) {
            return false;
        }
        let mut apps = std::iter::once((process, exe_path)).chain(to);
        if apps.clone().any(|(name, path)| self.is_app_ignored(name, path)) {
            return false;
        }
        !self.white_enabled || apps.any(|(name, path)| self.white_names.contains(&name.to_lowercase()) || regex_matches_app(&self.white_regs, name, path))
    }

    /// Matched by the user's ignore list (exact name or regex on name/path, case-insensitive).
    pub fn is_app_ignored(&self, process: &str, exe_path: &str) -> bool {
        self.ignore_names.contains(&process.to_lowercase())
            || regex_matches_app(&self.ignore_regs, process, exe_path)
    }

    fn url_domain_listed(&self, page_url: &str) -> bool {
        !self.url_domains.is_empty() && self.url_domains.contains(&url::domain(page_url))
    }

    pub fn is_url_ignored(&self, page_url: &str) -> bool {
        if page_url.is_empty() {
            return true;
        }
        self.url_domain_listed(page_url) || self.url_regs.iter().any(|r| r.is_match(page_url))
    }

    /// On the user's website allowlist, whether it is switched on or not.
    pub fn is_url_white_listed(&self, page_url: &str) -> bool {
        self.url_white_domains.contains(&url::domain(page_url)) || self.url_white_regs.iter().any(|r| r.is_match(page_url))
    }

    /// Whether time on this page is recorded. Apart from [`Filter::is_url_ignored`], which also decides what counts as
    /// ignored in the lists and what 清空已忽略 deletes: records from before the allowlist stay.
    pub fn should_track_url(&self, page_url: &str) -> bool {
        !self.is_url_ignored(page_url) && (!self.url_white_enabled || self.is_url_white_listed(page_url))
    }

    /// Matched by the user's own URL ignore list (exact domain or regex), leaving out the built-in rules
    /// (`chrome://` and the like). Used to clear the data of ignored sites (#383).
    pub fn is_url_ignored_by_user(&self, page_url: &str) -> bool {
        !page_url.is_empty()
            && (self.url_domain_listed(page_url) || self.url_regs[..self.url_user_regs].iter().any(|r| r.is_match(page_url)))
    }

    /// True when the user's URL ignore list has at least one usable rule.
    pub fn has_user_url_rules(&self) -> bool {
        !self.url_domains.is_empty() || self.url_user_regs > 0
    }

    /// True when only a regex (not an exact entry) ignores this domain.
    pub fn is_url_regex_ignored(&self, page_url: &str) -> bool {
        self.url_regs.iter().any(|r| r.is_match(page_url))
    }
}

/// Whether window titles of this program may be recorded at all, whatever the settings say.
pub fn can_record_title(process: &str) -> bool {
    !crate::web_insights::is_browser_process(process) && !TITLE_PRIVATE.contains(&process_key(process).as_str())
}

// ------------------------------------------------------------- background apps / local sites

/// Words in an app's process name or description that mark installers / updaters (case-sensitive,
/// the listed case variants only — same list as the approved Apps-page mock).
const BG_JUNK: &[&str] = &[
    "安装", "setup", "Setup", "SETUP", "install", "Install", "INSTALL", "Update", "update", "updater", "Updater", "卸载",
    ".tmp", "Uninstall", "uninst", "Unins", "Installer", "redist", "Redist",
];
/// Words that mark system helpers / hosts / services.
const BG_SYS: &[&str] = &[
    "Host", "Broker", "Surrogate", "Service", "服务", "rundll32", "regsvr32", "dllhost", "WerFault", "问题报告", "crashpad",
    "WebView", "webview", "AppEx", "helper", "Helper", "msiexec",
];
/// The words match, but it is something the user opens: WeChat mini programs (#161).
const BG_NEVER: &[&str] = &["WeChatAppEx"];
/// Apps used at least this long (all time) are never background, except [`BG_ALWAYS`].
pub const BG_MAX_TOTAL_SECONDS: i64 = 50 * 3600;
/// Matched apps that stay background however long they ran.
const BG_ALWAYS: &[&str] = &["steamwebhelper"];

/// "后台程序" rule (design 14 §7.5), shared by the Apps list and its charts so their numbers agree:
/// the process name or description contains an installer / system-helper word AND the app was used
/// less than 50 h in total (steamwebhelper: always, WeChatAppEx: never).
pub fn is_background_app(process: &str, description: &str, total_seconds: i64) -> bool {
    if BG_NEVER.contains(&process) || (total_seconds >= BG_MAX_TOTAL_SECONDS && !BG_ALWAYS.contains(&process)) {
        return false;
    }
    BG_JUNK.iter().chain(BG_SYS).any(|w| process.contains(w) || description.contains(w))
}

/// 安装 / 更新程序 (design 16 §3.5): the process name, the description or the file name (last segment of `file`)
/// contains one of the installer / updater words of [`BG_JUNK`] (case-sensitive, like [`is_background_app`]).
/// Unlike the 后台程序 rule there is no 50 h cap: an installer stays an installer however long it ran.
pub fn is_installer(process: &str, description: &str, file: &str) -> bool {
    let base = file.rsplit(['\\', '/']).next().unwrap_or(file);
    BG_JUNK.iter().any(|w| process.contains(w) || description.contains(w) || base.contains(w))
        || versioned_package(process)
        || versioned_package(base)
}

/// A downloaded package name: a `-1.2.3` version together with a platform / pre-release word
/// (`T3-Code-0.1.11-x64`, `deepseek-harness-0.2.2-rc.5-win-x64`, `QQ-9.9.15-26909-win64`).
fn versioned_package(name: &str) -> bool {
    static VER: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    static TAG: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let ver = VER.get_or_init(|| Regex::new(r"-\d+\.\d+\.\d+").expect("regex"));
    let tag = TAG.get_or_init(|| Regex::new(r"(?i)x64|win|(^|[-_.])rc([-_.\d]|$)").expect("regex"));
    ver.is_match(name) && tag.is_match(name)
}

/// "本机地址" rule for sites (design 14 §7.1): empty domain, `localhost`, any IPv4 literal (with or without a
/// port), `[::1]`, and browser-internal pages (`chrome-*`, `edge-*`, `about`, `file`).
pub fn is_local_site(domain: &str) -> bool {
    let d = domain.trim();
    if d.is_empty() || d.starts_with("localhost") || d.starts_with("[::1]") {
        return true;
    }
    if d.starts_with("chrome-") || d.starts_with("edge-") || d == "about" || d.starts_with("about:") || d == "file" || d.starts_with("file:") {
        return true;
    }
    // IPv4 literal: four dot-separated digit groups at the start (port / path allowed after).
    let host = d.split([':', '/']).next().unwrap_or(d);
    let parts: Vec<&str> = host.split('.').collect();
    parts.len() == 4 && parts.iter().all(|p| !p.is_empty() && p.len() <= 3 && p.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_rules() {
        let b = Behavior {
            ignore_process_list: vec!["steam".into(), r"^C:\\Games\\.*".into()],
            ..Default::default()
        };
        let f = Filter::new(&b);
        assert!(!f.should_track_app("steam", r"C:\steam.exe"));
        assert!(!f.should_track_app("game", r"C:\Games\game.exe"));
        assert!(!f.should_track_app("dwm", r"C:\Windows\dwm.exe"));
        assert!(f.should_track_app("Code", r"C:\Code.exe"));
        // #99: a protected game whose path cannot be read is still tracked by name; name rules still apply
        assert!(f.should_track_app("GenshinImpact", ""));
        assert!(!f.should_track_app("steam", ""));
        assert!(!f.should_track_app("", ""));
    }

    /// Entries written as `name.exe` also match when the path cannot be read, in both lists.
    #[test]
    fn exe_entries_match_without_a_path() {
        let list = vec!["Game.exe".to_string(), r"^D:\\Work\\.*".to_string()];
        let f = Filter::new(&Behavior { ignore_process_list: list.clone(), ..Default::default() });
        assert!(!f.should_track_app("game", ""));
        assert!(!f.should_track_app("game", r"C:\x\Game.exe"));
        assert!(f.should_track_app("other", ""));
        let f = Filter::new(&Behavior { is_white_list: true, process_white_list: list, ..Default::default() });
        assert!(f.should_track_app("game", "") && f.should_track_app("game", r"C:\x\Game.exe"));
        assert!(!f.should_track_app("other", ""));
        assert!(f.should_track_app("other", r"D:\Work\other.exe") && !f.should_track_app("other", r"C:\other.exe"));
    }

    /// #387: names and regexes match regardless of case (Windows file names are case-insensitive).
    #[test]
    fn process_rules_ignore_case() {
        let b = Behavior {
            ignore_process_list: vec!["Steam".into(), r"^c:\\games\\.*".into()],
            is_white_list: true,
            process_white_list: vec!["Excel".into(), "^winword$".into(), "Code".into(), "steamwebhelper".into(), "game".into()],
            ..Default::default()
        };
        let f = Filter::new(&b);
        assert!(f.is_app_ignored("steam", r"C:\steam.exe") && f.is_app_ignored("STEAM", ""));
        assert!(f.is_app_ignored("game", r"C:\Games\game.exe"), "path regex, other case");
        assert!(f.should_track_app("EXCEL", r"C:\Office\EXCEL.EXE"));
        assert!(f.should_track_app("WINWORD", r"C:\Office\WINWORD.EXE"));
        assert!(f.should_track_app("code", r"C:\code.exe"));
        assert!(!f.should_track_app("chrome", r"C:\chrome.exe"), "not on the white list");
        assert!(!f.should_track_app("Game", r"C:\Games\game.exe"), "ignored wins over white");
        assert!(!f.should_track_app("TAI", r"C:\Tai\Tai.exe"), "built-in exclusions too");
    }

    #[test]
    fn overlay_processes() {
        let f = Filter::new(&Behavior { overlay_process_list: vec!["MyOverlay.exe".into(), " ".into()], ..Default::default() });
        assert!(f.is_overlay_process("LosslessScaling") && f.is_overlay_process("losslessscaling"));
        assert!(f.is_overlay_process("NVIDIA Overlay") && f.is_overlay_process("RadeonSoftware"));
        assert!(f.is_overlay_process("myoverlay"), "user entry, .exe and case dropped");
        assert!(!f.is_overlay_process("") && !f.is_overlay_process("Code"));
        assert!(!Filter::new(&Behavior::default()).is_overlay_process("MyOverlay"));
    }

    #[test]
    fn programs_without_window_titles() {
        let on = Behavior { is_title_notice_shown: true, title_ignore_process_list: vec!["WeChat.exe".into()], ..Default::default() };
        let f = Filter::new(&on);
        assert!(f.records_title("WINWORD") && f.records_title("Code"));
        for p in ["wechat", "WECHAT.EXE", "chrome", "msedge.exe", "KeePass.exe", "1Password", "Proton Pass"] {
            assert!(!f.records_title(p), "{p}");
        }
        assert!(!can_record_title("Bitwarden") && can_record_title("WeChat"));
        // off, or the user has not been told yet
        for b in [Behavior { is_window_title_enabled: false, ..on.clone() }, Behavior::default()] {
            assert!(!Filter::new(&b).records_title("WINWORD"));
        }
    }

    #[test]
    fn versioned_packages_are_installers() {
        assert!(is_installer("T3-Code-0.1.11-x64", "T3 Code is an open-source desktop app", r"C:\d\T3-Code-0.1.11-x64.exe"));
        assert!(is_installer("deepseek-harness-0.2.2-rc.5-win-x64", "Electron desktop shell", ""));
        assert!(is_installer("x", "", r"C:\Users\a\Downloads\QQ-9.9.15-26909-win64.exe"));
        assert!(!is_installer("python-3.12.5", "Python", r"C:\p\python-3.12.5.exe"), "a version alone is not enough");
        assert!(!is_installer("winword", "Microsoft Word", r"C:\Office\WINWORD.EXE"), "a platform word alone is not enough");
        assert!(!is_installer("studio64", "Android Studio", r"D:\android-studio-2024.3.2.14-windows\bin\studio64.exe"));
    }

    #[test]
    fn whitelist() {
        let b = Behavior { is_white_list: true, process_white_list: vec!["Code".into()], ..Default::default() };
        let f = Filter::new(&b);
        assert!(f.should_track_app("Code", r"C:\Code.exe"));
        assert!(!f.should_track_app("chrome", r"C:\chrome.exe"));
    }

    /// An app that was merged into another one: `old` with its path goes to `New`.
    #[test]
    fn a_process_that_counts_for_another_app() {
        let rule = |ignore: &[&str], white: &[&str]| {
            let v = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
            Filter::new(&Behavior { ignore_process_list: v(ignore), process_white_list: v(white), is_white_list: !white.is_empty(), ..Default::default() })
        };
        let counts = |f: &Filter| f.counts("old", r"C:\a\old.exe", Some(("New", r"D:\b\New.exe")));
        assert!(counts(&rule(&[], &[])));
        for ignored in ["old", "new", r"C:\\a\\.*", r"D:\\b\\.*"] {
            assert!(!counts(&rule(&[ignored], &[])), "{ignored}");
            assert!(!counts(&rule(&[ignored], &["old", "new"])), "{ignored}");
        }
        for white in ["OLD", "new", r"D:\\b\\.*"] {
            assert!(counts(&rule(&[], &[white])), "{white}");
        }
        assert!(!counts(&rule(&[], &["other"])));
        assert!(!rule(&[], &[]).counts("Taskmgr", "", Some(("New", ""))));
    }

    fn urls(white: &[&str], ignored: &[&str]) -> Filter {
        let v = |l: &[&str]| l.iter().map(|s| s.to_string()).collect();
        Filter::new(&Behavior { is_url_white_list: true, url_white_list: v(white), ignore_url_list: v(ignored), ..Default::default() })
    }

    #[test]
    fn url_whitelist() {
        let f = urls(&["github.com", r"^https://docs\.rs/.*", "https://Example.org/", "https://www.bilibili.com/video/"], &[]);
        for u in ["https://github.com/x", "https://docs.rs/a", "https://example.org/z", "https://www.bilibili.com/"] {
            assert!(f.should_track_url(u), "{u}");
        }
        for u in ["https://gist.github.com/x", "https://reddit.com/", "chrome://settings", ""] {
            assert!(!f.should_track_url(u), "{u}");
        }
        // what is not on the list is not "ignored": its records stay, and stay visible
        assert!(!f.is_url_ignored("https://reddit.com/") && !f.is_url_ignored_by_user("https://reddit.com/") && !f.has_user_url_rules());
        // the ignore list wins
        let f = urls(&["github.com", "a.com"], &["github.com"]);
        assert!(!f.should_track_url("https://github.com/x") && f.should_track_url("https://a.com/"));
        // switched off
        let f = Filter::new(&Behavior { url_white_list: vec!["a.com".into()], ..Default::default() });
        assert!(f.should_track_url("https://reddit.com/") && f.is_url_white_listed("https://a.com/x"));
    }

    #[test]
    fn whitelists_without_a_usable_entry_do_nothing() {
        for list in [vec![], vec![" "], vec!["("], vec!["https://"]] {
            assert!(urls(&list, &[]).should_track_url("https://reddit.com/"), "{list:?}");
        }
        for list in [vec![], vec![" ".to_string()], vec!["[".to_string()]] {
            let f = Filter::new(&Behavior { is_white_list: true, process_white_list: list.clone(), ..Default::default() });
            assert!(f.should_track_app("chrome", r"C:\chrome.exe"), "{list:?}");
        }
        // `(` is an ordinary character in a process name
        let f = Filter::new(&Behavior { is_white_list: true, process_white_list: vec!["(".into()], ..Default::default() });
        assert!(!f.should_track_app("chrome", r"C:\chrome.exe"));
    }

    #[test]
    fn domain_wildcards_in_both_url_lists() {
        let (white, ignored) = (urls(&["*.GitHub.com"], &[]), urls(&[], &["*.GitHub.com"]));
        for u in ["https://gist.github.com/x", "https://github.com/", "github.com", "http://api.github.com:8080/x"] {
            assert!(white.should_track_url(u) && ignored.is_url_ignored_by_user(u) && ignored.is_url_regex_ignored(u), "{u}");
        }
        for u in ["https://notgithub.com/", "https://x.com/github.com", "https://github.com.cn/", "https://x.com/?u=a.github.com/"] {
            assert!(!white.should_track_url(u) && !ignored.is_url_ignored(u), "{u}");
        }
        // an address with a path has never ignored anything: that stays
        assert!(!urls(&[], &["https://www.bilibili.com/video/"]).is_url_ignored("https://www.bilibili.com/"));
    }

    #[test]
    fn a_bad_entry_is_logged_without_its_text() {
        let logs = crate::diag::testlog::capture(|| {
            Filter::new(&Behavior { ignore_url_list: vec!["a.com".into(), "(secret".into()], ..Default::default() });
        });
        assert_eq!(logs.len(), 1, "{logs:?}");
        assert!(logs[0].contains("ignored urls: entry 2") && !logs[0].contains("secret"), "{logs:?}");
    }

    #[test]
    fn url_rules() {
        let b = Behavior { ignore_url_list: vec!["localhost:3000".into(), r"^https://mail\.".into()], ..Default::default() };
        let f = Filter::new(&b);
        assert!(f.is_url_ignored("http://localhost:3000/x"));
        assert!(f.is_url_ignored("https://mail.google.com/"));
        assert!(f.is_url_ignored("chrome://settings"));
        assert!(!f.is_url_ignored("https://github.com"));
        // the user's own rules only (no chrome://)
        assert!(f.has_user_url_rules());
        assert!(f.is_url_ignored_by_user("http://localhost:3000/x") && f.is_url_ignored_by_user("https://mail.google.com/"));
        assert!(!f.is_url_ignored_by_user("chrome://settings") && !f.is_url_ignored_by_user(""));
        assert!(!Filter::new(&Behavior::default()).has_user_url_rules());
        // a bad regex entry is skipped, not fatal
        let f = Filter::new(&Behavior { ignore_url_list: vec!["(".into()], ..Default::default() });
        assert!(!f.is_url_ignored("https://github.com"));
    }
}
