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
    pub is_save_window_size: bool,
    pub window_width: f64,
    pub window_height: f64,
    /// The main window was maximized when last closed / quit (with `IsSaveWindowSize`); restored on start (#392).
    /// `WindowWidth` / `WindowHeight` keep the size it returns to. New in the Rust version; 1.x ignores the key.
    pub is_window_maximized: bool,
    /// 0 overview, 1 chart, 2 detail, 3 category.
    pub start_page: i32,
    pub is_startup_show_main_window: bool,
    /// Option index: shows `value + 1` items.
    pub index_page_frequent_use_num: i32,
    /// Option index: shows `value + 1` items.
    pub index_page_more_num: i32,
    pub is_web_enabled: bool,
    /// Leave apps on the ignore list out of statistics (overview totals, rankings, charts, category totals).
    /// New in the Rust version; 1.x ignores the unknown key.
    pub hide_ignored_in_stats: bool,
    /// Log level (`debug` / `info` / `warn`; empty = default Info). Hidden: no UI, written only when set; the
    /// `TAI_LOG` environment variable wins over it. New in the Rust version; 1.x ignores the unknown key.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub log_level: String,
}

/// Smallest window size restored on start (the window's own minimum, `tauri.conf.json` minWidth / minHeight).
pub const MIN_WINDOW_SIZE: (f64, f64) = (860.0, 560.0);

impl General {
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
            is_save_window_size: false,
            window_width: 815.0,
            window_height: 585.0,
            is_window_maximized: false,
            start_page: 0,
            is_startup_show_main_window: true,
            index_page_frequent_use_num: 2,
            index_page_more_num: 11,
            is_web_enabled: false,
            hide_ignored_in_stats: true,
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
}

impl Default for Behavior {
    fn default() -> Self {
        Self {
            is_sleep_watch: true,
            ignore_process_list: vec![],
            ignore_url_list: vec![],
            is_white_list: false,
            process_white_list: vec![],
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
    /// 第几个摄像头（0 = 系统默认）。
    pub device_index: i32,
    /// 键鼠空闲多久后开始查摄像头（秒）。
    pub idle_secs: u32,
    /// 持续空闲时每隔多久再查一帧（秒）。
    pub recheck_secs: u32,
    /// 连续几帧判无人才算离座（防误判）。
    pub confirm: u32,
    /// 没有新请求后摄像头保持打开的秒数（避免每 20 秒重开一次，也保证指示灯不久留）。
    pub keep_secs: u32,
    /// 标定区域。
    pub roi: Roi,
    /// 标定时记下的"人在场"占比（0 = 未标定，用内置默认值）。
    pub reference: f64,
    /// 灵敏度：占比低于 `参考值 × Sensitivity` 判无人（越大越容易判离座，0.05..0.95；默认 0.65）。
    pub sensitivity: f64,
}

impl Default for Presence {
    fn default() -> Self {
        Self {
            is_enabled: false,
            device_index: 0,
            idle_secs: 60,
            recheck_secs: 20,
            confirm: 2,
            keep_secs: 45,
            roi: Roi::default(),
            reference: 0.0,
            sensitivity: 0.65,
        }
    }
}

impl Presence {
    /// 夹过的灵敏度系数。
    pub fn absent_ratio(&self) -> f64 {
        self.sensitivity.clamp(0.05, 0.95)
    }
}

impl Default for Link {
    fn default() -> Self {
        Self { name: "新的关联".into(), process_list: vec![] }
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
}

impl Config {
    /// Load the config; a missing file gives defaults, a corrupt file is backed up and replaced.
    pub fn load(path: &Path) -> Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let text = text.trim_start_matches('\u{feff}');
                match serde_json::from_str::<Config>(text) {
                    Ok(c) => Ok(c),
                    Err(e) => {
                        log::error!("config parse failed ({e}); backing up and using defaults");
                        let _ = std::fs::copy(path, backup_path(path));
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
        let (g, b) = (&self.general, &self.behavior);
        let on = |v: bool| if v { "on" } else { "off" };
        format!(
            "web stats {}, sleep watch {}, whitelist {} ({} entries), ignored apps {}, ignored urls {}, hide ignored in stats {}, links {} ({} active), autostart {}, log level {}, presence watch {}",
            on(g.is_web_enabled),
            on(b.is_sleep_watch),
            on(b.is_white_list),
            b.process_white_list.len(),
            b.ignore_process_list.len(),
            b.ignore_url_list.len(),
            on(g.hide_ignored_in_stats),
            self.links.len(),
            self.links.iter().filter(|l| l.process_list.len() >= 2).count(),
            on(g.is_startatboot),
            if g.log_level.is_empty() { "default" } else { g.log_level.as_str() },
            on(self.presence.is_enabled),
        )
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
        flag("hide ignored in stats", og.hide_ignored_in_stats, ng.hide_ignored_in_stats);
        flag("show window at startup", og.is_startup_show_main_window, ng.is_startup_show_main_window);
        flag("save window size", og.is_save_window_size, ng.is_save_window_size);
        flag("presence watch", old.presence.is_enabled, self.presence.is_enabled);
        let mut list = |name: &str, a: &[String], b: &[String]| {
            if a != b {
                out.push(format!("{name} {} -> {} entries", a.len(), b.len()));
            }
        };
        list("ignored apps", &ob.ignore_process_list, &nb.ignore_process_list);
        list("ignored urls", &ob.ignore_url_list, &nb.ignore_url_list);
        list("whitelist entries", &ob.process_white_list, &nb.process_white_list);
        if old.links != self.links {
            let active = |c: &Config| c.links.iter().filter(|l| l.process_list.len() >= 2).count();
            out.push(format!("links {} ({} active) -> {} ({} active)", old.links.len(), active(old), self.links.len(), active(self)));
        }
        if og.log_level != ng.log_level {
            out.push(format!("log level '{}' -> '{}'", og.log_level, ng.log_level));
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
    fn diff_and_summary_keep_lists_private() {
        let old = Config::default();
        let mut new = old.clone();
        new.general.is_web_enabled = true;
        new.behavior.ignore_process_list = vec!["secretgame".into()];
        new.behavior.ignore_url_list = vec!["private.example.com".into()];
        new.links = vec![Link { name: "work".into(), process_list: vec!["code".into(), "term".into()] }];
        new.general.window_width = 1000.0;
        let d = new.switch_diff(&old);
        assert_eq!(
            d,
            ["web stats off -> on", "ignored apps 0 -> 1 entries", "ignored urls 0 -> 1 entries", "links 0 (0 active) -> 1 (1 active)"]
        );
        let s = new.summary();
        assert!(s.contains("web stats on") && s.contains("ignored apps 1") && s.contains("links 1 (1 active)"), "{s}");
        let all = format!("{d:?} {s}");
        assert!(!all.contains("secretgame") && !all.contains("private.example") && !all.contains("work"), "{all}");
        assert!(old.switch_diff(&old).is_empty());
    }

    /// 2.0.1：摄像头在座检测。1.x / 2.0.0 的配置里没有这一节 → 全部默认（功能关闭）。
    #[test]
    fn presence_section_defaults_and_round_trip() {
        let c: Config = serde_json::from_str(r#"{"Behavior":{"IsSleepWatch":true}}"#).unwrap();
        assert!(!c.presence.is_enabled, "默认关闭：涉及摄像头，必须用户主动开");
        assert_eq!(c.presence.roi, Roi::default());
        assert_eq!(c.presence.absent_ratio(), 0.65);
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

    #[test]
    fn missing_fields_use_defaults_and_corrupt_file_recovers() {
        let c: Config = serde_json::from_str(r#"{"General":{"Theme":1}}"#).unwrap();
        assert!(c.behavior.is_sleep_watch);
        assert!(c.general.hide_ignored_in_stats, "a 1.x config (no key) hides ignored apps from statistics");
        assert_eq!(c.general.theme_color, "#2b20d9");

        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("AppConfig.json");
        std::fs::write(&p, "{not json").unwrap();
        let c = Config::load(&p).unwrap();
        assert_eq!(c, Config::default());
        assert!(p.with_extension("json.bad").exists());
    }
}
