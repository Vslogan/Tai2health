//! 健康提醒（2.0.2 新增）：纯状态机，只读跟踪结果，不写数据库。
//!
//! 模块名 2.6 起叫 `health`：主仓库的 `reminders` 是「使用时长提醒」（按应用 / 网站当天时长弹通知），
//! 与本文件的健康提醒不是一件事，同名让给它，配置节也跟着叫 `Health`。
//!
//! 设计文档见 `docs/health-plan.md`。要点：
//!
//! * **软提醒**：这里只决定"该说什么、什么时候能说"；怎么显示（横幅 / 卡片 / 遮罩 / 系统通知）、显示在哪儿
//!   完全由 [`crate::config::Style`] 决定，外壳照着开窗口。
//! * **不打扰不在的人**：离座、锁屏、暂停记录、勿扰时段一律闭嘴，并把"连续使用"的计时清零。
//! * **不重复轰炸**：每条规则有自己的冷却时间（默认等于它自己的阈值），并且任意两条提醒之间至少隔
//!   [`GAP_SECS`] 秒，不会同一秒弹出三条。
//! * 判定只用时间差与整数秒，单测不需要真实键盘钩子或摄像头。
//!
//! 键盘钩子只提供"最近一次按键的时刻"，本模块从不接触键名。

use std::collections::{HashMap, VecDeque};

use chrono::{NaiveDate, NaiveDateTime, Timelike};
use serde::Serialize;

use crate::config::{Health, Rule, Style};

/// 两次提醒之间的最小间隔（秒）。
pub const GAP_SECS: i64 = 20;
/// "频繁切换"的统计窗口（秒）。
pub const FLURRY_WINDOW_SECS: i64 = 15 * 60;
/// 窗口内切换多少次算涣散。
pub const FLURRY_SWITCHES: usize = 20;
/// 离开至少多久才值得播报"你刚才不在"。
pub const BACK_MIN_SECS: i64 = 60;
/// 空闲超过这么久就算人不在（与 `session::AWAY_AFTER_MS` 同一口径，兜住没开离座检测的情况）。
pub const IDLE_RESTING_MS: u64 = 5 * 60 * 1000;
/// 提醒日志最多留几条（设置页显示用，不入库）。
pub const LOG_KEEP: usize = 20;
/// 全部规则 id（顺序 = 设置页顺序，与 `Rules` 的字段一一对应）。
pub const RULE_IDS: &[&str] = &["sedentary", "stand", "eyes", "typing", "appdrift", "back", "water", "late"];

/// 一次 tick 能看到的全部事实（由 tracker 组装；测试里直接构造）。
#[derive(Debug, Clone, Default)]
pub struct Signals {
    /// 当前可统计的前台应用（`None` = 桌面 / 被忽略的程序）。
    pub app: Option<String>,
    /// 键鼠已空闲毫秒。
    pub idle_ms: u64,
    /// 统计引擎已判离座。
    pub away: bool,
    pub locked: bool,
    pub paused: bool,
    /// 摄像头在座检测的结论：`Some(false)` = 标定区域里没人；`None` = 没开或判不出来。
    pub present: Option<bool>,
    /// 最近一次按键的 `GetTickCount64` 毫秒（0 = 钩子刚挂上或从没按过）。
    pub last_key_ms: u64,
    /// 本次 tick 的 `GetTickCount64` 毫秒。
    pub tick_ms: u64,
    /// 键盘钩子是否在跑（没跑就不能判断打字，宁可不提醒）。
    pub hook_on: bool,
}

impl Signals {
    /// 最后一次真正操作的时刻（用 idle 倒推，与 `session.rs` 的口径一致）。
    fn last_input(&self, now: NaiveDateTime) -> NaiveDateTime {
        now - chrono::Duration::milliseconds(self.idle_ms as i64)
    }
}

/// 一条要显示的提醒。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fired {
    /// 规则 id（`sedentary` / `typing` / …），「稍后再说」和单独样式都靠它。
    pub id: String,
    pub title: String,
    pub body: String,
    /// `info` = 普通，`warn` = 值得立刻停下来（久坐太久、夜深了）。
    pub level: &'static str,
    pub at: NaiveDateTime,
    /// 合成好的最终样式（规则覆盖或全局默认）。
    pub style: Style,
}

/// 提醒状态机。放在 `Shared::health` 里：跟踪线程每秒 tick，外壳命令读日志、写「稍后再说」。
#[derive(Debug, Default)]
pub struct Engine {
    /// 连续使用起点（离开 / 锁屏 / 暂停后清零重算）。
    active_since: Option<NaiveDateTime>,
    last_app: Option<String>,
    app_since: Option<NaiveDateTime>,
    /// 最近的应用切换时刻（滑动窗口，用来算"频繁切换"）。
    switches: VecDeque<NaiveDateTime>,
    typing_since: Option<NaiveDateTime>,
    /// 上次看到的按键时刻（tick 毫秒），用来区分"真又按了键"和"一直停在那"。
    typing_last_key: u64,
    asleep_since: Option<NaiveDateTime>,
    last_fired: HashMap<String, NaiveDateTime>,
    snooze: HashMap<String, NaiveDateTime>,
    last_any: Option<NaiveDateTime>,
    late_day: Option<NaiveDate>,
    /// 已经提醒过什么（设置页显示，重启即清）。
    log: Vec<Fired>,
    day: Option<NaiveDate>,
}

/// 时长怎么说人话（45 分钟以内说分钟，更久说"1 小时 30 分"）。
pub fn span_cn(secs: i64) -> String {
    let m = (secs / 60).max(0);
    if m < 60 {
        format!("{m} 分钟")
    } else {
        let (h, r) = (m / 60, m % 60);
        if r == 0 {
            format!("{h} 小时")
        } else {
            format!("{h} 小时 {r} 分")
        }
    }
}

fn ready(map: &HashMap<String, NaiveDateTime>, id: &str, now: NaiveDateTime, secs: i64) -> bool {
    match map.get(id) {
        Some(at) => (now - *at).num_seconds() >= secs,
        None => true,
    }
}

impl Engine {
    /// 「稍后再说」：这条规则在 `mins` 分钟内不再开口。
    pub fn snooze(&mut self, id: &str, now: NaiveDateTime, mins: i64) {
        self.snooze.insert(id.into(), now + chrono::Duration::minutes(mins.max(1)));
    }

    /// 用户点了「知道了」：记下时刻，按规则自己的冷却时间重来。
    pub fn ack(&mut self, id: &str, now: NaiveDateTime) {
        self.last_fired.insert(id.into(), now);
        self.snooze.remove(id);
    }

    /// 全部规则一起静音 `mins` 分钟（托盘「安静一会儿」）。正在屏幕上的那条由外壳负责关掉。
    pub fn hush_all(&mut self, now: NaiveDateTime, mins: i64) {
        let until = now + chrono::Duration::minutes(mins.max(1));
        for id in RULE_IDS {
            self.snooze.insert((*id).to_string(), until);
        }
    }

    /// 推进一次，返回这一刻该显示的提醒。
    pub fn tick(&mut self, cfg: &Health, now: NaiveDateTime, sig: &Signals) -> Vec<Fired> {
        let mut out = Vec::new();
        if !cfg.is_enabled {
            self.reset(now.date());
            return out;
        }
        if self.day != Some(now.date()) {
            self.reset(now.date());
        }

        // 锁屏 / 暂停 / 人不在：期间一律安静（弹了也没人看），区别只在于连续计时要不要清零重算，
        // 那由 `Quiet` 的三个开关决定（见 config.rs）。
        let away_like = sig.away || sig.present == Some(false) || sig.idle_ms >= IDLE_RESTING_MS;
        if sig.paused || sig.locked || away_like {
            let restart = (away_like && cfg.quiet.when_away)
                || (sig.locked && cfg.quiet.when_locked)
                || (sig.paused && cfg.quiet.when_paused);
            if restart {
                self.active_since = None;
                self.typing_since = None;
                self.app_since = None;
                self.last_app = None;
                self.switches.clear();
                // 离开的起点取「最后一次操作」，多段连续离开也只记最早的那个。
                let since = sig.last_input(now);
                self.asleep_since = Some(match self.asleep_since {
                    Some(prev) if prev < since => prev,
                    _ => since,
                });
            }
            return out;
        }

        // 回来了：先播报离开多久，其它规则从零再计。
        if let Some(since) = self.asleep_since.take() {
            let gone = (now - since).num_seconds();
            let r = &cfg.rules.back;
            if r.is_enabled && gone >= BACK_MIN_SECS.max(r.minutes.max(1) as i64 * 60) {
                if let Some(f) = self.fire(
                    cfg,
                    "back",
                    r,
                    now,
                    "回来了",
                    &format!("你离开了 {}。先喝口水、转转肩膀再开始。", span_cn(gone)),
                    "info",
                ) {
                    out.push(f);
                }
            }
        }

        let since = *self.active_since.get_or_insert(now);
        let active = (now - since).num_seconds().max(0);

        for (id, r) in [
            ("sedentary", &cfg.rules.sedentary),
            ("stand", &cfg.rules.stand),
            ("eyes", &cfg.rules.eyes),
            ("water", &cfg.rules.water),
        ] {
            if !r.is_enabled || active < r.minutes.max(1) as i64 * 60 {
                continue;
            }
            let (title, body, level) = match id {
                "sedentary" => (
                    "该起身了",
                    format!("已经连续坐了 {}，站起来走两步、转转脖子。", span_cn(active)),
                    if active >= 2 * r.minutes.max(1) as i64 * 60 { "warn" } else { "info" },
                ),
                "stand" => ("走动一下", format!("坐了 {} 了，去倒杯水或望望窗外。", span_cn(active)), "info"),
                "eyes" => ("让眼睛歇歇", format!("盯屏幕 {} 了：看 6 米外的地方 20 秒，再眨眨眼。", span_cn(active)), "info"),
                _ => ("喝口水", "到点补点水，顺便把手从键盘上拿开一会儿。".to_string(), "info"),
            };
            if let Some(f) = self.fire(cfg, id, r, now, title, &body, level) {
                out.push(f);
            }
        }

        // 连续打字：只在钩子真的在跑时判断。
        let typing = &cfg.rules.typing;
        if typing.is_enabled && sig.hook_on && sig.last_key_ms > 0 {
            let quiet = sig.tick_ms.saturating_sub(sig.last_key_ms) / 1000;
            if quiet <= typing.gap_secs().max(0) as u64 {
                if sig.last_key_ms != self.typing_last_key {
                    self.typing_last_key = sig.last_key_ms;
                    let since = *self.typing_since.get_or_insert(sig.last_input(now));
                    let typed = (now - since).num_seconds().max(0);
                    if typed >= typing.minutes.max(1) as i64 * 60 {
                        if let Some(f) = self.fire(
                            cfg,
                            "typing",
                            typing,
                            now,
                            "手该歇歇了",
                            &format!("连续敲了 {} 键盘：甩甩手、拉伸一下手腕，别硬撑。", span_cn(typed)),
                            "info",
                        ) {
                            out.push(f);
                        }
                    }
                }
            } else {
                self.typing_since = None;
            }
        }

        // 同一应用待太久 / 来回乱切。
        let drift = &cfg.rules.appdrift;
        if drift.is_enabled {
            if let Some(app) = sig.app.as_deref() {
                if self.last_app.as_deref() != Some(app) {
                    if self.app_since.is_some() {
                        self.switches.push_back(now);
                    }
                    self.last_app = Some(app.to_string());
                    self.app_since = Some(now);
                }
                while self.switches.front().is_some_and(|at| (now - *at).num_seconds() > FLURRY_WINDOW_SECS) {
                    self.switches.pop_front();
                }
                let on_app = (now - self.app_since.unwrap_or(now)).num_seconds().max(0);
                if on_app >= drift.minutes.max(1) as i64 * 60 {
                    if let Some(f) = self.fire(
                        cfg,
                        "appdrift",
                        drift,
                        now,
                        "还停在同一个应用",
                        &format!("{app} 已经连续开了 {}，看看是不是该换个环节了。", span_cn(on_app)),
                        "info",
                    ) {
                        out.push(f);
                    }
                } else if self.switches.len() >= FLURRY_SWITCHES {
                    let n = self.switches.len();
                    if let Some(f) = self.fire(
                        cfg,
                        "appdrift",
                        drift,
                        now,
                        "有点静不下来",
                        &format!("15 分钟里来回切了 {n} 次应用，要不要收掉无关窗口，只做一件事？"),
                        "info",
                    ) {
                        out.push(f);
                    }
                }
            }
        }

        // 夜深了（一天最多一次）。
        let late = &cfg.rules.late;
        let mins = now.hour() as i64 * 60 + now.minute() as i64;
        if late.is_enabled && self.late_day != Some(now.date()) && mins >= late.minutes.max(0) as i64 {
            if let Some(f) = self.fire(
                cfg,
                "late",
                late,
                now,
                "不早了",
                &format!("已经 {:02}:{:02}，还在用电脑。该给明天留点睡眠了。", now.hour(), now.minute()),
                "warn",
            ) {
                self.late_day = Some(now.date());
                out.push(f);
            }
        }

        out
    }

    /// 统一处理勿扰、延后、冷却与间隔；不该说话时返回 `None`。
    fn fire(&mut self, cfg: &Health, id: &str, r: &Rule, now: NaiveDateTime, title: &str, body: &str, level: &'static str) -> Option<Fired> {
        if !r.is_enabled {
            return None;
        }
        if let Some(until) = self.snooze.get(id).copied() {
            if until > now {
                return None;
            }
            self.snooze.remove(id);
        }
        if cfg.in_dnd(now.hour() as i32 * 60 + now.minute() as i32) {
            return None;
        }
        if !ready(&self.last_fired, id, now, r.cooldown_secs()) {
            return None;
        }
        if self.last_any.is_some_and(|at| (now - at).num_seconds() < GAP_SECS) {
            return None;
        }
        let f = Fired { id: id.to_string(), title: title.to_string(), body: body.to_string(), level, at: now, style: cfg.style_for(id) };
        // 当场记账：否则同一个 tick 里后面的规则也能挤进来，两条提醒会共用一秒。
        self.last_any = Some(now);
        self.last_fired.insert(id.into(), now);
        self.log.push(f.clone());
        if self.log.len() > LOG_KEEP {
            self.log.remove(0);
        }
        Some(f)
    }

    /// 已经提醒过的（设置页倒序显示）。
    pub fn today(&self) -> Vec<Fired> {
        self.log.iter().rev().cloned().collect()
    }

    /// 当前连续使用秒数（设置页"你已经坐了多久"）。
    pub fn active_secs(&self, now: NaiveDateTime) -> i64 {
        self.active_since.map(|s| (now - s).num_seconds().max(0)).unwrap_or(0)
    }

    fn reset(&mut self, day: NaiveDate) {
        self.day = Some(day);
        self.active_since = None;
        self.typing_since = None;
        self.typing_last_key = 0;
        self.app_since = None;
        self.last_app = None;
        self.switches.clear();
        self.asleep_since = None;
        self.last_fired.clear();
        self.snooze.clear();
        self.last_any = None;
        self.late_day = None;
        self.log.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Quiet, Rules};
    use chrono::NaiveDate;

    fn at(h: u32, m: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 1, 5).unwrap().and_hms_opt(h, m, 0).unwrap()
    }

    /// 只有 `on` 列出的规则开着（阈值统一 5 分钟、冷却 1 分钟），其余全关。
    fn cfg_with(on: &[&str]) -> Health {
        let mut rules = Rules::default();
        for id in Rules::IDS {
            if let Some(r) = rules.get_mut(id) {
                *r = Rule { is_enabled: false, minutes: 5, gap_minutes: 2, every_minutes: 1, style: None };
            }
        }
        for id in on {
            if let Some(r) = rules.get_mut(id) {
                r.is_enabled = true;
                r.minutes = 5;
                r.gap_minutes = 2;
                r.every_minutes = 1;
            }
        }
        Health { rules, ..Health::default() }
    }

    /// 从 `from` 起每秒 tick 一次，返回触发顺序。
    fn run(e: &mut Engine, cfg: &Health, from: NaiveDateTime, secs: i64, mut sig: Signals) -> Vec<String> {
        let mut ids = Vec::new();
        // 调用方 last_key_ms != 0 表示「手一直在敲」：每 tick 都刷新成当前时刻。
        let typing_live = sig.last_key_ms != 0;
        for i in 0..secs {
            // 从 1 起：0 在 Signals 里的意思是「没有按键」。
            sig.tick_ms = (i as u64) * 1000 + 1;
            if typing_live {
                sig.last_key_ms = sig.tick_ms;
            }
            ids.extend(e.tick(cfg, from + chrono::Duration::seconds(i), &sig).into_iter().map(|f| f.id));
        }
        ids
    }

    fn active() -> Signals {
        Signals { app: Some("Code".into()), idle_ms: 0, hook_on: false, ..Signals::default() }
    }

    #[test]
    fn disabled_master_switch_says_nothing() {
        let mut e = Engine::default();
        let off = Health { is_enabled: false, ..cfg_with(&["sedentary"]) };
        assert!(run(&mut e, &off, at(9, 0), 900, active()).is_empty());
        assert_eq!(e.active_secs(at(9, 15)), 0);
    }

    #[test]
    fn sedentary_waits_for_the_threshold_then_paces_itself() {
        let mut e = Engine::default();
        let c = cfg_with(&["sedentary"]);
        assert!(run(&mut e, &c, at(9, 0), 300, active()).is_empty(), "不到 5 分钟不说");
        let ids = run(&mut e, &c, at(9, 5), 600, active());
        assert!(ids.iter().all(|i| i == "sedentary"), "{ids:?}");
        assert_eq!(ids.len(), 10, "到点之后按 1 分钟冷却一次说一次：{ids:?}");
        assert_eq!(e.active_secs(at(9, 15)), 900);
    }

    #[test]
    fn typing_needs_the_hook_and_stops_when_hands_leave() {
        let mut e = Engine::default();
        let c = cfg_with(&["typing"]);
        let mut sig = active();
        sig.hook_on = true;
        sig.last_key_ms = 1;
        assert_eq!(run(&mut e, &c, at(9, 0), 400, sig.clone()), vec!["typing".to_string(), "typing".to_string()]);
        // 手离开键盘（idle 还不至于算休息）：打字计时作废
        let mut idle = active();
        idle.hook_on = true;
        let ids = run(&mut e, &c, at(9, 30), 300, idle);
        assert!(ids.is_empty(), "没有按键就不该说有连续打字：{ids:?}");
        // 钩子没挂上时同样不出声（宁可不提醒）
        let mut nohook = active();
        nohook.hook_on = false;
        assert!(run(&mut e, &c, at(10, 0), 900, nohook).is_empty());
    }

    #[test]
    fn appdrift_counts_the_same_app() {
        let mut e = Engine::default();
        let c = cfg_with(&["appdrift"]);
        let ids = run(&mut e, &c, at(10, 0), 400, active());
        assert_eq!(ids, vec!["appdrift".to_string(), "appdrift".to_string()]);
    }

    #[test]
    fn away_breaks_the_streak_and_back_reports_the_gap() {
        let mut e = Engine::default();
        let c = cfg_with(&["sedentary", "back"]);
        let mut sig = active();
        sig.away = true;
        sig.idle_ms = 200_000;
        assert!(run(&mut e, &c, at(11, 0), 300, sig.clone()).is_empty(), "离座期间闭嘴");
        // 回来：第一句是离开多久；久坐计时从回来这一刻重新开始（240 秒不够再判久坐）
        assert_eq!(run(&mut e, &c, at(11, 5), 240, active()), vec!["back".to_string()]);
        assert_eq!(e.active_secs(at(11, 9)), 240);
    }

    #[test]
    fn camera_absence_quiets_everything() {
        let mut e = Engine::default();
        let c = cfg_with(&["sedentary"]);
        let mut sig = active();
        sig.present = Some(false);
        assert!(run(&mut e, &c, at(12, 0), 900, sig).is_empty());
    }

    #[test]
    fn locked_and_paused_say_nothing() {
        let mut e = Engine::default();
        let c = cfg_with(&["sedentary", "back"]);
        let mut l = active();
        l.locked = true;
        l.idle_ms = 10_000;
        assert!(run(&mut e, &c, at(13, 0), 900, l).is_empty());
        let mut p = active();
        p.paused = true;
        assert!(run(&mut e, &c, at(14, 0), 900, p).is_empty());
    }

    #[test]
    fn dnd_and_snooze_are_respected() {
        let mut e = Engine::default();
        let c = Health { quiet: Quiet { dnd: vec!["13:00-14:00".into()], ..Quiet::default() }, ..cfg_with(&["sedentary"]) };
        assert!(run(&mut e, &c, at(13, 0), 600, active()).is_empty(), "勿扰时段里不出声");
        assert_eq!(run(&mut e, &c, at(14, 1), 30, active()), vec!["sedentary".to_string()]);

        let mut e2 = Engine::default();
        let c2 = cfg_with(&["sedentary"]);
        assert!(!run(&mut e2, &c2, at(9, 0), 400, active()).is_empty());
        e2.snooze("sedentary", at(9, 7), 10);
        assert!(run(&mut e2, &c2, at(9, 7), 120, active()).is_empty(), "「稍后再说」之内不出声");
        assert!(e2.today().iter().all(|f| f.id == "sedentary"));
        e2.ack("sedentary", at(9, 9));
        assert!(run(&mut e2, &c2, at(9, 9), 30, active()).is_empty());
    }

    #[test]
    fn two_rules_never_share_the_same_second() {
        let mut e = Engine::default();
        let c = cfg_with(&["sedentary", "stand", "eyes"]);
        let ids = run(&mut e, &c, at(9, 0), 900, active());
        assert!(ids.len() >= 3, "三条规则都该有机会说话：{ids:?}");
        let times: Vec<NaiveDateTime> = e.today().iter().map(|f| f.at).collect();
        for w in times.windows(2) {
            assert!((w[0] - w[1]).num_seconds().abs() >= GAP_SECS, "两条提醒之间至少隔 {} 秒", GAP_SECS);
        }
    }

    #[test]
    fn late_night_once_a_day() {
        let mut e = Engine::default();
        let mut c = cfg_with(&["late"]);
        c.rules.late.minutes = 1410;
        assert!(run(&mut e, &c, at(23, 31), 60, active()).contains(&"late".to_string()));
        assert!(!run(&mut e, &c, at(23, 40), 60, active()).contains(&"late".to_string()), "一天只说一次");
    }

    #[test]
    fn style_comes_from_the_rule_override() {
        let mut e = Engine::default();
        let mut c = cfg_with(&["sedentary"]);
        c.style = Style { anchor: "bottom-right".into(), ..Style::default() };
        c.rules.sedentary.style = Some(Style { form: "sheet".into(), hard: true, ..Style::default() });
        run(&mut e, &c, at(9, 0), 400, active());
        let f = e.today().first().unwrap().clone();
        assert_eq!(f.style.form, "sheet");
        assert!(f.style.hard);
        assert_eq!(f.style.anchor, "center", "遮罩铺满整屏，锚点归到中间");
    }

    #[test]
    fn span_cn_reads_naturally() {
        assert_eq!(span_cn(59), "0 分钟");
        assert_eq!(span_cn(45 * 60), "45 分钟");
        assert_eq!(span_cn(90 * 60), "1 小时 30 分");
        assert_eq!(span_cn(2 * 3600), "2 小时");
    }
}
