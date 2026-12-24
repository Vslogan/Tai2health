//! App / site detail pages (round-2 design A, owner pick 2026-12-19): everything one page needs in one call.
//!
//! Frontend contract: `app/src/lib/api.ts` (`AppDetail`, `SiteDetail`) + wording in `app/src/lib/detail.ts`.
//! Ported from the approved mocks `tai_tools/detail_rd2/vA/data.py` (+ `vB/data.py` `newold`).
//!
//! Units: seconds; dates `yyyy-MM-dd`; hours `yyyy-MM-dd HH` (the data is hour-granular only).
//! App hour rows are merged per (hour, app) and capped at 3600 s; app day totals come from the daily table
//! (same numbers as the Apps list). Site rows are grouped by *main domain* (`www.bilibili.com` +
//! `t.bilibili.com` + … = one group, represented by its root site) and capped at 3600 s per group-hour.
//!
//! # 平时 (one definition for every card)
//! 平时 is always taken from a reference window that ends the day before the period starts, counting only
//! the days (months) the item was actually used:
//! - hour bars (day view) and day bars: the **28 days before the period start**, used days only; the band is
//!   P25–P75 with the median as 平时. Per hour for hour bars, per day total for day bars (a live today is
//!   compared with the same days cut at the current hour). Fewer than 3 used days → no band.
//! - month bars (year view): the **12 months before the period's first month**, used months only.
//! - the day-view headline (比平时多 …) = the median used-day total of that window ([`PeriodSum::usual`]);
//!   multi-day periods compare with the previous period instead ([`PeriodSum::prev`], cut like the list).
//! - 常和它一起用的 tick: share of the item's hours in the 90 days before the co-use window.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;

use anyhow::{anyhow, Result};
use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, Timelike};
use regex::Regex;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::db::{fmt_dt, parse_dt, Db};
use crate::filter::{is_background_app, is_local_site};
use crate::i18n::tr;
use crate::models::{App, WebSite};
use crate::store::{link_hour_rows, merged_days, merged_hours, row_app, HOUR_CAP};
use crate::web::{row_site, SITE_COLS};
use crate::web_insights::is_browser_process;

/// Used seconds that make an hour count as "in use" for runs / spans / co-use (apps).
pub const USE_SECS_APP: i64 = 300;
/// The same for sites.
pub const USE_SECS_SITE: i64 = 180;
/// A stop at least this long is drawn as "停了 N 天".
pub const STOP_DAYS: i64 = 45;
/// Reference window of 平时 for hour / day bars.
pub const USUAL_DAYS: i64 = 28;
/// Reference window of 平时 for month bars.
pub const USUAL_MONTHS: i32 = 12;
/// Periods longer than this are drawn with month bars.
pub const DAY_BARS_MAX: i64 = 62;
/// Whole-history bounds (full date-times: a bare "9999" gets numeric affinity against the datetime columns).
const ALL_LO: &str = "0000-01-01 00:00:00";
const ALL_HI: &str = "9999-12-31 23:59:59";

// ------------------------------------------------------------------ types

/// 平时 range of one bar: P25 / median / P75 seconds.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Band {
    pub lo: i64,
    pub mid: i64,
    pub hi: i64,
}

/// t card: bars of the period with the 平时 band.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Trend {
    /// "hour" (one-day period: 30 slots = the day 00–23 + next day 00–05), "day" (<= 62 days), "month".
    pub unit: String,
    /// hour: `yyyy-MM-dd HH`; day: `yyyy-MM-dd`; month: `yyyy-MM`.
    pub keys: Vec<String>,
    /// Seconds; `null` = not reached yet (after now).
    pub values: Vec<Option<i64>>,
    /// 平时 per bar; `null` = fewer than 3 used days (months) in the reference window.
    pub band: Vec<Option<Band>>,
    /// Reference window (inclusive) and how many used days (months) it had.
    pub ref_from: String,
    pub ref_to: String,
    pub ref_count: i64,
}

/// Headline numbers of the period.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PeriodSum {
    pub total: i64,
    /// Previous period (its last day cut at `prevCutHour` when given).
    pub prev: i64,
    /// One-day periods: 平时 = median used-day total of the 28 days before (cut at the current hour when live);
    /// `null` for longer periods or < 3 used days.
    pub usual: Option<i64>,
    /// Rank among the items used >= 60 s in the period (background apps / local sites left out); `null` = unused.
    pub rank: Option<i64>,
    pub ranked: i64,
    /// Seconds of all ranked items (share = total / all).
    pub all: i64,
    /// Period contains today.
    pub live: bool,
    /// Last day with possible data: min(end, today).
    pub pend: String,
}

/// Day-view icon strip: the top other item of one hour slot.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LaneCell {
    pub id: i64,
    pub secs: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    /// `yyyy-MM-dd HH` of the first hour.
    pub start: String,
    pub hours: i64,
    pub secs: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RunBin {
    pub count: i64,
    pub secs: i64,
    /// Runs starting inside the period.
    pub period_count: i64,
    pub period_secs: i64,
}

/// f card 一次连着用多久: runs of consecutive clock hours with >= 5 min (apps and sites alike: `site_detail` uses
/// `USE_SECS_APP` too, as the mock does; the site page has no runs card).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Runs {
    /// Window (contains the period): 30 days (periods <= 7 days), 90 days (<= 62 days) or all history.
    pub from: String,
    pub to: String,
    /// 5 bins: 1 h, 2 h, 3 h, 4–5 h, 6 h+.
    pub bins: Vec<RunBin>,
    /// Runs starting in the period, in time order.
    pub period_runs: Vec<Run>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GanttRow {
    /// `yyyy-MM-dd` (a day) or `yyyy-MM` (year view: a month summed per hour of day).
    pub key: String,
    /// 24 values from 06:00 of that day to 05:00 of the next day.
    pub hours: Vec<i64>,
    pub total: i64,
    /// Not part of the period (day view: the comparison days; week view: days before a short live week).
    pub reference: bool,
}

/// c card 几点在用 (merged spans per row).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Gantt {
    pub rows: Vec<GanttRow>,
    /// Most common first / last+1 used hour (>= 5 min) per day on the 6→30 axis (25 = 次日 1 点).
    pub usual_start: Option<u32>,
    pub usual_end: Option<u32>,
    /// Window of `usual_*`: 30 days for periods <= 7 days else the period; 90 days when < 8 used days.
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CoRow {
    pub id: i64,
    /// Own in-use hours where this item was also in use.
    pub hours: i64,
    /// The same share in the 90 days before `from` (平时 tick); `null` = fewer than 4 own hours there.
    pub base: Option<f64>,
}

/// 常和它一起用的 / 同时在看的网站.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CoList {
    /// Own qualifying hours in the window.
    pub hours: i64,
    /// Too few >= 5 min hours: any use counts (partners >= 60 s).
    pub light: bool,
    pub from: String,
    pub to: String,
    pub base_hours: i64,
    /// Top 14, most shared hours first.
    pub rows: Vec<CoRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DayRun {
    pub from: String,
    pub to: String,
    pub days: i64,
}

/// A stop of >= 45 days: `from` = last used day before, `to` = first used day after (ongoing: the data end
/// day + 1), `days` = to − from.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Stop {
    pub from: String,
    pub to: String,
    pub days: i64,
    pub ongoing: bool,
}

/// 全部记录 facts (all history, ignores the period).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Facts {
    /// `yyyy-MM-dd HH` of the first / last hour row.
    pub first: String,
    pub last: String,
    pub total: i64,
    /// Used days and the days from the first one to today (inclusive).
    pub days: i64,
    pub span: i64,
    /// total / days.
    pub avg: i64,
    pub best_day: String,
    pub best_secs: i64,
    pub longest_run: Option<DayRun>,
    /// Consecutive used days ending today or yesterday (>= 2 days).
    pub current_run: Option<DayRun>,
    /// Longest idle stretch between two used days: `from`/`to` = those used days, `days` = idle days between.
    pub longest_gap: Option<DayRun>,
    /// 3-hour window of the day with the most time: start hour 0–23 and its share 0–1.
    pub peak_hour: u32,
    pub peak_share: f64,
    /// Rank in the year of the period end (items >= 60 s, background / local left out).
    pub rank_year: i32,
    pub rank: Option<i64>,
    pub ranked: i64,
    /// Last 30 × 24 hours before now, and the 30 days before that.
    pub last30: i64,
    pub prev30: i64,
}

/// 热力图 时段 mode: one row per week (Monday), seconds per hour of day summed over the week.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HeatWeek {
    pub start: String,
    pub hours: Vec<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct IdSecs {
    pub id: i64,
    pub secs: i64,
    pub local: bool,
}

/// i card 在 Chrome 里看了什么 (browsers only), estimated from the hours where only this browser was open.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Inside {
    /// Browser seconds in the period / site seconds matched to it.
    pub browser_secs: i64,
    pub web_secs: i64,
    /// Site groups (ids = group representative), most first, top 60.
    pub sites: Vec<IdSecs>,
    pub count: i64,
}

/// i card 占电脑时间 (non-browsers): 12 weeks ending the period's week, or the period's months (year view).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SharePoint {
    pub from: String,
    pub to: String,
    pub secs: i64,
    /// All apps (per hour capped at 3600 s).
    pub all: i64,
    pub in_period: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HourCell {
    pub day: String,
    pub hour: u32,
    pub secs: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppDetail {
    /// `totalTime` = all-time seconds.
    pub app: App,
    pub browser: bool,
    /// 少用应用 layout (间隔条码 + 全历史点阵): under 10 min a week lately.
    pub light: bool,
    pub facts: Facts,
    pub period: PeriodSum,
    pub trend: Trend,
    /// One-day periods: per trend slot the top site (browsers) or the top other app; else empty.
    pub lanes: Vec<Option<LaneCell>>,
    /// "site" for browsers, "app" otherwise.
    pub lane_kind: String,
    pub runs: Runs,
    pub gantt: Gantt,
    pub co: CoList,
    pub heat: Vec<HeatWeek>,
    /// Seconds per day from `day0` (first used day) to today; calendar, yearly cumulative lines, intervals.
    pub day0: String,
    pub daily: Vec<i64>,
    pub stops: Vec<Stop>,
    pub inside: Option<Inside>,
    pub share: Vec<SharePoint>,
    /// Every used hour (light apps only, else empty).
    pub hours_all: Vec<HourCell>,
    /// Details of every app / site id referenced above.
    pub apps: Vec<App>,
    pub sites: Vec<WebSite>,
    /// Time credited through a 关联 group (not part of any total).
    #[serde(default)]
    pub linked: LinkedTime,
}

/// 关联计时 of one app: seconds credited while another app of its link group was in the foreground (issues #323 /
/// #407). Not included in `period`, `facts`, the bars or any total; 1.x wrote such time into the normal tables, so
/// history from before the Rust version cannot be told apart and stays in the normal totals.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LinkedTime {
    /// In the period.
    pub period: i64,
    /// All time.
    pub total: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SiteMember {
    pub id: i64,
    pub domain: String,
    pub secs: i64,
}

/// 新网页还是回头看: one column = a month (or the period itself, last).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NewOldCol {
    /// `yyyy-MM`, or "period" for the trailing period column (day / week / short custom periods).
    pub key: String,
    pub from: String,
    pub to: String,
    /// Seconds on URLs first seen inside the column / seen before it.
    pub new_secs: i64,
    pub old_secs: i64,
    pub new_urls: i64,
    pub old_urls: i64,
    /// The selected period (year view: every month of the year).
    pub is_period: bool,
    pub future: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PageRow {
    /// Cleaned title (pages with the same title are one row).
    pub title: String,
    pub url: String,
    pub secs: i64,
    /// Distinct clock hours it was open.
    pub hours: i64,
    /// Last `yyyy-MM-dd HH:mm:ss` row.
    pub last: String,
    /// Section key (see [`Section`]).
    pub section: String,
}

/// Page section: `/` (root), `/video` (first path segment) or `@t` (a sub-domain). `label` = the tab
/// name (首页 / 视频 / 动态 / 搜索 …) or "" for sections without a plain name.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Section {
    pub key: String,
    pub label: String,
    pub secs: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UrlBin {
    pub count: i64,
    pub secs: i64,
    pub ref_count: i64,
    pub ref_secs: i64,
}

/// w card 每个网页一共看了多久: URLs by their total in the period — < 1 min, 1–5, 5–20, 20 min+.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UrlBins {
    pub bins: Vec<UrlBin>,
    /// Reference: the 90 days before the period (>= 15 URLs, not year view), else everything before it.
    pub ref_from: String,
    pub ref_to: String,
}

/// Which browser the site was seen in, by hour: `appId` > 0 = that browser, 0 = several, -1 = none matched.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BrowserShare {
    pub app_id: i64,
    pub secs: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SiteDetail {
    /// The requested site (`duration` = the page's all-time seconds).
    pub site: WebSite,
    /// Main domain (`bilibili.com`).
    pub domain: String,
    /// The requested site is its group's root: sub-domains are included (`members`).
    pub grouped: bool,
    /// Sites counted on this page (>= 60 s, most first).
    pub members: Vec<SiteMember>,
    /// Last recorded web hour `yyyy-MM-dd HH` (the extension can stop earlier than the app).
    pub data_end: String,
    pub facts: Facts,
    pub period: PeriodSum,
    pub trend: Trend,
    /// One-day periods: per trend slot the top other site group.
    pub lanes: Vec<Option<LaneCell>>,
    pub runs: Runs,
    pub gantt: Gantt,
    pub co: CoList,
    pub heat: Vec<HeatWeek>,
    pub day0: String,
    pub daily: Vec<i64>,
    pub stops: Vec<Stop>,
    pub new_old: Vec<NewOldCol>,
    /// Period pages (top 300 by time) and the all-time top 40 (titles of the 400 biggest URLs merged).
    pub pages: Vec<PageRow>,
    pub pages_all: Vec<PageRow>,
    pub url_count: i64,
    pub url_count_all: i64,
    pub sections: Vec<Section>,
    pub sections_all: Vec<Section>,
    pub url_bins: UrlBins,
    pub browsers: Vec<BrowserShare>,
    pub apps: Vec<App>,
    pub sites: Vec<WebSite>,
}

/// Period arguments shared by both calls (dates inclusive; `prev_*` like the Apps list).
#[derive(Debug, Clone, Copy)]
pub struct DetailArgs {
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub prev_start: NaiveDate,
    pub prev_end: NaiveDate,
    pub prev_cut_hour: Option<u32>,
    pub now: NaiveDateTime,
}

// ------------------------------------------------------------------ small helpers

type Hk = i64; // hours since 1970-01-01 00:00 (local clock, no zone)

/// FNV-1a: the hot maps below hold tens of thousands of small keys; SipHash dominates debug builds.
#[derive(Default, Clone, Copy)]
struct Fnv(u64);
impl std::hash::Hasher for Fnv {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        let mut h = if self.0 == 0 { 0xcbf2_9ce4_8422_2325 } else { self.0 };
        for b in bytes {
            h ^= *b as u64;
            h = h.wrapping_mul(0x100_0000_01b3);
        }
        self.0 = h;
    }
}
type FastMap<K, V> = HashMap<K, V, std::hash::BuildHasherDefault<Fnv>>;

fn hk(t: NaiveDateTime) -> Hk {
    t.and_utc().timestamp().div_euclid(3600)
}
/// Hour key of a stored `yyyy-MM-dd HH…` string without a full date-time parse (falls back to [`parse_dt`]).
fn hk_str(s: &str) -> Option<Hk> {
    let b = s.as_bytes();
    let num = |r: std::ops::Range<usize>| -> Option<u32> {
        let mut v = 0u32;
        for &c in b.get(r)? {
            if !c.is_ascii_digit() {
                return None;
            }
            v = v * 10 + (c - b'0') as u32;
        }
        Some(v)
    };
    if b.len() >= 13 && b[4] == b'-' && b[7] == b'-' {
        if let (Some(y), Some(m), Some(d), Some(h)) = (num(0..4), num(5..7), num(8..10), num(11..13)) {
            if let Some(day) = NaiveDate::from_ymd_opt(y as i32, m, d) {
                return Some(hk_of(day, h as i64));
            }
        }
    }
    parse_dt(s).map(hk)
}
fn hk_of(d: NaiveDate, h: i64) -> Hk {
    hk(d.and_hms_opt(0, 0, 0).expect("midnight")) + h
}
fn hk_dt(k: Hk) -> NaiveDateTime {
    DateTime::from_timestamp(k * 3600, 0).expect("valid hour").naive_utc()
}
fn hk_day(k: Hk) -> NaiveDate {
    hk_dt(k).date()
}
fn ymd(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}
fn ymdh(k: Hk) -> String {
    hk_dt(k).format("%Y-%m-%d %H").to_string()
}
fn ym(d: NaiveDate) -> String {
    d.format("%Y-%m").to_string()
}
fn ds(d: NaiveDate) -> String {
    fmt_dt(d.and_hms_opt(0, 0, 0).expect("midnight"))
}
fn de(d: NaiveDate) -> String {
    fmt_dt(d.and_hms_opt(23, 59, 59).expect("eod"))
}
fn days(a: NaiveDate, b: NaiveDate) -> Vec<NaiveDate> {
    let mut v = Vec::new();
    let mut d = a;
    while d <= b {
        v.push(d);
        d += Duration::days(1);
    }
    v
}
fn month0(d: NaiveDate) -> NaiveDate {
    d.with_day(1).expect("day 1")
}
fn add_months(m: NaiveDate, n: i32) -> NaiveDate {
    let i = m.year() * 12 + m.month0() as i32 + n;
    NaiveDate::from_ymd_opt(i.div_euclid(12), i.rem_euclid(12) as u32 + 1, 1).expect("month")
}
fn month_end(m: NaiveDate) -> NaiveDate {
    add_months(month0(m), 1) - Duration::days(1)
}
fn id_list(ids: &[i64]) -> String {
    if ids.is_empty() {
        return "-1".into();
    }
    ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
}
fn week_start(d: NaiveDate) -> NaiveDate {
    d - Duration::days(d.weekday().num_days_from_monday() as i64)
}

/// Linear-interpolated quantile of an unsorted slice (numpy default, as in the mock).
fn qt(v: &[i64], p: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    let mut a = v.to_vec();
    a.sort_unstable();
    let k = (a.len() - 1) as f64 * p;
    let f = k.floor() as usize;
    let g = (f + 1).min(a.len() - 1);
    a[f] as f64 + (a[g] - a[f]) as f64 * (k - f as f64)
}
fn band_of(v: &[i64]) -> Option<Band> {
    (v.len() >= 3).then(|| Band { lo: qt(v, 0.25).round() as i64, mid: qt(v, 0.5).round() as i64, hi: qt(v, 0.75).round() as i64 })
}

/// Hour rows of `(id, hour, seconds)` for apps (merged, capped) in `[lo, hi]`.
fn app_hour_rows(c: &Connection, lo: &str, hi: &str, only: Option<&[i64]>) -> Result<Vec<(i64, Hk, i64)>> {
    let extra = match only {
        Some(ids) => format!("AND AppModelID IN ({}) AND AppModelID <> 0", id_list(ids)),
        None => "AND AppModelID <> 0".into(),
    };
    let mut s = c.prepare(&merged_hours(&extra))?;
    let mut q = s.query(params![lo, hi])?;
    let mut out = Vec::new();
    while let Some(r) = q.next()? {
        if let Some(k) = r.get_ref(0)?.as_str_or_null()?.and_then(hk_str) {
            out.push((r.get(1)?, k, r.get::<_, Option<i64>>(2)?.unwrap_or(0)));
        }
    }
    Ok(out)
}

/// Site hour rows `(site id, hour, seconds)` (summed per site-hour, capped) in `[lo, hi]`.
fn site_hour_rows(c: &Connection, lo: &str, hi: &str, only: Option<&[i64]>) -> Result<Vec<(i64, Hk, i64)>> {
    let extra = match only {
        Some(ids) => format!("AND SiteId IN ({})", id_list(ids)),
        None => "AND SiteId <> 0".into(),
    };
    let mut s = c.prepare(&format!(
        "SELECT SiteId, LogTime, MIN(SUM(COALESCE(Duration,0)), {HOUR_CAP}) FROM WebBrowseLogModels
         WHERE LogTime >= ?1 AND LogTime <= ?2 {extra} GROUP BY SiteId, LogTime"
    ))?;
    let mut q = s.query(params![lo, hi])?;
    let mut out = Vec::new();
    while let Some(r) = q.next()? {
        if let Some(k) = r.get_ref(1)?.as_str_or_null()?.and_then(hk_str) {
            out.push((r.get(0)?, k, r.get::<_, Option<i64>>(2)?.unwrap_or(0)));
        }
    }
    Ok(out)
}

/// Background apps (the Apps list rule) and the all-time total of every app.
/// (background app ids, all-time seconds per app, browser app ids).
type AppMeta = (HashSet<i64>, HashMap<i64, i64>, HashSet<i64>);

fn app_meta(c: &Connection) -> Result<AppMeta> {
    let mut totals = HashMap::new();
    {
        let mut s = c.prepare(&format!("SELECT AppModelID, SUM(Time) FROM ({}) GROUP BY AppModelID", merged_days("AND AppModelID <> 0")))?;
        let mut q = s.query(params![ALL_LO, ALL_HI])?;
        while let Some(r) = q.next()? {
            totals.insert(r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?.unwrap_or(0));
        }
    }
    let mut hidden = HashSet::new();
    let mut browsers = HashSet::new();
    let mut s = c.prepare("SELECT ID, Name, Description FROM AppModels")?;
    let mut q = s.query([])?;
    while let Some(r) = q.next()? {
        let id: i64 = r.get(0)?;
        let name = r.get::<_, Option<String>>(1)?.unwrap_or_default();
        let desc = r.get::<_, Option<String>>(2)?.unwrap_or_default();
        if is_background_app(&name, &desc, totals.get(&id).copied().unwrap_or(0)) {
            hidden.insert(id);
        }
        if is_browser_process(&name) {
            browsers.insert(id);
        }
    }
    Ok((hidden, totals, browsers))
}

fn apps_by_ids(c: &Connection, ids: &HashSet<i64>, totals: &HashMap<i64, i64>) -> Result<Vec<App>> {
    let v: Vec<i64> = ids.iter().copied().collect();
    let mut s = c.prepare(&format!(
        "SELECT ID, Name, Alias, Description, File, CategoryID, IconFile, 0 FROM AppModels WHERE ID IN ({}) ORDER BY ID",
        id_list(&v)
    ))?;
    let mut out = s.query_map([], row_app)?.collect::<rusqlite::Result<Vec<_>>>()?;
    for a in &mut out {
        a.total_time = totals.get(&a.id).copied().unwrap_or(0);
    }
    Ok(out)
}

// ------------------------------------------------------------------ site groups (main domain)

const SUFFIX2: &[&str] = &[
    "com.cn", "net.cn", "org.cn", "gov.cn", "edu.cn", "co.uk", "com.hk", "com.tw", "co.jp", "github.io", "vercel.app",
    "netlify.app", "pages.dev", "workers.dev", "gitee.io",
];

/// Registrable domain: `t.bilibili.com` → `bilibili.com`, `a.github.io` → `a.github.io`; local hosts unchanged.
pub fn main_domain(domain: &str) -> String {
    let d = domain.to_ascii_lowercase();
    let d = if d.starts_with("blob:") { d.rsplit(':').next().unwrap_or("").to_string() } else { d };
    if d.is_empty() || d.starts_with("localhost") || !d.contains('.') || is_local_site(&d) {
        return d;
    }
    // byte offsets of the last 3 dots
    let dots: Vec<usize> = d.match_indices('.').map(|x| x.0).collect();
    let tail = |n: usize| -> &str { if dots.len() >= n { &d[dots[dots.len() - n] + 1..] } else { &d } };
    let n = if dots.len() >= 2 && SUFFIX2.contains(&tail(2)) { 3 } else { 2 };
    tail(n).to_string()
}

/// Every site grouped by main domain. `rep[id]` = the group's representative (root site with time, else the
/// member with the most time).
struct Groups {
    /// id → lower-case domain.
    domains: HashMap<i64, String>,
    rep: HashMap<i64, i64>,
    members: HashMap<i64, Vec<i64>>,
    main: HashMap<i64, String>,
}

/// [`site_groups`] cached per database file for 10 minutes, rebuilt as soon as a site is added.
fn site_groups_cached(db: &Db, c: &Connection) -> Result<std::sync::Arc<Groups>> {
    use std::sync::{Arc, Mutex};
    type Slot = Option<((std::path::PathBuf, u64), (i64, i64), std::time::Instant, Arc<Groups>)>;
    static CACHE: Mutex<Slot> = Mutex::new(None);
    let key: (i64, i64) = c.query_row("SELECT COUNT(*), COALESCE(MAX(ID),0) FROM WebSiteModels", [], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let path = db.cache_key();
    let memory = path.0.as_os_str() == ":memory:";
    if !memory {
        if let Some((p, k, t, g)) = CACHE.lock().ok().as_deref().and_then(|x| x.as_ref()) {
            if *p == path && *k == key && t.elapsed().as_secs() < 600 {
                return Ok(g.clone());
            }
        }
    }
    let g = Arc::new(site_groups(c)?);
    if !memory {
        if let Ok(mut slot) = CACHE.lock() {
            *slot = Some((path, key, std::time::Instant::now(), g.clone()));
        }
    }
    Ok(g)
}

/// The websites whose time the page of `site_id` shows: itself first, then its sub-domains when it stands for them.
pub(crate) fn page_sites(db: &Db, c: &Connection, site_id: i64) -> Result<Vec<i64>> {
    let g = site_groups_cached(db, c)?;
    let mut ids = vec![site_id];
    if g.rep_of(site_id) == site_id {
        ids.extend(g.members.get(&site_id).into_iter().flatten().copied().filter(|&i| i != site_id));
    }
    Ok(ids)
}

fn site_groups(c: &Connection) -> Result<Groups> {
    // `WebSiteModels.Duration` is kept by the writer (= the site's log sum; it only picks the group representative).
    let mut s = c.prepare("SELECT ID, Domain, Duration FROM WebSiteModels")?;
    let all = s
        .query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?.unwrap_or_default().to_ascii_lowercase(), r.get::<_, Option<i64>>(2)?.unwrap_or(0)))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let raw_total: HashMap<i64, i64> = all.iter().map(|s| (s.0, s.2)).collect();
    let mut by_main: HashMap<String, Vec<i64>> = HashMap::new();
    let mut domains = HashMap::with_capacity(all.len());
    for (id, d, _) in all {
        by_main.entry(main_domain(&d)).or_default().push(id);
        domains.insert(id, d);
    }
    let (mut rep, mut members, mut main) = (HashMap::new(), HashMap::new(), HashMap::new());
    for (m, mut ids) in by_main {
        ids.sort_by_key(|i| (-raw_total.get(i).copied().unwrap_or(0), *i));
        let www = format!("www.{m}");
        let root = ids.iter().copied().find(|i| domains[i] == m || domains[i] == www);
        let r = match root {
            Some(r) if raw_total.get(&r).copied().unwrap_or(0) > 0 => r,
            _ => ids[0],
        };
        for &i in &ids {
            rep.insert(i, r);
        }
        main.insert(r, m);
        members.insert(r, ids);
    }
    Ok(Groups { domains, rep, members, main })
}

impl Groups {
    fn rep_of(&self, id: i64) -> i64 {
        self.rep.get(&id).copied().unwrap_or(id)
    }
    fn local(&self, rep: i64) -> bool {
        self.domains.get(&rep).is_none_or(|d| is_local_site(d))
    }
}

fn sites_by_ids(c: &Connection, ids: &HashSet<i64>) -> Result<Vec<WebSite>> {
    let v: Vec<i64> = ids.iter().copied().collect();
    let mut s = c.prepare(&format!("SELECT {SITE_COLS} FROM WebSiteModels s WHERE s.ID IN ({}) ORDER BY s.ID", id_list(&v)))?;
    let out = s.query_map([], row_site)?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(out)
}

// ------------------------------------------------------------------ the shared per-item core

/// Hour map of the item plus its day totals.
struct Item {
    hours: BTreeMap<Hk, i64>,
    daily: BTreeMap<NaiveDate, i64>,
}

/// All items' hours in a window (other ids), keyed by hour: (id, secs). Hidden ids are already left out.
type HourIndex = FastMap<Hk, Vec<(i64, i64)>>;

struct Ctx {
    a: DetailArgs,
    today: NaiveDate,
    pend: NaiveDate,
    live: bool,
    span: i64,
    use_secs: i64,
}

impl Ctx {
    fn new(a: DetailArgs, use_secs: i64) -> Result<Self> {
        if a.end < a.start {
            return Err(anyhow!("end before start"));
        }
        let today = a.now.date();
        let pend = a.end.min(today).max(a.start);
        Ok(Ctx { a, today, pend, live: a.start <= today && today <= a.end, span: (a.end - a.start).num_days() + 1, use_secs })
    }
    fn unit(&self) -> &'static str {
        if self.span == 1 {
            "hour"
        } else if self.span <= DAY_BARS_MAX {
            "day"
        } else {
            "month"
        }
    }
    fn period_days(&self) -> Vec<NaiveDate> {
        days(self.a.start, self.pend)
    }
    fn now_hk(&self) -> Hk {
        hk(self.a.now)
    }
}

fn day_total(it: &Item, d: NaiveDate) -> i64 {
    it.daily.get(&d).copied().unwrap_or(0)
}
fn hour_secs(it: &Item, k: Hk) -> i64 {
    it.hours.get(&k).copied().unwrap_or(0)
}
fn day_hours_upto(it: &Item, d: NaiveDate, last_hour: i64) -> i64 {
    (0..=last_hour.min(23)).map(|h| hour_secs(it, hk_of(d, h))).sum()
}

fn trend_of(cx: &Ctx, it: &Item) -> (Trend, Option<i64>) {
    let a = &cx.a;
    let unit = cx.unit();
    let now_k = cx.now_hk();
    let ref_to = a.start - Duration::days(1);
    let ref_from = a.start - Duration::days(USUAL_DAYS);
    let base: Vec<NaiveDate> = days(ref_from, ref_to).into_iter().filter(|d| day_total(it, *d) > 0).collect();
    let mut t = Trend { unit: unit.into(), ref_from: ymd(ref_from), ref_to: ymd(ref_to), ref_count: base.len() as i64, ..Default::default() };
    let mut usual = None;
    match unit {
        "hour" => {
            let d0 = a.start;
            for h in 0..30i64 {
                let k = hk_of(d0, h);
                t.keys.push(ymdh(k));
                t.values.push((k <= now_k).then(|| hour_secs(it, k)));
                let vs: Vec<i64> = base.iter().map(|b| hour_secs(it, hk_of(*b, h))).collect();
                t.band.push(band_of(&vs));
            }
            let cut = if cx.live { a.now.hour() as i64 } else { 23 };
            let tots: Vec<i64> =
                base.iter().map(|b| if cx.live { day_hours_upto(it, *b, cut) } else { day_total(it, *b) }).collect();
            usual = (tots.len() >= 3).then(|| qt(&tots, 0.5).round() as i64);
        }
        "day" => {
            let full: Vec<i64> = base.iter().map(|b| day_total(it, *b)).collect();
            let fb = band_of(&full);
            let cut: Vec<i64> = base.iter().map(|b| day_hours_upto(it, *b, a.now.hour() as i64)).collect();
            let cb = band_of(&cut);
            for d in days(a.start, a.end) {
                t.keys.push(ymd(d));
                t.values.push((d <= cx.today).then(|| day_total(it, d)));
                t.band.push(if d == cx.today { cb } else { fb });
            }
        }
        _ => {
            let m_start = month0(a.start);
            let mut mt: BTreeMap<NaiveDate, i64> = BTreeMap::new();
            for (d, v) in &it.daily {
                *mt.entry(month0(*d)).or_default() += v;
            }
            let pool: Vec<i64> =
                (1..=USUAL_MONTHS).map(|i| add_months(m_start, -i)).filter_map(|m| mt.get(&m).copied().filter(|v| *v > 0)).collect();
            t.ref_from = ymd(add_months(m_start, -USUAL_MONTHS));
            t.ref_to = ymd(m_start - Duration::days(1));
            t.ref_count = pool.len() as i64;
            let b = band_of(&pool);
            // the running month is compared like-for-like: each reference month only up to the same day of the month,
            // its last day cut at the current hour (as the day bars cut today)
            let live_m = cx.live.then(|| month0(cx.today));
            let cut_pool = |m0: NaiveDate| -> Vec<i64> {
                let dn = cx.today.day() as i64 - 1;
                (1..=USUAL_MONTHS)
                    .map(|i| add_months(m0, -i))
                    .filter(|m| mt.get(m).copied().unwrap_or(0) > 0)
                    .map(|m| {
                        let last = (m + Duration::days(dn)).min(month_end(m));
                        let whole: i64 = if last > m { days(m, last - Duration::days(1)).iter().map(|d| day_total(it, *d)).sum() } else { 0 };
                        whole + day_hours_upto(it, last, a.now.hour() as i64)
                    })
                    .collect()
            };
            let mut m = m_start;
            while m <= a.end {
                t.keys.push(ym(m));
                let lo = m.max(a.start);
                let hi = month_end(m).min(a.end);
                t.values.push((lo <= cx.today).then(|| days(lo, hi.min(cx.today)).iter().map(|d| day_total(it, *d)).sum()));
                t.band.push(if live_m == Some(m) { band_of(&cut_pool(m)) } else { b });
                m = add_months(m, 1);
            }
        }
    }
    (t, usual)
}

fn prev_total(cx: &Ctx, it: &Item, use_daily: bool) -> i64 {
    let a = &cx.a;
    if a.prev_end < a.prev_start {
        return 0;
    }
    let sum_days = |x: NaiveDate, y: NaiveDate| -> i64 {
        if use_daily {
            days(x, y).iter().map(|d| day_total(it, *d)).sum()
        } else {
            it.hours.range(hk_of(x, 0)..hk_of(y, 24)).map(|(_, v)| v).sum()
        }
    };
    match a.prev_cut_hour {
        None => sum_days(a.prev_start, a.prev_end),
        Some(cut) => {
            let whole = if a.prev_start < a.prev_end { sum_days(a.prev_start, a.prev_end - Duration::days(1)) } else { 0 };
            whole + it.hours.range(hk_of(a.prev_end, 0)..hk_of(a.prev_end, cut.min(24) as i64)).map(|(_, v)| v).sum::<i64>()
        }
    }
}

fn runs_of(cx: &Ctx, it: &Item) -> Runs {
    let (from, to) = if cx.span <= 7 {
        (cx.pend - Duration::days(29), cx.pend)
    } else if cx.span <= DAY_BARS_MAX {
        (cx.pend - Duration::days(89), cx.pend)
    } else {
        (it.daily.keys().next().copied().unwrap_or(cx.a.start).min(cx.a.start), cx.pend)
    };
    let tail = if to < cx.today { 6 } else { 0 };
    let (k0, k1) = (hk_of(from, 0), hk_of(to, 24 + tail));
    let mut bins = vec![RunBin::default(); 5];
    let mut period_runs = Vec::new();
    let mut cur: Option<(Hk, i64, i64)> = None;
    let mut flush = |r: (Hk, i64, i64)| {
        let i = match r.1 {
            1 => 0,
            2 => 1,
            3 => 2,
            4 | 5 => 3,
            _ => 4,
        };
        let inp = (cx.a.start..=cx.pend).contains(&hk_day(r.0));
        bins[i].count += 1;
        bins[i].secs += r.2;
        if inp {
            bins[i].period_count += 1;
            bins[i].period_secs += r.2;
            period_runs.push(Run { start: ymdh(r.0), hours: r.1, secs: r.2 });
        }
    };
    let mut k = k0;
    for (&hk_, &v) in it.hours.range(k0..k1) {
        if v < cx.use_secs {
            continue;
        }
        match cur {
            Some((s, n, t)) if hk_ == k => cur = Some((s, n + 1, t + v)),
            Some(r) => {
                flush(r);
                cur = Some((hk_, 1, v));
            }
            None => cur = Some((hk_, 1, v)),
        }
        k = hk_ + 1;
    }
    if let Some(r) = cur {
        flush(r);
    }
    Runs { from: ymd(from), to: ymd(to), bins, period_runs }
}

/// 24 values of a day on the 6→30 axis.
fn row6(it: &Item, d: NaiveDate) -> Vec<i64> {
    (6..30).map(|h| hour_secs(it, hk_of(d, h))).collect()
}

fn gantt_of(cx: &Ctx, it: &Item) -> Gantt {
    let a = &cx.a;
    let mut rows = Vec::new();
    let mk = |d: NaiveDate, reference: bool| GanttRow { key: ymd(d), hours: row6(it, d), total: day_total(it, d), reference };
    match cx.unit() {
        "hour" => {
            rows.push(mk(a.start, false));
            let cand: Vec<NaiveDate> = (1..=30).map(|k| a.start - Duration::days(k)).filter(|d| day_total(it, *d) > 0).collect();
            let mut prevd = cand;
            prevd.sort_by_key(|d| (-day_total(it, *d), std::cmp::Reverse(*d)));
            prevd.truncate(6);
            if prevd.len() < 3 {
                prevd = (1..120).map(|k| a.start - Duration::days(k)).filter(|d| day_total(it, *d) > 0).take(6).collect();
            }
            prevd.sort_by(|x, y| y.cmp(x));
            rows.extend(prevd.into_iter().map(|d| mk(d, true)));
        }
        "day" => {
            let pd = cx.period_days();
            if cx.span == 7 && pd.len() < 7 {
                for k in (1..=(7 - pd.len()) as i64).rev() {
                    rows.push(mk(a.start - Duration::days(k), true));
                }
            }
            rows.extend(pd.into_iter().map(|d| mk(d, false)));
        }
        _ => {
            let mut m = month0(a.start);
            while m <= cx.pend {
                let (lo, hi) = (m.max(a.start), month_end(m).min(cx.pend));
                let mut hours = vec![0i64; 24];
                for (&k, &v) in it.hours.range(hk_of(lo, 0)..hk_of(hi, 24)) {
                    let h = hk_dt(k).hour() as usize;
                    hours[(h + 18) % 24] += v;
                }
                rows.push(GanttRow { key: ym(m), total: hours.iter().sum(), hours, reference: false });
                m = add_months(m, 1);
            }
        }
    }
    // usual start / stop
    let win_of = |n: i64| (cx.pend - Duration::days(n - 1), cx.pend);
    let (mut from, mut to) = if cx.span <= 7 { win_of(30) } else { (a.start, cx.pend) };
    let ss = |f: NaiveDate, t: NaiveDate| -> Vec<(u32, u32)> {
        days(f, t)
            .into_iter()
            .filter_map(|d| {
                let hh: Vec<u32> = (6..30u32).filter(|h| hour_secs(it, hk_of(d, *h as i64)) >= cx.use_secs).collect();
                Some((*hh.first()?, *hh.last()? + 1))
            })
            .collect()
    };
    let mut se = ss(from, to);
    if se.len() < 8 && (cx.pend - from).num_days() < 89 {
        (from, to) = win_of(90);
        se = ss(from, to);
    }
    let mode = |v: Vec<u32>| -> Option<u32> {
        let mut c: BTreeMap<u32, usize> = BTreeMap::new();
        for x in v {
            *c.entry(x).or_default() += 1;
        }
        // most common; ties → the earlier hour
        c.into_iter().max_by(|x, y| x.1.cmp(&y.1).then(y.0.cmp(&x.0))).map(|x| x.0)
    };
    Gantt {
        rows,
        usual_start: mode(se.iter().map(|x| x.0).collect()),
        usual_end: mode(se.iter().map(|x| x.1).collect()),
        from: ymd(from),
        to: ymd(to),
    }
}

fn co_of(cx: &Ctx, it: &Item, idx: &HourIndex, thr: i64) -> CoList {
    let partners = |w0: NaiveDate, w1: NaiveDate| -> (Vec<Hk>, bool, HashMap<i64, i64>) {
        let (k0, k1) = (hk_of(w0, 0), hk_of(w1, 24));
        let mut mine: Vec<Hk> = it.hours.range(k0..k1).filter(|(_, v)| **v >= thr).map(|(k, _)| *k).collect();
        let mut light = false;
        if mine.len() < 4 {
            mine = it.hours.range(k0..k1).filter(|(_, v)| **v > 0).map(|(k, _)| *k).collect();
            light = true;
        }
        let pthr = if light { 60 } else { thr };
        let mut cnt: HashMap<i64, i64> = HashMap::new();
        for k in &mine {
            if let Some(v) = idx.get(k) {
                for &(id, s) in v {
                    if s >= pthr {
                        *cnt.entry(id).or_default() += 1;
                    }
                }
            }
        }
        (mine, light, cnt)
    };
    let mut tries: Vec<(NaiveDate, NaiveDate)> = Vec::new();
    if cx.span > 1 {
        tries.push((cx.a.start, cx.pend));
    }
    tries.push((cx.pend - Duration::days(29), cx.pend));
    tries.push((cx.pend - Duration::days(89), cx.pend));
    let mut pick = None;
    for (f, t) in tries {
        let r = partners(f, t);
        let ok = r.2.values().filter(|n| **n >= 2).count() >= 6;
        pick = Some((f, t, r));
        if ok {
            break;
        }
    }
    let (f, t, (mine, light, cnt)) = pick.expect("one window");
    let (bf, bt) = (f - Duration::days(90), f - Duration::days(1));
    let (bmine, _, bcnt) = partners(bf, bt);
    let mut rows: Vec<(i64, i64)> = cnt.into_iter().collect();
    rows.sort_by(|x, y| y.1.cmp(&x.1).then(x.0.cmp(&y.0)));
    rows.truncate(14);
    let bn = bmine.len() as i64;
    CoList {
        hours: mine.len() as i64,
        light,
        from: ymd(f),
        to: ymd(t),
        base_hours: bn,
        rows: rows
            .into_iter()
            .map(|(id, n)| CoRow { id, hours: n, base: (bn >= 4).then(|| bcnt.get(&id).copied().unwrap_or(0) as f64 / bn as f64) })
            .collect(),
    }
}

fn heat_of(cx: &Ctx, it: &Item) -> Vec<HeatWeek> {
    let (w0, w1) = if cx.span > 182 {
        let w1 = week_start(cx.pend);
        (week_start(cx.a.start).max(w1 - Duration::weeks(52)), w1)
    } else {
        let w1 = week_start(cx.pend);
        (w1 - Duration::weeks(25), w1)
    };
    let mut out = Vec::new();
    let mut w = w0;
    while w <= w1 {
        let mut hours = vec![0i64; 24];
        for (&k, &v) in it.hours.range(hk_of(w, 0)..hk_of(w + Duration::days(7), 0)) {
            hours[hk_dt(k).hour() as usize] += v;
        }
        out.push(HeatWeek { start: ymd(w), hours });
        w += Duration::weeks(1);
    }
    out
}

fn daily_series(it: &Item, end: NaiveDate) -> (String, Vec<i64>) {
    let Some(&d0) = it.daily.keys().next() else { return (String::new(), Vec::new()) };
    let end = end.max(*it.daily.keys().last().expect("non-empty"));
    (ymd(d0), days(d0, end).iter().map(|d| day_total(it, *d)).collect())
}

fn stops_of(it: &Item, end: NaiveDate) -> Vec<Stop> {
    let used: Vec<NaiveDate> = it.daily.iter().filter(|(_, v)| **v > 0).map(|(d, _)| *d).collect();
    let mut out: Vec<Stop> = used
        .windows(2)
        .filter(|w| (w[1] - w[0]).num_days() >= STOP_DAYS)
        .map(|w| Stop { from: ymd(w[0]), to: ymd(w[1]), days: (w[1] - w[0]).num_days(), ongoing: false })
        .collect();
    if let Some(&l) = used.last() {
        let n = (end - l).num_days() + 1;
        if n >= STOP_DAYS {
            out.push(Stop { from: ymd(l), to: ymd(end + Duration::days(1)), days: n, ongoing: true });
        }
    }
    out
}

/// `ranked`: (id → seconds) of every candidate in the window (hidden ones already left out except `me`).
fn rank_in(ranked: &HashMap<i64, i64>, me: i64) -> (Option<i64>, i64, i64) {
    let mut v: Vec<(i64, i64)> = ranked.iter().filter(|(id, s)| **s >= 60 || (**id == me && **s > 0)).map(|(a, b)| (*a, *b)).collect();
    v.sort_by(|x, y| y.1.cmp(&x.1).then(x.0.cmp(&y.0)));
    let rank = v.iter().position(|x| x.0 == me).map(|i| i as i64 + 1);
    (rank, v.len() as i64, v.iter().map(|x| x.1).sum())
}

fn facts_of(cx: &Ctx, it: &Item, year_rank: (Option<i64>, i64), rank_year: i32) -> Facts {
    let mut f = Facts { rank_year, rank: year_rank.0, ranked: year_rank.1, ..Default::default() };
    let (Some((&k0, _)), Some((&k1, _))) = (it.hours.iter().find(|x| *x.1 > 0), it.hours.iter().rev().find(|x| *x.1 > 0)) else {
        return f;
    };
    f.first = ymdh(k0);
    f.last = ymdh(k1);
    let used: Vec<(NaiveDate, i64)> = it.daily.iter().filter(|(_, v)| **v > 0).map(|(d, v)| (*d, *v)).collect();
    f.total = used.iter().map(|x| x.1).sum();
    f.days = used.len() as i64;
    let first_day = hk_day(k0).min(used.first().map_or(hk_day(k0), |x| x.0));
    f.span = (cx.today - first_day).num_days() + 1;
    f.avg = if f.days > 0 { f.total / f.days } else { 0 };
    if let Some(b) = used.iter().max_by(|x, y| x.1.cmp(&y.1).then(y.0.cmp(&x.0))) {
        f.best_day = ymd(b.0);
        f.best_secs = b.1;
    }
    // runs of consecutive days
    let mut runs: Vec<(NaiveDate, NaiveDate)> = Vec::new();
    for &(d, _) in &used {
        match runs.last_mut() {
            Some(r) if (d - r.1).num_days() == 1 => r.1 = d,
            _ => runs.push((d, d)),
        }
    }
    let dr = |r: &(NaiveDate, NaiveDate)| DayRun { from: ymd(r.0), to: ymd(r.1), days: (r.1 - r.0).num_days() + 1 };
    f.longest_run = runs.iter().max_by(|x, y| (x.1 - x.0).cmp(&(y.1 - y.0)).then(y.0.cmp(&x.0))).map(dr);
    f.current_run = runs.last().filter(|r| (cx.today - r.1).num_days() <= 1 && r.1 > r.0).map(dr);
    f.longest_gap = used
        .windows(2)
        .map(|w| (w[0].0, w[1].0))
        .filter(|w| (w.1 - w.0).num_days() > 1)
        .max_by(|x, y| (x.1 - x.0).cmp(&(y.1 - y.0)).then(x.0.cmp(&y.0)))
        .map(|w| DayRun { from: ymd(w.0), to: ymd(w.1), days: (w.1 - w.0).num_days() - 1 });
    let mut hp = [0i64; 24];
    for (&k, &v) in &it.hours {
        hp[hk_dt(k).hour() as usize] += v;
    }
    let tot: i64 = hp.iter().sum();
    let w3 = |h: usize| hp[h] + hp[(h + 1) % 24] + hp[(h + 2) % 24];
    let bh = (0..24).max_by(|x, y| w3(*x).cmp(&w3(*y)).then(y.cmp(x))).unwrap_or(0);
    f.peak_hour = bh as u32;
    f.peak_share = if tot > 0 { w3(bh) as f64 / tot as f64 } else { 0.0 };
    let nk = cx.now_hk();
    f.last30 = it.hours.range(nk - 30 * 24..=nk).map(|(_, v)| v).sum();
    f.prev30 = it.hours.range(nk - 60 * 24..nk - 30 * 24).map(|(_, v)| v).sum();
    f
}

/// Day-view icon strip over the 30 trend slots: the top (>= 60 s) item of `idx` in each slot.
fn lanes_of(cx: &Ctx, idx: &HourIndex, only_when: Option<&Item>, exclude: &dyn Fn(i64) -> bool) -> Vec<Option<LaneCell>> {
    if cx.unit() != "hour" {
        return Vec::new();
    }
    (0..30)
        .map(|h| {
            let k = hk_of(cx.a.start, h);
            if only_when.is_some_and(|it| hour_secs(it, k) <= 0) {
                return None;
            }
            idx.get(&k)?
                .iter()
                .filter(|(id, s)| *s >= 60 && !exclude(*id))
                .max_by(|x, y| x.1.cmp(&y.1).then(y.0.cmp(&x.0)))
                .map(|&(id, secs)| LaneCell { id, secs })
        })
        .collect()
}

// ------------------------------------------------------------------ site page helpers

fn title_res() -> &'static (Regex, Regex) {
    static R: OnceLock<(Regex, Regex)> = OnceLock::new();
    R.get_or_init(|| {
        (
            Regex::new(r"^\(\d+ (封私信|条消息)( / \d+ 条消息)?\) ").expect("regex"),
            Regex::new(r"_哔哩哔哩_bilibili$| - 知乎$|-bilibili$").expect("regex"),
        )
    })
}

/// `(host, path)` of a URL without scheme / query / fragment, host lower-case without port.
fn split_url(url: &str) -> (String, String) {
    let (h, p) = split_url_ref(url);
    (h.to_ascii_lowercase(), p.to_string())
}

/// [`split_url`] without allocating (host keeps its case).
fn split_url_ref(url: &str) -> (&str, &str) {
    let rest = url.split_once("://").map_or(url, |x| x.1);
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = rest[..end].rsplit('@').next().unwrap_or("").split(':').next().unwrap_or("");
    let path = rest[end..].split(['?', '#']).next().unwrap_or("");
    (host, path)
}

fn clean_title(t: &str, url: &str) -> String {
    let t = t.trim();
    let t: std::borrow::Cow<str> = if t.starts_with('(') || t.ends_with("bilibili") || t.ends_with("知乎") {
        let (a, b) = title_res();
        let x = a.replace(t, "");
        std::borrow::Cow::Owned(b.replace(&x, "").into_owned())
    } else {
        std::borrow::Cow::Borrowed(t)
    };
    let t = t.trim();
    if !t.is_empty() {
        return t.to_string();
    }
    let (_, p) = split_url(url);
    if p.is_empty() || p == "/" {
        url.to_string()
    } else {
        p
    }
}

fn sub_label(sub: &str) -> &str {
    tr(match sub {
        "t" => "rs.sec.posts",
        "search" => "rs.sec.search",
        "space" => "rs.sec.profile",
        "live" => "rs.sec.live",
        "zhuanlan" => "rs.sec.columns",
        "message" => "rs.sec.messages",
        "member" => "rs.sec.creator",
        "music" => "rs.sec.music",
        "manga" => "rs.sec.comics",
        "education" => "rs.sec.education",
        "daily" => "rs.sec.daily",
        "zhida" => "rs.sec.answers",
        "link" => "rs.sec.links",
        "api" => "rs.sec.api",
        x => return x,
    })
}

fn section_of(url: &str, main: &str) -> String {
    let (host, path) = split_url_ref(url);
    let lower;
    let host = if host.bytes().any(|b| b.is_ascii_uppercase()) {
        lower = host.to_ascii_lowercase();
        lower.as_str()
    } else {
        host
    };
    let is_sub = host.len() > main.len() + 1
        && host.ends_with(main)
        && host.as_bytes()[host.len() - main.len() - 1] == b'.'
        && !(host.len() == main.len() + 4 && host.starts_with("www."));
    if is_sub {
        let sub = &host[..host.len() - main.len() - 1];
        let sub = sub.rsplit('.').next().unwrap_or(sub);
        return format!("@{sub}");
    }
    match path.trim_matches('/').split('/').next() {
        Some(s) if !s.is_empty() => format!("/{s}"),
        _ => "/".into(),
    }
}

/// Tab name of a section key ("" = no plain name).
pub fn section_label(key: &str) -> String {
    if let Some(s) = key.strip_prefix('@') {
        return sub_label(s).to_string();
    }
    let key = match key {
        "/" => "rs.sec.home",
        "/video" | "/zvideo" => "rs.sec.videos",
        "/question" => "rs.sec.questions",
        "/bangumi" => "rs.sec.shows",
        "/search" => "rs.sec.search",
        "/tardis" | "/p" => "rs.sec.articles",
        "/people" => "rs.sec.people",
        "/signin" => "rs.sec.signIn",
        "/read" => "rs.sec.columns",
        "/list" => "rs.sec.favorites",
        _ => return String::new(),
    };
    tr(key).to_string()
}

/// UrlId → (url, section index) of one site page, plus the section keys.
struct UrlTable {
    urls: FastMap<i64, (String, u32)>,
    sections: Vec<String>,
}

fn url_table_cached(db: &Db, c: &Connection, site_id: i64, mem: &[i64], main: &str, n_urls: usize) -> Result<std::sync::Arc<UrlTable>> {
    use std::sync::{Arc, Mutex};
    type Slot = Option<((std::path::PathBuf, u64), i64, usize, Arc<UrlTable>)>;
    static CACHE: Mutex<Slot> = Mutex::new(None);
    let path = db.cache_key();
    let memory = path.0.as_os_str() == ":memory:";
    if !memory {
        if let Some((p, sid, n, t)) = CACHE.lock().ok().as_deref().and_then(|x| x.as_ref()) {
            if *p == path && *sid == site_id && *n == n_urls {
                return Ok(t.clone());
            }
        }
    }
    let mut urls: FastMap<i64, (String, u32)> = FastMap::default();
    urls.reserve(n_urls);
    let mut sec_ix: FastMap<String, u32> = FastMap::default();
    let mut s = c.prepare(&format!(
        "SELECT ID, Url FROM WebUrlModels WHERE ID IN (SELECT DISTINCT UrlId FROM WebBrowseLogModels WHERE SiteId IN ({}))",
        id_list(mem)
    ))?;
    let mut q = s.query([])?;
    while let Some(r) = q.next()? {
        let url = r.get_ref(1)?.as_str_or_null()?.unwrap_or("").to_string();
        let sn = sec_ix.len() as u32;
        let sec = *sec_ix.entry(section_of(&url, main)).or_insert(sn);
        urls.insert(r.get(0)?, (url, sec));
    }
    let mut sections = vec![String::new(); sec_ix.len()];
    for (k, i) in sec_ix {
        sections[i as usize] = k;
    }
    let t = Arc::new(UrlTable { urls, sections });
    if !memory {
        if let Ok(mut slot) = CACHE.lock() {
            *slot = Some((path, site_id, n_urls, t.clone()));
        }
    }
    Ok(t)
}

/// One browse row of the page's site(s): hour key, seconds, index into the interned URL list.
struct UrlRow {
    k: Hk,
    secs: i64,
    u: u32,
}

struct UrlInfo {
    url: String,
    /// Cleaned title and its interned index (pages with the same title are one row).
    title: String,
    t: u32,
    /// Index into the page's section keys.
    section: u32,
}

/// Page rows sent to the 看了哪些页面 card (period and all history); the card scrolls (virtualised).
const PAGES_ALL_CAP: usize = 20_000;

fn pages_of<'a>(rows: impl Iterator<Item = &'a UrlRow>, urls: &[UrlInfo], sec_keys: &[String], cap: usize) -> Vec<PageRow> {
    // per title: (first url, secs, last hour, distinct hours); rows come time-ordered, so a new hour = a new key
    let mut map: FastMap<u32, (u32, i64, Hk, i64)> = FastMap::default();
    for r in rows {
        let info = &urls[r.u as usize];
        let e = map.entry(info.t).or_insert((r.u, 0, Hk::MIN, 0));
        e.1 += r.secs;
        if r.k != e.2 {
            e.3 += 1;
            e.2 = r.k;
        }
    }
    let mut v: Vec<PageRow> = map
        .into_values()
        .map(|(u, secs, last, hs)| {
            let info = &urls[u as usize];
            PageRow {
                title: info.title.clone(),
                url: info.url.clone(),
                secs,
                hours: hs,
                last: fmt_dt(hk_dt(last)),
                section: sec_keys[info.section as usize].clone(),
            }
        })
        .collect();
    v.sort_by(|a, b| b.secs.cmp(&a.secs).then(b.last.cmp(&a.last)).then(a.title.cmp(&b.title)));
    v.truncate(cap);
    v
}

fn sections_of<'a>(rows: impl Iterator<Item = &'a UrlRow>, urls: &[UrlInfo], secs: &[String]) -> Vec<Section> {
    let mut m = vec![0i64; secs.len()];
    for r in rows {
        m[urls[r.u as usize].section as usize] += r.secs;
    }
    let mut v: Vec<Section> = m
        .into_iter()
        .enumerate()
        .filter(|x| x.1 > 0)
        .map(|(i, s)| Section { label: section_label(&secs[i]), key: secs[i].clone(), secs: s })
        .collect();
    v.sort_by(|a, b| b.secs.cmp(&a.secs).then(a.key.cmp(&b.key)));
    v
}

// ------------------------------------------------------------------ queries

impl Db {
    /// Everything the app detail page needs for one app and one period.
    pub fn app_detail(&self, app_id: i64, a: DetailArgs) -> Result<AppDetail> {
        let cx = Ctx::new(a, USE_SECS_APP)?;
        let c = self.conn();
        let (hidden, totals, browsers) = app_meta(&c)?;
        let mut app = c
            .query_row("SELECT ID, Name, Alias, Description, File, CategoryID, IconFile, 0 FROM AppModels WHERE ID = ?1", [app_id], row_app)
            .map_err(|_| anyhow!("no app {app_id}"))?;
        app.total_time = totals.get(&app_id).copied().unwrap_or(0);
        let browser = browsers.contains(&app_id);
        // own hours + days (all time)
        let mut it = Item { hours: BTreeMap::new(), daily: BTreeMap::new() };
        for (_, k, v) in app_hour_rows(&c, ALL_LO, ALL_HI, Some(&[app_id]))? {
            if v > 0 {
                it.hours.insert(k, v);
            }
        }
        {
            let mut s = c.prepare(&format!("SELECT Date, Time FROM ({}) WHERE Time > 0", merged_days("AND AppModelID = ?3 AND Time > 0")))?;
            let mut q = s.query(params![ALL_LO, ALL_HI, app_id])?;
            while let Some(r) = q.next()? {
                if let Some(d) = r.get::<_, Option<String>>(0)?.as_deref().and_then(parse_dt) {
                    *it.daily.entry(d.date()).or_default() += r.get::<_, Option<i64>>(1)?.unwrap_or(0);
                }
            }
        }
        // every app's hours in the window the co-use list, lanes and share line need
        let share_from = if cx.unit() == "month" { cx.a.start } else { week_start(cx.pend) - Duration::weeks(11) };
        let lo = (cx.a.start.min(cx.pend - Duration::days(89)) - Duration::days(90)).min(share_from);
        let hi = cx.pend + Duration::days(1);
        let all_rows = app_hour_rows(&c, &ds(lo), &fmt_dt(hi.and_hms_opt(5, 59, 59).expect("t")), None)?;
        // Apps left out of statistics (HideIgnoredInStats) are not in the share base or the ranking (this app always is).
        let stats_hidden = self.stats_hidden(&c)?;
        let mut idx: HourIndex = FastMap::default();
        let mut all_hour: HashMap<Hk, i64> = HashMap::new();
        let mut browser_hours: HashMap<Hk, Vec<i64>> = HashMap::new();
        for &(id, k, v) in &all_rows {
            if id == app_id || !stats_hidden.contains(&id) {
                *all_hour.entry(k).or_default() += v;
            }
            if browsers.contains(&id) && v >= 60 {
                browser_hours.entry(k).or_default().push(id);
            }
            if id != app_id && !hidden.contains(&id) {
                idx.entry(k).or_default().push((id, v));
            }
        }
        // ranks (daily table, like the list)
        let sums = |lo: NaiveDate, hi: NaiveDate| -> Result<HashMap<i64, i64>> {
            let mut s = c.prepare(&format!("SELECT AppModelID, SUM(Time) FROM ({}) GROUP BY AppModelID", merged_days("AND AppModelID <> 0")))?;
            let mut q = s.query(params![ds(lo), de(hi)])?;
            let mut m = HashMap::new();
            while let Some(r) = q.next()? {
                let id: i64 = r.get(0)?;
                if id == app_id || (!hidden.contains(&id) && !stats_hidden.contains(&id)) {
                    m.insert(id, r.get::<_, Option<i64>>(1)?.unwrap_or(0));
                }
            }
            Ok(m)
        };
        let pr = sums(cx.a.start, cx.a.end)?;
        let (rank, ranked, all) = rank_in(&pr, app_id);
        let ry = cx.pend.year();
        let yr = rank_in(&sums(NaiveDate::from_ymd_opt(ry, 1, 1).expect("d"), NaiveDate::from_ymd_opt(ry, 12, 31).expect("d"))?, app_id);
        let (trend, usual) = trend_of(&cx, &it);
        let total: i64 = days(cx.a.start, cx.a.end).iter().map(|d| day_total(&it, *d)).sum();
        let period = PeriodSum {
            total,
            prev: prev_total(&cx, &it, true),
            usual,
            rank,
            ranked,
            all,
            live: cx.live,
            pend: ymd(cx.pend),
        };
        // sites (browsers: lanes + inside), grouped by main domain
        let lanes: Vec<Option<LaneCell>>;
        let mut inside = None;
        let mut site_ids: HashSet<i64> = HashSet::new();
        if browser {
            let g = site_groups_cached(self, &c)?;
            let w_lo = cx.a.start;
            let w_hi = if cx.unit() == "hour" { cx.a.start + Duration::days(1) } else { cx.pend };
            let srows = site_hour_rows(&c, &ds(w_lo), &de(w_hi), None)?;
            let mut sidx: HashMap<Hk, HashMap<i64, i64>> = HashMap::new();
            for (sid, k, v) in srows {
                let e = sidx.entry(k).or_default().entry(g.rep_of(sid)).or_default();
                *e = (*e + v).min(HOUR_CAP);
            }
            let sidx2: HourIndex = sidx.iter().map(|(k, m)| (*k, m.iter().map(|(a, b)| (*a, *b)).collect())).collect();
            lanes = lanes_of(&cx, &sidx2, Some(&it), &|id| g.local(id));
            // inside: hours of the period where only this browser was open
            let mut agg: HashMap<i64, i64> = HashMap::new();
            let (mut tb, mut tw) = (0, 0);
            for (&k, &v) in it.hours.range(hk_of(cx.a.start, 0)..hk_of(cx.pend, 24)) {
                tb += v;
                if !matches!(browser_hours.get(&k).map(|x| x.as_slice()), Some([b]) if *b == app_id) {
                    continue;
                }
                if let Some(m) = sidx.get(&k) {
                    for (&sid, &s) in m {
                        *agg.entry(sid).or_default() += s;
                        tw += s;
                    }
                }
            }
            let mut rows: Vec<(i64, i64)> = agg.into_iter().collect();
            rows.sort_by(|x, y| y.1.cmp(&x.1).then(x.0.cmp(&y.0)));
            let count = rows.len() as i64;
            rows.truncate(60);
            inside = Some(Inside {
                browser_secs: tb,
                web_secs: tw,
                sites: rows.into_iter().map(|(id, secs)| IdSecs { id, secs, local: g.local(id) }).collect(),
                count,
            });
            site_ids.extend(lanes.iter().flatten().map(|l| l.id));
            if let Some(i) = &inside {
                site_ids.extend(i.sites.iter().map(|s| s.id));
            }
        } else {
            lanes = lanes_of(&cx, &idx, None, &|_| false);
        }
        // share line (non-browsers)
        let mut share = Vec::new();
        if !browser {
            let mut pts: Vec<(NaiveDate, NaiveDate)> = Vec::new();
            if cx.unit() == "month" {
                let mut m = month0(cx.a.start);
                while m <= cx.pend {
                    pts.push((m.max(cx.a.start), month_end(m).min(cx.a.end)));
                    m = add_months(m, 1);
                }
            } else {
                let w1 = week_start(cx.pend);
                for k in (0..12).rev() {
                    let s = w1 - Duration::weeks(k);
                    pts.push((s, s + Duration::days(6)));
                }
            }
            for (f, t) in pts {
                let (k0, k1) = (hk_of(f, 0), hk_of(t, 24));
                let all: i64 = all_hour.iter().filter(|(k, _)| **k >= k0 && **k < k1).map(|(_, v)| (*v).min(HOUR_CAP)).sum();
                share.push(SharePoint {
                    from: ymd(f),
                    to: ymd(t),
                    secs: it.hours.range(k0..k1).map(|(_, v)| v).sum(),
                    all,
                    in_period: !(t < cx.a.start || f > cx.pend),
                });
            }
        }
        let runs = runs_of(&cx, &it);
        let gantt = gantt_of(&cx, &it);
        let co = co_of(&cx, &it, &idx, USE_SECS_APP);
        let heat = heat_of(&cx, &it);
        let (day0, daily) = daily_series(&it, cx.today);
        let stops = stops_of(&it, cx.today);
        let facts = facts_of(&cx, &it, (yr.0, yr.1), ry);
        // light: under 10 min a week lately (or a week with < 5 min)
        let wk: Vec<NaiveDate> = if cx.span <= 7 { days(cx.pend - Duration::days(27), cx.pend) } else { cx.period_days() };
        let wkavg = wk.iter().map(|d| day_total(&it, *d)).sum::<i64>() as f64 / wk.len().max(1) as f64 * 7.0;
        let light = wkavg < 600.0 || (cx.span > 1 && cx.span <= 7 && total < 300);
        let hours_all = if light {
            it.hours
                .iter()
                .map(|(k, v)| HourCell { day: ymd(hk_day(*k)), hour: hk_dt(*k).hour(), secs: *v })
                .collect()
        } else {
            Vec::new()
        };
        let mut app_ids: HashSet<i64> = co.rows.iter().map(|r| r.id).collect();
        if !browser {
            app_ids.extend(lanes.iter().flatten().map(|l| l.id));
        }
        let apps = apps_by_ids(&c, &app_ids, &totals)?;
        let sites = sites_by_ids(&c, &site_ids)?;
        // 关联计时: time credited through a link group, shown here only (never in totals, #323 / #407).
        let (mut lp, mut la) = (0, 0);
        for (t, v) in link_hour_rows(&c, app_id, ALL_LO, ALL_HI)? {
            la += v;
            if t.date() >= cx.a.start && t.date() <= cx.a.end {
                lp += v;
            }
        }
        let linked = LinkedTime { period: lp, total: la };
        Ok(AppDetail {
            linked,
            app,
            browser,
            light,
            facts,
            period,
            trend,
            lanes,
            lane_kind: if browser { "site" } else { "app" }.into(),
            runs,
            gantt,
            co,
            heat,
            day0,
            daily,
            stops,
            inside,
            share,
            hours_all,
            apps,
            sites,
        })
    }

    /// One site's seconds on one day: a main domain (`example.com`, `www.example.com`) with its sub-domains, like on its
    /// detail page; a sub-domain always alone, also when it stands for its group because the main domain has no time.
    /// Each clock hour at most one hour.
    pub fn site_day_seconds(&self, site_id: i64, day: NaiveDate) -> Result<i64> {
        let c = self.conn();
        let g = site_groups_cached(self, &c)?;
        let is_main = g.domains.get(&site_id).is_some_and(|d| main_domain(d) == d.strip_prefix("www.").unwrap_or(d));
        let ids = g.members.get(&site_id).filter(|_| is_main).cloned().unwrap_or_else(|| vec![site_id]);
        let v = c.query_row(
            &format!(
                "SELECT COALESCE(SUM(h),0) FROM (SELECT MIN(SUM(COALESCE(Duration,0)), {HOUR_CAP}) h FROM WebBrowseLogModels
                 WHERE LogTime>=?1 AND LogTime<=?2 AND SiteId IN ({}) GROUP BY LogTime)",
                id_list(&ids)
            ),
            [crate::catalog::ds(day), crate::catalog::de(day)],
            |r| r.get(0),
        )?;
        Ok(v)
    }

    /// Everything the site detail page needs. When `site_id` is its main domain's root site, the whole domain
    /// (sub-domains included) is counted; any other site is counted alone.
    pub fn site_detail(&self, site_id: i64, a: DetailArgs) -> Result<SiteDetail> {
        let cx = Ctx::new(a, USE_SECS_APP)?;
        let c = self.conn();
        let g = site_groups_cached(self, &c)?;
        let site = c
            .query_row(&format!("SELECT {SITE_COLS} FROM WebSiteModels s WHERE s.ID = ?1"), [site_id], row_site)
            .map_err(|_| anyhow!("no site {site_id}"))?;
        let rep = g.rep_of(site_id);
        let grouped = rep == site_id;
        let main = g.main.get(&rep).cloned().unwrap_or_else(|| main_domain(&site.domain));
        let mem: Vec<i64> = if grouped { g.members.get(&rep).cloned().unwrap_or_else(|| vec![site_id]) } else { vec![site_id] };
        let my_group = |id: i64| -> bool { if grouped { g.rep_of(id) == rep } else { id == site_id } };
        let key_of = |id: i64| -> i64 { if !grouped && id == site_id { -site_id } else { g.rep_of(id) } };
        // own hours (group-capped)
        let mut it = Item { hours: BTreeMap::new(), daily: BTreeMap::new() };
        let mut member_secs: HashMap<i64, i64> = HashMap::new();
        for (sid, k, v) in site_hour_rows(&c, ALL_LO, ALL_HI, Some(&mem))? {
            *member_secs.entry(sid).or_default() += v;
            let e = it.hours.entry(k).or_default();
            *e = (*e + v).min(HOUR_CAP);
        }
        it.hours.retain(|_, v| *v > 0);
        for (&k, &v) in &it.hours {
            *it.daily.entry(hk_day(k)).or_default() += v;
        }
        let data_end: Option<NaiveDateTime> =
            c.query_row("SELECT MAX(LogTime) FROM WebBrowseLogModels", [], |r| r.get::<_, Option<String>>(0))?.as_deref().and_then(parse_dt);
        let web_end = data_end.map_or(cx.today, |t| t.date());
        // all sites' hours in the window (co-use + lanes + period rank), by group
        let lo = cx.a.start.min(cx.pend - Duration::days(89)) - Duration::days(90);
        let hi = cx.pend + Duration::days(1);
        let mut gh: FastMap<(i64, Hk), i64> = FastMap::default();
        // only the hours this site was open matter (co-use, lanes)
        let (lo_s, hi_s) = (ds(lo), fmt_dt(hi.and_hms_opt(5, 59, 59).expect("t")));
        let mut other = c.prepare(&format!(
            "SELECT SiteId, LogTime, MIN(SUM(COALESCE(Duration,0)), {HOUR_CAP}) FROM WebBrowseLogModels
             WHERE LogTime IN (SELECT LogTime FROM WebBrowseLogModels WHERE LogTime >= ?1 AND LogTime <= ?2 AND SiteId IN ({}))
               AND SiteId <> 0
             GROUP BY SiteId, LogTime",
            id_list(&mem)
        ))?;
        let mut orows = Vec::new();
        {
            let mut q = other.query(params![lo_s, hi_s])?;
            while let Some(r) = q.next()? {
                if let Some(k) = r.get_ref(1)?.as_str_or_null()?.and_then(hk_str) {
                    orows.push((r.get::<_, i64>(0)?, k, r.get::<_, Option<i64>>(2)?.unwrap_or(0)));
                }
            }
        }
        for (sid, k, v) in orows {
            if my_group(sid) {
                continue;
            }
            let e = gh.entry((g.rep_of(sid), k)).or_default();
            *e = (*e + v).min(HOUR_CAP);
        }
        let mut idx: HourIndex = FastMap::default();
        for (&(id, k), &v) in &gh {
            if !g.local(id) {
                idx.entry(k).or_default().push((id, v));
            }
        }
        // ranks by group (period + year of the period end)
        let me = key_of(site_id);
        // ranks (period + year of the period end) by group: per-site SQL sums (not hour-capped — only the order
        // and the rough share matter); this page's own total is the exact capped one.
        let ranks_of = |lo: NaiveDate, hi: NaiveDate| -> Result<HashMap<i64, i64>> {
            let mut m: HashMap<i64, i64> = HashMap::new();
            let mut s = c.prepare(
                "SELECT SiteId, SUM(Duration) FROM WebBrowseLogModels WHERE LogTime >= ?1 AND LogTime <= ?2 AND SiteId <> 0 GROUP BY SiteId",
            )?;
            let mut q = s.query(params![ds(lo), de(hi)])?;
            while let Some(r) = q.next()? {
                let sid: i64 = r.get(0)?;
                if my_group(sid) {
                    continue;
                }
                let id = g.rep_of(sid);
                if !g.local(id) {
                    *m.entry(id).or_default() += r.get::<_, Option<i64>>(1)?.unwrap_or(0);
                }
            }
            let own: i64 = it.hours.range(hk_of(lo, 0)..hk_of(hi, 24)).map(|(_, v)| v).sum();
            if own > 0 {
                m.insert(me, own);
            }
            Ok(m)
        };
        let (rank, ranked, all) = rank_in(&ranks_of(cx.a.start, cx.a.end)?, me);
        let ry = cx.pend.year();
        let yr = rank_in(&ranks_of(NaiveDate::from_ymd_opt(ry, 1, 1).expect("d"), NaiveDate::from_ymd_opt(ry, 12, 31).expect("d"))?, me);
        let (pk0, pk1) = (hk_of(cx.a.start, 0), hk_of(cx.pend, 24));
        let (trend, usual) = trend_of(&cx, &it);
        let total: i64 = days(cx.a.start, cx.a.end).iter().map(|d| day_total(&it, *d)).sum();
        let period = PeriodSum { total, prev: prev_total(&cx, &it, false), usual, rank, ranked, all, live: cx.live, pend: ymd(cx.pend) };
        let lanes = lanes_of(&cx, &idx, Some(&it), &|_| false);
        let runs = runs_of(&cx, &it);
        let gantt = gantt_of(&cx, &it);
        let co = co_of(&cx, &it, &idx, USE_SECS_SITE);
        let heat = heat_of(&cx, &it);
        let (day0, daily) = daily_series(&it, web_end);
        let stops = stops_of(&it, web_end);
        let facts = facts_of(&cx, &it, (yr.0, yr.1), ry);
        // browsers by hour
        let (_, totals, browsers) = app_meta(&c)?;
        let bids: Vec<i64> = browsers.iter().copied().collect();
        let mut bh: HashMap<Hk, Vec<i64>> = HashMap::new();
        if !it.hours.is_empty() {
            let (k0, k1) = (*it.hours.keys().next().expect("k"), *it.hours.keys().last().expect("k"));
            for (id, k, v) in app_hour_rows(&c, &fmt_dt(hk_dt(k0)), &fmt_dt(hk_dt(k1)), Some(&bids))? {
                if v >= 60 {
                    bh.entry(k).or_default().push(id);
                }
            }
        }
        let mut bmix: HashMap<i64, i64> = HashMap::new();
        for (k, v) in &it.hours {
            let b = match bh.get(k).map(|v| v.as_slice()) {
                Some([one]) => *one,
                Some([]) | None => -1,
                Some(_) => 0,
            };
            *bmix.entry(b).or_default() += v;
        }
        let mut browsers_v: Vec<BrowserShare> = bmix.into_iter().map(|(app_id, secs)| BrowserShare { app_id, secs }).collect();
        browsers_v.sort_by(|x, y| y.secs.cmp(&x.secs).then(x.app_id.cmp(&y.app_id)));
        // URL rows: one per browse row (hour-keyed); URLs, titles and sections are interned once.
        let mut urls: Vec<UrlInfo> = Vec::new();
        let sec_keys: Vec<String>;
        let mut urows: Vec<UrlRow> = Vec::new();
        {
            let mut uidx: FastMap<i64, u32> = FastMap::default();
            let mut s = c.prepare(&format!(
                "SELECT w.LogTime, w.Duration, w.UrlId FROM WebBrowseLogModels w WHERE w.SiteId IN ({}) ORDER BY w.LogTime",
                id_list(&mem)
            ))?;
            let mut q = s.query([])?;
            while let Some(r) = q.next()? {
                let Some(k) = r.get_ref(0)?.as_str_or_null()?.and_then(hk_str) else { continue };
                let uid: i64 = r.get::<_, Option<i64>>(2)?.unwrap_or(0);
                let n = uidx.len() as u32;
                let u = *uidx.entry(uid).or_insert(n);
                urows.push(UrlRow { k, secs: r.get::<_, Option<i64>>(1)?.unwrap_or(0), u });
            }
            let n_urls = uidx.len();
            // every URL's section (needs the URL only; cached per site until it has new URLs)
            let table = url_table_cached(self, &c, site_id, &mem, &main, n_urls)?;
            let mut sec_of: Vec<u32> = vec![0; n_urls];
            let mut url_of: Vec<String> = vec![String::new(); n_urls];
            for (&id, &i) in &uidx {
                if let Some((url, sec)) = table.urls.get(&id) {
                    sec_of[i as usize] = *sec;
                    url_of[i as usize] = url.clone();
                }
            }
            // titles for every URL: the pages card scrolls through the whole history (owner 2026-12-19)
            let inp = vec![true; n_urls];
            let mut rev: Vec<i64> = vec![0; n_urls];
            for (&id, &u) in &uidx {
                rev[u as usize] = id;
            }
            let need: Vec<i64> = (0..n_urls).filter(|u| inp[*u]).map(|u| rev[u]).collect();
            let mut raw_title: Vec<Option<String>> = vec![None; n_urls];
            for chunk in need.chunks(900) {
                let mut s = c.prepare(&format!("SELECT ID, Title FROM WebUrlModels WHERE ID IN ({})", id_list(chunk)))?;
                let mut q = s.query([])?;
                while let Some(r) = q.next()? {
                    if let Some(&i) = uidx.get(&r.get::<_, i64>(0)?) {
                        raw_title[i as usize] = Some(r.get::<_, Option<String>>(1)?.unwrap_or_default());
                    }
                }
            }
            let mut titles: FastMap<String, u32> = FastMap::default();
            urls.reserve(n_urls);
            for (u, url) in url_of.into_iter().enumerate() {
                // URLs without a loaded title are never listed; each gets its own unique group
                let (title, t) = match &raw_title[u] {
                    Some(raw) => {
                        let title = clean_title(raw, &url);
                        let tn = titles.len() as u32;
                        let t = match titles.get(&title) {
                            Some(t) => *t,
                            None => {
                                titles.insert(title.clone(), tn);
                                tn
                            }
                        };
                        (title, t)
                    }
                    None => (String::new(), u32::MAX - u as u32),
                };
                urls.push(UrlInfo { section: sec_of[u], url, title, t });
            }
            sec_keys = table.sections.clone();
        }
        let in_p = |r: &UrlRow| r.k >= pk0 && r.k < pk1;
        let pages = pages_of(urows.iter().filter(|r| in_p(r)), &urls, &sec_keys, PAGES_ALL_CAP);
        let pages_all = pages_of(urows.iter().filter(|r| !urls[r.u as usize].title.is_empty()), &urls, &sec_keys, PAGES_ALL_CAP);
        let distinct = |it: &mut dyn Iterator<Item = &UrlRow>| {
            let mut seen = vec![false; urls.len()];
            it.filter(|r| !std::mem::replace(&mut seen[r.u as usize], true)).count() as i64
        };
        let url_count = distinct(&mut urows.iter().filter(|r| in_p(r)));
        let url_count_all = urls.len() as i64;
        let sections = sections_of(urows.iter().filter(|r| in_p(r)), &urls, &sec_keys);
        let sections_all = sections_of(urows.iter(), &urls, &sec_keys);
        // first hour each URL was seen (rows are time-ordered)
        let mut firsts: Vec<Hk> = vec![Hk::MAX; urls.len()];
        for r in &urows {
            let f = &mut firsts[r.u as usize];
            if *f == Hk::MAX {
                *f = r.k;
            }
        }
        let bar = |f: NaiveDate, t: NaiveDate, key: String, is_period: bool, future: bool| -> NewOldCol {
            let (lo, hi) = (hk_of(f, 0), hk_of(t, 24));
            let (mut ns, mut os) = (0, 0);
            let (mut nu, mut ou): (HashSet<u32>, HashSet<u32>) = (HashSet::new(), HashSet::new());
            let start = urows.partition_point(|r| r.k < lo);
            for r in urows[start..].iter().take_while(|r| r.k < hi) {
                if firsts[r.u as usize] >= lo {
                    ns += r.secs;
                    nu.insert(r.u);
                } else {
                    os += r.secs;
                    ou.insert(r.u);
                }
            }
            NewOldCol {
                key,
                from: ymd(f),
                to: ymd(t),
                new_secs: ns,
                old_secs: os,
                new_urls: nu.len() as i64,
                old_urls: ou.len() as i64,
                is_period,
                future,
            }
        };
        let mut new_old = Vec::new();
        if cx.unit() == "month" {
            let mut m = month0(cx.a.start);
            while m <= cx.a.end {
                new_old.push(bar(m, month_end(m), ym(m), true, m > web_end));
                m = add_months(m, 1);
            }
        } else {
            let e = cx.pend.min(web_end);
            let n = if cx.span <= 7 { 9 } else { 10 };
            let pm = month0(cx.a.start);
            let short = cx.span <= 7;
            for i in (0..n).rev() {
                let m = add_months(month0(e), -i);
                new_old.push(bar(m, month_end(m), ym(m), !short && m == pm, false));
            }
            if short {
                new_old.push(bar(cx.a.start, cx.a.end, "period".into(), true, false));
            }
        }
        // per-URL totals: period vs reference
        let mut up: FastMap<u32, i64> = FastMap::default();
        let mut ub: FastMap<u32, i64> = FastMap::default();
        let mut u90: FastMap<u32, i64> = FastMap::default();
        let r90 = hk_of(cx.a.start - Duration::days(90), 0);
        for r in &urows {
            if in_p(r) {
                *up.entry(r.u).or_default() += r.secs;
            } else if r.k < pk0 {
                *ub.entry(r.u).or_default() += r.secs;
                if r.k >= r90 {
                    *u90.entry(r.u).or_default() += r.secs;
                }
            }
        }
        let use90 = u90.len() >= 15 && cx.unit() != "month";
        let rf = if use90 { &u90 } else { &ub };
        let bi = |v: i64| if v < 60 { 0 } else if v < 300 { 1 } else if v < 1200 { 2 } else { 3 };
        let mut bins = vec![UrlBin::default(); 4];
        for v in up.values() {
            bins[bi(*v)].count += 1;
            bins[bi(*v)].secs += v;
        }
        for v in rf.values() {
            bins[bi(*v)].ref_count += 1;
            bins[bi(*v)].ref_secs += v;
        }
        let ref_from = if use90 {
            ymd(cx.a.start - Duration::days(90))
        } else {
            urows.first().map_or(String::new(), |r| ymd(hk_day(r.k)))
        };
        let url_bins = UrlBins { bins, ref_from, ref_to: ymd(cx.a.start - Duration::days(1)) };
        // lookups
        let mut sids: HashSet<i64> = co.rows.iter().map(|r| r.id).collect();
        sids.extend(lanes.iter().flatten().map(|l| l.id));
        let sites = sites_by_ids(&c, &sids)?;
        let aids: HashSet<i64> = browsers_v.iter().map(|b| b.app_id).filter(|i| *i > 0).collect();
        let apps = apps_by_ids(&c, &aids, &totals)?;
        let mut members: Vec<SiteMember> = mem
            .iter()
            .filter_map(|i| {
                let s = member_secs.get(i).copied().unwrap_or(0);
                (s >= 60 || *i == site_id).then(|| SiteMember { id: *i, domain: g.domains.get(i).cloned().unwrap_or_default(), secs: s })
            })
            .collect();
        members.sort_by(|a, b| b.secs.cmp(&a.secs).then(a.id.cmp(&b.id)));
        let mut site = site;
        site.duration = it.hours.values().sum();
        Ok(SiteDetail {
            site,
            domain: main,
            grouped,
            members,
            data_end: data_end.map(|t| ymdh(hk(t))).unwrap_or_default(),
            facts,
            period,
            trend,
            lanes,
            runs,
            gantt,
            co,
            heat,
            day0,
            daily,
            stops,
            new_old,
            pages,
            pages_all,
            url_count,
            url_count_all,
            sections,
            sections_all,
            url_bins,
            browsers: browsers_v,
            apps,
            sites,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dt(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").unwrap()
    }
    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }
    fn rec(db: &Db, app: &str, secs: i64, at: &str) {
        assert!(db.record_app_duration(app, secs, dt(at)).unwrap());
    }
    fn day_args(day: NaiveDate, now: &str) -> DetailArgs {
        DetailArgs { start: day, end: day, prev_start: day - Duration::days(1), prev_end: day - Duration::days(1), prev_cut_hour: None, now: dt(now) }
    }

    #[test]
    fn main_domain_rules() {
        assert_eq!(main_domain("www.bilibili.com"), "bilibili.com");
        assert_eq!(main_domain("t.bilibili.com"), "bilibili.com");
        assert_eq!(main_domain("api.live.bilibili.com"), "bilibili.com");
        assert_eq!(main_domain("news.sina.com.cn"), "sina.com.cn");
        assert_eq!(main_domain("bilibili.github.io"), "bilibili.github.io");
        assert_eq!(main_domain("localhost:5173"), "localhost:5173");
        assert_eq!(main_domain("127.0.0.1:80"), "127.0.0.1:80");
        assert_eq!(main_domain("GitHub.com"), "github.com");
    }

    #[test]
    fn url_parts_titles_sections() {
        assert_eq!(split_url("https://www.bilibili.com/video/BV1?x=1"), ("www.bilibili.com".into(), "/video/BV1".into()));
        assert_eq!(split_url("http://localhost:5173"), ("localhost".into(), "".into()));
        assert_eq!(section_of("https://t.bilibili.com/123", "bilibili.com"), "@t");
        assert_eq!(section_of("https://search.bilibili.com/all?k=1", "bilibili.com"), "@search");
        assert_eq!(section_of("https://www.bilibili.com/", "bilibili.com"), "/");
        assert_eq!(section_of("https://www.bilibili.com/video/BV1", "bilibili.com"), "/video");
        assert_eq!(section_label("/video"), "视频");
        assert_eq!(section_label("@t"), "动态");
        assert_eq!(crate::i18n::with_lang("en", || section_label("@t")), "Posts");
        assert_eq!(section_label("@abc"), "abc");
        assert_eq!(section_label("/x"), "");
        assert_eq!(clean_title("(3 条消息) 标题 - 知乎", "https://zhihu.com/q"), "标题");
        assert_eq!(clean_title("视频_哔哩哔哩_bilibili", "u"), "视频");
        assert_eq!(clean_title(" ", "https://a.com/p/q"), "/p/q");
    }

    #[test]
    fn quantile_matches_numpy() {
        assert_eq!(qt(&[1, 2, 3, 4], 0.25), 1.75);
        assert_eq!(qt(&[5], 0.5), 5.0);
        assert!(band_of(&[1, 2]).is_none());
        assert_eq!(band_of(&[0, 10, 20]), Some(Band { lo: 5, mid: 10, hi: 15 }));
    }

    /// `a` used 1 h at 10:00 on 4 days before 01-10 and 2 h 10–12 on 01-10; `b` overlaps at 10:00.
    fn db_ab() -> Db {
        let db = Db::open_in_memory().unwrap();
        db.ensure_app("a", "Editor", r"C:\a.exe", "").unwrap();
        db.ensure_app("b", "Other", r"C:\b.exe", "").unwrap();
        db.ensure_app("ChromeSetup", "", r"C:\c.exe", "").unwrap();
        for day in [3, 5, 6, 8] {
            rec(&db, "a", 3600, &format!("2026-01-0{day} 10:00:00"));
            rec(&db, "b", 900, &format!("2026-01-0{day} 10:10:00"));
        }
        rec(&db, "a", 7200, "2026-01-10 10:00:00");
        rec(&db, "b", 600, "2026-01-10 11:00:00");
        rec(&db, "ChromeSetup", 3000, "2026-01-10 10:00:00");
        db
    }

    /// #323 / #407: linked time shows on the app's own detail only; period / facts / rank shares exclude it.
    /// With HideIgnoredInStats, an ignored app is out of the ranking (#352).
    #[test]
    fn app_detail_linked_time_and_ignored_ranking() {
        let db = db_ab();
        db.record_link_duration("b", 1800, dt("2026-01-10 14:00:00")).unwrap();
        db.record_link_duration("b", 600, dt("2026-01-03 09:00:00")).unwrap();
        let r = db.app_detail(2, day_args(d(2026, 1, 10), "2026-01-12 09:00:00")).unwrap();
        assert_eq!(r.linked, LinkedTime { period: 1800, total: 2400 });
        assert_eq!(r.period.total, 600, "own time only");
        assert_eq!(r.period.all, 7200 + 600);
        assert_eq!(db.app_detail(1, day_args(d(2026, 1, 10), "2026-01-12 09:00:00")).unwrap().linked, LinkedTime::default());
        let cfg = crate::config::Config {
            behavior: crate::config::Behavior { ignore_process_list: vec!["a".into()], ..Default::default() },
            ..Default::default()
        };
        db.set_stats_filter(cfg.stats_filter());
        let r = db.app_detail(2, day_args(d(2026, 1, 10), "2026-01-12 09:00:00")).unwrap();
        assert_eq!((r.period.rank, r.period.ranked, r.period.all), (Some(1), 1, 600));
        // the ignored app's own page still ranks itself
        let r = db.app_detail(1, day_args(d(2026, 1, 10), "2026-01-12 09:00:00")).unwrap();
        assert_eq!(r.period.total, 7200);
    }

    #[test]
    fn app_detail_day() {
        let db = db_ab();
        let r = db.app_detail(1, day_args(d(2026, 1, 10), "2026-01-12 09:00:00")).unwrap();
        assert!(!r.browser);
        assert_eq!(r.period.total, 7200);
        assert_eq!(r.period.prev, 0);
        assert_eq!(r.period.usual, Some(3600), "median of the 4 used days in the 28 before");
        assert_eq!(r.period.rank, Some(1));
        assert_eq!(r.period.ranked, 2, "ChromeSetup is background");
        assert_eq!(r.period.all, 7200 + 600);
        assert!(!r.period.live);
        assert_eq!(r.trend.unit, "hour");
        assert_eq!(r.trend.keys.len(), 30);
        assert_eq!(r.trend.keys[10], "2026-01-10 10");
        assert_eq!(r.trend.values[10], Some(3600));
        assert_eq!(r.trend.values[11], Some(3600));
        assert_eq!(r.trend.band[10], Some(Band { lo: 3600, mid: 3600, hi: 3600 }));
        assert_eq!(r.trend.band[11], Some(Band { lo: 0, mid: 0, hi: 0 }));
        assert_eq!(r.trend.ref_count, 4);
        // lanes: b in hours 10 (none: b has 0 at 10 on 01-10) and 11
        assert_eq!(r.lanes[11], Some(LaneCell { id: 2, secs: 600 }));
        assert_eq!(r.lanes[10], None, "background app never shows");
        // runs: 4 one-hour runs + one 2-hour run in the 30-day window
        assert_eq!(r.runs.bins[0].count, 4);
        assert_eq!(r.runs.bins[1].count, 1);
        assert_eq!(r.runs.bins[1].period_count, 1);
        assert_eq!(r.runs.period_runs, vec![Run { start: "2026-01-10 10".into(), hours: 2, secs: 7200 }]);
        // gantt: the day + 4 reference days, newest first
        assert_eq!(r.gantt.rows.len(), 5);
        assert_eq!(r.gantt.rows[0].hours[4], 3600, "10:00 is the 5th slot on the 6→30 axis");
        assert_eq!(r.gantt.rows[1].key, "2026-01-08");
        assert_eq!(r.gantt.usual_start, Some(10));
        // co: a has 6 hours >= 5 min; b >= 5 min in 5 of them; too few partners → the 90-day window.
        assert!(!r.co.light);
        assert_eq!((r.co.hours, r.co.rows[0].id, r.co.rows[0].hours), (6, 2, 5));
        assert_eq!(r.co.from, "2025-10-13");
        assert_eq!(r.apps.iter().map(|a| a.id).collect::<Vec<_>>(), [2]);
        // facts
        assert_eq!(r.facts.total, 4 * 3600 + 7200);
        assert_eq!(r.facts.days, 5);
        assert_eq!(r.facts.first, "2026-01-03 10");
        assert_eq!(r.facts.last, "2026-01-10 11");
        assert_eq!(r.facts.best_day, "2026-01-10");
        assert_eq!(r.facts.longest_run.as_ref().unwrap().days, 2);
        assert_eq!(r.facts.longest_gap.as_ref().unwrap().days, 1);
        assert_eq!(r.facts.peak_hour, 9);
        assert_eq!(r.facts.rank, Some(1));
        // daily series from the first day to today
        assert_eq!(r.day0, "2026-01-03");
        assert_eq!(r.daily.len(), 10);
        assert_eq!(r.daily[7], 7200);
        assert!(r.stops.is_empty());
        assert_eq!(r.heat.len(), 26);
        assert_eq!(r.heat.last().unwrap().start, "2026-01-05");
        assert_eq!(r.heat.last().unwrap().hours[10], 4 * 3600, "01-05, 01-06, 01-08, 01-10");
        assert_eq!(r.heat.last().unwrap().hours[11], 3600);
    }

    #[test]
    fn live_month_band_is_cut_like_for_like() {
        // three earlier months with 1 h on day 2 and 10 h on day 20; today = month 4, day 10, 12:00
        let db = Db::open_in_memory().unwrap();
        db.ensure_app("a", "Editor", r"C:\a.exe", "").unwrap();
        for m in 1..=3 {
            rec(&db, "a", 3600, &format!("2026-0{m}-02 10:00:00"));
            for h in 0..10 {
                rec(&db, "a", 3600, &format!("2026-0{m}-20 {:02}:00:00", h + 8));
            }
        }
        rec(&db, "a", 1800, "2026-04-02 10:00:00");
        let yr = DetailArgs {
            start: d(2026, 1, 1),
            end: d(2026, 12, 31),
            prev_start: d(2025, 1, 1),
            prev_end: d(2025, 4, 10),
            prev_cut_hour: Some(12),
            now: dt("2026-04-10 12:30:00"),
        };
        let r = db.app_detail(1, yr).unwrap();
        assert_eq!(r.trend.unit, "month");
        assert_eq!(r.trend.values[3], Some(1800));
        // finished months compare with whole months (each 11 h), the running one with days 1..10 only (1 h each)
        assert_eq!(r.trend.band[0], None, "no 3 earlier months before January");
        assert_eq!(r.trend.band[3].as_ref().unwrap().mid, 3600);
    }

    #[test]
    fn app_detail_week_month_year() {
        let db = db_ab();
        let wk = DetailArgs {
            start: d(2026, 1, 5),
            end: d(2026, 1, 11),
            prev_start: d(2025, 12, 29),
            prev_end: d(2026, 1, 4),
            prev_cut_hour: None,
            now: dt("2026-01-12 09:00:00"),
        };
        let r = db.app_detail(1, wk).unwrap();
        assert_eq!(r.trend.unit, "day");
        assert_eq!(r.trend.values.len(), 7);
        assert_eq!(r.trend.values[5], Some(7200));
        assert_eq!(r.period.prev, 3600);
        assert!(r.period.usual.is_none());
        assert_eq!(r.gantt.rows.len(), 7);
        assert!(r.lanes.is_empty());
        assert_eq!(r.share.len(), 12);
        assert_eq!(r.share.last().unwrap().from, "2026-01-05");
        assert_eq!(r.share.last().unwrap().secs, 3 * 3600 + 7200);
        assert_eq!(r.share.last().unwrap().all, 3 * 3600 + 7200, "all apps, each hour capped at 1 h");
        assert!(r.share.last().unwrap().in_period);
        assert_eq!(r.share[10].secs, 3600);
        let yr = DetailArgs { start: d(2026, 1, 1), end: d(2026, 12, 31), prev_start: d(2025, 1, 1), prev_end: d(2025, 12, 31), ..wk };
        let r = db.app_detail(1, yr).unwrap();
        assert_eq!(r.trend.unit, "month");
        assert_eq!(r.trend.keys.len(), 12);
        assert_eq!(r.trend.values[0], Some(6 * 3600));
        assert_eq!(r.trend.values[1], None, "future month");
        assert_eq!(r.gantt.rows.len(), 1);
        assert_eq!(r.gantt.rows[0].hours[4], 5 * 3600);
        assert_eq!(r.share.len(), 1);
        // live today, cut at the current hour
        let r = db.app_detail(1, day_args(d(2026, 1, 10), "2026-01-10 10:30:00")).unwrap();
        assert!(r.period.live);
        assert_eq!(r.trend.values[11], None);
        assert_eq!(r.period.usual, Some(3600));
        assert!(db.app_detail(99, wk).is_err());
    }

    #[test]
    fn browser_inside_and_site_detail() {
        let db = Db::open_in_memory().unwrap();
        db.ensure_app("chrome", "Google Chrome", r"C:\chrome.exe", "").unwrap();
        db.ensure_app("msedge", "Microsoft Edge", r"C:\msedge.exe", "").unwrap();
        rec(&db, "chrome", 3600, "2026-01-10 10:00:00");
        rec(&db, "chrome", 1800, "2026-01-10 11:00:00");
        rec(&db, "msedge", 600, "2026-01-10 11:30:00");
        let w = |u: &str, t: &str, s: i64, at: &str| db.record_web_duration(u, t, s, dt(at)).unwrap();
        w("https://www.bilibili.com/video/BV1", "视频一_哔哩哔哩_bilibili", 1500, "2026-01-10 10:00:00");
        w("https://t.bilibili.com/1", "动态首页-哔哩哔哩", 600, "2026-01-10 10:30:00");
        w("https://github.com/x", "x", 900, "2026-01-10 10:40:00");
        w("https://github.com/x", "x", 900, "2026-01-10 11:00:00");
        w("https://www.bilibili.com/video/BV1", "视频一_哔哩哔哩_bilibili", 300, "2025-12-01 10:00:00");
        let a = day_args(d(2026, 1, 10), "2026-01-12 09:00:00");
        let r = db.app_detail(1, a).unwrap();
        assert!(r.browser);
        assert_eq!(r.lane_kind, "site");
        let i = r.inside.unwrap();
        assert_eq!(i.browser_secs, 5400);
        assert_eq!(i.web_secs, 1500 + 600 + 900, "11:00 has two browsers → not counted");
        assert_eq!(i.sites[0].id, 1, "bilibili group (www root) first");
        assert_eq!(i.sites[0].secs, 2100);
        assert_eq!(r.lanes[10].as_ref().unwrap().id, 1);
        assert!(r.share.is_empty());
        // site page: www.bilibili.com is the root → t.bilibili.com is included
        let s = db.site_detail(1, a).unwrap();
        assert!(s.grouped);
        assert_eq!(s.domain, "bilibili.com");
        assert_eq!(s.members.len(), 2);
        assert_eq!(s.period.total, 2100);
        assert_eq!(s.pages.len(), 2);
        assert_eq!(s.pages[0].title, "视频一");
        assert_eq!(s.pages[0].section, "/video");
        assert_eq!(s.pages[1].section, "@t");
        assert_eq!(s.url_count, 2);
        assert_eq!(s.url_count_all, 2);
        assert_eq!(s.sections.iter().map(|x| x.label.as_str()).collect::<Vec<_>>(), ["视频", "动态"]);
        let p = s.new_old.last().unwrap();
        assert_eq!(p.key, "period");
        assert_eq!((p.new_secs, p.old_secs, p.new_urls, p.old_urls), (600, 1500, 1, 1));
        assert_eq!(s.new_old.len(), 10);
        assert_eq!(s.url_bins.bins[3].count, 1, "BV1 25 min");
        assert_eq!(s.url_bins.bins[2].count, 1, "动态 10 min");
        assert_eq!(s.browsers[0], BrowserShare { app_id: 1, secs: 2100 });
        assert_eq!(s.co.rows[0].id, 3, "github");
        assert_eq!(s.data_end, "2026-01-10 11");
        assert_eq!(s.facts.days, 2);
        assert_eq!(s.daily.len(), 41);
        // a sub-domain site alone
        let t = db.site_detail(2, a).unwrap();
        assert!(!t.grouped);
        assert_eq!(t.period.total, 600);
        assert_eq!(t.co.rows.iter().map(|r| r.id).collect::<Vec<_>>(), [1, 3], "its own root counts as another site");
    }

    /// Real-data timing / cross-check: `TAI_DETAIL_DB=<copy of data.db> cargo test -p tai-core detail::tests::real -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real() {
        let Ok(p) = std::env::var("TAI_DETAIL_DB") else { return };
        let db = Db::open(std::path::Path::new(&p)).unwrap();
        let now = std::env::var("TAI_DETAIL_NOW").unwrap_or("2026-12-18 13:24:00".into());
        let now = dt(&now);
        let day = d(2026, 12, 13);
        let a = DetailArgs { start: day, end: day, prev_start: d(2026, 12, 12), prev_end: d(2026, 12, 12), prev_cut_hour: None, now };
        let wk = DetailArgs { start: d(2026, 12, 14), end: d(2026, 12, 20), prev_start: d(2026, 12, 7), prev_end: d(2026, 12, 13), prev_cut_hour: Some(14), now };
        let yr = DetailArgs { start: d(2026, 1, 1), end: d(2026, 12, 31), prev_start: d(2025, 1, 1), prev_end: d(2025, 12, 31), prev_cut_hour: None, now };
        for (name, args) in [("day", a), ("week", wk), ("year", yr)] {
            let t = std::time::Instant::now();
            let r = db.app_detail(7, args).unwrap();
            println!("chrome {name}: {:?} total {} usual {:?} rank {:?}/{}", t.elapsed(), r.period.total, r.period.usual, r.period.rank, r.period.ranked);
            if name == "day" {
                println!("  facts {:?}", r.facts);
                println!("  values {:?}", r.trend.values);
                println!("  band mids {:?}", r.trend.band.iter().map(|b| b.map(|b| b.mid)).collect::<Vec<_>>());
                println!("  runs {:?}", r.runs.bins);
                println!("  gantt usual {:?}-{:?} {}..{}", r.gantt.usual_start, r.gantt.usual_end, r.gantt.from, r.gantt.to);
                println!("  co {} light {} {:?}", r.co.hours, r.co.light, r.co.rows.iter().take(5).collect::<Vec<_>>());
                let i = r.inside.as_ref().unwrap();
                println!("  inside {} {} {:?}", i.browser_secs, i.web_secs, i.sites.iter().take(4).collect::<Vec<_>>());
                println!("  json {} bytes", serde_json::to_string(&r).unwrap().len());
            }
            let t = std::time::Instant::now();
            let s = db.site_detail(36, args).unwrap();
            println!("bili {name}: {:?} total {} usual {:?} rank {:?}/{} pages {} urls {}", t.elapsed(), s.period.total, s.period.usual, s.period.rank, s.period.ranked, s.pages.len(), s.url_count);
            if name == "day" {
                println!("  facts {:?}", s.facts);
                println!("  members {} urlsAll {} newold {:?}", s.members.len(), s.url_count_all, s.new_old.iter().map(|c| (c.key.clone(), c.new_secs, c.old_secs)).collect::<Vec<_>>());
                println!("  bins {:?} ref {}", s.url_bins.bins, s.url_bins.ref_from);
                println!("  co {:?}", s.co.rows.iter().take(5).collect::<Vec<_>>());
                println!("  browsers {:?}", s.browsers);
                println!("  sections {:?}", s.sections.iter().take(5).collect::<Vec<_>>());
                println!("  json {} bytes", serde_json::to_string(&s).unwrap().len());
            }
        }
        let t = std::time::Instant::now();
        let e = db.app_detail(43, wk);
        println!("app 43 week: {:?} light {:?}", t.elapsed(), e.map(|r| (r.light, r.hours_all.len())).ok());
    }
}
