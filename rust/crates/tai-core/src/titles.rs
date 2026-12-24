//! Window titles: from what a program shows in its title bar to the name of a document or window.
//!
//! The database only ever holds cleaned titles, and [`clean_title`] is the only place that makes them. It takes away
//! what the program adds (its own name, "not saved" marks, "Read-Only") and what changes by itself (unread counts,
//! progress, frame rates), so one document stays one name.
//!
//! Titles are private: they never go to the log or into an error text, a panic text included. So nothing here cuts a
//! title at a byte position.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use chrono::{Duration, NaiveDateTime};
use regex::Regex;

use crate::filter::process_key;

/// Longest stored title, in characters.
pub const TITLE_MAX_CHARS: usize = 200;

/// A cleaned title; empty = the window has no usable name.
#[derive(Clone, PartialEq, Eq)]
pub struct WindowTitle(Arc<str>);

impl WindowTitle {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl From<&str> for WindowTitle {
    fn from(s: &str) -> Self {
        Self(s.into())
    }
}

impl Default for WindowTitle {
    fn default() -> Self {
        "".into()
    }
}

/// Without the text: observations end up in debug output.
impl std::fmt::Debug for WindowTitle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "WindowTitle({} chars)", self.0.chars().count())
    }
}

const OFFICE: &[&str] = &["winword", "excel", "powerpnt", "wps", "et", "wpp", "wpspdf"];
const PDF: &[&str] = &["acrobat", "acrord32", "foxitpdfreader", "foxitreader", "foxitphantompdf", "foxitpdfeditor", "sumatrapdf"];
/// Their titles start with the number of unread messages.
const CHAT: &[&str] = &[
    "telegram", "discord", "slack", "ms-teams", "teams", "whatsapp", "whatsapp.root", "qq", "tim", "wechat", "weixin", "dingtalk", "feishu",
    "lark", "wxwork", "outlook", "olk", "thunderbird", "foxmail", "signal",
];
/// Their titles start with the progress.
const ZIP: &[&str] = &["7zg", "7zfm", "winrar", "bandizip"];

/// What a program calls itself in its titles, besides its process name and file description.
fn aliases(process: &str) -> &'static [&'static str] {
    match process {
        "winword" => &["word", "microsoft word"],
        "excel" => &["microsoft excel"],
        "powerpnt" => &["powerpoint", "microsoft powerpoint"],
        "wps" | "et" | "wpp" | "wpspdf" => &["wps office", "wps 文字", "wps 表格", "wps 演示", "wps pdf"],
        "acrobat" | "acrord32" => &[
            "adobe acrobat",
            "adobe acrobat reader",
            "adobe acrobat pro",
            "adobe acrobat reader dc",
            "adobe acrobat pro dc",
            "adobe reader",
        ],
        "foxitpdfreader" | "foxitreader" => &["foxit pdf reader", "foxit reader"],
        "foxitpdfeditor" => &["foxit pdf editor"],
        "explorer" => &["文件资源管理器", "file explorer"],
        "notepad" => &["记事本"],
        "devenv" => &["microsoft visual studio"],
        "code" => &["visual studio code"],
        "photoshop" => &["adobe photoshop"],
        "vlc" => &["vlc 媒体播放器", "vlc media player"],
        "vmware" => &["vmware workstation", "vmware workstation pro"],
        _ => &[],
    }
}

/// What Office and WPS put between the file name and their own name.
const OFFICE_STATES: &[&str] = &[
    "只读", "read-only", "兼容模式", "compatibility mode", "已保存", "saved", "已保存到这台电脑", "saved to this pc", "受保护的视图",
    "protected view", "自动恢复", "autorecovered", "已恢复", "repaired", "已修复",
];

/// A playing time, `1:02:03` or `12:31 / 45:00`. A plain `12:31` may as well be a time of day.
const CLOCK: &str =
    r"(?:\d{1,3}:\d{2}:\d{2}(?:\.\d+)?|\d{1,3}:\d{2}(?::\d{2})?)\s*/\s*\d{1,3}:\d{2}(?::\d{2})?|\d{1,3}:\d{2}:\d{2}(?:\.\d+)?";
/// A number that says nothing about the window when it stands alone.
const NUM: &str = r"fps\s*[:=：]?\s*\d+(?:\.\d+)?|\d+(?:\.\d+)?\s*fps|(?:已完成|完成)\s*\d{1,3}(?:\.\d+)?\s*%|\d{1,3}(?:\.\d+)?\s*%(?:\s*(?:complete|completed|done|已完成|完成))?";
/// Numbers taken out anywhere once they were seen counting, see [`TitleCleaner`].
const COUNTER: &str = r"\b(?:fps|vps)\s*[:=：]?\s*\d+(?:\.\d+)?|\d+(?:\.\d+)?\s*(?:fps\b|vps\b|ms\b|%|[kmg]i?b/s)";

/// Regexes without regard to case, built on first use.
macro_rules! regexes {
    ($($name:ident = $($part:expr),+;)+) => {
        $(static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new(&["(?i)", $($part),+].concat()).expect("builtin regex"));)+
    };
}

regexes! {
    NOT_RESPONDING = r"\s*[(（](?:not responding|未响应|无响应|沒有回應)[)）]$";
    // "Not saved" marks and the spinners of command line programs.
    MARKS = r"^(?:[*●•○◌\u{2800}-\u{28ff}\u{2733}\u{2736}\u{273b}\u{273d}\u{2722}\u{23f3}]+\s*)+";
    MARK_AT_END = r"\s*[*●•]$";
    UNREAD = r"^[(\[【（]\s*\d{1,4}\+?\s*(?:条消息|条新消息|封私信|unread)?\s*[)\]】）]\s*";
    COUNT_AT_END = r"\s*[-–—]?\s*[(（]\d{1,4}\+?[)）]$";
    ZIP_PROGRESS = r"^\d{1,3}(?:\.\d+)?\s*%\s+";
    ADMIN = r"^(?:(?:select|选择)\s+)?(?:administrator|管理员)\s*[:：]\s*";
    IMAGE_ZOOM = r"\s+@\s*\d+(?:\.\d+)?\s*%.*$";
    NUM_IN_BRACKETS = r"\s*[(\[【（]\s*(?:", NUM, "|", CLOCK, r"|\d{1,3}:\d{2})\s*[)\]】）]";
    ONLY_NUM = "^(?:", NUM, "|", CLOCK, ")$";
    COUNTERS = COUNTER, "|", CLOCK;
    EMPTY_BRACKETS = r"\s*[(\[【（][\s,，;；/|·-]*[)\]】）]";
    OFFICE_TAG = r"\s*\[(?:只读|read-only|兼容模式|compatibility mode|受保护的视图|protected view)\]\s*";
    SLIDE_SHOW = r"^(?:powerpoint 幻灯片放映|powerpoint slide show)\s*[-–—]\s*\[(.+)\]$";
    SUMATRA = r"^(.+?) - \[.*\] - sumatrapdf(?: \((?:64|32)-bit\))?$";
    SEPARATOR = r"\s+([-–—|·])\s+";
    LONE_AT_START = r"^(?:[-–—|·](?:\s+|$))+";
    LONE_AT_END = r"(?:(?:^|\s+)[-–—|·])+$";
    NAME_IN_BRACKETS = r"\s*\[([^\[\]]+)\]$";
    MORE_TABS = r"\s+(?:和另外 \d+ 个选项卡|and \d+ more tabs?)$";
    WINDOW_NUMBER = r":\d{1,2}$";
    FULL_PATH = r"^(?:[a-z]:|\\)[\\/].*[\\/]([^\\/]+)$";
}

/// Characters without a look of their own: direction marks, joiners, the variation selectors of emoji.
fn is_invisible(c: char) -> bool {
    matches!(c,
        '\0'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{7f}' | '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206f}' | '\u{fe0e}' | '\u{fe0f}' | '\u{feff}' | '\u{fffd}')
}

/// Visible characters only, runs of white space as one space.
fn one_line(s: &str) -> String {
    let s: String = s.chars().filter(|c| !is_invisible(*c)).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `s` without what `r` finds first.
fn without(r: &Regex, s: &str) -> String {
    r.replace(s, "").into_owned()
}

/// Which special rules a program needs.
struct Kind {
    office: bool,
    /// Office and PDF readers: numbers belong to the file name.
    doc: bool,
    chat: bool,
    zip: bool,
}

impl Kind {
    fn of(key: &str) -> Self {
        let office = OFFICE.contains(&key);
        Self { office, doc: office || PDF.contains(&key), chat: CHAT.contains(&key), zip: ZIP.contains(&key) }
    }
}

/// The name of the window with the title `raw`; None when nothing with a letter or digit is left. `description` is the
/// file description of the program.
pub fn clean_title(process: &str, description: &str, raw: &str) -> Option<String> {
    clean(&process_key(process), description, raw, false)
}

fn clean(key: &str, description: &str, raw: &str, counters: bool) -> Option<String> {
    let kind = Kind::of(key);
    let description = description.trim().to_lowercase();
    let is_own_name = |s: &str| {
        let s = s.trim().to_lowercase();
        let s = s.strip_suffix("(64-bit)").or_else(|| s.strip_suffix("(32-bit)")).unwrap_or(&s).trim_end();
        s == key || s == description || aliases(key).contains(&s)
    };

    let mut s = without(&NOT_RESPONDING, &one_line(raw));
    s = without(&MARKS, &s);
    if kind.chat {
        s = without(&UNREAD, &s);
    }
    if kind.zip {
        s = without(&ZIP_PROGRESS, &s);
    }
    s = without(&ADMIN, &s);
    if !kind.doc {
        s = without(&IMAGE_ZOOM, &s);
        s = NUM_IN_BRACKETS.replace_all(&s, "").into_owned();
        if counters {
            s = COUNTERS.replace_all(&s, "").into_owned();
            s = EMPTY_BRACKETS.replace_all(&s, "").into_owned();
        }
    }
    if kind.office {
        s = OFFICE_TAG.replace_all(&s, " ").trim().to_string();
        s = SLIDE_SHOW.replace(&s, "$1").into_owned();
    }
    if key == "sumatrapdf" {
        s = SUMATRA.replace(&s, "$1").into_owned();
    }

    // The parts between " - " and the like, each with the separator in front of it.
    let mut parts: Vec<(String, String)> = Vec::new();
    let (mut from, mut sep) = (0, String::new());
    let ends = SEPARATOR.captures_iter(&s).map(|c| {
        let all = c.get(0).expect("whole match");
        (all.start(), all.end(), format!(" {} ", &c[1]))
    });
    for (end, next, next_sep) in ends.chain([(s.len(), s.len(), String::new())]) {
        let p = without(&MARK_AT_END, &without(&MARKS, s[from..end].trim()));
        let p = without(&LONE_AT_END, &without(&LONE_AT_START, &p)).trim().to_string();
        let state = kind.office && !parts.is_empty() && OFFICE_STATES.contains(&p.to_lowercase().as_str());
        if !p.is_empty() && !state && (kind.doc || !ONLY_NUM.is_match(&p)) {
            parts.push((sep, p));
        }
        (from, sep) = (next, next_sep);
    }
    while parts.len() > 1 && is_own_name(&parts[parts.len() - 1].1) {
        parts.pop();
    }
    while kind.office && parts.len() > 1 && is_own_name(&parts[0].1) {
        parts.remove(0);
    }
    let mut s = String::new();
    for (i, (sep, p)) in parts.iter().enumerate() {
        if i > 0 {
            s.push_str(sep);
        }
        s.push_str(p);
    }

    if NAME_IN_BRACKETS.captures(&s).is_some_and(|c| is_own_name(&c[1])) {
        s = keep_some(&NAME_IN_BRACKETS, s);
    }
    if key == "explorer" {
        s = without(&MORE_TABS, &s);
    }
    if kind.office {
        s = without(&WINDOW_NUMBER, &s);
    }
    if kind.chat {
        s = keep_some(&COUNT_AT_END, s);
    }
    if kind.doc || key == "notepad++" {
        s = FULL_PATH.replace(&s, "$1").into_owned();
    }
    let s: String = s.chars().take(TITLE_MAX_CHARS).collect();
    let s = s.trim();
    s.chars().any(char::is_alphanumeric).then(|| s.to_string())
}

/// [`without`], unless nothing would be left.
fn keep_some(r: &Regex, s: String) -> String {
    let t = without(r, &s);
    if t.trim().is_empty() { s } else { t }
}

/// [`clean_title`] for titles as they come in, one after the other. It notices programs that count in their title
/// (frame rate, progress, playing time): when only such numbers changed twice in a row, they are taken out of the
/// titles of that program from then on. Before that they stay, because "100% Orange Juice" is a name.
#[derive(Default)]
pub struct TitleCleaner(HashMap<String, Seen>);

/// The last title of one program.
#[derive(Default)]
struct Seen {
    raw: String,
    /// `raw` with every counter replaced by the same sign.
    masked: String,
    /// Changes in a row in which only counters differed.
    counted: u8,
    counters: bool,
    clean: WindowTitle,
}

impl TitleCleaner {
    /// Empty when the window has no usable name.
    pub fn clean(&mut self, process: &str, description: &str, raw: &str) -> WindowTitle {
        let key = process_key(process);
        let kind = Kind::of(&key);
        let seen = self.0.entry(key.clone()).or_default();
        if seen.raw == raw {
            return seen.clean.clone();
        }
        if !seen.counters && !kind.doc && key != "explorer" {
            let masked = COUNTERS.replace_all(raw, "\0").into_owned();
            seen.counted = if masked == seen.masked { seen.counted + 1 } else { 0 };
            seen.counters = seen.counted >= 2;
            seen.masked = masked;
        }
        seen.raw = raw.to_string();
        seen.clean = clean(&key, description, raw, seen.counters).unwrap_or_default().as_str().into();
        seen.clean.clone()
    }
}

/// A title in front for less than this goes to the one before it: a click through some windows is not use of each.
pub const TITLE_MIN_SECS: i64 = 3;
/// More than this of such short titles in a row counts for no window at all.
pub const TITLE_RUN_SECS: i64 = 10;

/// `[from, to)` with one title; an empty title = other windows.
pub(crate) type Span = (NaiveDateTime, NaiveDateTime, WindowTitle);

/// The titles of the app in front during one session. The spans it gives out cover the session without a gap, so they
/// add up to the time of the app.
#[derive(Debug, Clone)]
pub(crate) struct TitleTrack {
    /// Everything before is given out.
    from: NaiveDateTime,
    /// When each title came up; the first one not after `from`.
    marks: Vec<(NaiveDateTime, WindowTitle)>,
    /// The title given out last.
    last: Option<WindowTitle>,
}

impl TitleTrack {
    pub fn new(at: NaiveDateTime, title: WindowTitle) -> Self {
        Self { from: at, marks: vec![(at, title)], last: None }
    }

    pub fn see(&mut self, at: NaiveDateTime, title: &WindowTitle) {
        if self.marks.last().is_none_or(|m| m.1 != *title) {
            self.marks.push((at, title.clone()));
        }
    }

    /// The spans up to `end` that are decided. Titles seen up to `now` help to decide; a short title at the end waits
    /// for what comes after it. `closing`: nothing comes after `end`.
    pub fn cut(&mut self, end: NaiveDateTime, now: NaiveDateTime, closing: bool) -> Vec<Span> {
        let now = if closing { end } else { now };
        let mut runs: Vec<Span> = Vec::new();
        for (i, (at, title)) in self.marks.iter().enumerate() {
            let to = self.marks.get(i + 1).map_or(now, |m| m.0.min(now));
            push_span(&mut runs, (self.from.max(*at), to, title.clone()));
        }
        let mut out: Vec<Span> = Vec::new();
        let mut last = self.last.clone();
        let mut wait: Vec<Span> = Vec::new();
        for r in runs {
            if (r.1 - r.0).num_seconds() >= TITLE_MIN_SECS || last.as_ref() == Some(&r.2) {
                settle(&mut out, &mut wait, last.as_ref().or(Some(&r.2)));
                last = Some(r.2.clone());
                push_span(&mut out, r);
            } else {
                wait.push(r);
            }
        }
        if closing {
            settle(&mut out, &mut wait, last.as_ref());
        } else if let [first, .., newest] = wait.as_slice() {
            if (newest.0 - first.0).num_seconds() > TITLE_RUN_SECS {
                push_span(&mut out, (first.0, newest.0, WindowTitle::default()));
            }
        }
        out.retain(|s| s.0 < end);
        let Some(s) = out.last_mut() else { return out };
        s.1 = s.1.min(end);
        (self.from, self.last) = (s.1, Some(s.2.clone()));
        let current = self.marks.iter().rposition(|m| m.0 <= self.from).unwrap_or(0);
        self.marks.drain(..current);
        out
    }
}

/// Decide the short titles in `wait`: they go to the window `to`, without one to the longest of them, and to no window
/// when they are many.
fn settle(out: &mut Vec<Span>, wait: &mut Vec<Span>, to: Option<&WindowTitle>) {
    let (Some(a), Some(b)) = (wait.first().map(|s| s.0), wait.last().map(|s| s.1)) else { return };
    let title = if b - a > Duration::seconds(TITLE_RUN_SECS) {
        WindowTitle::default()
    } else {
        to.or(wait.iter().max_by_key(|s| s.1 - s.0).map(|s| &s.2)).cloned().unwrap_or_default()
    };
    push_span(out, (a, b, title));
    wait.clear();
}

/// Add a span that follows the last one; one with the same title becomes part of it.
fn push_span(v: &mut Vec<Span>, s: Span) {
    if s.0 >= s.1 {
        return;
    }
    match v.last_mut() {
        Some(l) if l.2 == s.2 => l.1 = s.1,
        _ => v.push(s),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(process: &str, description: &str, raw: &str, want: &str) {
        let got = clean_title(process, description, raw);
        assert_eq!(got.as_deref(), Some(want), "{process}: {raw}");
        assert_eq!(clean_title(process, description, want).as_deref(), Some(want), "{process}: {want} once more");
    }

    #[test]
    fn names_that_stay() {
        for (process, title) in [
            ("MuMuPlayer", "MuMu模拟器12-1"),
            ("dnplayer", "雷电模拟器-1"),
            ("HD-Player", "BlueStacks App Player 1"),
            ("idea64", "shop – OrderService.java [shop.main]"),
            ("javaw", "Minecraft 1.21.4 - 单人游戏"),
            ("WeChatAppEx", "腾讯文档"),
            ("explorer", "新建文件夹 (2)"),
            ("EXCEL", "Excel"),
            ("game", "100% Orange Juice"),
            ("notes", "Meeting 12:30"),
        ] {
            check(process, "", title, title);
        }
    }

    #[test]
    fn names_without_what_programs_add() {
        for (process, raw, want) in [
            ("Code", "● store.rs - Tai - Visual Studio Code", "store.rs - Tai"),
            ("devenv", "Tai - MainWindow.xaml.cs* - Microsoft Visual Studio", "Tai - MainWindow.xaml.cs"),
            ("WINWORD", "季度总结.docx  -  兼容模式 - Word", "季度总结.docx"),
            ("WINWORD", "季度总结.docx:2 - Word", "季度总结.docx"),
            ("WINWORD", "报告(2).docx - Word", "报告(2).docx"),
            ("WINWORD", "报告 - 终稿.docx - Word", "报告 - 终稿.docx"),
            ("WINWORD", "Saved - Word", "Saved"),
            ("EXCEL", "预算 2026.xlsx [只读] - Excel", "预算 2026.xlsx"),
            ("EXCEL", "预算 2026.xlsx - Saved - Excel", "预算 2026.xlsx"),
            ("EXCEL", "预算 2026.xlsx  -  Protected View - Excel", "预算 2026.xlsx"),
            ("EXCEL", "Microsoft Excel - 预算.xls", "预算.xls"),
            ("EXCEL", "进度(80%).xlsx - Excel", "进度(80%).xlsx"),
            ("POWERPNT", "PowerPoint 幻灯片放映 - [年会.pptx]", "年会.pptx"),
            ("wps", "会议纪要.docx * - WPS Office", "会议纪要.docx"),
            ("et", "工资表.xlsx - WPS 表格", "工资表.xlsx"),
            ("Acrobat", "说明书.pdf - Adobe Acrobat Reader (64-bit)", "说明书.pdf"),
            ("SumatraPDF", "paper.pdf - [Deep Learning - A Survey] - SumatraPDF", "paper.pdf"),
            ("SumatraPDF", r"D:\书 - 旧\a.pdf - SumatraPDF", "a.pdf"),
            ("Acrobat", r"\\nas\share\a.pdf - Adobe Acrobat", "a.pdf"),
            ("notepad++", r"*D:\docs\list.txt - Notepad++", "list.txt"),
            ("Photoshop", "海报.psd @ 66.7% (图层 1, RGB/8#) *", "海报.psd"),
            ("WindowsTerminal", "管理员: Windows PowerShell", "Windows PowerShell"),
            ("cmd", r"选择 管理员: C:\Windows\system32\cmd.exe", r"C:\Windows\system32\cmd.exe"),
            ("explorer", "下载 和另外 2 个选项卡 - 文件资源管理器", "下载"),
            ("Telegram", "(12) Rust 中文", "Rust 中文"),
            ("Telegram", "Rust 中文 – (12)", "Rust 中文"),
            ("Discord", "(3) #综合 | 开发群 - Discord", "#综合 | 开发群"),
            ("vmware", "Windows 11 x64 - VMware Workstation", "Windows 11 x64"),
            ("vlc", "电影.mkv - VLC 媒体播放器", "电影.mkv"),
            ("foobar2000", "周杰伦 - 晴天  [foobar2000]", "周杰伦 - 晴天"),
            ("7zG", "45% 正在解压缩 素材.7z", "正在解压缩 素材.7z"),
            ("notepad", "50% 折扣方案.txt - Notepad", "50% 折扣方案.txt"),
            ("game", "My Game - 143 FPS", "My Game"),
            ("game", "My Game [FPS: 59.9]", "My Game"),
            ("game", "My\u{200b} Game\u{202c}  (未响应)", "My Game"),
            ("claude", "⠐ ✳ Fix the build", "Fix the build"),
        ] {
            check(process, "", raw, want);
        }
        check("PotPlayerMini64", "PotPlayer", "[00:12:31/01:45:02] 电影.mkv - PotPlayer", "电影.mkv");
        check("mspaint", "画图", "Saved - 画图", "Saved");
    }

    #[test]
    fn titles_without_a_name() {
        for raw in ["", " ", "* - ", " - ", "●", "\u{200b}"] {
            assert_eq!(clean_title("x", "", raw), None, "{raw:?}");
        }
        assert_eq!(clean_title("explorer", "", "已完成 45%"), None);
        assert_eq!(clean_title("x", "", &"报".repeat(300)), Some("报".repeat(TITLE_MAX_CHARS)));
    }

    /// The titles of one program in turn, and what the last one becomes.
    fn row(process: &str, titles: &[&str]) -> Vec<String> {
        let mut c = TitleCleaner::default();
        titles.iter().map(|t| c.clean(process, "", t).as_str().to_string()).collect()
    }

    #[test]
    fn numbers_that_count_are_left_out() {
        assert_eq!(row("game", &["My Game 143 FPS", "My Game 142 FPS", "My Game 141 FPS", "My Game 90 FPS"])[2..], ["My Game", "My Game"]);
        assert_eq!(row("game", &["My Game (143 fps, 6.9 ms)", "My Game (142 fps, 7.0 ms)", "My Game (99 fps, 10 ms)"])[2], "My Game");
        let dolphin = |n: i32| format!("Dolphin 5.0 | FPS: {n} - VPS: {n} - {n}% | Mario Kart");
        assert_eq!(row("Dolphin", &[&dolphin(60), &dolphin(59), &dolphin(58)])[2], "Dolphin 5.0 - Mario Kart");
        let load = row("idm", &["45% ubuntu.iso", "46% ubuntu.iso", "47% ubuntu.iso", "3% debian.iso"]);
        assert_eq!(load, ["45% ubuntu.iso", "46% ubuntu.iso", "ubuntu.iso", "debian.iso"]);
    }

    #[test]
    fn numbers_in_names_are_kept() {
        let files = ["10% 折扣.txt", "20% 折扣.txt", "a.txt", "30% 折扣.txt"];
        assert_eq!(row("notepad", &files), files);
        let files = ["进度(80%).xlsx", "进度(81%).xlsx", "进度(82%).xlsx", "进度(83%).xlsx"];
        assert_eq!(row("EXCEL", &files), files);
        // the same title again is no change
        assert_eq!(row("game", &["A 1 FPS", "A 1 FPS", "A 1 FPS", "A 2 FPS"])[3], "A 2 FPS");
    }

    #[test]
    fn debug_output_hides_the_text() {
        assert_eq!(format!("{:?}", WindowTitle::from("机密.docx")), "WindowTitle(7 chars)");
        assert!(WindowTitle::default().is_empty());
    }
}
