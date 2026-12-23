//! 定时闹钟（功能三，v2.0.3）：标准 5 段 cron 的到点判断。
//!
//! 与健康提醒完全分开：不读统计、不进 `reminders` 状态机，只借同一套弹层窗口。
//! 这里只做纯计算（解析 + 下一次时刻 + 该显示什么），开窗和出声在外壳层，所以全部能在 CI 里测。
//!
//! cron 支持：`分 时 日 月 周`，每段可用 `*`、`a`、`a-b`、`a-b/n`、`a/n`、`*/n` 和逗号列表；
//! 月份/星期接受英文名（jan..dec / sun..sat，星期 7 = 周日）。不支持 `@daily`、年份和秒。
//! 时间都按本机墙上时间算（`NaiveDateTime`），跨夏令式与否取决于系统时区。

use std::collections::HashMap;

use chrono::{Datelike, NaiveDateTime, Timelike};

/// 一条闹钟设置。
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Item {
    pub name: String,
    /// 5 段 cron（见模块注释）。解析不出来的条目当作没配，不报错也不响。
    pub cron: String,
    /// 提前多少分钟开始挂倒计时卡片（0 = 只在到点时弹）。
    pub ahead: i64,
    /// `auto` = 到点弹一条会自己消失的；`manual` = 只能手动点掉。
    pub action: String,
    pub is_enabled: bool,
}

impl Default for Item {
    fn default() -> Self {
        Self { name: "休息".into(), cron: "0 12 * * *".into(), ahead: 5, action: "auto".into(), is_enabled: true }
    }
}

impl Item {
    /// 显示用的名字（没填就用 cron 原文，至少能看出是哪条）。
    pub fn label(&self) -> String {
        let n = self.name.trim();
        if n.is_empty() {
            self.cron.trim().to_string()
        } else {
            n.to_string()
        }
    }

    pub fn is_manual(&self) -> bool {
        self.action == "manual"
    }
}

/// 一次 tick 之后外壳要做的事。
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// 挂出「还有多久」的常驻卡片。
    Show { idx: usize, due: NaiveDateTime },
    /// 时间到。
    Ring { idx: usize, due: NaiveDateTime },
    /// 收起卡片。
    Clear,
}

/// 记住每条闹钟的下一次时刻，以及现在屏幕上显示的是哪一条。
#[derive(Debug, Default)]
pub struct Engine {
    next: HashMap<usize, NaiveDateTime>,
    showing: Option<usize>,
    /// 「安静到下次」：这条在 `until` 之前既不挂卡片也不响。
    hushed: HashMap<usize, NaiveDateTime>,
    /// 「这次别烦我」：卡片被点掉了，但到点还是要响。
    dismissed: HashMap<usize, NaiveDateTime>,
}

impl Engine {
    /// 推进一次。`items` 是配置里的闹钟列表（下标即 `Event::idx`）。
    pub fn tick(&mut self, items: &[Item], on: bool, now: NaiveDateTime) -> Vec<Event> {
        if !on {
            let had = self.showing.take().is_some();
            self.next.clear();
            self.hushed.clear();
            self.dismissed.clear();
            return if had { vec![Event::Clear] } else { vec![] };
        }
        let mut out = Vec::new();
        // 条目被删 / 被关 / 时刻已经过去的一次静音与关闭，都不再占内存。
        self.next.retain(|i, _| items.get(*i).is_some_and(|it| it.is_enabled));
        self.hushed.retain(|i, u| *u > now && items.get(*i).is_some_and(|it| it.is_enabled));
        self.dismissed.retain(|i, d| *d > now && items.get(*i).is_some_and(|it| it.is_enabled));

        // 先处理到点的：无论静音与否，都要把这一次推进掉，否则会攒着下次补响。
        let mut rang = false;
        for (idx, it) in items.iter().enumerate() {
            if !it.is_enabled {
                continue;
            }
            let spec = match parse_cron(&it.cron) {
                Ok(s) => s,
                Err(_) => continue,
            };
            let due = match self.next.get(&idx).copied() {
                Some(d) => d,
                None => {
                    let n = match spec.next_after(now - chrono::Duration::seconds(1)) {
                        Some(n) => n,
                        None => continue,
                    };
                    self.next.insert(idx, n);
                    n
                }
            };
            if due > now {
                continue;
            }
            match spec.next_after(due) {
                Some(n) => self.next.insert(idx, n),
                None => self.next.remove(&idx),
            };
            let muted = self.hushed.get(&idx).is_some_and(|u| *u > now);
            if muted {
                continue;
            }
            out.push(Event::Ring { idx, due });
            rang = true;
            self.dismissed.remove(&idx);
            if self.showing == Some(idx) {
                self.showing = None;
            }
        }

        // 再看有没有哪条已经接近到点（最接近的那一条上屏）。
        let best = items
            .iter()
            .enumerate()
            .filter(|(_, it)| it.is_enabled)
            .filter_map(|(i, it)| {
                let due = *self.next.get(&i)?;
                let secs = (due - now).num_seconds();
                if secs <= 0 || secs > it.ahead.max(0) * 60 {
                    return None;
                }
                if self.hushed.get(&i).is_some_and(|u| *u > now) || self.dismissed.get(&i) == Some(&due) {
                    return None;
                }
                Some((i, due, secs))
            })
            .min_by_key(|&(_, _, s)| s);

        match best {
            Some((idx, due, _)) if self.showing != Some(idx) && !rang => {
                self.showing = Some(idx);
                out.push(Event::Show { idx, due });
            }
            None if self.showing.take().is_some() && !rang => out.push(Event::Clear),
            _ => {}
        }
        out
    }

    /// 「安静到下次」：本次到点也不响，卡片立刻收起。
    pub fn hush(&mut self, idx: usize, now: NaiveDateTime) {
        let until = self.next.get(&idx).copied().unwrap_or(now) + chrono::Duration::seconds(1);
        self.hushed.insert(idx, until);
        self.dismissed.insert(idx, until);
    }

    /// 卡片被点掉：这一次不再挂出来，到点照样响。`showing` 留给下一次 tick 发 Clear
    ///（外壳自己会立刻收起窗口，这里只需要不再重复挂回来）。
    ///
    /// 只对**正在显示卡片**的那条生效：已经响过的那条再点一次不该把下一次 occurrence 的
    /// 倒计时也顺手静音掉（`next` 那时已经指向明天了）。
    pub fn dismiss(&mut self, idx: usize) {
        if self.showing != Some(idx) {
            return;
        }
        if let Some(due) = self.next.get(&idx).copied() {
            self.dismissed.insert(idx, due);
        }
    }

    /// 保存配置后让缓存作废（cron 改了、条目增删了，下标可能已经不是同一条）。
    pub fn forget(&mut self) {
        self.next.clear();
        self.showing = None;
        self.hushed.clear();
        self.dismissed.clear();
    }

    /// 外壳用来决定「关掉卡片」要不要顺手静音：屏幕上是谁。
    pub fn shown(&self) -> Option<usize> {
        self.showing
    }
}

/// 一段里允许的取值集合，用位掩码存（分 0-59 / 时 0-23 / 日 1-31 / 月 1-12 / 周 0-6）。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Spec {
    min: u64,
    hour: u64,
    dom: u64,
    mon: u64,
    dow: u64,
    /// `日` 段是不是 `*`（Vixie cron 的规则：日和周都限定了才算「或」）。
    dom_any: bool,
    dow_any: bool,
}

const MONTHS: [(&str, u32); 12] = [
    ("jan", 1),
    ("feb", 2),
    ("mar", 3),
    ("apr", 4),
    ("may", 5),
    ("jun", 6),
    ("jul", 7),
    ("aug", 8),
    ("sep", 9),
    ("oct", 10),
    ("nov", 11),
    ("dec", 12),
];
const DAYS: [(&str, u32); 7] = [("sun", 0), ("mon", 1), ("tue", 2), ("wed", 3), ("thu", 4), ("fri", 5), ("sat", 6)];

fn atom(tok: &str, lo: u32, hi: u32, names: Option<&[(&str, u32)]>) -> Option<u32> {
    let t = tok.trim();
    if t.is_empty() {
        return None;
    }
    if let Ok(v) = t.parse::<u32>() {
        // 星期允许写 7 = 周日
        if v == 7 && hi == 6 {
            return Some(0);
        }
        return if (lo..=hi).contains(&v) { Some(v) } else { None };
    }
    let l = t.to_lowercase();
    names?.iter().find(|(n, _)| *n == l).map(|(_, v)| *v)
}

/// 解析一段（`*` / `*/n` / `a` / `a-b` / `a-b/n` / `a/n`，逗号分隔）。
fn field(spec: &str, lo: u32, hi: u32, names: Option<&[(&str, u32)]>) -> Result<(u64, bool), String> {
    let mut mask = 0u64;
    let mut any = false;
    if spec.trim().is_empty() {
        return Err("空了一段".into());
    }
    for part0 in spec.split(',') {
        let part = part0.trim();
        if part == "*" {
            any = true;
            for v in lo..=hi {
                mask |= 1 << v;
            }
            continue;
        }
        let (range, step) = match part.split_once('/') {
            Some((r, s)) => {
                let st: u32 = s.trim().parse().map_err(|_| format!("步数看不懂：{part}"))?;
                if st == 0 || st > hi {
                    return Err(format!("步数不对：{part}"));
                }
                (r.trim(), st)
            }
            None => (part, 1),
        };
        if range == "*" {
            if part.contains('/') {
                any = true;
            }
            let mut v = lo;
            while v <= hi {
                mask |= 1 << v;
                v += step;
            }
            continue;
        }
        let (a, b) = match range.split_once('-') {
            Some((x, y)) => (
                atom(x, lo, hi, names).ok_or_else(|| format!("范围看不懂：{range}"))?,
                atom(y, lo, hi, names).ok_or_else(|| format!("范围看不懂：{range}"))?,
            ),
            None => {
                let v = atom(range, lo, hi, names).ok_or_else(|| format!("这个值不在范围内：{range}"))?;
                (v, v)
            }
        };
        let (from, to) = if a <= b { (a, b) } else { (b, a) };
        let mut v = from;
        while v <= to {
            mask |= 1 << v;
            v += step;
        }
    }
    if mask == 0 {
        return Err(format!("这一段没有可用取值：{spec}"));
    }
    Ok((mask, any))
}

/// 解析一条 5 段 cron；返回 [`Spec`] 或一句中文原因。
pub fn parse_cron(src: &str) -> Result<Spec, String> {
    let mut it = src.split_whitespace();
    let (f0, f1, f2, f3, f4) = match (it.next(), it.next(), it.next(), it.next(), it.next()) {
        (Some(a), Some(b), Some(c), Some(d), Some(e)) => (a, b, c, d, e),
        _ => return Err("要正好五段：分 时 日 月 周".into()),
    };
    if it.next().is_some() {
        return Err("只支持五段（分 时 日 月 周），没有年份和秒".into());
    }
    let (min, _) = field(f0, 0, 59, None)?;
    let (hour, _) = field(f1, 0, 23, None)?;
    let (dom, dom_any) = field(f2, 1, 31, None)?;
    let (mon, mon_any) = field(f3, 1, 12, Some(&MONTHS))?;
    let (dow, dow_any) = field(f4, 0, 6, Some(&DAYS))?;
    let _ = mon_any;
    Ok(Spec { min, hour, dom, mon, dow, dom_any, dow_any })
}

fn hit(mask: u64, v: u32) -> bool {
    v < 64 && (mask >> v) & 1 == 1
}

fn full(mask: u64, lo: u32, hi: u32) -> bool {
    (lo..=hi).all(|v| hit(mask, v))
}

fn bits(mask: u64) -> Vec<u32> {
    (0..64u32).filter(|v| (mask >> v) & 1 == 1).collect()
}

impl Spec {
    /// 这一天算不算（日和周都限定时取并集，与普通 cron 一致）。
    fn day_ok(&self, d: chrono::NaiveDate) -> bool {
        if !hit(self.mon, d.month()) {
            return false;
        }
        let dom = hit(self.dom, d.day());
        let dow = hit(self.dow, d.weekday().num_days_from_sunday());
        if !self.dom_any && !self.dow_any {
            dom || dow
        } else {
            dom && dow
        }
    }

    /// `from` 之后第一次匹配的时刻（从下一分钟起算）。找不到（比如 2 月 30 日）返回 `None`。
    pub fn next_after(&self, from: NaiveDateTime) -> Option<NaiveDateTime> {
        let mut day = from.date();
        let mut start_min = from.hour() * 60 + from.minute() + 1;
        for _ in 0..=400 {
            if self.day_ok(day) {
                if let Some(t) = self.time_on(day, start_min) {
                    return Some(t);
                }
            }
            day = day.checked_add_signed(chrono::Duration::days(1))?;
            start_min = 0;
        }
        None
    }

    /// 当天从 `from_min`（当天的第几分钟）起最早的匹配时刻。
    fn time_on(&self, day: chrono::NaiveDate, from_min: u32) -> Option<NaiveDateTime> {
        if from_min >= 1440 {
            return None;
        }
        for m in from_min..1440 {
            let h = m / 60;
            let mi = m % 60;
            if hit(self.hour, h) && hit(self.min, mi) {
                return day.and_hms_opt(h, mi, 0);
            }
        }
        None
    }

    /// 设置页用：常见的几种形状翻成人话，认不出就回原文（不装懂）。
    pub fn describe(&self, src: &str) -> String {
        if full(self.min, 0, 59) && full(self.hour, 0, 23) && full(self.dom, 1, 31) && full(self.mon, 1, 12) && full(self.dow, 0, 6) {
            return "每分钟".into();
        }
        let mins = bits(self.min);
        let hours = bits(self.hour);
        if mins.len() != 1 || hours.len() != 1 {
            return src.trim().to_string();
        }
        let dw = bits(self.dow);
        let day = if dw.len() == 7 && full(self.dom, 1, 31) {
            "每天"
        } else if dw.len() == 5 && (1..=5).all(|v| hit(self.dow, v)) {
            "工作日"
        } else if dw.len() == 7 && !full(self.dom, 1, 31) {
            "每月指定日期"
        } else if dw.len() == 1 {
            "每周指定的一天"
        } else {
            return src.trim().to_string();
        };
        format!("{day} {:02}:{:02}", hours[0], mins[0])
    }
}

/// 下次到点的可读说法（设置页校验输入框用）；解析失败时返回一句中文原因。
pub fn next_hint(cron: &str, now: NaiveDateTime) -> Result<String, String> {
    let spec = parse_cron(cron)?;
    match spec.next_after(now) {
        Some(n) => Ok(format!(
            "{} · 下次 {:02}-{:02} {:02}:{:02}（还有 {}）",
            spec.describe(cron),
            n.month(),
            n.day(),
            n.hour(),
            n.minute(),
            human((n - now).num_seconds())
        )),
        None => Err("这条在可预见的 400 天里不会触发（日期和月份的组合不存在）".into()),
    }
}

fn human(secs: i64) -> String {
    let s = secs.max(0);
    if s < 60 {
        return format!("{s} 秒");
    }
    let m = s / 60;
    if m < 60 {
        return format!("{m} 分钟");
    }
    let h = m / 60;
    if h < 24 {
        let r = m % 60;
        return if r == 0 { format!("{h} 小时") } else { format!("{h} 小时 {r} 分") };
    }
    format!("{} 天", h / 24)
}

/// 卡片上那个大数字（超过一小时才带小时位）。
pub fn countdown_text(secs: i64) -> String {
    let s = secs.max(0);
    let (h, m, sec) = (s / 3600, (s % 3600) / 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{sec:02}")
    } else {
        format!("{m:02}:{sec:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn at(mo: u32, d: u32, h: u32, mi: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, mo, d).unwrap().and_hms_opt(h, mi, 0).unwrap()
    }

    #[test]
    fn parses_the_common_shapes() {
        // 2026-01-05 是星期一
        let s = parse_cron("*/15 9-17 * * 1-5").unwrap();
        assert_eq!(s.next_after(at(1, 5, 8, 50)), Some(at(1, 5, 9, 0)));
        assert_eq!(s.next_after(at(1, 5, 17, 45)), Some(at(1, 6, 9, 0)), "过点就顺延到下一个工作日");
        assert_eq!(s.next_after(at(1, 9, 17, 50)), Some(at(1, 12, 9, 0)), "周五下班后跳到下周一");
    }

    #[test]
    fn every_minute_and_named_weekday() {
        let e = parse_cron("* * * * *").unwrap();
        assert_eq!(e.next_after(at(1, 5, 10, 30)), Some(at(1, 5, 10, 31)));
        let t = parse_cron("0 12 * * fri").unwrap();
        assert_eq!(t.next_after(at(1, 5, 13, 0)), Some(at(1, 9, 12, 0)));
        assert_eq!(t.next_after(at(1, 9, 12, 0)), Some(at(1, 16, 12, 0)), "同一分钟不会连着触发两次");
    }

    #[test]
    fn day_of_month_and_weekday_are_or_when_both_set() {
        let s = parse_cron("0 8 1 * 1").unwrap();
        // 2026-02-01 既是 1 号也是周日：两个条件命中其一即可
        assert_eq!(s.next_after(at(1, 31, 9, 0)), Some(at(2, 1, 8, 0)));
        let w = parse_cron("0 8 * * 1").unwrap();
        assert_eq!(w.next_after(at(2, 1, 9, 0)), Some(at(2, 2, 8, 0)));
    }

    #[test]
    fn rejects_junk_with_a_chinese_reason() {
        assert_eq!(parse_cron("* * *").unwrap_err(), "要正好五段：分 时 日 月 周");
        assert!(parse_cron("60 * * * *").is_err(), "分钟最大 59");
        assert!(parse_cron("*/0 * * * *").is_err(), "步数不能为 0");
        assert!(parse_cron("* * * * * 2026").is_err(), "没有第六段");
        assert!(parse_cron("0 0 30 2 *").unwrap().next_after(at(1, 1, 0, 0)).is_none(), "2 月没有 30 号");
        assert!(parse_cron("0 0 * * xyz").is_err());
    }

    fn item(name: &str, cron: &str, ahead: i64, action: &str) -> Item {
        Item { name: name.into(), cron: cron.into(), ahead, action: action.into(), is_enabled: true }
    }

    #[test]
    fn engine_shows_then_rings_once() {
        let items = vec![item("休息", "30 10 * * *", 5, "auto")];
        let mut e = Engine::default();
        assert_eq!(e.tick(&items, true, at(1, 5, 10, 25)), vec![Event::Show { idx: 0, due: at(1, 5, 10, 30) }]);
        assert!(e.tick(&items, true, at(1, 5, 10, 26)).is_empty(), "已经在显示就不重复发事件");
        assert_eq!(e.tick(&items, true, at(1, 5, 10, 30)), vec![Event::Ring { idx: 0, due: at(1, 5, 10, 30) }]);
        assert!(e.tick(&items, true, at(1, 5, 10, 31)).is_empty(), "同一次不能响两遍");
        assert_eq!(e.next.get(&0), Some(&at(1, 6, 10, 30)));
        // 关总开关时没有卡片在显示，就不发 Clear
        assert_eq!(e.tick(&items, false, at(1, 5, 10, 32)), vec![]);
    }

    #[test]
    fn hush_mutes_the_ring_and_clears_the_card() {
        let mut items = vec![item("a", "0 9 * * *", 10, "manual"), item("b", "0 9 * * *", 10, "auto")];
        let mut e = Engine::default();
        items[1].is_enabled = false;
        let now = at(1, 5, 8, 55);
        assert!(e.tick(&items, true, now).contains(&Event::Show { idx: 0, due: at(1, 5, 9, 0) }));
        e.hush(0, now);
        assert_eq!(e.tick(&items, true, at(1, 5, 8, 56)), vec![Event::Clear]);
        assert!(e.tick(&items, true, at(1, 5, 8, 59)).is_empty());
        // 到点也不响，但这一次已经被悄悄推走了
        assert!(e.tick(&items, true, at(1, 5, 9, 0)).is_empty());
        assert_eq!(e.next.get(&0), Some(&at(1, 6, 9, 0)));
        // 第二天恢复显示
        assert!(e.tick(&items, true, at(1, 6, 8, 55)).contains(&Event::Show { idx: 0, due: at(1, 6, 9, 0) }));
    }

    #[test]
    fn dismissing_the_card_does_not_silence_the_ring() {
        let items = vec![item("交表", "0 15 * * *", 30, "auto")];
        let mut e = Engine::default();
        assert!(e.tick(&items, true, at(1, 5, 14, 40)).contains(&Event::Show { idx: 0, due: at(1, 5, 15, 0) }));
        e.dismiss(0);
        assert_eq!(e.tick(&items, true, at(1, 5, 14, 41)), vec![Event::Clear]);
        // 期间不再挂回来
        assert!(e.tick(&items, true, at(1, 5, 14, 50)).is_empty());
        // 到点照常响
        assert_eq!(e.tick(&items, true, at(1, 5, 15, 0)), vec![Event::Ring { idx: 0, due: at(1, 5, 15, 0) }]);
        // 响完再点一次「知道了」不该把明天的卡片也顺手静音（那时 next 已经指向下一天了）
        e.dismiss(0);
        assert!(e.tick(&items, true, at(1, 6, 14, 40)).contains(&Event::Show { idx: 0, due: at(1, 6, 15, 0) }));
    }

    #[test]
    fn nearest_item_wins_the_card() {
        let items = vec![item("晚", "0 18 * * *", 60, "auto"), item("午", "0 12 * * *", 60, "auto")];
        let mut e = Engine::default();
        assert!(e.tick(&items, true, at(1, 5, 11, 30)).contains(&Event::Show { idx: 1, due: at(1, 5, 12, 0) }));
        // 午已过点，晚还远：换一条上屏
        e.tick(&items, true, at(1, 5, 12, 0));
        assert!(e.tick(&items, true, at(1, 5, 17, 30)).contains(&Event::Show { idx: 0, due: at(1, 5, 18, 0) }));
    }

    #[test]
    fn text_helpers_read_like_a_person() {
        assert_eq!(countdown_text(95), "01:35");
        assert_eq!(countdown_text(3725), "1:02:05");
        assert_eq!(parse_cron("30 10 * * *").unwrap().describe("30 10 * * *"), "每天 10:30");
        assert_eq!(parse_cron("0 8 * * 1-5").unwrap().describe("0 8 * * 1-5"), "工作日 08:00");
        assert_eq!(parse_cron("*/5 * * * *").unwrap().describe("*/5 * * * *"), "*/5 * * * *");
        assert!(next_hint("* * * * *", at(1, 5, 10, 0)).unwrap().starts_with("每分钟 · 下次 01-05 10:01"));
        assert_eq!(next_hint("nope", at(1, 5, 10, 0)).unwrap_err(), "要正好五段：分 时 日 月 周");
    }
}
