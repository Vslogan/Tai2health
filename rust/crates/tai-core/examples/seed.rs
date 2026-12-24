//! Fill a database with ~120 days of rich, deterministic demo data ending now (for UI development).
//!
//! Usage: cargo run -p tai-core --example seed -- <root dir> [en] [days]   (creates <root>/Data/data.db)
//! `en`: apps, websites and categories with English names, for the pictures in the README.
//!
//! The data is built from a single simulated foreground timeline per day (so hours never exceed
//! 60 min): weekday work blocks 9–12 / 14–18 with evening entertainment, different weekends, a few
//! late-night (0–3 点) sessions, a vacation gap, an app that faded out (Visual Studio), an app that
//! first appears 4 days ago (Cursor), an app used every single day (微信), risers (Figma, Steam) and
//! browser sessions where the extension records only part of the browser time (Firefox only for the
//! last 20 days). Web visits range from a few seconds to 40 minutes. Window titles exist for the last 45 days.

use std::collections::HashSet;

use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, Timelike, Weekday};
use tai_core::models::{Category, WebCategory};
use tai_core::session::TitleSpan;
use tai_core::Db;

/// Days to fill, unless given.
const DAYS: i64 = 120;
const SEED: u64 = 0x7a1_5eed_2026;

/// Window titles were recorded from this many days ago on.
const TITLE_DAYS: i64 = 45;

/// The windows of an app, most used first. An empty name = a window without one.
fn titles(app: &str, en: bool) -> &'static [&'static str] {
    match (app, en) {
        ("Code", false) => &["session.rs - Tai", "Overview.vue - Tai", "api.ts - Tai", "README.md - Tai", "main.py - 数据清洗", "index.html - 个人主页", "欢迎使用"],
        ("Code", true) => &["session.rs - Tai", "Overview.vue - Tai", "api.ts - Tai", "README.md - Tai", "main.py - data-cleanup", "index.html - homepage", "Welcome"],
        ("devenv", _) => &["Tai - Microsoft Visual Studio", "Converter - Microsoft Visual Studio"],
        ("Cursor", _) => &["merge.rs - Tai", "App.tsx - notes-app"],
        ("WindowsTerminal", _) => &["PowerShell", "cargo test", "ssh demo-server", "~/notes"],
        ("WeChat", false) => &["微信", "产品讨论群", "文件传输助手", "羊了个羊", "跳一跳", "周末爬山", "腾讯文档", "图片查看"],
        ("Feishu", false) => &["飞书", "第三季度计划 - 飞书云文档", "视频会议", "需求评审"],
        ("Telegram", _) => &["Telegram", "Rust 中文社区"],
        ("steam", _) => &["Steam", "Hades II", "Stardew Valley", "Dota 2"],
        ("PotPlayerMini64", false) => &["流浪地球.mkv", "第 03 集.mp4", "第 04 集.mp4", "旅行录像 2026-08.mp4"],
        ("vlc", true) => &["Big Buck Bunny.mkv", "Episode 03.mp4", "Episode 04.mp4", "holiday 2026-08.mp4"],
        ("Figma", false) => &["Tai 界面稿", "图标草稿", "活动海报"],
        ("Figma", true) => &["Tai screens", "Icon drafts", "Event poster"],
        ("Photoshop", _) => &["poster.psd", "banner-1080.psd", ""],
        ("notepad", false) => &["待办.txt", "无标题", "密钥说明.txt"],
        ("notepad", true) => &["todo.txt", "Untitled", "read me.txt"],
        ("Obsidian", false) => &["读书笔记", "2026 年终总结", "一个名字特别特别长的笔记，用来看看窗口列表和提示框在放不下的时候会怎么显示，会不会把右边的时长挤掉"],
        ("Obsidian", true) => &["Reading notes", "Year in review", "A note with a very long name that shows what the window list and the tooltips do when a title does not fit next to its time"],
        ("Discord", true) => &["#general | Tai", "#help | Tai", "Friends", "Voice: Movie night"],
        ("slack", true) => &["design-team (Channel)", "Alex (DM)", "Q3 plan"],
        ("explorer", false) => &["下载", "文档", "Tai", ""],
        ("explorer", true) => &["Downloads", "Documents", "Tai", ""],
        _ => &[],
    }
}

// ------------------------------------------------------------------ rng

/// splitmix64: tiny, deterministic, good enough for demo data.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Uniform in [0, 1).
    fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    /// Uniform integer in [lo, hi] (inclusive).
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.f() * (hi - lo + 1) as f64) as i64
    }
    fn chance(&mut self, p: f64) -> bool {
        self.f() < p
    }
    fn weighted(&mut self, w: &[f64]) -> Option<usize> {
        let total: f64 = w.iter().sum();
        if total <= 0.0 {
            return None;
        }
        let mut x = self.f() * total;
        for (i, v) in w.iter().enumerate() {
            if x < *v {
                return Some(i);
            }
            x -= v;
        }
        w.iter().rposition(|v| *v > 0.0)
    }
}

// ------------------------------------------------------------------ apps

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ctx {
    Work,
    Evening,
    Weekend,
    Late,
}

impl Ctx {
    fn idx(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Copy)]
struct AppDef {
    name: &'static str,
    desc: &'static str,
    file: &'static str,
    /// Index into CATEGORIES; None = 未分类.
    cat: Option<usize>,
    /// Session length range in minutes.
    len: (i64, i64),
    /// Base weights per context: work, evening, weekend day, late night.
    w: [f64; 4],
}

const CATEGORIES: [(&str, &str, u32); 5] =
    [("开发", "#0d9488", 11), ("浏览", "#0ea5e9", 21), ("沟通", "#8b5cf6", 1), ("娱乐", "#f59e0b", 25), ("设计", "#f43f5e", 26)];

const APPS: &[AppDef] = &[
    AppDef { name: "Code", desc: "Visual Studio Code", file: r"C:\Users\Demo\AppData\Local\Programs\Microsoft VS Code\Code.exe", cat: Some(0), len: (10, 75), w: [30.0, 5.0, 6.0, 10.0] },
    AppDef { name: "WindowsTerminal", desc: "Windows Terminal", file: r"C:\Program Files\WindowsApps\Microsoft.WindowsTerminal_1.21.3231.0_x64__8wekyb3d8bbwe\WindowsTerminal.exe", cat: Some(0), len: (3, 25), w: [10.0, 1.0, 1.5, 4.0] },
    AppDef { name: "devenv", desc: "Microsoft Visual Studio 2022", file: r"C:\Program Files\Microsoft Visual Studio\2022\Community\Common7\IDE\devenv.exe", cat: Some(0), len: (15, 80), w: [16.0, 0.5, 1.0, 2.0] },
    AppDef { name: "Cursor", desc: "Cursor", file: r"C:\Users\Demo\AppData\Local\Programs\cursor\Cursor.exe", cat: Some(0), len: (15, 70), w: [26.0, 3.0, 4.0, 6.0] },
    AppDef { name: "msedge", desc: "Microsoft Edge", file: r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe", cat: Some(1), len: (8, 45), w: [14.0, 8.0, 6.0, 3.0] },
    AppDef { name: "chrome", desc: "Google Chrome", file: r"C:\Program Files\Google\Chrome\Application\chrome.exe", cat: Some(1), len: (8, 55), w: [8.0, 12.0, 12.0, 6.0] },
    AppDef { name: "firefox", desc: "Firefox", file: r"C:\Program Files\Mozilla Firefox\firefox.exe", cat: Some(1), len: (6, 40), w: [3.0, 4.0, 4.0, 1.0] },
    AppDef { name: "WeChat", desc: "微信", file: r"C:\Program Files\Tencent\WeChat\WeChat.exe", cat: Some(2), len: (2, 15), w: [5.0, 8.0, 6.0, 1.0] },
    AppDef { name: "Feishu", desc: "飞书", file: r"C:\Users\Demo\AppData\Local\Feishu\Feishu.exe", cat: Some(2), len: (3, 30), w: [9.0, 0.5, 0.5, 0.0] },
    AppDef { name: "Telegram", desc: "Telegram Desktop", file: r"C:\Users\Demo\AppData\Roaming\Telegram Desktop\Telegram.exe", cat: Some(2), len: (2, 12), w: [1.0, 3.0, 2.0, 1.0] },
    AppDef { name: "cloudmusic", desc: "网易云音乐", file: r"C:\Program Files\NetEase\CloudMusic\cloudmusic.exe", cat: Some(3), len: (2, 10), w: [1.0, 6.0, 5.0, 1.0] },
    AppDef { name: "steam", desc: "Steam", file: r"C:\Program Files (x86)\Steam\steam.exe", cat: Some(3), len: (20, 120), w: [0.0, 12.0, 10.0, 8.0] },
    AppDef { name: "PotPlayerMini64", desc: "PotPlayer", file: r"C:\Program Files\DAUM\PotPlayer\PotPlayerMini64.exe", cat: Some(3), len: (20, 100), w: [0.0, 8.0, 6.0, 4.0] },
    AppDef { name: "Figma", desc: "Figma", file: r"C:\Users\Demo\AppData\Local\Figma\Figma.exe", cat: Some(4), len: (15, 80), w: [4.0, 0.5, 4.0, 0.0] },
    AppDef { name: "Photoshop", desc: "Adobe Photoshop 2025", file: r"C:\Program Files\Adobe\Adobe Photoshop 2025\Photoshop.exe", cat: Some(4), len: (10, 60), w: [1.0, 2.0, 5.0, 0.0] },
    AppDef { name: "explorer", desc: "Windows 资源管理器", file: r"C:\Windows\explorer.exe", cat: None, len: (1, 6), w: [4.0, 2.0, 3.0, 1.0] },
    AppDef { name: "notepad", desc: "记事本", file: r"C:\Windows\System32\notepad.exe", cat: None, len: (1, 8), w: [2.0, 0.5, 0.5, 0.5] },
    AppDef { name: "Obsidian", desc: "Obsidian", file: r"C:\Users\Demo\AppData\Local\Programs\Obsidian\Obsidian.exe", cat: None, len: (5, 30), w: [3.0, 3.0, 4.0, 1.0] },
];

const CATEGORY_NAMES_EN: [&str; 5] = ["Development", "Browsing", "Communication", "Entertainment", "Design"];

/// What stands in for an app of [`APPS`] in English: (its name there, name, description, file).
const APPS_EN: [(&str, &str, &str, &str); 6] = [
    ("WeChat", "Discord", "Discord", r"C:\Users\Demo\AppData\Local\Discord\app-1.0.9175\Discord.exe"),
    ("Feishu", "slack", "Slack", r"C:\Users\Demo\AppData\Local\slack\slack.exe"),
    ("cloudmusic", "Spotify", "Spotify", r"C:\Users\Demo\AppData\Roaming\Spotify\Spotify.exe"),
    ("PotPlayerMini64", "vlc", "VLC media player", r"C:\Program Files\VideoLAN\VLC\vlc.exe"),
    ("explorer", "explorer", "Windows Explorer", r"C:\Windows\explorer.exe"),
    ("notepad", "notepad", "Notepad", r"C:\Windows\System32\notepad.exe"),
];

/// Apps opened for a minute now and then, only in English.
const SMALL_EN: [AppDef; 6] = [
    AppDef { name: "CalculatorApp", desc: "Calculator", file: r"C:\Program Files\WindowsApps\Microsoft.WindowsCalculator_11.2405.2.0_x64__8wekyb3d8bbwe\CalculatorApp.exe", cat: None, len: (1, 1), w: [0.5, 0.1, 0.2, 0.0] },
    AppDef { name: "SnippingTool", desc: "Snipping Tool", file: r"C:\Program Files\WindowsApps\Microsoft.ScreenSketch_11.2405.32.0_x64__8wekyb3d8bbwe\SnippingTool\SnippingTool.exe", cat: None, len: (1, 1), w: [0.7, 0.2, 0.2, 0.1] },
    AppDef { name: "mspaint", desc: "Paint", file: r"C:\Program Files\WindowsApps\Microsoft.Paint_11.2404.45.0_x64__8wekyb3d8bbwe\PaintApp\mspaint.exe", cat: None, len: (1, 3), w: [0.2, 0.0, 0.3, 0.0] },
    AppDef { name: "Photos", desc: "Photos", file: r"C:\Program Files\WindowsApps\Microsoft.Windows.Photos_2024.11050.3002.0_x64__8wekyb3d8bbwe\Photos.exe", cat: None, len: (1, 2), w: [0.1, 0.3, 0.5, 0.0] },
    AppDef { name: "regedit", desc: "Registry Editor", file: r"C:\Windows\regedit.exe", cat: None, len: (1, 2), w: [0.2, 0.0, 0.0, 0.0] },
    AppDef { name: "Everything", desc: "Everything", file: r"C:\Program Files\Everything\Everything.exe", cat: None, len: (1, 1), w: [0.6, 0.2, 0.3, 0.1] },
];

/// The English data covers more than a year: since when an app is used, in days ago.
fn since_en(name: &str) -> i64 {
    match name {
        "slack" => 318,
        "Figma" => 262,
        "Photoshop" => 236,
        "Obsidian" => 141,
        "Spotify" => 97,
        "firefox" => 58,
        _ => i64::MAX,
    }
}

fn apps(en: bool) -> Vec<AppDef> {
    let english = |a: &AppDef| match APPS_EN.iter().find(|x| x.0 == a.name) {
        Some(&(_, name, desc, file)) => AppDef { name, desc, file, ..*a },
        None => *a,
    };
    if !en {
        return APPS.to_vec();
    }
    APPS.iter().map(english).chain(SMALL_EN).collect()
}

/// Weight multiplier for an app on a given day (trends: faders, risers, newcomers).
fn trend(name: &str, days_ago: i64) -> f64 {
    match name {
        // Faded: heavy until ~60 days ago, tapering to nothing ~25 days ago.
        "devenv" => {
            if days_ago > 60 {
                1.0
            } else if days_ago > 25 {
                (days_ago - 25) as f64 / 35.0
            } else {
                0.0
            }
        }
        // New: first appears exactly 4 days ago and takes over part of VS Code's time.
        "Cursor" => f64::from(u8::from(days_ago <= 4)),
        "Code" if days_ago <= 4 => 0.45,
        // Risers in the last weeks.
        "Figma" if days_ago <= 20 => 3.0,
        "Photoshop" if days_ago <= 20 => 0.5,
        "steam" if days_ago <= 14 => 1.6,
        _ => 1.0,
    }
}

// ------------------------------------------------------------------ web

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Normal,
    Video,
    Tool,
}

struct SiteDef {
    domain: &'static str,
    /// Index into WEB_CATEGORIES; None = 未分类.
    cat: Option<usize>,
    kind: Kind,
    work: f64,
    leisure: f64,
    pages: &'static [(&'static str, &'static str)],
}

const WEB_CATEGORIES: [(&str, &str, u32); 4] =
    [("开发技术", "#0d9488", 11), ("视频娱乐", "#f97316", 28), ("资讯社区", "#6366f1", 30), ("效率工具", "#84cc16", 8)];

const SITES: &[SiteDef] = &[
    // ---- 开发技术
    SiteDef { domain: "github.com", cat: Some(0), kind: Kind::Normal, work: 30.0, leisure: 5.0, pages: &[
        ("/woijfwefw/Tai", "woijfwefw/Tai: Windows 应用与网站使用时长统计"),
        ("/woijfwefw/Tai/issues", "Issues · woijfwefw/Tai"),
        ("/woijfwefw/Tai/pulls", "Pull requests · woijfwefw/Tai"),
        ("/", "GitHub"),
        ("/tauri-apps/tauri", "tauri-apps/tauri: Build smaller, faster, and more secure desktop applications"),
        ("/woijfwefw/Tai/actions", "Actions · woijfwefw/Tai"),
        ("/tauri-apps/tauri/issues/10234", "WebView2 transparent window flickers on resize · Issue #10234"),
        ("/apache/echarts", "apache/echarts: Apache ECharts is a powerful, interactive charting library"),
        ("/vuejs/core", "vuejs/core: Vue.js is a progressive JavaScript framework"),
        ("/rusqlite/rusqlite", "rusqlite/rusqlite: Ergonomic bindings to SQLite for Rust"),
        ("/notifications", "Notifications"),
    ] },
    SiteDef { domain: "docs.rs", cat: Some(0), kind: Kind::Normal, work: 18.0, leisure: 1.0, pages: &[
        ("/rusqlite/latest/rusqlite/", "rusqlite - Rust"),
        ("/chrono/latest/chrono/struct.NaiveDateTime.html", "NaiveDateTime in chrono::naive - Rust"),
        ("/tauri/latest/tauri/", "tauri - Rust"),
        ("/serde_json/latest/serde_json/", "serde_json - Rust"),
        ("/windows/latest/windows/Win32/UI/WindowsAndMessaging/fn.GetForegroundWindow.html", "GetForegroundWindow in windows::Win32::UI::WindowsAndMessaging - Rust"),
        ("/anyhow/latest/anyhow/", "anyhow - Rust"),
        ("/tungstenite/latest/tungstenite/", "tungstenite - Rust"),
        ("/", "Docs.rs"),
    ] },
    SiteDef { domain: "stackoverflow.com", cat: Some(0), kind: Kind::Normal, work: 14.0, leisure: 1.0, pages: &[
        ("/questions/1711631", "Improve INSERT-per-second performance of SQLite - Stack Overflow"),
        ("/questions/24158114", "What are the differences between Rust's `String` and `str`? - Stack Overflow"),
        ("/questions/57412316", "How to share a SQLite connection across threads in Rust - Stack Overflow"),
        ("/questions/71213429", "Vue 3 computed property not updating - Stack Overflow"),
        ("/questions/46345436", "CSS grid: auto-fill vs auto-fit - Stack Overflow"),
        ("/questions/36928569", "Get the foreground window process name in Windows - Stack Overflow"),
        ("/questions/tagged/rust", "Newest 'rust' Questions - Stack Overflow"),
    ] },
    SiteDef { domain: "developer.mozilla.org", cat: Some(0), kind: Kind::Normal, work: 12.0, leisure: 1.0, pages: &[
        ("/zh-CN/docs/Web/CSS/CSS_grid_layout", "CSS 网格布局 - CSS：层叠样式表 | MDN"),
        ("/zh-CN/docs/Web/CSS/color_value/color-mix", "color-mix() - CSS：层叠样式表 | MDN"),
        ("/en-US/docs/Web/API/WebSocket", "WebSocket - Web APIs | MDN"),
        ("/zh-CN/docs/Web/JavaScript/Reference/Global_Objects/Intl/DateTimeFormat", "Intl.DateTimeFormat - JavaScript | MDN"),
        ("/en-US/docs/Web/CSS/font-variant-numeric", "font-variant-numeric - CSS | MDN"),
        ("/zh-CN/docs/Web/API/ResizeObserver", "ResizeObserver - Web API | MDN"),
    ] },
    SiteDef { domain: "crates.io", cat: Some(0), kind: Kind::Tool, work: 6.0, leisure: 0.5, pages: &[
        ("/crates/rusqlite", "rusqlite - crates.io: Rust Package Registry"),
        ("/", "crates.io: Rust Package Registry"),
        ("/crates/tauri", "tauri - crates.io: Rust Package Registry"),
        ("/crates/chrono", "chrono - crates.io: Rust Package Registry"),
        ("/crates/windows", "windows - crates.io: Rust Package Registry"),
        ("/search?q=sqlite", "Search Results for 'sqlite' - crates.io"),
    ] },
    SiteDef { domain: "cn.vuejs.org", cat: Some(0), kind: Kind::Normal, work: 10.0, leisure: 0.5, pages: &[
        ("/guide/essentials/reactivity-fundamentals.html", "响应式基础 | Vue.js"),
        ("/guide/components/props.html", "Props | Vue.js"),
        ("/api/sfc-script-setup.html", "<script setup> | Vue.js"),
        ("/guide/essentials/computed.html", "计算属性 | Vue.js"),
        ("/guide/built-ins/transition.html", "Transition | Vue.js"),
        ("/api/composition-api-lifecycle.html", "组合式 API：生命周期钩子 | Vue.js"),
    ] },
    SiteDef { domain: "v2.tauri.app", cat: Some(0), kind: Kind::Normal, work: 9.0, leisure: 0.5, pages: &[
        ("/develop/calling-rust/", "Calling Rust from the Frontend | Tauri"),
        ("/zh-cn/start/", "什么是 Tauri？ | Tauri"),
        ("/reference/javascript/api/namespacecore/", "core | Tauri"),
        ("/learn/system-tray/", "System Tray | Tauri"),
        ("/plugin/autostart/", "Autostart | Tauri"),
        ("/reference/config/", "Configuration | Tauri"),
    ] },
    SiteDef { domain: "doc.rust-lang.org", cat: Some(0), kind: Kind::Normal, work: 8.0, leisure: 1.0, pages: &[
        ("/std/sync/struct.Mutex.html", "Mutex in std::sync - Rust"),
        ("/book/ch16-03-shared-state.html", "Shared-State Concurrency - The Rust Programming Language"),
        ("/std/collections/struct.HashMap.html", "HashMap in std::collections - Rust"),
        ("/rust-by-example/error/iter_result.html", "Iterating over Results - Rust By Example"),
        ("/cargo/reference/profiles.html", "Profiles - The Cargo Book"),
        ("/std/iter/trait.Iterator.html", "Iterator in std::iter - Rust"),
    ] },
    SiteDef { domain: "echarts.apache.org", cat: Some(0), kind: Kind::Normal, work: 9.0, leisure: 0.5, pages: &[
        ("/zh/option.html#series-heatmap", "Documentation - Apache ECharts"),
        ("/examples/zh/index.html", "Examples - Apache ECharts"),
        ("/examples/zh/editor.html?c=calendar-heatmap", "Examples - calendar-heatmap - Apache ECharts"),
        ("/examples/zh/editor.html?c=sankey-simple", "Examples - sankey-simple - Apache ECharts"),
        ("/zh/option.html#polar", "polar - Documentation - Apache ECharts"),
        ("/handbook/zh/concepts/style", "颜色主题和调色盘 - 概念 - Handbook - Apache ECharts"),
        ("/examples/zh/editor.html?c=sunburst-simple", "Examples - sunburst-simple - Apache ECharts"),
    ] },
    SiteDef { domain: "juejin.cn", cat: Some(0), kind: Kind::Normal, work: 5.0, leisure: 3.0, pages: &[
        ("/post/7301234567890123456", "Rust + Tauri 2.0 桌面应用开发实战 - 掘金"),
        ("/", "稀土掘金"),
        ("/post/7312345678901234567", "Vue 3.5 响应式系统重构详解 - 掘金"),
        ("/post/7323456789012345678", "SQLite WAL 模式下的并发读写踩坑记录 - 掘金"),
        ("/post/7334567890123456789", "ECharts 6 新特性一览 - 掘金"),
        ("/post/7345678901234567890", "如何设计一个高信息密度的仪表盘 - 掘金"),
    ] },
    // ---- 视频娱乐
    SiteDef { domain: "www.bilibili.com", cat: Some(1), kind: Kind::Video, work: 2.0, leisure: 30.0, pages: &[
        ("/", "哔哩哔哩 (゜-゜)つロ 干杯~-bilibili"),
        ("/video/BV1Xx411c7mD", "【4K】黑神话：悟空 全流程实况 第一期"),
        ("/video/BV1s34y1E7XZ", "Rust 从入门到放弃？三小时速通所有权"),
        ("/v/popular/all", "热门视频 - 哔哩哔哩"),
        ("/video/BV1hp4y1k7SV", "【何同学】我做了一个……"),
        ("/video/BV1ab411c7NP", "十分钟看懂 CSS Grid 布局"),
        ("/video/BV1Wz4y1m7Lq", "【美食】在家复刻兰州牛肉面"),
        ("/video/BV1yt4y1Q7SS", "年度最佳游戏盘点 2026"),
        ("/video/BV1Ms4y1N7Jk", "【纪录片】航拍中国 第三季"),
        ("/anime/", "番剧 - 哔哩哔哩"),
        ("/video/BV1GJ411x7h7", "【官方 MV】Never Gonna Give You Up"),
    ] },
    SiteDef { domain: "www.youtube.com", cat: Some(1), kind: Kind::Video, work: 1.0, leisure: 12.0, pages: &[
        ("/watch?v=jfKfPfyJRdk", "lofi hip hop radio - beats to relax/study to - YouTube"),
        ("/", "YouTube"),
        ("/watch?v=5C_HPTJg5ek", "Rust in 100 Seconds - YouTube"),
        ("/watch?v=VeNfHj6MhgA", "Vue.js Explained in 100 Seconds - YouTube"),
        ("/watch?v=b7k0a5hYnSI", "Designing Data-Dense Dashboards | Config 2026 - YouTube"),
        ("/watch?v=dQw4w9WgXcQ", "Rick Astley - Never Gonna Give You Up (Official Music Video) - YouTube"),
        ("/feed/subscriptions", "Subscriptions - YouTube"),
    ] },
    SiteDef { domain: "www.douyin.com", cat: Some(1), kind: Kind::Video, work: 0.5, leisure: 8.0, pages: &[
        ("/", "抖音-记录美好生活"),
        ("/video/7312000000000000001", "下班后的 vlog｜独居程序员的一天 - 抖音"),
        ("/video/7312000000000000002", "三分钟学会做番茄炒蛋 - 抖音"),
        ("/video/7312000000000000003", "这只猫会自己开门 - 抖音"),
        ("/video/7312000000000000004", "周末露营好去处推荐 - 抖音"),
        ("/discover", "抖音精选"),
    ] },
    SiteDef { domain: "www.iqiyi.com", cat: Some(1), kind: Kind::Video, work: 0.0, leisure: 5.0, pages: &[
        ("/v_19rrok4nt0.html", "庆余年 第二季 第12集-电视剧-爱奇艺"),
        ("/v_19rrhzkxa8.html", "繁花 第8集-电视剧-爱奇艺"),
        ("/", "爱奇艺-在线视频网站"),
        ("/v_19rr7qhfg0.html", "漫长的季节 第3集-电视剧-爱奇艺"),
        ("/v_19rrabcd12.html", "狂飙 第20集-电视剧-爱奇艺"),
    ] },
    SiteDef { domain: "music.163.com", cat: Some(1), kind: Kind::Normal, work: 2.0, leisure: 5.0, pages: &[
        ("/#/playlist?id=3778678", "云音乐热歌榜 - 歌单 - 网易云音乐"),
        ("/", "网易云音乐"),
        ("/#/song?id=1901371647", "孤勇者 - 陈奕迅 - 单曲 - 网易云音乐"),
        ("/#/song?id=186016", "晴天 - 周杰伦 - 单曲 - 网易云音乐"),
        ("/#/my/", "我的音乐 - 网易云音乐"),
    ] },
    SiteDef { domain: "www.twitch.tv", cat: Some(1), kind: Kind::Video, work: 0.0, leisure: 3.0, pages: &[
        ("/shroud", "shroud - Twitch"),
        ("/", "Twitch"),
        ("/directory", "Browse - Twitch"),
        ("/esl_csgo", "ESL Counter-Strike - Twitch"),
    ] },
    // ---- 资讯社区
    SiteDef { domain: "www.zhihu.com", cat: Some(2), kind: Kind::Normal, work: 4.0, leisure: 14.0, pages: &[
        ("/", "首页 - 知乎"),
        ("/hot", "热榜 - 知乎"),
        ("/question/19550225", "如何评价 Rust 语言？ - 知乎"),
        ("/question/31809713", "程序员如何保持专注？ - 知乎"),
        ("/question/20899988", "有哪些好用的 Windows 效率软件？ - 知乎"),
        ("/question/40910547", "为什么越来越多的桌面应用使用 Web 技术开发？ - 知乎"),
        ("/question/52341675", "每天屏幕使用时间多少算正常？ - 知乎"),
        ("/question/27653284", "如何评价 Vue 3.5？ - 知乎"),
    ] },
    SiteDef { domain: "v2ex.com", cat: Some(2), kind: Kind::Normal, work: 5.0, leisure: 6.0, pages: &[
        ("/", "V2EX"),
        ("/t/1012345", "你们每天电脑使用时间大概多少？ - V2EX"),
        ("/t/1013456", "Tauri 2 和 Electron 怎么选 - V2EX"),
        ("/t/1014567", "分享一个自己写的时间统计工具 - V2EX"),
        ("/go/programmer", "程序员 - V2EX"),
        ("/t/1015678", "2026 年了，还有人用 Windows 做开发吗 - V2EX"),
    ] },
    SiteDef { domain: "www.reddit.com", cat: Some(2), kind: Kind::Normal, work: 2.0, leisure: 6.0, pages: &[
        ("/r/rust/", "r/rust"),
        ("/r/rust/comments/1h2abcd/announcing_rust_1920/", "Announcing Rust 1.92.0 : r/rust"),
        ("/r/vuejs/", "r/vuejs"),
        ("/r/dataisbeautiful/", "r/dataisbeautiful"),
        ("/r/pcgaming/", "r/pcgaming"),
        ("/r/productivity/comments/1h3wxyz/how_do_you_track_your_screen_time/", "How do you track your screen time? : r/productivity"),
    ] },
    SiteDef { domain: "news.ycombinator.com", cat: Some(2), kind: Kind::Normal, work: 3.0, leisure: 5.0, pages: &[
        ("/", "Hacker News"),
        ("/item?id=41234567", "Show HN: A local-first screen time tracker | Hacker News"),
        ("/item?id=41345678", "SQLite is not a toy database | Hacker News"),
        ("/item?id=41456789", "Tauri 2.0 Stable Release | Hacker News"),
        ("/newest", "New Links | Hacker News"),
        ("/item?id=41567890", "The case for information-dense interfaces | Hacker News"),
    ] },
    SiteDef { domain: "sspai.com", cat: Some(2), kind: Kind::Normal, work: 1.0, leisure: 4.0, pages: &[
        ("/post/86234", "用数据了解自己：屏幕时间统计工具横评 - 少数派"),
        ("/", "少数派 - 高品质数字消费指南"),
        ("/post/86001", "我的 2026 年度效率工具清单 - 少数派"),
        ("/post/86455", "Windows 上值得一试的小众软件 - 少数派"),
        ("/matrix", "Matrix 精选 - 少数派"),
    ] },
    SiteDef { domain: "www.36kr.com", cat: Some(2), kind: Kind::Normal, work: 1.0, leisure: 3.0, pages: &[
        ("/", "36氪_让一部分人先看到未来"),
        ("/p/2901234567", "AI 编程助手的下一个战场-36氪"),
        ("/p/2902345678", "桌面软件还有机会吗？-36氪"),
        ("/newsflashes", "快讯_36氪"),
    ] },
    SiteDef { domain: "weibo.com", cat: Some(2), kind: Kind::Normal, work: 0.5, leisure: 6.0, pages: &[
        ("/hot/search", "微博热搜"),
        ("/", "微博"),
        ("/u/2803301701", "人民日报的微博_微博"),
        ("/2803301701/Nabc1DEF2", "微博正文 - 微博"),
    ] },
    SiteDef { domain: "x.com", cat: Some(2), kind: Kind::Normal, work: 1.0, leisure: 4.0, pages: &[
        ("/home", "Home / X"),
        ("/rustlang", "Rust Language (@rustlang) / X"),
        ("/vuejs", "Vue.js (@vuejs) / X"),
        ("/explore", "Explore / X"),
    ] },
    // ---- 效率工具
    SiteDef { domain: "translate.google.com", cat: Some(3), kind: Kind::Tool, work: 6.0, leisure: 1.0, pages: &[
        ("/?sl=en&tl=zh-CN", "Google 翻译"),
        ("/", "Google 翻译"),
        ("/?sl=zh-CN&tl=en", "Google 翻译"),
    ] },
    SiteDef { domain: "www.notion.so", cat: Some(3), kind: Kind::Normal, work: 8.0, leisure: 2.0, pages: &[
        ("/Tai-roadmap-8a1b2c3d", "Tai 路线图"),
        ("/Weekly-review-3d4e5f6a", "每周复盘"),
        ("/Reading-list-6a7b8c9d", "阅读清单"),
        ("/Design-system-notes-9d0e1f2a", "设计系统笔记"),
        ("/Meeting-notes-2a3b4c5d", "会议纪要 12 月"),
    ] },
    SiteDef { domain: "mail.qq.com", cat: Some(3), kind: Kind::Tool, work: 5.0, leisure: 1.0, pages: &[
        ("/cgi-bin/frame_html?sid=inbox", "QQ邮箱 - 收件箱"),
        ("/", "QQ邮箱"),
        ("/cgi-bin/readmail?mailid=ZL0001", "QQ邮箱 - 读信"),
        ("/cgi-bin/compose", "QQ邮箱 - 写信"),
    ] },
    SiteDef { domain: "claude.ai", cat: Some(3), kind: Kind::Normal, work: 8.0, leisure: 2.0, pages: &[
        ("/new", "Claude"),
        ("/chat/0f1e2d3c", "Rust SQLite 并发写入方案 - Claude"),
        ("/chat/4b5a6978", "ECharts 日历热力图配置 - Claude"),
        ("/chat/8c9dab0e", "Vue 组件拆分建议 - Claude"),
        ("/chat/1f2e3d4c", "周报润色 - Claude"),
    ] },
    SiteDef { domain: "www.figma.com", cat: Some(3), kind: Kind::Normal, work: 5.0, leisure: 1.0, pages: &[
        ("/design/AbC123/Tai-Redesign", "Tai Redesign – Figma"),
        ("/files/recent", "Recents – Figma"),
        ("/design/DeF456/Icon-Set", "Icon Set – Figma"),
        ("/community", "Figma Community"),
    ] },
    // ---- 未分类
    SiteDef { domain: "www.taobao.com", cat: None, kind: Kind::Normal, work: 0.5, leisure: 4.0, pages: &[
        ("/", "淘宝"),
        ("/item.htm?id=6789012345", "机械键盘 87 键 热插拔 - 淘宝网"),
        ("/item.htm?id=6790123456", "人体工学椅 - 淘宝网"),
        ("/search?q=显示器支架", "显示器支架 - 淘宝搜索"),
    ] },
    SiteDef { domain: "www.jd.com", cat: None, kind: Kind::Normal, work: 0.3, leisure: 3.0, pages: &[
        ("/", "京东(JD.COM)-正品低价、品质保障"),
        ("/item/100012345678.html", "27 英寸 4K 显示器 - 京东"),
        ("/item/100023456789.html", "主动降噪耳机 - 京东"),
    ] },
    SiteDef { domain: "www.ctrip.com", cat: None, kind: Kind::Normal, work: 0.2, leisure: 1.5, pages: &[
        ("/", "携程旅行网"),
        ("/hotels/shanghai", "上海酒店预订 - 携程"),
        ("/flights/sha-ctu", "上海 → 成都 机票 - 携程"),
    ] },
];

const SITE_NAMES_EN: [(&str, &str); 21] = [
    ("github.com", "GitHub"),
    ("docs.rs", "Docs.rs"),
    ("stackoverflow.com", "Stack Overflow"),
    ("developer.mozilla.org", "MDN"),
    ("crates.io", "crates.io"),
    ("vuejs.org", "Vue.js"),
    ("v2.tauri.app", "Tauri"),
    ("doc.rust-lang.org", "Rust docs"),
    ("echarts.apache.org", "ECharts"),
    ("dev.to", "DEV"),
    ("www.netflix.com", "Netflix"),
    ("www.youtube.com", "YouTube"),
    ("www.twitch.tv", "Twitch"),
    ("open.spotify.com", "Spotify"),
    ("en.wikipedia.org", "Wikipedia"),
    ("www.theverge.com", "The Verge"),
    ("www.reddit.com", "Reddit"),
    ("translate.google.com", "Google Translate"),
    ("www.notion.so", "Notion"),
    ("mail.google.com", "Gmail"),
    ("www.booking.com", "Booking.com"),
];

const WEB_CATEGORY_NAMES_EN: [&str; 4] = ["Programming", "Video and music", "News and forums", "Tools"];

/// Together with the sites of [`SITES`] that have no Chinese page titles.
const SITES_EN: &[SiteDef] = &[
    SiteDef { domain: "github.com", cat: Some(0), kind: Kind::Normal, work: 30.0, leisure: 5.0, pages: &[
        ("/woijfwefw/Tai", "woijfwefw/Tai: App and website time tracker for Windows"),
        ("/woijfwefw/Tai/issues", "Issues · woijfwefw/Tai"),
        ("/woijfwefw/Tai/pulls", "Pull requests · woijfwefw/Tai"),
        ("/", "GitHub"),
        ("/tauri-apps/tauri", "tauri-apps/tauri: Build smaller, faster, and more secure desktop applications"),
        ("/woijfwefw/Tai/actions", "Actions · woijfwefw/Tai"),
        ("/vuejs/core", "vuejs/core: Vue.js is a progressive JavaScript framework"),
        ("/rusqlite/rusqlite", "rusqlite/rusqlite: Ergonomic bindings to SQLite for Rust"),
        ("/notifications", "Notifications"),
    ] },
    SiteDef { domain: "developer.mozilla.org", cat: Some(0), kind: Kind::Normal, work: 12.0, leisure: 1.0, pages: &[
        ("/en-US/docs/Web/CSS/CSS_grid_layout", "CSS grid layout - CSS | MDN"),
        ("/en-US/docs/Web/CSS/color_value/color-mix", "color-mix() - CSS | MDN"),
        ("/en-US/docs/Web/API/WebSocket", "WebSocket - Web APIs | MDN"),
        ("/en-US/docs/Web/JavaScript/Reference/Global_Objects/Intl/DateTimeFormat", "Intl.DateTimeFormat - JavaScript | MDN"),
        ("/en-US/docs/Web/API/ResizeObserver", "ResizeObserver - Web APIs | MDN"),
    ] },
    SiteDef { domain: "vuejs.org", cat: Some(0), kind: Kind::Normal, work: 10.0, leisure: 0.5, pages: &[
        ("/guide/essentials/reactivity-fundamentals.html", "Reactivity Fundamentals | Vue.js"),
        ("/guide/components/props.html", "Props | Vue.js"),
        ("/api/sfc-script-setup.html", "<script setup> | Vue.js"),
        ("/guide/essentials/computed.html", "Computed Properties | Vue.js"),
        ("/guide/built-ins/transition.html", "Transition | Vue.js"),
    ] },
    SiteDef { domain: "v2.tauri.app", cat: Some(0), kind: Kind::Normal, work: 9.0, leisure: 0.5, pages: &[
        ("/develop/calling-rust/", "Calling Rust from the Frontend | Tauri"),
        ("/start/", "What is Tauri? | Tauri"),
        ("/learn/system-tray/", "System Tray | Tauri"),
        ("/plugin/autostart/", "Autostart | Tauri"),
        ("/reference/config/", "Configuration | Tauri"),
    ] },
    SiteDef { domain: "dev.to", cat: Some(0), kind: Kind::Normal, work: 5.0, leisure: 3.0, pages: &[
        ("/", "DEV Community"),
        ("/demo/building-a-desktop-app-with-tauri-2", "Building a desktop app with Tauri 2 - DEV Community"),
        ("/demo/sqlite-in-wal-mode", "What I learned about SQLite in WAL mode - DEV Community"),
        ("/demo/designing-a-dense-dashboard", "Designing a dense dashboard - DEV Community"),
    ] },
    SiteDef { domain: "www.netflix.com", cat: Some(1), kind: Kind::Video, work: 0.0, leisure: 16.0, pages: &[
        ("/browse", "Home - Netflix"),
        ("/watch/70143836", "Netflix"),
        ("/browse/my-list", "My List - Netflix"),
    ] },
    SiteDef { domain: "open.spotify.com", cat: Some(1), kind: Kind::Normal, work: 2.0, leisure: 5.0, pages: &[
        ("/", "Spotify - Web Player: Music for everyone"),
        ("/playlist/37i9dQZF1DX4sWSpwq3LiO", "Peaceful Piano - playlist by Spotify | Spotify"),
        ("/collection/tracks", "Spotify - Liked Songs"),
    ] },
    SiteDef { domain: "en.wikipedia.org", cat: Some(2), kind: Kind::Normal, work: 4.0, leisure: 9.0, pages: &[
        ("/wiki/Main_Page", "Wikipedia, the free encyclopedia"),
        ("/wiki/Screen_time", "Screen time - Wikipedia"),
        ("/wiki/SQLite", "SQLite - Wikipedia"),
        ("/wiki/Time-tracking_software", "Time-tracking software - Wikipedia"),
        ("/wiki/Rust_(programming_language)", "Rust (programming language) - Wikipedia"),
    ] },
    SiteDef { domain: "www.theverge.com", cat: Some(2), kind: Kind::Normal, work: 1.0, leisure: 5.0, pages: &[
        ("/", "The Verge"),
        ("/tech", "Tech - The Verge"),
        ("/reviews", "Reviews - The Verge"),
    ] },
    SiteDef { domain: "www.notion.so", cat: Some(3), kind: Kind::Normal, work: 8.0, leisure: 2.0, pages: &[
        ("/Tai-roadmap-8a1b2c3d", "Tai roadmap"),
        ("/Weekly-review-3d4e5f6a", "Weekly review"),
        ("/Reading-list-6a7b8c9d", "Reading list"),
        ("/Meeting-notes-2a3b4c5d", "Meeting notes, December"),
    ] },
    SiteDef { domain: "mail.google.com", cat: Some(3), kind: Kind::Tool, work: 6.0, leisure: 1.5, pages: &[
        ("/mail/u/0/#inbox", "Inbox - Gmail"),
        ("/mail/u/0/#sent", "Sent - Gmail"),
        ("/mail/u/0/#drafts", "Drafts - Gmail"),
    ] },
    SiteDef { domain: "claude.ai", cat: Some(3), kind: Kind::Normal, work: 8.0, leisure: 2.0, pages: &[
        ("/new", "Claude"),
        ("/chat/0f1e2d3c", "Concurrent SQLite writes in Rust - Claude"),
        ("/chat/4b5a6978", "Splitting a Vue component - Claude"),
        ("/chat/8c9dab0e", "Weekly report - Claude"),
    ] },
    SiteDef { domain: "www.amazon.com", cat: None, kind: Kind::Normal, work: 0.5, leisure: 5.0, pages: &[
        ("/", "Amazon.com. Spend less. Smile more."),
        ("/s?k=monitor+arm", "Amazon.com : monitor arm"),
        ("/s?k=mechanical+keyboard", "Amazon.com : mechanical keyboard"),
    ] },
    SiteDef { domain: "www.booking.com", cat: None, kind: Kind::Normal, work: 0.2, leisure: 1.5, pages: &[
        ("/", "Booking.com | Official site"),
        ("/searchresults.html?ss=Lisbon", "Booking.com: Hotels in Lisbon"),
    ] },
];

fn sites(en: bool) -> Vec<&'static SiteDef> {
    let chinese = |s: &SiteDef| s.pages.iter().any(|(path, title)| path.contains("zh") || title.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)));
    if en { SITES.iter().filter(|s| !chinese(s)).chain(SITES_EN).collect() } else { SITES.iter().collect() }
}

/// Visit-duration buckets (seconds, inclusive): <10s, 10-30s, 30s-1m, 1-3m, 3-10m, 10-30m, >=30m.
const BUCKETS: [(i64, i64); 7] = [(3, 9), (10, 29), (30, 59), (60, 179), (180, 599), (600, 1799), (1800, 2400)];

fn bucket_weights(kind: Kind) -> [f64; 7] {
    match kind {
        Kind::Normal => [10.0, 14.0, 14.0, 22.0, 22.0, 13.0, 5.0],
        Kind::Video => [4.0, 5.0, 6.0, 10.0, 18.0, 27.0, 40.0],
        Kind::Tool => [26.0, 26.0, 18.0, 15.0, 10.0, 4.0, 1.0],
    }
}

// ------------------------------------------------------------------ simulation

#[derive(Default)]
struct Stats {
    app_sessions: u64,
    app_seconds: i64,
    web_visits: u64,
    web_seconds: i64,
    browser_seconds: i64,
    late_blocks: u64,
}

struct Sim<'a> {
    db: &'a Db,
    en: bool,
    apps: &'a [AppDef],
    sites: &'a [&'static SiteDef],
    rng: Rng,
    /// Its own numbers: the timeline stays the same with and without titles.
    title_rng: Rng,
    now: NaiveDateTime,
    stats: Stats,
    /// (site, page, hour) already visited: the store merges same-URL visits within one hour,
    /// which would swallow short visits, so each page is visited at most once per clock hour.
    seen: HashSet<(usize, usize, NaiveDateTime)>,
}

fn at(date: NaiveDate, hour: i64, minute: i64) -> NaiveDateTime {
    date.and_time(NaiveTime::MIN) + Duration::minutes(hour * 60 + minute)
}

impl Sim<'_> {
    /// Fill one block of foreground time with app sessions. Returns false once `now` is reached.
    fn run_block(&mut self, start: NaiveDateTime, end: NaiveDateTime, ctx: Ctx, days_ago: i64, forced: &mut Vec<&str>) -> anyhow::Result<bool> {
        let gap_p = 0.12 + self.rng.f() * 0.2;
        let mut t = start;
        let mut last: Option<usize> = None;
        while t < end {
            if t >= self.now {
                return Ok(false);
            }
            let idx = if let (Some(name), false) = (forced.last(), ctx == Ctx::Late) {
                self.apps.iter().position(|a| a.name == *name).expect("forced app")
            } else {
                let w: Vec<f64> = self
                    .apps
                    .iter()
                    .enumerate()
                    .map(|(i, a)| {
                        let mut w = a.w[ctx.idx()] * trend(a.name, days_ago);
                        // English: what was not there yet, and a break of Steam in spring
                        if self.en && (days_ago > since_en(a.name) || (a.name == "steam" && (205..=262).contains(&days_ago))) {
                            w = 0.0;
                        }
                        if Some(i) == last { w * 0.25 } else { w }
                    })
                    .collect();
                self.rng.weighted(&w).expect("weights")
            };
            let app = self.apps[idx];
            let mut len = self.rng.range(app.len.0, app.len.1) * 60 + self.rng.range(0, 59);
            len = len.min((end - t).num_seconds()).min((self.now - t).num_seconds());
            if len < 20 {
                break;
            }
            self.db.record_app_duration(app.name, len, t)?;
            if days_ago < TITLE_DAYS {
                self.windows(app.name, t, len)?;
            }
            forced.retain(|n| *n != app.name);
            self.stats.app_sessions += 1;
            self.stats.app_seconds += len;
            if matches!(app.name, "msedge" | "chrome" | "firefox") {
                self.stats.browser_seconds += len;
                self.browse(app.name, t, len, ctx, days_ago)?;
            }
            last = Some(idx);
            t += Duration::seconds(len);
            if self.rng.chance(gap_p) {
                t += Duration::seconds(self.rng.range(60, 900));
            }
        }
        Ok(true)
    }

    /// Split a session over the windows of the app.
    fn windows(&mut self, app: &str, start: NaiveDateTime, len: i64) -> anyhow::Result<()> {
        let names = titles(app, self.en);
        if names.is_empty() {
            return Ok(());
        }
        let mut spans = vec![];
        let mut t = 0;
        while t < len {
            let seconds = self.title_rng.range(40, 1500).min(len - t);
            let name = names[((self.title_rng.f().powf(1.7)) * names.len() as f64) as usize];
            spans.push(TitleSpan { process: app.into(), start: start + Duration::seconds(t), seconds, title: (!name.is_empty()).then(|| name.into()) });
            t += seconds;
        }
        self.db.record_title_spans(&spans)?;
        Ok(())
    }

    /// Record extension visits inside a browser session; only part of the browser time is covered.
    fn browse(&mut self, browser: &str, start: NaiveDateTime, len: i64, ctx: Ctx, days_ago: i64) -> anyhow::Result<()> {
        let coverage = match browser {
            // The Firefox extension was only installed 20 days ago.
            "firefox" if days_ago > 20 => return Ok(()),
            "firefox" => 0.5 + self.rng.f() * 0.3,
            "msedge" => 0.6 + self.rng.f() * 0.28,
            _ => 0.55 + self.rng.f() * 0.3,
        };
        // Occasionally the extension is disconnected for a whole session.
        if self.rng.chance(0.05) {
            return Ok(());
        }
        let budget = (len as f64 * coverage) as i64;
        let end = start + Duration::seconds(len);
        let mut t = start + Duration::seconds(self.rng.range(2, 40));
        let mut used = 0;
        let mut site: Option<usize> = None;
        let mut page: Option<usize> = None;
        while used < budget && t < end {
            let stay = site.is_some_and(|s| self.rng.chance(if self.sites[s].kind == Kind::Video { 0.6 } else { 0.5 }));
            let s = match site {
                Some(s) if stay => s,
                _ => {
                    let w: Vec<f64> = self
                        .sites
                        .iter()
                        .map(|d| match ctx {
                            Ctx::Work => d.work,
                            Ctx::Weekend => d.leisure + d.work * 0.3,
                            Ctx::Evening | Ctx::Late => d.leisure + d.work * 0.1,
                        })
                        .collect();
                    page = None;
                    self.rng.weighted(&w).expect("site weights")
                }
            };
            site = Some(s);
            let def = self.sites[s];
            // Zipf-ish: earlier pages are more popular; avoid reloading the same page right away.
            // English: the later pages of a site turn up one after the other, the last one some days ago
            let all = def.pages.len();
            let first_seen = |k: usize| if k < 4 { i64::MAX } else { 8 + 45 * (all - 1 - k) as i64 };
            let n = if self.en { (0..all).take_while(|k| first_seen(*k) >= days_ago).count() } else { all };
            let mut p = ((self.rng.f().powf(1.8)) * n as f64) as usize;
            if self.en && n > 4 && first_seen(n - 1) - days_ago < 12 && self.rng.chance(0.3) {
                p = n - 1;
            }
            if Some(p) == page && n > 1 {
                p = (p + 1 + self.rng.range(0, n as i64 - 2) as usize) % n;
            }
            let hour = t.with_minute(0).and_then(|h| h.with_second(0)).expect("hour");
            match (0..n).map(|k| (p + k) % n).find(|q| !self.seen.contains(&(s, *q, hour))) {
                Some(q) => p = q,
                None => {
                    site = None;
                    t += Duration::seconds(5);
                    continue;
                }
            }
            page = Some(p);
            let (path, title) = def.pages[p];
            let b = self.rng.weighted(&bucket_weights(def.kind)).expect("bucket");
            let mut dur = self.rng.range(BUCKETS[b].0, BUCKETS[b].1);
            dur = dur.min((end - t).num_seconds()).min(budget - used + 60);
            if dur < 3 {
                break;
            }
            let mut h = hour;
            while h < t + Duration::seconds(dur) {
                self.seen.insert((s, p, h));
                h += Duration::hours(1);
            }
            self.db.record_web_duration(&format!("https://{}{}", def.domain, path), title, dur, t)?;
            self.stats.web_visits += 1;
            self.stats.web_seconds += dur;
            used += dur;
            let gap = if self.rng.chance(0.7) { self.rng.range(1, 15) } else { self.rng.range(20, 240) };
            t += Duration::seconds(dur + gap);
        }
        Ok(())
    }
}

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let root = std::path::PathBuf::from(args.next().expect("usage: seed <root dir> [en] [days]"));
    let (mut en, mut days) = (false, DAYS);
    for a in args {
        match a.as_str() {
            "en" => en = true,
            n => days = n.parse()?,
        }
    }
    let (apps, sites) = (apps(en), sites(en));
    std::fs::create_dir_all(root.join("Data"))?;
    let db = Db::open(&root.join("Data").join("data.db"))?;
    anyhow::ensure!(db.all_apps()?.is_empty(), "{} already contains data; seed into a new directory", root.display());
    // Demo data only: trade durability for speed (thousands of tiny transactions).
    db.conn().execute_batch("PRAGMA synchronous=OFF; PRAGMA journal_mode=MEMORY;")?;

    // ---- categories and apps
    let mut cat_ids = vec![];
    for (i, (name, color, emoji)) in CATEGORIES.into_iter().enumerate() {
        let name = if en { CATEGORY_NAMES_EN[i] } else { name };
        cat_ids.push(db.create_category(&Category {
            id: 0,
            name: name.into(),
            icon_file: format!("pack://application:,,,/Tai;component/Resources/Emoji/({emoji}).png"),
            color: color.into(),
            is_directory_match: false,
            directories: vec![],
        })?);
    }
    for a in &apps {
        let app = db.ensure_app(a.name, a.desc, a.file, "")?;
        if let Some(c) = a.cat {
            db.set_app_category(&[app.id], cat_ids[c])?;
        }
        if a.name == "Code" {
            db.set_app_alias(app.id, "VS Code")?;
        }
    }

    // ---- timeline
    let now = Local::now().naive_local().with_nanosecond(0).expect("now");
    let today = now.date();
    let mut sim = Sim { db: &db, en, apps: &apps, sites: &sites, rng: Rng(SEED), title_rng: Rng(SEED + 1), now, stats: Stats::default(), seen: HashSet::new() };
    'days: for days_ago in (0..days).rev() {
        let date = today - Duration::days(days_ago);
        let wd = date.weekday();
        let weekend = matches!(wd, Weekday::Sat | Weekday::Sun);
        let vacation = (52..=55).contains(&days_ago);
        let r = &mut sim.rng;
        let mut blocks: Vec<(NaiveDateTime, NaiveDateTime, Ctx)> = vec![];

        let late_p = if weekend { 0.22 } else { 0.07 };
        if !vacation && r.chance(late_p) {
            blocks.push((at(date, 0, r.range(0, 25)), at(date, 1, r.range(10, 140)), Ctx::Late));
            sim.stats.late_blocks += 1;
        }
        if vacation {
            // Away: only a quick evening check of messages and the browser.
            blocks.push((at(date, 21, r.range(0, 20)), at(date, 21, r.range(35, 55)), Ctx::Evening));
        } else if weekend {
            if r.chance(0.75) {
                blocks.push((at(date, 10, r.range(0, 59)), at(date, 12, r.range(0, 45)), Ctx::Weekend));
            }
            if !r.chance(0.3) {
                blocks.push((at(date, 14, r.range(0, 60)), at(date, 17, r.range(0, 60)), Ctx::Weekend));
            }
            blocks.push((at(date, 19, r.range(30, 90)), at(date, 22, r.range(30, 80)), Ctx::Evening));
        } else {
            blocks.push((at(date, 8, r.range(45, 85)), at(date, 11, r.range(45, 75)), Ctx::Work));
            let overtime = r.chance(0.25);
            let work_end = if overtime { at(date, 19, r.range(0, 90)) } else { at(date, 17, r.range(45, 90)) };
            blocks.push((at(date, 13, r.range(40, 75)), work_end, Ctx::Work));
            if r.chance(0.9) {
                let ev_start = (work_end + Duration::minutes(r.range(40, 90))).max(at(date, 19, r.range(30, 90)));
                let ev_end = at(date, 22, r.range(0, 100));
                if ev_start < ev_end {
                    blocks.push((ev_start, ev_end, Ctx::Evening));
                }
            }
        }

        // Today before the first regular block (e.g. QA "now" = Monday 01:10): add a short late session ending
        // at `now`, so the default today / this-week views have live data. Today is the last day drawn, so this
        // doesn't shift the RNG stream for earlier days.
        if days_ago == 0 && blocks.iter().all(|(s, _, _)| *s >= now) {
            let start = (now - Duration::minutes(r.range(35, 70))).max(at(date, 0, 2));
            if now - start >= Duration::minutes(5) {
                blocks.insert(0, (start, now, if now.hour() < 6 { Ctx::Late } else { Ctx::Work }));
            }
        }

        // 微信 (Discord) is used every single day (long streak); Cursor's first-ever session is 4 days ago.
        let mut forced = vec![if en { "Discord" } else { "WeChat" }];
        if days_ago == 4 {
            forced.push("Cursor");
        }
        for (s, e, ctx) in blocks {
            if !sim.run_block(s, e, ctx, days_ago, &mut forced)? {
                break 'days;
            }
        }
    }

    // ---- web categories, site categories and an alias
    let mut wcat_ids = vec![];
    for (i, (name, color, emoji)) in WEB_CATEGORIES.into_iter().enumerate() {
        let name = if en { WEB_CATEGORY_NAMES_EN[i] } else { name };
        wcat_ids.push(db.create_web_category(&WebCategory {
            id: 0,
            name: name.into(),
            icon_file: format!("pack://application:,,,/Tai;component/Resources/Emoji/({emoji}).png"),
            color: color.into(),
        })?);
    }
    for site in db.all_sites()? {
        if let Some(def) = sites.iter().find(|d| d.domain == site.domain) {
            if let Some(c) = def.cat {
                db.set_site_category(&[site.id], wcat_ids[c])?;
            }
        }
        if site.domain == "news.ycombinator.com" {
            db.set_site_alias(site.id, "Hacker News")?;
        }
        if let Some(x) = SITE_NAMES_EN.iter().find(|x| en && x.0 == site.domain) {
            db.set_site_alias(site.id, x.1)?;
        }
    }

    // ---- config: the seed has web visits, so web tracking must be on (otherwise every web view shows "未开启")
    let cfg_path = root.join("Data").join("AppConfig.json");
    let mut cfg = tai_core::Config::load(&cfg_path)?;
    cfg.general.is_web_enabled = true;
    // the seed has window titles: the notice about them has been seen
    cfg.behavior.is_title_notice_shown = true;
    cfg.general.language = if en { "en" } else { "zh-CN" }.into();
    cfg.save(&cfg_path)?;

    let s = &sim.stats;
    println!("seeded {} (now {now})", root.display());
    println!(
        "  apps {} · categories {} · app sessions {} · app time {:.1} h · browser time {:.1} h",
        apps.len(),
        CATEGORIES.len(),
        s.app_sessions,
        s.app_seconds as f64 / 3600.0,
        s.browser_seconds as f64 / 3600.0
    );
    println!(
        "  sites {} · web categories {} · web visits {} · web time {:.1} h · late-night blocks {}",
        db.all_sites()?.len(),
        WEB_CATEGORIES.len(),
        s.web_visits,
        s.web_seconds as f64 / 3600.0,
        s.late_blocks
    );
    Ok(())
}
