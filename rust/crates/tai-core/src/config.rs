//! `Data/AppConfig.json`, field-compatible with the C# `ConfigModel` (PascalCase keys).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct General {
    pub is_startatboot: bool,
    /// 0 = light, 1 = dark, 2 = follow system (new in the Rust version).
    pub theme: i32,
    pub theme_color: String,
    /// Light skin family id (#434): "" = Tai default (rules in `lib/skins.ts`).
    pub theme_skin: String,
    /// Dark override (#434): "" = pair with `theme_skin`, "default" = Tai default dark, else a family id.
    pub dark_theme_skin: String,
    pub is_save_window_size: bool,
    pub window_width: f64,
    pub window_height: f64,
    /// The main window was maximized when last closed / quit (with `IsSaveWindowSize`); restored on start (#392).
    /// `WindowWidth` / `WindowHeight` keep the size it returns to. New in the Rust version; 1.x ignores the key.
    pub is_window_maximized: bool,
    /// 0 overview, 1 chart, 2 detail, 3 category.
    pub start_page: i32,
    pub is_startup_show_main_window: bool,
    /// Show the tray icon (#389). Off: starting Tai again brings the window back. New in the Rust version; 1.x ignores
    /// the unknown key.
    pub show_tray_icon: bool,
    /// Option index: shows `value + 1` items.
    pub index_page_frequent_use_num: i32,
    /// Option index: shows `value + 1` items.
    pub index_page_more_num: i32,
    pub is_web_enabled: bool,
    /// Leave apps on the ignore list out of statistics (overview totals, rankings, charts, category totals).
    /// New in the Rust version; 1.x ignores the unknown key.
    pub hide_ignored_in_stats: bool,
    /// Page zoom in percent (100 / 110 / 125, see [`General::zoom_percent`]) (#115). New in the Rust version; 1.x
    /// ignores the unknown key.
    pub ui_zoom: u32,
    /// UI font (#296): empty = built-in, [`SYSTEM_FONT`] = the font Windows uses, else a font family name. Numbers and
    /// code keep their own fonts. New in the Rust version.
    pub font_family: String,
    /// Ask GitHub for the latest version after starting, at most once a day (#294). New in the Rust version.
    pub check_update_on_start: bool,
    /// Corner radius of a card in px (0–16, the page clamps it); the other corners keep their proportion to it. New in
    /// the Rust version.
    pub corner_size: u32,
    /// Squircle corners instead of circular ones. New in the Rust version.
    pub is_squircle: bool,
    /// Language of the UI: a code of [`crate::i18n::LANGS`], empty (or unknown) = the one Windows uses. New in the Rust
    /// version; for a file without the key see [`Config::load`].
    pub language: String,
    /// Log level (`debug` / `info` / `warn`; empty = default Info). Hidden: no UI, written only when set; the
    /// `TAI_LOG` environment variable wins over it. New in the Rust version; 1.x ignores the unknown key.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub log_level: String,
}

/// Smallest window size restored on start (the window's own minimum, `tauri.conf.json` minWidth / minHeight).
pub const MIN_WINDOW_SIZE: (f64, f64) = (860.0, 560.0);

/// Range of `General.UiZoom`.
pub const UI_ZOOM_RANGE: std::ops::RangeInclusive<u32> = 100..=125;
/// `General.FontFamily` for 跟随系统 (the CSS keyword).
pub const SYSTEM_FONT: &str = "system-ui";
/// `General.Language` for a settings file from before the setting: Tai spoke only Chinese then.
const LANGUAGE_BEFORE: &str = "zh-CN";

impl General {
    /// The page zoom in percent; values outside 100–125 (a hand-edited file) are clamped.
    pub fn zoom_percent(&self) -> u32 {
        self.ui_zoom.clamp(*UI_ZOOM_RANGE.start(), *UI_ZOOM_RANGE.end())
    }

    /// Smallest window size that gives the page the same room as [`MIN_WINDOW_SIZE`] does at 100 %, but never more
    /// than `screen` (the usable part of the monitor, logical).
    pub fn min_window_size(&self, screen: Option<(f64, f64)>) -> (f64, f64) {
        let f = self.zoom_percent() as f64 / 100.0;
        let (w, h) = (MIN_WINDOW_SIZE.0 * f, MIN_WINDOW_SIZE.1 * f);
        screen.map_or((w, h), |(sw, sh)| (w.min(sw), h.min(sh)))
    }

    /// The font choice for the log, without the name.
    fn font_kind(&self) -> &'static str {
        match self.font_family.trim() {
            "" => "default",
            SYSTEM_FONT => "system",
            _ => "custom",
        }
    }

    /// The language choice for the log.
    fn language_kind(&self) -> &str {
        match self.language.as_str() {
            "" => "default",
            l if crate::i18n::LANGS.iter().any(|x| x.code == l) => l,
            _ => "unknown",
        }
    }

    /// Store the window geometry; returns true when anything changed (so callers can skip a pointless save).
    /// `size` is the logical size of the restored (non-maximized) window; None keeps the stored one (e.g. the
    /// window was only ever shown maximized). Sizes below [`MIN_WINDOW_SIZE`] (a minimized window reports 0×0) are
    /// ignored.
    pub fn set_window(&mut self, size: Option<(f64, f64)>, maximized: bool) -> bool {
        let mut changed = self.is_window_maximized != maximized;
        self.is_window_maximized = maximized;
        if let Some((w, h)) = size.filter(|&(w, h)| w >= MIN_WINDOW_SIZE.0 && h >= MIN_WINDOW_SIZE.1) {
            let (w, h) = ((w * 10.0).round() / 10.0, (h * 10.0).round() / 10.0);
            if (self.window_width - w).abs() > 0.05 || (self.window_height - h).abs() > 0.05 {
                self.window_width = w;
                self.window_height = h;
                changed = true;
            }
        }
        changed
    }

    /// `(size to restore, maximize)` on start: None when `IsSaveWindowSize` is off; the size is None when the stored
    /// one is below [`MIN_WINDOW_SIZE`] (the default 815×585 of 1.x is).
    pub fn window_to_restore(&self) -> Option<(Option<(f64, f64)>, bool)> {
        if !self.is_save_window_size {
            return None;
        }
        let size = (self.window_width >= MIN_WINDOW_SIZE.0 && self.window_height >= MIN_WINDOW_SIZE.1)
            .then_some((self.window_width, self.window_height));
        Some((size, self.is_window_maximized))
    }
}

impl Default for General {
    fn default() -> Self {
        Self {
            is_startatboot: false,
            theme: 0,
            theme_color: "#2b20d9".into(),
            theme_skin: String::new(),
            dark_theme_skin: String::new(),
            is_save_window_size: false,
            window_width: 815.0,
            window_height: 585.0,
            is_window_maximized: false,
            start_page: 0,
            is_startup_show_main_window: true,
            show_tray_icon: true,
            index_page_frequent_use_num: 2,
            index_page_more_num: 11,
            is_web_enabled: false,
            hide_ignored_in_stats: true,
            ui_zoom: 100,
            font_family: String::new(),
            check_update_on_start: false,
            corner_size: 8,
            is_squircle: false,
            language: String::new(),
            log_level: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct Behavior {
    pub is_sleep_watch: bool,
    #[serde(rename = "IgnoreProcessList")]
    pub ignore_process_list: Vec<String>,
    #[serde(rename = "IgnoreURLList")]
    pub ignore_url_list: Vec<String>,
    pub is_white_list: bool,
    pub process_white_list: Vec<String>,
    /// Record only the websites on `URLWhiteList` (#325). New in the Rust version, like the list.
    #[serde(rename = "IsURLWhiteList")]
    pub is_url_white_list: bool,
    #[serde(rename = "URLWhiteList")]
    pub url_white_list: Vec<String>,
    /// Minutes without input (and without sound) before the user counts as away (1–30, see [`Behavior::away_ms`]).
    /// New in the Rust version; 1.x ignores the unknown key and always used 5.
    pub away_minutes: u32,
    /// Extra overlay processes (frame generation, GPU overlays...): while one of them is in front, the time goes to
    /// the window below it. Process names, case-insensitive, `.exe` optional. New in the Rust version.
    pub overlay_process_list: Vec<String>,
    /// Record window titles. New in the Rust version, like the two below; see [`Behavior::records_titles`].
    pub is_window_title_enabled: bool,
    /// Programs without window titles, as process names.
    pub title_ignore_process_list: Vec<String>,
    /// The user has been told that titles are recorded.
    pub is_title_notice_shown: bool,
}

/// Default and allowed range of `Behavior.AwayMinutes`.
pub const AWAY_MINUTES_DEFAULT: u32 = 5;
pub const AWAY_MINUTES_RANGE: std::ops::RangeInclusive<u32> = 1..=30;

impl Behavior {
    /// The away threshold in milliseconds; values outside 1–30 minutes (a hand-edited file) are clamped.
    pub fn away_ms(&self) -> u64 {
        let m = self.away_minutes.clamp(*AWAY_MINUTES_RANGE.start(), *AWAY_MINUTES_RANGE.end());
        m as u64 * 60 * 1000
    }

    /// Window titles are recorded only once the user knows about it.
    pub fn records_titles(&self) -> bool {
        self.is_window_title_enabled && self.is_title_notice_shown
    }

    /// For the log.
    fn titles_text(&self) -> &'static str {
        match (self.is_window_title_enabled, self.is_title_notice_shown) {
            (false, _) => "off",
            (true, false) => "on (notice pending)",
            (true, true) => "on",
        }
    }
}

impl Default for Behavior {
    fn default() -> Self {
        Self {
            is_sleep_watch: true,
            ignore_process_list: vec![],
            ignore_url_list: vec![],
            is_white_list: false,
            process_white_list: vec![],
            is_url_white_list: false,
            url_white_list: vec![],
            away_minutes: AWAY_MINUTES_DEFAULT,
            overlay_process_list: vec![],
            is_window_title_enabled: true,
            title_ignore_process_list: vec![],
            is_title_notice_shown: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct Link {
    pub name: String,
    pub process_list: Vec<String>,
}

/// 归一化的标定矩形（相对整帧的 0..1，x/y = 左上角）。见 [`crate::presence`]。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct Roi {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Default for Roi {
    fn default() -> Self {
        // 中间偏上：正常坐姿下上半身落在这里。
        Self { x: 0.25, y: 0.1, w: 0.5, h: 0.7 }
    }
}

impl Roi {
    pub fn of(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }

    /// 夹到 0..1 的合法矩形（面积为 0 时退回默认区域）。
    pub fn clamped(&self) -> Self {
        let mut s = *self;
        s.x = s.x.clamp(0.0, 1.0);
        s.y = s.y.clamp(0.0, 1.0);
        s.w = s.w.clamp(0.0, 1.0 - s.x);
        s.h = s.h.clamp(0.0, 1.0 - s.y);
        if s.w < 0.02 || s.h < 0.02 {
            return Self::default();
        }
        s
    }

    /// 区域在 `w × h` 帧里的像素边界 `(x0, y0, x1, y1)`（保证 0 ≤ x0 < x1 ≤ w）。
    pub fn rect(&self, w: u32, h: u32) -> (i64, i64, i64, i64) {
        let s = self.clamped();
        let fw = w.max(1) as f64;
        let fh = h.max(1) as f64;
        let x0 = (s.x * fw).floor().clamp(0.0, fw - 1.0) as i64;
        let y0 = (s.y * fh).floor().clamp(0.0, fh - 1.0) as i64;
        let x1 = ((s.x + s.w) * fw).ceil().clamp((x0 + 1) as f64, fw) as i64;
        let y1 = ((s.y + s.h) * fh).ceil().clamp((y0 + 1) as f64, fh) as i64;
        (x0, y0, x1, y1)
    }
}

/// 摄像头在座检测（`Data/AppConfig.json` 的 `Presence` 节，2.0.1 新增；1.x 忽略未知键）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct Presence {
    /// 默认关闭：涉及摄像头，必须由用户主动开启。
    pub is_enabled: bool,
    /// 第几个摄像头（0 = 系统默认）。认不出 `Device` 时才按序号取。
    pub device_index: i32,
    /// 用哪一台的稳定标识（Media Foundation 的 symbolic link）。空 = 按 `DeviceIndex` 取。
    pub device: String,
    /// 强制像素格式（`MJPG` / `NV12` / `YUY2` / `RGB32`…）。空 = 自动挑一个能用的。
    /// 驱动不接受要求的类型时（错误码 0xC00D36B4），手工点名一种往往就好了。
    pub format: String,
    /// 自动挑选时宽度不超过这个值（0 = 不限）：在座检测只要看清有没有人，4K 只是白白费电。
    pub max_w: u32,
    /// 键鼠空闲多久后开始查摄像头（秒）。
    pub idle_secs: u32,
    /// 持续空闲时每隔多久再查一帧（秒）。
    pub recheck_secs: u32,
    /// 连续几帧判无人才算离座（防误判）。
    pub confirm: u32,
    /// 一次拍照最多允许开着摄像头多少秒（硬超时，实际生效范围 5~12 秒）。正常情况下只开 1~2 秒：
    /// 拍一张就释放设备，别的程序随时能用，指示灯不长亮。
    pub keep_secs: u32,
    /// 标定区域。
    pub roi: Roi,
    /// 标定时记下的"人在场"占比（0 = 未标定，用内置默认值）。
    pub reference: f64,
    /// 灵敏度：占比低于 `参考值 × Sensitivity` 判无人（越大越容易判离座，0.05..0.95；默认 0.65）。
    pub sensitivity: f64,
    /// 调试用，默认关：开着才把**最近一次**抓到的完整画面留在 `Data\Presence\last-frame.png`（每帧覆盖，
    /// 关掉功能或关掉本项立刻删掉）。除此之外磁盘上仍然一张照片都不留。
    pub debug_frame: bool,
}

impl Default for Presence {
    fn default() -> Self {
        Self {
            is_enabled: false,
            device_index: 0,
            device: String::new(),
            format: String::new(),
            max_w: 1280,
            idle_secs: 60,
            recheck_secs: 20,
            confirm: 2,
            keep_secs: 12,
            roi: Roi::default(),
            reference: 0.0,
            sensitivity: 0.65,
            debug_frame: false,
        }
    }
}

impl Presence {
    /// 夹过的灵敏度系数。
    pub fn absent_ratio(&self) -> f64 {
        self.sensitivity.clamp(0.05, 0.95)
    }
}

/// 一条提醒长什么样（全局默认，或某条规则单独覆盖）。所有字段都能改，见 `docs/health-plan.md`。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct Style {
    /// `banner`（角落横幅，不抢焦点）/ `card`（置顶小卡片，可点按钮）/ `sheet`（遮罩）/ `os`（系统通知，失败退回横幅）。
    pub form: String,
    /// `top-left` `top` `top-right` `left` `center` `right` `bottom-left` `bottom` `bottom-right` `mouse` `custom`。
    pub anchor: String,
    /// 距屏幕工作区边缘的像素（`custom` 时是左上角坐标）。
    pub margin_x: i32,
    pub margin_y: i32,
    /// 弹层宽高，0 = 由内容自己决定。
    pub width: i32,
    pub height: i32,
    /// 自动消失秒数（0 = 不自动消失，只能点掉）。
    pub seconds: i32,
    /// 背景不透明度（0.35..=1）。
    pub opacity: f64,
    /// 是否响铃（关了则 `Sound` 无效）。
    pub bell: bool,
    /// `none` / `chime` / `soft` / `custom`（用 `SoundFile`）。
    pub sound: String,
    /// 自定义音频的绝对路径（wav / mp3 / ogg）。
    pub sound_file: String,
    pub always_on_top: bool,
    /// 卡片上显示"还剩几秒"的进度条。
    pub show_progress: bool,
    /// 遮罩硬模式：抢焦点、不自动消失、必须点确认（只有 `sheet` 有意义）。
    pub hard: bool,
}

pub const FORMS: &[&str] = &["banner", "card", "sheet", "os"];
pub const ANCHORS: &[&str] = &[
    "top-left",
    "top",
    "top-right",
    "left",
    "center",
    "right",
    "bottom-left",
    "bottom",
    "bottom-right",
    "mouse",
    "custom",
];

impl Default for Style {
    fn default() -> Self {
        Self {
            form: "banner".into(),
            anchor: "bottom-right".into(),
            margin_x: 24,
            margin_y: 24,
            width: 0,
            height: 0,
            seconds: 10,
            opacity: 0.96,
            bell: true,
            sound: "chime".into(),
            sound_file: String::new(),
            always_on_top: true,
            show_progress: true,
            hard: false,
        }
    }
}

impl Style {
    /// 认不出的值退回默认，避免手改配置把弹层画到屏幕外。
    pub fn normalized(&self) -> Style {
        let mut s = self.clone();
        if !FORMS.contains(&s.form.as_str()) {
            s.form = Style::default().form;
        }
        if !ANCHORS.contains(&s.anchor.as_str()) {
            s.anchor = "bottom-right".into();
        }
        if !matches!(s.sound.as_str(), "none" | "chime" | "soft" | "custom") {
            s.sound = "chime".into();
        }
        s.opacity = s.opacity.clamp(0.35, 1.0);
        s.seconds = s.seconds.clamp(0, 3600);
        s.margin_x = s.margin_x.clamp(-4096, 4096);
        s.margin_y = s.margin_y.clamp(-4096, 4096);
        s.width = s.width.clamp(0, 2048);
        s.height = s.height.clamp(0, 2048);
        if s.form == "sheet" {
            // 遮罩本来就是铺满整屏，锚点只有一个意义：内容居中。
            s.anchor = "center".into();
        } else if s.hard {
            s.hard = false;
        }
        s
    }
}

/// 一条规则的开关与阈值。字段的含义随规则不同（见 `health.rs` 的注释）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct Rule {
    pub is_enabled: bool,
    /// 主阈值，单位分钟（`late` 例外：从 0 点起的小时数 × 60，即当天几点开始管）。
    pub minutes: i32,
    /// 允许的最大间断（分钟）：中间离开超过它就重新计时。
    pub gap_minutes: i32,
    /// 触发之后多久允许再次触发（分钟），0 = 用主阈值。
    pub every_minutes: i32,
    /// 单独样式；`None` = 跟随全局默认。
    pub style: Option<Style>,
}

impl Default for Rule {
    fn default() -> Self {
        Rule::off(45, 5)
    }
}

impl Rule {
    fn on(minutes: i32, gap: i32) -> Self {
        Self { is_enabled: true, minutes, gap_minutes: gap, every_minutes: 0, style: None }
    }
    fn off(minutes: i32, gap: i32) -> Self {
        Self { is_enabled: false, minutes, gap_minutes: gap, every_minutes: 0, style: None }
    }

    /// 再次触发的最小间隔（秒）。
    pub fn cooldown_secs(&self) -> i64 {
        (if self.every_minutes > 0 { self.every_minutes } else { self.minutes.max(1) }).max(1) as i64 * 60
    }

    pub fn gap_secs(&self) -> i64 {
        self.gap_minutes.max(1) as i64 * 60
    }
}

/// 八条健康规则（`Health.Rules`）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct Rules {
    /// 久坐：连续使用满 `Minutes` 分钟。
    pub sedentary: Rule,
    /// 起身走走：连续使用满 `Minutes` 分钟（比久坐更久）。
    pub stand: Rule,
    /// 远眺（20-20-20）：每满 `Minutes` 分钟。
    pub eyes: Rule,
    /// 连续打字（腱鞘炎）：不间断敲满 `Minutes` 分钟（间断 > `GapMinutes` 重新计）。
    pub typing: Rule,
    /// 同一应用待太久 / 来回乱切（专注度涣散）。
    pub appdrift: Rule,
    /// 回来时播报离开了多久。
    pub back: Rule,
    /// 喝水。
    pub water: Rule,
    /// 夜深了（`Minutes` = 从 0 点起多少分钟开始管，默认 1410 = 23:30）。
    pub late: Rule,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            sedentary: Rule::on(45, 5),
            stand: Rule::off(90, 5),
            eyes: Rule::off(20, 5),
            typing: Rule::on(25, 1),
            appdrift: Rule::on(60, 5),
            back: Rule::on(1, 5),
            water: Rule::off(120, 10),
            late: Rule::off(1410, 60),
        }
    }
}

impl Rules {
    pub const IDS: [&'static str; 8] = ["sedentary", "stand", "eyes", "typing", "appdrift", "back", "water", "late"];

    pub fn get(&self, id: &str) -> Option<&Rule> {
        match id {
            "sedentary" => Some(&self.sedentary),
            "stand" => Some(&self.stand),
            "eyes" => Some(&self.eyes),
            "typing" => Some(&self.typing),
            "appdrift" => Some(&self.appdrift),
            "back" => Some(&self.back),
            "water" => Some(&self.water),
            "late" => Some(&self.late),
            _ => None,
        }
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut Rule> {
        match id {
            "sedentary" => Some(&mut self.sedentary),
            "stand" => Some(&mut self.stand),
            "eyes" => Some(&mut self.eyes),
            "typing" => Some(&mut self.typing),
            "appdrift" => Some(&mut self.appdrift),
            "back" => Some(&mut self.back),
            "water" => Some(&mut self.water),
            "late" => Some(&mut self.late),
            _ => None,
        }
    }

    pub fn enabled(&self) -> usize {
        Self::IDS.iter().filter(|id| self.get(id).is_some_and(|r| r.is_enabled)).count()
    }
}

/// 什么时候别打扰人。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct Quiet {
    /// 离座期间（Away / 摄像头无人 / 五分钟没动）要不要重新计时。
    /// 开：离开即视为休息，回来从零再算；关：离开期间安静但时间继续走，回到电脑前立刻提醒。
    pub when_away: bool,
    /// 锁屏期间同上（锁屏去开会 vs 只是锁屏走神，两种人都能选）。
    pub when_locked: bool,
    /// 暂停记录期间同上。
    pub when_paused: bool,
    /// 勿扰时段，`"23:00-07:00"` 形式，可多条，支持跨零点。
    pub dnd: Vec<String>,
}

impl Default for Quiet {
    fn default() -> Self {
        Self { when_away: true, when_locked: true, when_paused: true, dnd: vec![] }
    }
}

/// 健康提醒（`Data/AppConfig.json` 的 `Health` 节，2.0.2 新增；1.x 忽略未知键）。
///
/// 这一节 2.0.2–2.0.5 叫 `Reminders`；并入主仓库时那边把 `Reminders` 用给了「使用时长提醒」
/// （`Vec<Reminder>`，按应用 / 网站当天时长弹通知），两件事同名会撞车，所以本仓库的节名让给主仓库，
/// 健康提醒改名 `Health`，旧配置在 [`Config::parse`] 里自动搬过来。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct Health {
    pub is_enabled: bool,
    pub style: Style,
    pub quiet: Quiet,
    pub rules: Rules,
}

impl Default for Health {
    fn default() -> Self {
        Self { is_enabled: true, style: Style::default(), quiet: Quiet::default(), rules: Rules::default() }
    }
}

impl Health {
    /// 外壳据此决定装不装那个低级键盘钩子（只有「连续打字」用到它，别白挂在系统里）。
    pub fn wants_keys(&self) -> bool {
        self.is_enabled && self.rules.typing.is_enabled
    }

    /// 某条规则最终用的样式（自带覆盖或全局默认），已归一化。
    pub fn style_for(&self, id: &str) -> Style {
        self.rules.get(id).and_then(|r| r.style.clone()).unwrap_or_else(|| self.style.clone()).normalized()
    }

    /// `"HH:MM-HH:MM"` 里有一段时间正覆盖 `mins`（从 0 点起的分钟）吗？跨零点的写法按两端处理。
    pub fn in_dnd(&self, mins: i32) -> bool {
        if !(0..1440).contains(&mins) {
            return false;
        }
        self.quiet.dnd.iter().any(|spec| {
            let mut it = spec.splitn(2, '-');
            let (Some(a), Some(b)) = (it.next().and_then(parse_hhmm), it.next().and_then(parse_hhmm)) else { return false };
            if a <= b {
                mins >= a && mins < b
            } else {
                mins >= a || mins < b
            }
        })
    }
}

fn parse_hhmm(v: &str) -> Option<i32> {
    let v = v.trim();
    let (h, m) = v.split_once(':')?;
    let h: i32 = h.trim().parse().ok()?;
    let m: i32 = m.trim().parse().ok()?;
    if !(0..24).contains(&h) || !(0..60).contains(&m) {
        return None;
    }
    Some(h * 60 + m)
}

impl Default for Link {
    fn default() -> Self {
        Self { name: "新的关联".into(), process_list: vec![] }
    }
}

/// 定时闹钟（`Data/AppConfig.json` 的 `Alarm` 节，2.0.3 新增；旧版本忽略未知键）。
///
/// 与统计、健康提醒完全无关：`Items` 是用户自己写的 cron 列表，到点借提醒的窗口说话。
/// `Style` 是「时间到」那条的样式，`Card` 是提前挂出来的倒计时卡片样式（默认常驻、不响）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct Alarm {
    pub is_enabled: bool,
    /// 到点那条的样式（`action = manual` 时无视 Seconds，必须点掉）。
    pub style: Style,
    /// 倒计时卡片的样式。
    pub card: Style,
    pub items: Vec<crate::alarms::Item>,
}

impl Default for Alarm {
    fn default() -> Self {
        Self {
            is_enabled: true,
            style: Style {
                form: "card".into(),
                anchor: "center".into(),
                margin_x: 0,
                margin_y: 0,
                width: 420,
                height: 190,
                seconds: 90,
                opacity: 0.98,
                bell: true,
                sound: "chime".into(),
                sound_file: String::new(),
                always_on_top: true,
                show_progress: true,
                hard: false,
            },
            card: Style {
                form: "card".into(),
                anchor: "bottom-right".into(),
                margin_x: 16,
                margin_y: 16,
                width: 300,
                height: 112,
                seconds: 0,
                opacity: 0.92,
                bell: false,
                sound: "none".into(),
                sound_file: String::new(),
                always_on_top: true,
                show_progress: false,
                hard: false,
            },
            items: Vec::new(),
        }
    }
}

/// What a [`Reminder`] watches. App and site categories are separate tables, so their ids overlap.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ReminderKind {
    #[default]
    App,
    Site,
    Category,
    SiteCategory,
}

/// Longest limit of a [`Reminder`]: a whole day.
pub const REMINDER_MINUTES_MAX: u32 = 24 * 60;

/// A usage reminder (#416, #276): a notification once the target's time today reaches `minutes`, at most once a day
/// (see `reminders.rs`). New in the Rust version; 1.x ignores the unknown `Reminders` key.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct Reminder {
    /// Unique and never reused (creation time in ms): the rules that fired today are remembered by it.
    pub id: i64,
    pub kind: ReminderKind,
    /// App / site / category id in the database.
    pub target_id: i64,
    /// The target's display name when the rule was made, shown when the target no longer exists.
    pub name: String,
    pub minutes: u32,
    pub enabled: bool,
}

impl Default for Reminder {
    fn default() -> Self {
        Self { id: 0, kind: ReminderKind::App, target_id: 0, name: String::new(), minutes: 60, enabled: true }
    }
}

impl Reminder {
    /// The limit in minutes; values outside one minute to one day (a hand-edited file) are clamped.
    pub fn limit_minutes(&self) -> i64 {
        self.minutes.clamp(1, REMINDER_MINUTES_MAX) as i64
    }
}

/// Automatic backup (`backup.rs`, #221). New in the Rust version; 1.x ignores the unknown `Backup` key.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct Backup {
    pub is_enabled: bool,
    /// Where the copies go; empty = not chosen.
    pub folder: String,
    /// See [`Backup::days`] and [`Backup::keep`].
    pub every_days: u32,
    pub keep_count: u32,
}

impl Default for Backup {
    fn default() -> Self {
        Self { is_enabled: false, folder: String::new(), every_days: 1, keep_count: 7 }
    }
}

impl Backup {
    /// Days between two backups, 1–30.
    pub fn days(&self) -> u32 {
        self.every_days.clamp(1, 30)
    }

    /// Copies to keep, 1–99.
    pub fn keep(&self) -> usize {
        self.keep_count.clamp(1, 99) as usize
    }

    /// For the log. The folder is a path of the user's and stays out of it.
    fn text(&self) -> String {
        if self.is_enabled { format!("on (every {} day(s), keep {})", self.days(), self.keep()) } else { "off".into() }
    }
}

/// The displays outside the window: the taskbar timer and the desktop panel. All off by default. Their places are in
/// `Data\\live-state.json` (`live_place.rs`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct Live {
    /// The taskbar timer.
    pub strip: bool,
    /// Its second line is the screen time today instead of the app's.
    pub screen_line: bool,
    /// The desktop panel.
    pub panel: bool,
    /// Neither can be dragged, and clicks go through them.
    pub locked: bool,
}

/// A change to [`Live`]: the page, the tray and the menus of the displays change one switch at a time, so none of them
/// writes back an old value of another.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct LivePatch {
    pub strip: Option<bool>,
    pub screen_line: Option<bool>,
    pub panel: Option<bool>,
    pub locked: Option<bool>,
}

impl Live {
    pub fn patched(&self, p: &LivePatch) -> Live {
        Live {
            strip: p.strip.unwrap_or(self.strip),
            screen_line: p.screen_line.unwrap_or(self.screen_line),
            panel: p.panel.unwrap_or(self.panel),
            locked: p.locked.unwrap_or(self.locked),
        }
    }
}

impl Alarm {
    /// 有没有任何一条闹钟可能用到键盘之外的东西？（现在没有，占位给外壳判断要不要 tick）
    pub fn active(&self) -> bool {
        self.is_enabled && self.items.iter().any(|i| i.is_enabled)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct Config {
    pub links: Vec<Link>,
    pub general: General,
    pub behavior: Behavior,
    /// 摄像头在座检测（2.0.1 新增，默认关闭）。
    pub presence: Presence,
    /// 健康提醒（2.0.2 新增）。2.6 起这一节叫 `Health`：主仓库把 `Reminders` 用在了「使用时长提醒」上，
    /// 两个功能不是一回事，所以这里让名，旧配置里的 `Reminders` 对象在 `parse` 时搬到 `Health`。
    pub health: Health,
    /// 定时闹钟（2.0.3 新增）：与统计、健康提醒互不相干，只借同一套弹层。
    pub alarm: Alarm,
    /// 使用时长提醒（主仓库的功能）：按应用 / 网站 / 分类的当天时长弹通知。
    pub reminders: Vec<Reminder>,
    pub backup: Backup,
    pub live: Live,
}

impl Config {
    /// Load the config; a missing file gives defaults, a corrupt one (bad JSON, not UTF-8) is backed up and replaced.
    /// An error means the file is there but could not be read or backed up: it is left as it is.
    ///
    /// A file without `General.Language` belongs to someone who has used Tai in Chinese: it stays Chinese. A new
    /// install follows Windows.
    pub fn load(path: &Path) -> Result<Self> {
        match std::fs::read(path) {
            Ok(bytes) => {
                match Self::parse(&bytes) {
                    Ok(c) => Ok(c),
                    Err(e) => {
                        log::error!("config parse failed ({e}); backing up and using defaults");
                        let bak = backup_path(path);
                        std::fs::copy(path, &bak).with_context(|| format!("back up to {}", bak.display()))?;
                        let c = Config::default();
                        c.save(path)?;
                        Ok(c)
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let c = Config::default();
                c.save(path)?;
                Ok(c)
            }
            Err(e) => Err(e).with_context(|| format!("read {}", path.display())),
        }
    }

    fn parse(bytes: &[u8]) -> std::result::Result<Self, String> {
        let text = std::str::from_utf8(bytes).map_err(|e| e.to_string())?.trim_start_matches('\u{feff}');
        let mut all: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        // 改名迁移：2.0.2–2.0.5 的健康提醒写在 `Reminders` 节（一个对象），而主仓库的 `Reminders`
        // 是使用时长提醒（一个数组）。同名会让整份配置解析失败（等于用户丢光所有设置），
        // 所以先按形状把旧对象搬到 `Health`，再照新形状读。已经有 `Health` 的以 `Health` 为准。
        if all.get("Reminders").is_some_and(|v| v.is_object()) {
            let old = all.as_object_mut().and_then(|m| m.remove("Reminders"));
            if let (Some(old), Some(m)) = (old, all.as_object_mut()) {
                m.entry("Health".to_string()).or_insert(old);
            }
            log::info!("config: moved the old `Reminders` object to `Health` (health reminders renamed)");
        }
        let mut c: Config = serde_json::from_value(all.clone()).map_err(|e| e.to_string())?;
        if all.pointer("/General/Language").is_none() {
            c.general.language = LANGUAGE_BEFORE.into();
        }
        Ok(c)
    }

    /// Atomic save (write temp file, then rename).
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn frequent_count(&self) -> usize {
        (self.general.index_page_frequent_use_num.max(0) + 1) as usize
    }

    pub fn more_count(&self) -> usize {
        (self.general.index_page_more_num.max(0) + 1) as usize
    }

    /// One line with the switches and list sizes, for the log and the diagnostics text. Never the list contents.
    pub fn summary(&self) -> String {
        let (g, b, l) = (&self.general, &self.behavior, &self.live);
        let on = |v: bool| if v { "on" } else { "off" };
        format!(
            "web stats {}, sleep watch {} ({} min), whitelist {} ({} entries), url whitelist {} ({} entries), ignored apps {}, ignored urls {}, overlay apps {}, window titles {} ({} apps excluded), hide ignored in stats {}, links {} ({} active), reminders {} ({} on), auto backup {}, live strip {} (second line {}), desktop panel {}, live locked {}, autostart {}, tray icon {}, language {}, zoom {}%, font {}, corners {}{}, update check {}, log level {}, presence watch {}, health {} ({} rules on), alarms {} on",
            on(g.is_web_enabled),
            on(b.is_sleep_watch),
            b.away_ms() / 60_000,
            on(b.is_white_list),
            b.process_white_list.len(),
            on(b.is_url_white_list),
            b.url_white_list.len(),
            b.ignore_process_list.len(),
            b.ignore_url_list.len(),
            b.overlay_process_list.len(),
            b.titles_text(),
            b.title_ignore_process_list.len(),
            on(g.hide_ignored_in_stats),
            self.links.len(),
            self.links.iter().filter(|l| l.process_list.len() >= 2).count(),
            self.reminders.len(),
            self.reminders.iter().filter(|r| r.enabled).count(),
            self.backup.text(),
            on(l.strip),
            if l.screen_line { "screen time" } else { "app" },
            on(l.panel),
            on(l.locked),
            on(g.is_startatboot),
            on(g.show_tray_icon),
            g.language_kind(),
            g.zoom_percent(),
            g.font_kind(),
            g.corner_size,
            if g.is_squircle { " (squircle)" } else { "" },
            on(g.check_update_on_start),
            if g.log_level.is_empty() { "default" } else { g.log_level.as_str() },
            on(self.presence.is_enabled),
            on(self.health.is_enabled),
            self.health.rules.enabled(),
            self.alarm.items.iter().filter(|i| i.is_enabled).count(),
        )
    }

    /// Take over what has a command of its own from the settings in use: `self` can be an older copy (the page's, or the
    /// one an import began with).
    pub fn keep_switches(&mut self, now: &Config) {
        self.behavior.is_title_notice_shown |= now.behavior.is_title_notice_shown;
        self.general.check_update_on_start = now.general.check_update_on_start;
        self.live = now.live.clone();
    }

    /// What changed from `old` to `self`, for the log: switches by value, lists by size only (never their contents).
    /// Window size and other cosmetic fields are left out. Empty = nothing worth logging.
    pub fn switch_diff(&self, old: &Config) -> Vec<String> {
        let mut out = Vec::new();
        let mut flag = |name: &str, a: bool, b: bool| {
            if a != b {
                out.push(format!("{name} {} -> {}", if a { "on" } else { "off" }, if b { "on" } else { "off" }));
            }
        };
        let (og, ng, ob, nb) = (&old.general, &self.general, &old.behavior, &self.behavior);
        flag("autostart", og.is_startatboot, ng.is_startatboot);
        flag("web stats", og.is_web_enabled, ng.is_web_enabled);
        flag("sleep watch", ob.is_sleep_watch, nb.is_sleep_watch);
        flag("whitelist", ob.is_white_list, nb.is_white_list);
        flag("url whitelist", ob.is_url_white_list, nb.is_url_white_list);
        flag("window titles", ob.is_window_title_enabled, nb.is_window_title_enabled);
        flag("hide ignored in stats", og.hide_ignored_in_stats, ng.hide_ignored_in_stats);
        flag("show window at startup", og.is_startup_show_main_window, ng.is_startup_show_main_window);
        flag("tray icon", og.show_tray_icon, ng.show_tray_icon);
        flag("save window size", og.is_save_window_size, ng.is_save_window_size);
        flag("presence watch", old.presence.is_enabled, self.presence.is_enabled);
        flag("health reminders", old.health.is_enabled, self.health.is_enabled);
        flag("alarm", old.alarm.is_enabled, self.alarm.is_enabled);
        flag("update check at startup", og.check_update_on_start, ng.check_update_on_start);
        flag("squircle corners", og.is_squircle, ng.is_squircle);
        flag("live strip", old.live.strip, self.live.strip);
        flag("live strip: screen time", old.live.screen_line, self.live.screen_line);
        flag("desktop panel", old.live.panel, self.live.panel);
        flag("live locked", old.live.locked, self.live.locked);
        let mut list = |name: &str, a: &[String], b: &[String]| {
            if a != b {
                out.push(format!("{name} {} -> {} entries", a.len(), b.len()));
            }
        };
        list("ignored apps", &ob.ignore_process_list, &nb.ignore_process_list);
        list("ignored urls", &ob.ignore_url_list, &nb.ignore_url_list);
        list("whitelist entries", &ob.process_white_list, &nb.process_white_list);
        list("url whitelist entries", &ob.url_white_list, &nb.url_white_list);
        list("overlay apps", &ob.overlay_process_list, &nb.overlay_process_list);
        list("apps without titles", &ob.title_ignore_process_list, &nb.title_ignore_process_list);
        // 本分支自己的健康提醒（放在两个闭包之后：`flag` / `list` 占着 `out` 的可变借用，
        // 闭包还没用完就直接 out.push 会被借用检查打回 E0499）
        if old.health.rules != self.health.rules {
            let on = |r: &Rules| Rules::IDS.iter().filter(|id| r.get(id).is_some_and(|x| x.is_enabled)).count();
            out.push(format!("health rules {} -> {} on", on(&old.health.rules), on(&self.health.rules)));
        }
        if old.health.style != self.health.style {
            out.push(format!("health style '{}'@{} -> '{}'@{}", old.health.style.form, old.health.style.anchor, self.health.style.form, self.health.style.anchor));
        }
        if old.health.quiet.dnd != self.health.quiet.dnd {
            out.push(format!("do-not-disturb {} -> {} windows", old.health.quiet.dnd.len(), self.health.quiet.dnd.len()));
        }
        if ob.away_ms() != nb.away_ms() {
            out.push(format!("away after {} -> {} min", ob.away_ms() / 60_000, nb.away_ms() / 60_000));
        }
        if og.language != ng.language {
            out.push(format!("language {} -> {}", og.language_kind(), ng.language_kind()));
        }
        if og.zoom_percent() != ng.zoom_percent() {
            out.push(format!("zoom {}% -> {}%", og.zoom_percent(), ng.zoom_percent()));
        }
        if og.font_kind() != ng.font_kind() {
            out.push(format!("font {} -> {}", og.font_kind(), ng.font_kind()));
        }
        if og.corner_size != ng.corner_size {
            out.push(format!("corners {} -> {}", og.corner_size, ng.corner_size));
        }
        if old.links != self.links {
            let active = |c: &Config| c.links.iter().filter(|l| l.process_list.len() >= 2).count();
            out.push(format!("links {} ({} active) -> {} ({} active)", old.links.len(), active(old), self.links.len(), active(self)));
        }
        if old.reminders != self.reminders {
            let on = |c: &Config| c.reminders.iter().filter(|r| r.enabled).count();
            out.push(format!("reminders {} ({} on) -> {} ({} on)", old.reminders.len(), on(old), self.reminders.len(), on(self)));
        }
        let (oa, na) = (old.backup.text(), self.backup.text());
        if oa != na {
            out.push(format!("auto backup {oa} -> {na}"));
        }
        if old.backup.folder != self.backup.folder {
            out.push("backup folder changed".into());
        }
        if og.log_level != ng.log_level {
            out.push(format!("log level '{}' -> '{}'", og.log_level, ng.log_level));
        }
        // 我们的闹钟：条目增删要单独说一句（`reminders` 那行是主仓库的使用时长提醒）
        if old.alarm.items != self.alarm.items {
            out.push(format!("alarms {} -> {} entries", old.alarm.items.len(), self.alarm.items.len()));
        }
        out
    }

    /// The rule for apps left out of statistics: the ignore list when `HideIgnoredInStats` is on and the list is not
    /// empty, else None (every app counts).
    pub fn stats_filter(&self) -> Option<crate::filter::Filter> {
        (self.general.hide_ignored_in_stats && self.behavior.ignore_process_list.iter().any(|s| !s.trim().is_empty()))
            .then(|| crate::filter::Filter::new(&self.behavior))
    }
}

fn backup_path(path: &Path) -> PathBuf {
    path.with_extension("json.bad")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_csharp_config() {
        let json = r##"{"Links":[{"Name":"写代码","ProcessList":["Code","WindowsTerminal"]}],
            "General":{"IsStartatboot":true,"Theme":1,"ThemeColor":"#ff0000","IsSaveWindowSize":false,
            "WindowWidth":815.0,"WindowHeight":585.0,"StartPage":0,"IsStartupShowMainWindow":true,
            "IndexPageFrequentUseNum":2,"IndexPageMoreNum":11,"IsWebEnabled":true},
            "Behavior":{"IsSleepWatch":true,"IgnoreProcessList":["steam"],"IgnoreURLList":["localhost"],
            "IsWhiteList":false,"ProcessWhiteList":[]}}"##;
        let c: Config = serde_json::from_str(json).unwrap();
        assert!(c.general.is_startatboot);
        assert_eq!(c.general.theme, 1);
        assert_eq!(c.behavior.ignore_url_list, vec!["localhost"]);
        assert_eq!(c.links[0].process_list.len(), 2);
        assert_eq!(c.frequent_count(), 3);
        // round-trips with the same key names
        let out = serde_json::to_string(&c).unwrap();
        assert!(out.contains("\"IgnoreURLList\""));
        assert!(out.contains("\"IsStartatboot\""));
        // new in 2.0
        assert!(!c.behavior.is_url_white_list && c.behavior.url_white_list.is_empty());
        assert!(out.contains(r#""IsURLWhiteList":false,"URLWhiteList":[]"#), "{out}");
    }

    #[test]
    fn theme_skin_defaults() {
        let c: Config = serde_json::from_str(r#"{"General":{"Theme":2}}"#).unwrap();
        assert_eq!((c.general.theme_skin.as_str(), c.general.dark_theme_skin.as_str()), ("", ""));
        let c: Config = serde_json::from_str(r#"{"General":{"ThemeSkin":"catppuccin","DarkThemeSkin":"github"}}"#).unwrap();
        assert_eq!((c.general.theme_skin.as_str(), c.general.dark_theme_skin.as_str()), ("catppuccin", "github"));
        let out = serde_json::to_string(&c).unwrap();
        assert!(out.contains(r#""ThemeSkin":"catppuccin","DarkThemeSkin":"github""#), "{out}");
    }

    /// #392: geometry is stored only when it changed, a minimized / tiny size is ignored, maximized is kept apart
    /// from the restored size, and nothing is restored with the switch off.
    #[test]
    fn window_geometry_round_trip() {
        let mut g = General::default();
        assert_eq!(g.window_to_restore(), None, "IsSaveWindowSize off");
        g.is_save_window_size = true;
        assert_eq!(g.window_to_restore(), Some((None, false)), "1.x default 815x585 is below the minimum");
        assert!(g.set_window(Some((1200.04, 800.0)), false));
        assert_eq!((g.window_width, g.window_height), (1200.0, 800.0));
        assert!(!g.set_window(Some((1200.0, 800.0)), false), "same geometry: no save");
        assert!(!g.set_window(Some((0.0, 0.0)), false), "minimized reports 0x0");
        assert!(g.set_window(None, true), "maximized keeps the restored size");
        assert_eq!(g.window_to_restore(), Some((Some((1200.0, 800.0)), true)));
        let text = serde_json::to_string(&Config { general: g.clone(), ..Default::default() }).unwrap();
        assert!(text.contains(r#""IsWindowMaximized":true"#), "{text}");
        let old: Config = serde_json::from_str(r#"{"General":{"IsSaveWindowSize":true,"WindowWidth":1000.0,"WindowHeight":700.0}}"#).unwrap();
        assert_eq!(old.general.window_to_restore(), Some((Some((1000.0, 700.0)), false)), "1.x config: not maximized");
    }

    #[test]
    fn backup_settings() {
        let c: Config = serde_json::from_str("{}").unwrap();
        assert_eq!((c.backup.is_enabled, c.backup.folder.as_str(), c.backup.days(), c.backup.keep()), (false, "", 1, 7));
        let c: Config = serde_json::from_str(r#"{"Backup":{"IsEnabled":true,"Folder":"D:\\Private","EveryDays":0,"KeepCount":0}}"#).unwrap();
        assert_eq!((c.backup.days(), c.backup.keep()), (1, 1));
        let big = Backup { every_days: 999, keep_count: 999, ..c.backup.clone() };
        assert_eq!((big.days(), big.keep()), (30, 99));
        let text = format!("{} {:?}", c.summary(), c.switch_diff(&Config::default()));
        assert!(text.contains("auto backup on (every 1 day(s), keep 1)") && text.contains("backup folder changed"), "{text}");
        assert!(!text.contains("Private"), "{text}");
    }

    #[test]
    fn an_older_copy_keeps_the_switches() {
        let mut now = Config::default();
        now.general.check_update_on_start = true;
        now.behavior.is_title_notice_shown = true;
        now.live.strip = !now.live.strip;
        let mut old = Config::default();
        old.general.theme = 1;
        old.keep_switches(&now);
        assert_eq!(old.general.theme, 1);
        old.general.theme = now.general.theme;
        assert_eq!(old, now);
        old.keep_switches(&Config::default());
        assert!(!old.general.check_update_on_start && old.behavior.is_title_notice_shown, "the user stays told");
    }

    #[test]
    fn window_title_settings() {
        let old: Config = serde_json::from_str(r#"{"Behavior":{"IsSleepWatch":true}}"#).unwrap();
        assert!(old.behavior.is_window_title_enabled && !old.behavior.records_titles(), "nothing is recorded before the notice");
        assert!(old.summary().contains("window titles on (notice pending) (0 apps excluded)"), "{}", old.summary());
        let mut new = old.clone();
        new.behavior.is_title_notice_shown = true;
        new.behavior.title_ignore_process_list = vec!["secretapp".into()];
        assert!(new.behavior.records_titles());
        let text = serde_json::to_string(&new).unwrap();
        assert!(text.contains(r#""IsWindowTitleEnabled":true,"TitleIgnoreProcessList":["secretapp"],"IsTitleNoticeShown":true"#), "{text}");
        assert_eq!(serde_json::from_str::<Config>(&text).unwrap(), new);
        assert!(new.summary().contains("window titles on (1 apps excluded)"), "{}", new.summary());
        assert_eq!(new.switch_diff(&old), ["apps without titles 0 -> 1 entries"]);
        new.behavior.is_window_title_enabled = false;
        assert!(!new.behavior.records_titles() && new.switch_diff(&old).contains(&"window titles on -> off".to_string()));
    }

    #[test]
    fn log_level_is_hidden_unless_set() {
        let mut c = Config::default();
        assert!(!serde_json::to_string(&c).unwrap().contains("LogLevel"));
        c.general.log_level = "debug".into();
        let text = serde_json::to_string(&c).unwrap();
        assert!(text.contains(r#""LogLevel":"debug""#));
        let back: Config = serde_json::from_str(&text).unwrap();
        assert_eq!(back.general.log_level, "debug");
    }

    /// Diff and summary carry switches and counts, never list contents.
    #[test]
    fn live_displays() {
        let c: Config = serde_json::from_str("{}").unwrap();
        assert_eq!(c.live, Live::default());
        assert!(serde_json::to_string(&c).unwrap().contains(r#""Live":{"Strip":false,"ScreenLine":false,"Panel":false,"Locked":false}"#));
        let old = Live { strip: true, locked: true, ..Live::default() };
        let patch: LivePatch = serde_json::from_str(r#"{"Panel":true}"#).unwrap();
        let new = old.patched(&patch);
        assert_eq!(new, Live { strip: true, screen_line: false, panel: true, locked: true });
        let new = Config { live: new, ..Config::default() };
        assert_eq!(serde_json::from_str::<Config>(&serde_json::to_string(&new).unwrap()).unwrap(), new);
        assert_eq!(new.switch_diff(&Config::default()), ["live strip off -> on", "desktop panel off -> on", "live locked off -> on"]);
        assert!(new.summary().contains("live strip on (second line app), desktop panel on, live locked on, autostart"), "{}", new.summary());
    }

    #[test]
    fn diff_and_summary_keep_lists_private() {
        let old = Config::default();
        let mut new = old.clone();
        new.general.is_web_enabled = true;
        new.behavior.ignore_process_list = vec!["secretgame".into()];
        new.behavior.ignore_url_list = vec!["private.example.com".into()];
        new.behavior.is_url_white_list = true;
        new.behavior.url_white_list = vec!["private.example.com".into(), "private.example.org".into()];
        new.links = vec![Link { name: "work".into(), process_list: vec!["code".into(), "term".into()] }];
        new.general.window_width = 1000.0;
        new.reminders = vec![Reminder { id: 1, target_id: 3, name: "SecretSite".into(), ..Default::default() }];
        let d = new.switch_diff(&old);
        assert_eq!(
            d,
            [
                "web stats off -> on",
                "url whitelist off -> on",
                "ignored apps 0 -> 1 entries",
                "ignored urls 0 -> 1 entries",
                "url whitelist entries 0 -> 2 entries",
                "links 0 (0 active) -> 1 (1 active)",
                "reminders 0 (0 on) -> 1 (1 on)"
            ]
        );
        let s = new.summary();
        assert!(s.contains("web stats on") && s.contains("ignored apps 1") && s.contains("links 1 (1 active)"), "{s}");
        assert!(s.contains("reminders 1 (1 on)") && s.contains("url whitelist on (2 entries)"), "{s}");
        let all = format!("{d:?} {s}");
        assert!(!all.contains("secretgame") && !all.contains("private.example") && !all.contains("work"), "{all}");
        assert!(!all.contains("SecretSite"), "{all}");
        assert!(old.switch_diff(&old).is_empty());
    }

    /// 2.0.1：摄像头在座检测。1.x / 2.0.0 的配置里没有这一节 → 全部默认（功能关闭）。
    #[test]
    fn presence_section_defaults_and_round_trip() {
        let c: Config = serde_json::from_str(r#"{"Behavior":{"IsSleepWatch":true}}"#).unwrap();
        assert!(!c.presence.is_enabled, "默认关闭：涉及摄像头，必须用户主动开");
        assert_eq!(c.presence.roi, Roi::default());
        assert_eq!(c.presence.absent_ratio(), 0.65);
        // 2.1：选哪台设备 / 强制哪种像素格式。默认不设 = 按序号取第一台、自动挑格式
        assert!(c.presence.device.is_empty() && c.presence.format.is_empty());
        assert_eq!(c.presence.max_w, 1280);
        let c2 = Config { presence: Presence { is_enabled: true, reference: 0.31, ..Default::default() }, ..Default::default() };
        let text = serde_json::to_string(&c2).unwrap();
        assert!(text.contains(r#""Presence":{"IsEnabled":true"#), "{text}");
        assert!(text.contains(r#""Reference":0.31"#));
        let back: Config = serde_json::from_str(&text).unwrap();
        assert_eq!(back.presence, c2.presence);
        assert_eq!(back, c2);
        // 只有灵敏度越界时夹一遍，区域畸形时退回默认
        assert_eq!(Presence { sensitivity: 3.0, ..Default::default() }.absent_ratio(), 0.95);
        assert_eq!(Roi::of(0.75, 0.75, 0.9, 0.9).clamped(), Roi::of(0.75, 0.75, 0.25, 0.25), "超出画面的部分被裁掉");
        assert_eq!(Roi::of(0.5, 0.5, 0.0, 0.2).clamped(), Roi::default(), "面积为 0 → 退回默认区域");
    }

    #[test]
    fn roi_rect_stays_inside_the_frame() {
        let r = Roi::of(0.25, 0.1, 0.5, 0.7);
        assert_eq!(r.rect(640, 480), (160, 48, 480, 384));
        // 越界 / 空区域都不会跑出画面
        let (x0, y0, x1, y1) = Roi::of(0.8, 0.8, 0.9, 0.9).rect(320, 240);
        assert!((0..=320).contains(&x0) && x1 > x0 && x1 <= 320, "{x0},{y0},{x1},{y1}");
        assert!((0..=240).contains(&y0) && y1 > y0 && y1 <= 240);
        assert_eq!(Roi::default().rect(1, 1), (0, 0, 1, 1));
    }

    /// #79: the away time is stored as `AwayMinutes`, clamped to 1–30 when read.
    #[test]
    fn away_minutes_round_trip_and_clamp() {
        let mut b = Behavior { away_minutes: 10, overlay_process_list: vec!["LosslessScaling".into()], ..Default::default() };
        let text = serde_json::to_string(&b).unwrap();
        assert!(text.contains(r#""AwayMinutes":10"#) && text.contains(r#""OverlayProcessList":["LosslessScaling"]"#), "{text}");
        assert_eq!(b.away_ms(), 600_000);
        b.away_minutes = 0;
        assert_eq!(b.away_ms(), 60_000);
        b.away_minutes = 999;
        assert_eq!(b.away_ms(), 30 * 60_000);
        let old = Config::default();
        let mut new = old.clone();
        new.behavior.away_minutes = 3;
        assert_eq!(new.switch_diff(&old), ["away after 5 -> 3 min"]);
        assert!(new.summary().contains("sleep watch on (3 min)"));
    }

    /// Round corners of the usual size unless the file says otherwise.
    #[test]
    fn corners() {
        let old: Config = serde_json::from_str(r#"{"General":{"UiZoom":110}}"#).unwrap();
        assert_eq!((old.general.corner_size, old.general.is_squircle), (8, false));
        assert!(old.summary().contains("corners 8, "), "{}", old.summary());
        let new: Config = serde_json::from_str(r#"{"General":{"UiZoom":110,"CornerSize":0,"IsSquircle":true}}"#).unwrap();
        assert_eq!(new.switch_diff(&old), ["squircle corners off -> on", "corners 8 -> 0"]);
        assert!(new.summary().contains("corners 0 (squircle), "), "{}", new.summary());
    }

    /// #115 #296 #294: stored under their own keys, the zoom is clamped, and the window minimum grows with the zoom but
    /// not past the screen.
    #[test]
    fn zoom_font_and_update_check() {
        let old = Config::default();
        assert_eq!((old.general.zoom_percent(), old.general.min_window_size(None)), (100, MIN_WINDOW_SIZE));
        let mut new = old.clone();
        new.general.ui_zoom = 125;
        new.general.font_family = "My Font".into();
        new.general.check_update_on_start = true;
        let text = serde_json::to_string(&new).unwrap();
        assert!(text.contains(r#""UiZoom":125,"FontFamily":"My Font","CheckUpdateOnStart":true"#), "{text}");
        assert_eq!(serde_json::from_str::<Config>(&text).unwrap(), new);
        assert_eq!(new.switch_diff(&old), ["update check at startup off -> on", "zoom 100% -> 125%", "font default -> custom"]);
        assert!(new.summary().contains("zoom 125%, font custom, corners 8, update check on"), "{}", new.summary());
        let mut g = new.general;
        assert_eq!(g.min_window_size(Some((1920.0, 1032.0))), (1075.0, 700.0));
        assert_eq!(g.min_window_size(Some((1280.0, 672.0))), (1075.0, 672.0), "1080p at 150 %");
        g.ui_zoom = 0;
        assert_eq!(g.zoom_percent(), 100);
        g.ui_zoom = 400;
        assert_eq!(g.zoom_percent(), 125);
        g.font_family = SYSTEM_FONT.into();
        assert_eq!(g.font_kind(), "system");
    }

    /// Whoever used Tai before it had languages keeps Chinese; a new install and a chosen "follow Windows" do not.
    #[test]
    fn language_of_old_and_new_files() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("AppConfig.json");
        let language = |text: &str| {
            std::fs::write(&p, text).unwrap();
            Config::load(&p).unwrap().general.language
        };
        assert_eq!(language(r#"{"General":{"Theme":1}}"#), "zh-CN");
        assert_eq!(language("\u{feff}{}"), "zh-CN");
        assert_eq!(language(r#"{"General":{"Language":""}}"#), "");
        assert_eq!(language(r#"{"General":{"Language":"en"}}"#), "en");
        assert_eq!(language("{bad"), "");
        std::fs::remove_file(&p).unwrap();
        assert_eq!(Config::load(&p).unwrap().general.language, "");
        assert_eq!(Config::load(&p).unwrap().general.language, "", "the new file has the key");

        let old = Config::default();
        let mut new = old.clone();
        new.general.language = "en".into();
        assert_eq!(new.switch_diff(&old), ["language default -> en"]);
        assert!(new.summary().contains("language en, zoom"), "{}", new.summary());
        new.general.language = "my words".into();
        assert!(new.summary().contains("language unknown, zoom"), "{}", new.summary());
    }

    /// #416: reminders are stored PascalCase like the rest; missing fields get defaults, odd limits are clamped.
    #[test]
    fn reminders_round_trip() {
        let r = Reminder { id: 1700000000000, kind: ReminderKind::SiteCategory, target_id: 4, name: "视频".into(), minutes: 45, enabled: false };
        let c = Config { reminders: vec![r], ..Default::default() };
        let text = serde_json::to_string(&c).unwrap();
        let want = r#""Reminders":[{"Id":1700000000000,"Kind":"siteCategory","TargetId":4,"Name":"视频","Minutes":45,"Enabled":false}]"#;
        assert!(text.contains(want), "{text}");
        assert_eq!(serde_json::from_str::<Config>(&text).unwrap(), c);
        let part: Config = serde_json::from_str(r#"{"Reminders":[{"Id":1,"TargetId":2,"Minutes":0}]}"#).unwrap();
        let p = &part.reminders[0];
        assert!(p.enabled && p.kind == ReminderKind::App);
        assert_eq!(p.limit_minutes(), 1);
        assert_eq!(Reminder { minutes: 99_999, ..Default::default() }.limit_minutes(), 1440);
    }

    #[test]
    fn missing_fields_use_defaults_and_corrupt_file_recovers() {
        let c: Config = serde_json::from_str(r#"{"General":{"Theme":1}}"#).unwrap();
        assert!(c.reminders.is_empty(), "a 1.x config (no key) has no reminders");
        assert!(c.behavior.is_sleep_watch);
        assert_eq!(c.behavior.away_ms(), 5 * 60 * 1000, "a 1.x config (no key) keeps the 5 min away rule");
        assert!(c.behavior.overlay_process_list.is_empty());
        assert!(c.general.hide_ignored_in_stats, "a 1.x config (no key) hides ignored apps from statistics");
        assert!(c.general.show_tray_icon, "a 1.x config (no key) keeps the tray icon");
        assert!(!c.general.check_update_on_start, "a 1.x config (no key) never asks GitHub by itself");
        assert_eq!((c.general.ui_zoom, c.general.font_family.as_str()), (100, ""));
        assert!(serde_json::to_string(&c).unwrap().contains(r#""ShowTrayIcon":true"#));
        assert_eq!(c.general.theme_color, "#2b20d9");

        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("AppConfig.json");
        std::fs::write(&p, "{not json").unwrap();
        let c = Config::load(&p).unwrap();
        assert_eq!(c, Config::default());
        assert!(p.with_extension("json.bad").exists());

        // saved as GBK by an old editor: backed up as well, the bytes unchanged
        let gbk = b"{\"Behavior\":{\"IgnoreProcessList\":[\"\xce\xa2\xd0\xc5\"]}}";
        std::fs::write(&p, gbk).unwrap();
        assert_eq!(Config::load(&p).unwrap(), Config::default());
        assert_eq!(std::fs::read(p.with_extension("json.bad")).unwrap(), gbk);
        // no backup possible: an error, and the file is not replaced
        std::fs::remove_file(p.with_extension("json.bad")).unwrap();
        std::fs::create_dir(p.with_extension("json.bad")).unwrap();
        std::fs::write(&p, gbk).unwrap();
        assert!(Config::load(&p).is_err());
        assert_eq!(std::fs::read(&p).unwrap(), gbk);
    }

    /// 2.0.2 的提醒配置：默认值、归一化、勿扰时段解析、JSON 往返。
    /// 2.6 改名：老配置里的 `Reminders` 对象（健康提醒）要自动搬到 `Health`，
    /// 否则主仓库的 `Reminders`（数组）会让整份文件解析失败，用户等于丢光设置。
    #[test]
    fn old_reminders_section_moves_to_health() {
        let old = r#"{"Reminders":{"IsEnabled":true,"Style":{"Form":"mask"}},"Behavior":{"IsSleepWatch":true}}"#;
        let c = Config::parse(old.as_bytes()).expect("旧配置必须能读");
        assert!(c.health.is_enabled && c.health.style.form == "mask", "{:?}", c.health);
        assert!(c.reminders.is_empty(), "使用时长提醒没有这条记录");
        // 新形状（数组）不受影响；两节都在时以 `Health` 为准
        let mix = r#"{"Reminders":[{"Id":7,"Minutes":30}],"Health":{"IsEnabled":false}}"#;
        let m = Config::parse(mix.as_bytes()).expect("数组形状照旧");
        assert_eq!(m.reminders.len(), 1);
        assert!(!m.health.is_enabled);
    }

    #[test]
    fn health_defaults_styles_and_dnd() {
        let r = Health::default();
        assert!(r.is_enabled);
        assert_eq!(r.rules.enabled(), 4, "久坐 / 打字 / 同一应用 / 回来播报默认开");
        assert_eq!(r.rules.sedentary.cooldown_secs(), 45 * 60);
        assert_eq!(r.rules.typing.gap_secs(), 60);
        // 全局默认样式：右下角横幅，10 秒自动收起，不抢焦点
        assert_eq!((r.style.form.as_str(), r.style.anchor.as_str()), ("banner", "bottom-right"));
        assert!(!r.style.hard, "遮罩硬模式必须用户主动打开");
        // 认不出的值退回默认，别把弹层画到屏幕外
        let bad = Style { form: "wat".into(), anchor: "moon".into(), sound: "loud".into(), opacity: 9.0, seconds: -5, hard: true, ..Style::default() };
        let n = bad.normalized();
        assert_eq!((n.form.as_str(), n.anchor.as_str(), n.sound.as_str()), ("banner", "bottom-right", "chime"));
        assert_eq!((n.opacity, n.seconds), (1.0, 0));
        assert!(!n.hard, "非遮罩形式不开硬模式");
        // 规则自带样式优先，没带就用全局
        let one = Health {
            rules: Rules {
                eyes: Rule { is_enabled: true, minutes: 20, style: Some(Style { anchor: "top".into(), ..Style::default() }), ..Rule::default() },
                ..Rules::default()
            },
            ..Health::default()
        };
        assert_eq!(one.style_for("eyes").anchor, "top");
        assert_eq!(one.style_for("water").anchor, "bottom-right");
        assert_eq!(one.rules.enabled(), 5);
        // 勿扰时段：正常区间与跨零点
        let q = Health {
            quiet: Quiet { dnd: vec!["23:00-07:00".into(), "12:30-13:00".into()], ..Quiet::default() },
            ..Health::default()
        };
        assert!(q.in_dnd(23 * 60 + 10) && q.in_dnd(6 * 60) && !q.in_dnd(12 * 60));
        assert!(q.in_dnd(12 * 60 + 45) && !q.in_dnd(13 * 60));
        assert!(!q.in_dnd(-1) && !q.in_dnd(24 * 60), "越界时间不算勿扰");
        let junk = Health { quiet: Quiet { dnd: vec!["bad".into(), "25:00-26:00".into()], ..Quiet::default() }, ..Health::default() };
        assert!(!junk.in_dnd(600), "写错的时段直接忽略");
        // JSON 往返 + 旧配置没有这一节时补默认
        let c = Config { health: Health { is_enabled: false, ..Health::default() }, ..Config::default() };
        let text = serde_json::to_string(&c).unwrap();
        assert!(text.contains(r#""Health":{"IsEnabled":false,"Style":{"Form":"banner""#), "{text}");
        let back: Config = serde_json::from_str(&text).unwrap();
        assert_eq!(back.health, c.health);
        let old: Config = serde_json::from_str(r#"{"General":{"Version":"1.5.9"}}"#).unwrap();
        assert!(old.health.is_enabled && old.health.rules.sedentary.is_enabled);
        // 诊断里只说开关与条数，不列出文案和路径
        let sum = Config { health: one, ..Config::default() }.summary();
        assert!(sum.contains("health on (5 rules on)"), "{sum}");
        // 闹钟节：默认开但没有条目，样式两套分开
        let d = Config::default();
        assert!(d.alarm.is_enabled && d.alarm.items.is_empty() && !d.alarm.active());
        assert_eq!(d.alarm.style.form, "card");
        assert_eq!(d.alarm.card.seconds, 0, "倒计时卡片不该自己跑掉");
        assert!(d.alarm.card.anchor == "bottom-right" && d.alarm.style.anchor == "center");
        let with = Config {
            alarm: Alarm {
                items: vec![crate::alarms::Item { name: "交表".into(), cron: "0 15 * * *".into(), ahead: 30, action: "manual".into(), is_enabled: true }],
                ..Alarm::default()
            },
            ..Config::default()
        };
        assert!(with.alarm.active());
        let back: Config = serde_json::from_str(&serde_json::to_string(&with).unwrap()).unwrap();
        assert_eq!(back.alarm, with.alarm);
        let d2 = Config::default();
        let diff = with.switch_diff(&d2);
        assert!(diff.iter().any(|l| l.contains("alarms 0 -> 1 entries")), "{diff:?}");
    }

}
