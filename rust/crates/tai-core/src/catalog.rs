//! Apps page (design 14): the all-time catalogue of apps / sites plus the data behind its four charts.
//!
//! Frontend contract: `app/src/lib/catalog.ts` + `app/src/lib/api.ts`. Dates are inclusive local
//! `yyyy-MM-dd`; durations are seconds. App hour rows are merged and capped like [`merged_hours`],
//! site hour rows are summed per `(SiteId, LogTime)` and capped at one hour (the writer's own cap,
//! re-applied because legacy C# databases hold duplicate rows). The background / local rules live in
//! [`crate::filter`] so the list and every chart agree.

use std::collections::{HashMap, HashSet};

use anyhow::{anyhow, Result};
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, Timelike};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::db::{fmt_dt, parse_dt, Db};
use crate::filter::{is_background_app, is_local_site, Filter};
use crate::models::{App, WebSite};
use crate::store::{merged_days, merged_hours, row_app, ALL_HI, ALL_LO, DAY_CAP, HOUR_CAP};
use crate::web::{row_site, SITE_COLS};

/// A gap between two active days at least this long is drawn as "停了 N 天".
pub const LIFELINE_GAP_DAYS: i64 = 45;
/// "很久没用" = last active day more than this many days before the period end.
pub const STALE_DAYS: i64 = 60;

// ------------------------------------------------------------------ types

/// What a catalogue / chart call is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    App,
    Site,
}

impl Kind {
    pub fn parse(s: &str) -> Result<Self> {
        match s {
            "app" => Ok(Kind::App),
            "site" => Ok(Kind::Site),
            _ => Err(anyhow!("bad kind: {s}")),
        }
    }
}

/// One app in the all-time list.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CatalogRow {
    /// `app.total_time` = `total`.
    pub app: App,
    /// `yyyy-MM-dd` of the first / last day with time > 0.
    pub first_day: String,
    pub last_day: String,
    /// `yyyy-MM-dd HH:mm`: start of the last hour row + its (capped) seconds.
    pub last_used: String,
    /// Distinct days with time > 0.
    pub days: i64,
    /// All-time seconds.
    pub total: i64,
    /// Seconds in `[start, end]`.
    pub period: i64,
    /// Seconds in `[prev_start, prev_end]`, the last day cut at `prev_cut_hour` when given.
    pub prev: i64,
    /// 后台程序 (design 14 §7.5).
    pub background: bool,
    /// Matched by the user's ignore list.
    pub ignored: bool,
}

/// One site in the all-time list.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SiteCatalogRow {
    /// `site.duration` = `total`.
    pub site: WebSite,
    pub first_day: String,
    pub last_day: String,
    pub last_used: String,
    pub days: i64,
    pub total: i64,
    pub period: i64,
    pub prev: i64,
    /// 本机地址: localhost, IP literals, browser-internal pages.
    pub local: bool,
    pub ignored: bool,
    /// Title of the site's most-visited page (all time, by seconds; the first non-empty of its top 3
    /// pages); "" when none has a title. The list shows it as the row's main text (design 14 §13).
    #[serde(default)]
    pub top_title: String,
}

/// 明细 feed (design 14 §13): one app's seconds in one clock hour.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppHourCell {
    /// `yyyy-MM-dd HH:00` (start of the clock hour).
    pub hour: String,
    pub id: i64,
    /// Merged seconds in that hour, capped at 3600; always >= 1.
    pub seconds: i64,
}

/// Row visuals for the visible list rows.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Spark {
    pub id: i64,
    /// 30 values: seconds per day, oldest first, the last one = `end`.
    pub d30: Vec<i64>,
    /// 24 values: seconds per hour of day, all time up to `end`.
    pub hours: Vec<i64>,
}

/// Per-item hour-of-day profile over a window (ridgeline).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HourProfileRow {
    pub id: i64,
    /// 24 values: seconds at that hour summed over the window, divided by `HourProfiles::days`.
    pub hours: Vec<f64>,
    /// Seconds in the window.
    pub total: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HourProfiles {
    /// Recorded days in the window (days with any data of this kind) — the divisor; `total / days` = 平均/天.
    pub days: i64,
    /// Same order as the requested ids.
    pub rows: Vec<HourProfileRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CoNode {
    pub id: i64,
    /// Clock hours in the window where this item had >= `min_secs`.
    pub hours: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app: Option<App>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub site: Option<WebSite>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CoPair {
    /// Node ids; `a` comes before `b` in `CoUse::nodes`.
    pub a: i64,
    pub b: i64,
    /// Clock hours in the window where both had >= `min_secs`.
    pub hours: i64,
    /// The same, inside the sub-range (the selected period).
    pub hours_in: i64,
}

/// 常一起用的 (design 14 §4).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CoUse {
    /// Top `top` items by qualifying hours, most first.
    pub nodes: Vec<CoNode>,
    /// Every node pair with >= 1 shared hour, most first (ties: node order).
    pub pairs: Vec<CoPair>,
    /// Clock hours where any (non-hidden) item qualified.
    pub active_hours: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Gap {
    /// Last active day before the gap / first active day after it.
    pub from: String,
    pub to: String,
    /// `to - from` in days (>= 45).
    pub days: i64,
}

/// 从哪天开始用的: one row (data up to `end` only).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Lifeline {
    pub id: i64,
    pub first: String,
    pub last: String,
    pub days: i64,
    pub total: i64,
    /// Seconds per calendar month from `Lifelines::month0` to the month of `end` (inclusive).
    pub months: Vec<i64>,
    pub gaps: Vec<Gap>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app: Option<App>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub site: Option<WebSite>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Lifelines {
    /// `yyyy-MM` of the first recorded month of this kind (the x axis start); "" when there is no data.
    pub month0: String,
    /// Requested ids that have data up to `end`, in request order.
    pub rows: Vec<Lifeline>,
}

// ------------------------------------------------------------------ helpers

pub(crate) fn ds(d: NaiveDate) -> String {
    fmt_dt(d.and_hms_opt(0, 0, 0).expect("midnight"))
}

pub(crate) fn de(d: NaiveDate) -> String {
    fmt_dt(d.and_hms_opt(23, 59, 59).expect("end of day"))
}

pub(crate) fn ymd(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

/// `yyyy-MM-dd` prefix of a stored date-time (fast path) or a parsed one.
pub(crate) fn day_of(s: &str) -> Option<NaiveDate> {
    s.get(..10)
        .and_then(|p| NaiveDate::parse_from_str(p, "%Y-%m-%d").ok())
        .or_else(|| parse_dt(s).map(|t| t.date()))
}

/// Above this many ids `catalog_sparks` scans without an `IN (...)` list.
const SPARK_IN_MAX: usize = 400;

pub(crate) fn id_list(ids: &[i64]) -> String {
    ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
}

/// `last hour + seconds` as `yyyy-MM-dd HH:mm`.
pub(crate) fn last_used_of(hour: NaiveDateTime, secs: i64) -> String {
    (hour + Duration::seconds(secs.clamp(0, HOUR_CAP))).format("%Y-%m-%d %H:%M").to_string()
}

/// Upper bound (inclusive) of a previous range whose last day is cut at `cut` (hours `< cut` kept).
/// `None` = the whole last day; `Some(0)` drops the last day.
fn prev_bounds(pe: NaiveDate, cut: Option<u32>) -> Option<String> {
    match cut {
        None => Some(de(pe)),
        Some(0) => (pe - Duration::days(1)).and_hms_opt(23, 59, 59).map(fmt_dt),
        Some(h) => pe.and_hms_opt(h.min(24).saturating_sub(1).min(23), 59, 59).map(fmt_dt),
    }
}

pub(crate) fn months_between(m0: NaiveDate, end: NaiveDate) -> usize {
    let n = (end.year() - m0.year()) * 12 + end.month() as i32 - m0.month() as i32 + 1;
    n.max(0) as usize
}

pub(crate) fn month_index(m0: NaiveDate, d: NaiveDate) -> i64 {
    ((d.year() - m0.year()) * 12 + d.month() as i32 - m0.month() as i32) as i64
}

/// `(SiteId, hour, capped seconds)` for `SiteId <> 0` in `[lo, hi]`, optionally restricted to `ids`.
pub(crate) fn site_hours(c: &Connection, lo: &str, hi: &str, ids: Option<&[i64]>) -> Result<Vec<(i64, NaiveDateTime, i64)>> {
    let only = match ids {
        Some(v) => format!("AND SiteId IN ({})", id_list(v)),
        None => "AND SiteId <> 0".into(),
    };
    let mut s = c.prepare(&format!(
        "SELECT SiteId, LogTime, MIN(SUM(COALESCE(Duration,0)), {HOUR_CAP}) FROM WebBrowseLogModels
         WHERE LogTime >= ?1 AND LogTime <= ?2 {only} GROUP BY SiteId, LogTime"
    ))?;
    let mut rows = s.query(params![lo, hi])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        let t: Option<String> = r.get(1)?;
        if let Some(t) = t.as_deref().and_then(parse_dt) {
            out.push((r.get(0)?, t, r.get::<_, Option<i64>>(2)?.unwrap_or(0)));
        }
    }
    Ok(out)
}

/// `(AppModelID, hour, merged seconds)` for real apps in `[lo, hi]`, optionally restricted to `ids`.
pub(crate) fn app_hours(c: &Connection, lo: &str, hi: &str, ids: Option<&[i64]>) -> Result<Vec<(i64, NaiveDateTime, i64)>> {
    let only = match ids {
        Some(v) => format!("AND AppModelID IN ({}) AND AppModelID <> 0", id_list(v)),
        None => "AND AppModelID <> 0".into(),
    };
    let mut s = c.prepare(&merged_hours(&only))?;
    let mut rows = s.query(params![lo, hi])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        let t: Option<String> = r.get(0)?;
        if let Some(t) = t.as_deref().and_then(parse_dt) {
            out.push((r.get(1)?, t, r.get::<_, Option<i64>>(2)?.unwrap_or(0)));
        }
    }
    Ok(out)
}

fn hour_rows(c: &Connection, kind: Kind, lo: &str, hi: &str, ids: Option<&[i64]>) -> Result<Vec<(i64, NaiveDateTime, i64)>> {
    match kind {
        Kind::App => app_hours(c, lo, hi, ids),
        Kind::Site => site_hours(c, lo, hi, ids),
    }
}

/// `(id, day, seconds)` per active day (> 0 s) up to `hi`, optionally restricted to `ids`.
fn day_rows(c: &Connection, kind: Kind, lo: &str, hi: &str, ids: Option<&[i64]>) -> Result<Vec<(i64, NaiveDate, i64)>> {
    let mut out = Vec::new();
    match kind {
        Kind::App => {
            let only = match ids {
                Some(v) => format!("AND AppModelID IN ({})", id_list(v)),
                None => String::new(),
            };
            let mut s = c.prepare(&format!(
                "SELECT AppModelID, Date, Time FROM ({}) WHERE Time > 0",
                merged_days(&format!("AND AppModelID <> 0 AND Time > 0 {only}"))
            ))?;
            let mut rows = s.query(params![lo, hi])?;
            let mut acc: HashMap<(i64, NaiveDate), i64> = HashMap::new();
            while let Some(r) = rows.next()? {
                let t: Option<String> = r.get(1)?;
                if let Some(d) = t.as_deref().and_then(day_of) {
                    *acc.entry((r.get(0)?, d)).or_default() += r.get::<_, Option<i64>>(2)?.unwrap_or(0);
                }
            }
            out.extend(acc.into_iter().map(|((id, d), v)| (id, d, v)));
        }
        Kind::Site => {
            let mut acc: HashMap<(i64, NaiveDate), i64> = HashMap::new();
            for (id, t, v) in site_hours(c, lo, hi, ids)? {
                if v > 0 {
                    *acc.entry((id, t.date())).or_default() += v;
                }
            }
            out.extend(acc.into_iter().map(|((id, d), v)| (id, d, v)));
        }
    }
    Ok(out)
}

/// All-time totals for every app (no row for apps without logs).
pub(crate) fn app_totals(c: &Connection) -> Result<HashMap<i64, i64>> {
    let mut s = c.prepare(&format!("SELECT AppModelID, SUM(Time) FROM ({}) GROUP BY AppModelID", merged_days("AND AppModelID <> 0")))?;
    let v = s
        .query_map(params![ALL_LO, ALL_HI], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?.unwrap_or(0))))?
        .collect::<rusqlite::Result<HashMap<_, _>>>()?;
    Ok(v)
}

/// Items hidden from the charts by default: background apps (§7.5) or local sites.
fn hidden_ids(c: &Connection, kind: Kind) -> Result<HashSet<i64>> {
    let mut out = HashSet::new();
    match kind {
        Kind::App => {
            let totals = app_totals(c)?;
            let mut s = c.prepare("SELECT ID, Name, Description FROM AppModels")?;
            let mut rows = s.query([])?;
            while let Some(r) = rows.next()? {
                let id: i64 = r.get(0)?;
                let name = r.get::<_, Option<String>>(1)?.unwrap_or_default();
                let desc = r.get::<_, Option<String>>(2)?.unwrap_or_default();
                if is_background_app(&name, &desc, totals.get(&id).copied().unwrap_or(0)) {
                    out.insert(id);
                }
            }
        }
        Kind::Site => {
            let mut s = c.prepare("SELECT ID, Domain FROM WebSiteModels")?;
            let mut rows = s.query([])?;
            while let Some(r) = rows.next()? {
                if is_local_site(&r.get::<_, Option<String>>(1)?.unwrap_or_default()) {
                    out.insert(r.get(0)?);
                }
            }
        }
    }
    Ok(out)
}

fn apps_of(c: &Connection, ids: &[i64]) -> Result<HashMap<i64, App>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let totals = app_totals(c)?;
    let mut s = c.prepare(&format!(
        "SELECT a.ID, a.Name, a.Alias, a.Description, a.File, a.CategoryID, a.IconFile, 0 FROM AppModels a WHERE a.ID IN ({})",
        id_list(ids)
    ))?;
    let v = s.query_map([], row_app)?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(v.into_iter()
        .map(|mut a| {
            a.total_time = totals.get(&a.id).copied().unwrap_or(0);
            (a.id, a)
        })
        .collect())
}

pub(crate) fn sites_of(c: &Connection, ids: &[i64]) -> Result<HashMap<i64, WebSite>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let mut s = c.prepare(&format!("SELECT {SITE_COLS} FROM WebSiteModels s WHERE s.ID IN ({})", id_list(ids)))?;
    let v = s.query_map([], row_site)?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(v.into_iter().map(|s| (s.id, s)).collect())
}

/// Shared per-item accumulator for the catalogue.
#[derive(Default)]
struct Acc {
    first: Option<NaiveDate>,
    last: Option<NaiveDate>,
    days: i64,
    total: i64,
    period: i64,
    prev: i64,
    last_hour: Option<(NaiveDateTime, i64)>,
}

/// Range bounds of one site-catalogue pass (stored date-time strings, compared as text).
struct SiteBounds<'a> {
    p_lo: &'a str,
    p_hi: &'a str,
    q_lo: &'a str,
    q_hi: Option<&'a str>,
}

/// One `(site, clock hour)` of the site-catalogue pass: `secs` = the hour's summed seconds (capped here).
/// Rows arrive ordered by `(site, time)`; `cur` tracks the last `(site, day)` to count active days.
fn site_hour(acc: &mut HashMap<i64, Acc>, cur: &mut (i64, Option<NaiveDate>), b: &SiteBounds, id: i64, ts: &str, secs: i64) {
    let Some(t) = parse_dt(ts) else { return };
    let v = secs.min(HOUR_CAP);
    let a = acc.entry(id).or_default();
    let d = t.date();
    a.first = Some(a.first.map_or(d, |x| x.min(d)));
    a.last = Some(a.last.map_or(d, |x| x.max(d)));
    if a.last_hour.is_none_or(|(h, _)| t > h) {
        a.last_hour = Some((t, v));
    }
    if v > 0 {
        a.total += v;
        if *cur != (id, Some(d)) {
            *cur = (id, Some(d));
            a.days += 1;
        }
        if ts >= b.p_lo && ts <= b.p_hi {
            a.period += v;
        }
        if let Some(hi) = b.q_hi {
            if ts >= b.q_lo && ts <= hi {
                a.prev += v;
            }
        }
    }
}

/// Up to 3 page ids of one site, most seconds first; `pages` = `(page, seconds > 0)` rows (reordered here).
fn top_urls(pages: &mut [(i64, i64)]) -> Vec<i64> {
    pages.sort_unstable_by_key(|p| p.0);
    let mut sums: Vec<(i64, i64)> = Vec::new();
    for &(u, v) in pages.iter() {
        match sums.last_mut() {
            Some(l) if l.0 == u => l.1 += v,
            _ => sums.push((u, v)),
        }
    }
    sums.sort_unstable_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    sums.into_iter().take(3).map(|(u, _)| u).collect()
}

// ------------------------------------------------------------------ queries

impl Db {
    /// Every app with any time recorded (all time), with its period / previous-period seconds.
    /// `prev_cut_hour` (live periods): only hours `< cut` of `prev_end` count. `filter` sets `ignored`.
    pub fn app_catalog(
        &self,
        start: NaiveDate,
        end: NaiveDate,
        prev_start: NaiveDate,
        prev_end: NaiveDate,
        prev_cut_hour: Option<u32>,
        filter: Option<&Filter>,
    ) -> Result<Vec<CatalogRow>> {
        self.app_catalog_on(&self.conn(), (start, end), (prev_start, prev_end), prev_cut_hour, filter)
    }

    pub(crate) fn app_catalog_on(
        &self,
        c: &Connection,
        (start, end): (NaiveDate, NaiveDate),
        (prev_start, prev_end): (NaiveDate, NaiveDate),
        prev_cut_hour: Option<u32>,
        filter: Option<&Filter>,
    ) -> Result<Vec<CatalogRow>> {
        let mut acc: HashMap<i64, Acc> = HashMap::new();
        // All-time: one pass over the (AppModelID, Date, Time) covering index.
        {
            let mut s = c.prepare(&format!(
                "SELECT AppModelID, MIN(Date), MAX(Date), COUNT(DISTINCT substr(Date,1,10)), SUM(Time)
                 FROM ({}) WHERE Time > 0 GROUP BY AppModelID",
                merged_days("AND AppModelID <> 0 AND Time > 0")
            ))?;
            let mut rows = s.query(params![ALL_LO, ALL_HI])?;
            while let Some(r) = rows.next()? {
                let first = r.get::<_, Option<String>>(1)?.as_deref().and_then(day_of);
                let last = r.get::<_, Option<String>>(2)?.as_deref().and_then(day_of);
                acc.insert(
                    r.get(0)?,
                    Acc { first, last, days: r.get(3)?, total: r.get::<_, Option<i64>>(4)?.unwrap_or(0), ..Default::default() },
                );
            }
        }
        let range_sum = |lo: &str, hi: &str, f: &mut dyn FnMut(i64, i64)| -> Result<()> {
            let mut s = c.prepare(&format!("SELECT AppModelID, SUM(Time) FROM ({}) GROUP BY AppModelID", merged_days("AND AppModelID <> 0")))?;
            let mut rows = s.query(params![lo, hi])?;
            while let Some(r) = rows.next()? {
                f(r.get(0)?, r.get::<_, Option<i64>>(1)?.unwrap_or(0));
            }
            Ok(())
        };
        if start <= end {
            range_sum(&ds(start), &de(end), &mut |id, v| {
                if let Some(a) = acc.get_mut(&id) {
                    a.period += v;
                }
            })?;
        }
        if prev_start <= prev_end {
            match prev_cut_hour {
                None => range_sum(&ds(prev_start), &de(prev_end), &mut |id, v| {
                    if let Some(a) = acc.get_mut(&id) {
                        a.prev += v;
                    }
                })?,
                Some(cut) => {
                    if prev_start < prev_end {
                        range_sum(&ds(prev_start), &de(prev_end - Duration::days(1)), &mut |id, v| {
                            if let Some(a) = acc.get_mut(&id) {
                                a.prev += v;
                            }
                        })?;
                    }
                    if cut > 0 {
                        let hi = prev_bounds(prev_end, Some(cut)).expect("valid bound");
                        for (id, _, v) in app_hours(c, &ds(prev_end), &hi, None)? {
                            if let Some(a) = acc.get_mut(&id) {
                                a.prev += v;
                            }
                        }
                    }
                }
            }
        }
        // Last used: the newest hour row per app and its merged seconds.
        {
            let mut s = c.prepare(&format!(
                "SELECT h.AppModelID, h.DataTime, MIN(SUM(COALESCE(h.Time,0)), {HOUR_CAP}) FROM HoursLogModels h
                 JOIN (SELECT AppModelID, MAX(DataTime) t FROM HoursLogModels WHERE AppModelID <> 0 GROUP BY AppModelID) m
                   ON h.AppModelID = m.AppModelID AND h.DataTime = m.t
                 GROUP BY h.AppModelID"
            ))?;
            let mut rows = s.query([])?;
            while let Some(r) = rows.next()? {
                let id: i64 = r.get(0)?;
                let t = r.get::<_, Option<String>>(1)?.as_deref().and_then(parse_dt);
                if let (Some(a), Some(t)) = (acc.get_mut(&id), t) {
                    a.last_hour = Some((t, r.get::<_, Option<i64>>(2)?.unwrap_or(0)));
                }
            }
        }
        let mut s = c.prepare("SELECT ID, Name, Alias, Description, File, CategoryID, IconFile, 0 FROM AppModels")?;
        let apps = s.query_map([], row_app)?.collect::<rusqlite::Result<Vec<_>>>()?;
        let mut out = Vec::with_capacity(acc.len());
        for mut app in apps {
            let Some(a) = acc.remove(&app.id) else { continue };
            let (Some(first), Some(last)) = (a.first, a.last) else { continue };
            app.total_time = a.total;
            let last_used = match a.last_hour {
                // A last hour row older than the last daily row (legacy data) is ignored.
                Some((t, secs)) if t.date() >= last => last_used_of(t, secs),
                _ => format!("{} 00:00", ymd(last)),
            };
            out.push(CatalogRow {
                background: is_background_app(&app.name, &app.description, a.total),
                ignored: filter.is_some_and(|f| f.is_app_ignored(&app.name, &app.file)),
                app,
                first_day: ymd(first),
                last_day: ymd(last),
                last_used,
                days: a.days,
                total: a.total,
                period: a.period,
                prev: a.prev,
            });
        }
        out.sort_by(|a, b| b.last_used.cmp(&a.last_used).then(a.app.id.cmp(&b.app.id)));
        Ok(out)
    }

    /// Every site with any browse row (all time); same fields as [`Db::app_catalog`] plus `local`.
    /// One pass over the `(SiteId, LogTime, Duration)` covering index, hours capped at 3600 s.
    pub fn site_catalog(
        &self,
        start: NaiveDate,
        end: NaiveDate,
        prev_start: NaiveDate,
        prev_end: NaiveDate,
        prev_cut_hour: Option<u32>,
        filter: Option<&Filter>,
    ) -> Result<Vec<SiteCatalogRow>> {
        let c = self.conn();
        let (p_lo, p_hi) = (ds(start), de(end));
        let q_lo = ds(prev_start);
        let q_hi = if prev_start <= prev_end { prev_bounds(prev_end, prev_cut_hour) } else { None };
        let b = SiteBounds { p_lo: &p_lo, p_hi: &p_hi, q_lo: &q_lo, q_hi: q_hi.as_deref() };
        let mut acc: HashMap<i64, Acc> = HashMap::new();
        let mut cur: (i64, Option<NaiveDate>) = (0, None);
        // Top pages of each site (all time, by seconds), for the site's best title.
        let mut tops: HashMap<i64, Vec<i64>> = HashMap::new();
        {
            // Raw rows in (site, time) order straight off the (SiteId, LogTime, Duration, UrlId) covering index;
            // the hour sums are formed here so the same pass also yields seconds per page.
            let mut s = c.prepare(
                "SELECT SiteId, LogTime, COALESCE(Duration,0), UrlId FROM WebBrowseLogModels
                 WHERE SiteId <> 0 ORDER BY SiteId, LogTime",
            )?;
            let mut rows = s.query([])?;
            let mut hour: Option<(i64, String, i64)> = None;
            // (page, seconds) rows of the current site (rows are grouped by site).
            let mut pages: Vec<(i64, i64)> = Vec::new();
            let mut page_site = 0i64;
            while let Some(r) = rows.next()? {
                let id: i64 = r.get(0)?;
                let ts = match r.get_ref(1)? {
                    rusqlite::types::ValueRef::Text(t) => std::str::from_utf8(t).unwrap_or(""),
                    _ => continue,
                };
                let v: i64 = r.get::<_, Option<i64>>(2)?.unwrap_or(0);
                if id != page_site {
                    if !pages.is_empty() {
                        tops.insert(page_site, top_urls(&mut pages));
                        pages.clear();
                    }
                    page_site = id;
                }
                if let (Some(u), true) = (r.get::<_, Option<i64>>(3)?, v > 0) {
                    pages.push((u, v));
                }
                match &mut hour {
                    Some((hid, hts, hv)) if *hid == id && hts.as_str() == ts => *hv += v,
                    _ => {
                        if let Some((hid, hts, hv)) = hour.take() {
                            site_hour(&mut acc, &mut cur, &b, hid, &hts, hv);
                        }
                        hour = Some((id, ts.to_string(), v));
                    }
                }
            }
            if let Some((hid, hts, hv)) = hour {
                site_hour(&mut acc, &mut cur, &b, hid, &hts, hv);
            }
            if !pages.is_empty() {
                tops.insert(page_site, top_urls(&mut pages));
            }
        }
        // Best title per site: the first of its top pages with a non-empty title. Round k looks up the k-th
        // page of the sites still without a title (round 1 settles ~97 %), in chunked `IN` lists.
        let mut titles: HashMap<i64, String> = HashMap::with_capacity(tops.len());
        for k in 0..3 {
            let want: Vec<(i64, i64)> =
                tops.iter().filter(|(s, _)| !titles.contains_key(s)).filter_map(|(&s, u)| u.get(k).map(|&u| (u, s))).collect();
            let site_of: HashMap<i64, Vec<i64>> = want.iter().fold(HashMap::new(), |mut m, &(u, s)| {
                m.entry(u).or_insert_with(Vec::new).push(s);
                m
            });
            let ids: Vec<i64> = site_of.keys().copied().collect();
            for chunk in ids.chunks(900) {
                let mut s = c.prepare(&format!("SELECT ID, Title FROM WebUrlModels WHERE ID IN ({})", id_list(chunk)))?;
                let mut rows = s.query([])?;
                while let Some(r) = rows.next()? {
                    let t = r.get::<_, Option<String>>(1)?.unwrap_or_default();
                    let t = t.trim();
                    if t.is_empty() {
                        continue;
                    }
                    for &site in site_of.get(&r.get::<_, i64>(0)?).into_iter().flatten() {
                        titles.insert(site, t.to_string());
                    }
                }
            }
        }
        let mut s = c.prepare(&format!("SELECT {SITE_COLS} FROM WebSiteModels s"))?;
        let sites = s.query_map([], row_site)?.collect::<rusqlite::Result<Vec<_>>>()?;
        let mut out = Vec::with_capacity(acc.len());
        for mut site in sites {
            let Some(a) = acc.remove(&site.id) else { continue };
            let (Some(first), Some(last), Some((lh, lv))) = (a.first, a.last, a.last_hour) else { continue };
            site.duration = a.total;
            let site_id = site.id;
            out.push(SiteCatalogRow {
                local: is_local_site(&site.domain),
                ignored: !site.domain.is_empty() && filter.is_some_and(|f| f.is_url_ignored(&site.domain)),
                site,
                first_day: ymd(first),
                last_day: ymd(last),
                last_used: last_used_of(lh, lv),
                days: a.days,
                total: a.total,
                period: a.period,
                prev: a.prev,
                top_title: titles.remove(&site_id).unwrap_or_default(),
            });
        }
        out.sort_by(|a, b| b.last_used.cmp(&a.last_used).then(a.site.id.cmp(&b.site.id)));
        Ok(out)
    }

    /// 明细 feed (design 14 §13): every `(clock hour, app)` in `[start, end]` with >= 1 s, merged and capped
    /// like [`merged_hours`]; newest hour first, most seconds first inside an hour (ties: id). App info,
    /// category and the background flag come from [`Db::app_catalog`] on the client.
    pub fn app_hour_cells(&self, start: NaiveDate, end: NaiveDate) -> Result<Vec<AppHourCell>> {
        if end < start {
            return Ok(Vec::new());
        }
        let c = self.conn();
        let mut s = c.prepare(&merged_hours("AND AppModelID <> 0"))?;
        let mut rows = s.query(params![ds(start), de(end)])?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            let secs = r.get::<_, Option<i64>>(2)?.unwrap_or(0);
            if secs < 1 {
                continue;
            }
            let Some(t) = r.get::<_, Option<String>>(0)?.as_deref().and_then(parse_dt) else { continue };
            let hour = t.with_minute(0).and_then(|t| t.with_second(0)).unwrap_or(t);
            out.push(AppHourCell { hour: hour.format("%Y-%m-%d %H:00").to_string(), id: r.get(1)?, seconds: secs });
        }
        // Legacy rows may sit at odd minutes inside one hour: fold them into the clock hour.
        out.sort_by(|a, b| b.hour.cmp(&a.hour).then(a.id.cmp(&b.id)));
        out.dedup_by(|b, a| {
            if a.hour == b.hour && a.id == b.id {
                a.seconds = (a.seconds + b.seconds).min(HOUR_CAP);
                true
            } else {
                false
            }
        });
        out.sort_by(|a, b| b.hour.cmp(&a.hour).then(b.seconds.cmp(&a.seconds)).then(a.id.cmp(&b.id)));
        Ok(out)
    }

    /// 30-day bars and the all-time hour profile for a batch of list rows (call per ~40 visible ids).
    /// Unknown ids get all-zero arrays; output order = `ids` order.
    pub fn catalog_sparks(&self, kind: Kind, ids: &[i64], end: NaiveDate) -> Result<Vec<Spark>> {
        let mut map: HashMap<i64, Spark> =
            ids.iter().map(|&id| (id, Spark { id, d30: vec![0; 30], hours: vec![0; 24] })).collect();
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let c = self.conn();
        let d0 = end - Duration::days(29);
        let hi = de(end);
        // a long id list (a whole category page) reads the unfiltered rows once; the map drops the others
        let only = (ids.len() <= SPARK_IN_MAX).then_some(ids);
        for (id, d, v) in day_rows(&c, kind, &ds(d0), &hi, only)? {
            let i = (d - d0).num_days();
            if let (Some(sp), true) = (map.get_mut(&id), (0..30).contains(&i)) {
                sp.d30[i as usize] += v;
            }
        }
        for (id, t, v) in hour_rows(&c, kind, "0000", &hi, only)? {
            if let Some(sp) = map.get_mut(&id) {
                sp.hours[t.hour() as usize] += v;
            }
        }
        Ok(ids.iter().filter_map(|id| map.remove(id)).collect())
    }

    /// Hour-of-day profiles of several items over `[start, end]` (ridgeline). The divisor is the number of
    /// *recorded* days of this kind in the window (days nothing was tracked do not dilute the average).
    pub fn hour_profiles(&self, kind: Kind, ids: &[i64], start: NaiveDate, end: NaiveDate) -> Result<HourProfiles> {
        if ids.is_empty() || end < start {
            return Ok(HourProfiles::default());
        }
        let c = self.conn();
        let (lo, hi) = (ds(start), de(end));
        let days: i64 = match kind {
            Kind::App => c.query_row(
                "SELECT COUNT(DISTINCT substr(Date,1,10)) FROM DailyLogModels WHERE Date >= ?1 AND Date <= ?2 AND AppModelID <> 0 AND Time > 0",
                params![lo, hi],
                |r| r.get(0),
            )?,
            Kind::Site => c.query_row(
                "SELECT COUNT(DISTINCT substr(LogTime,1,10)) FROM WebBrowseLogModels WHERE LogTime >= ?1 AND LogTime <= ?2 AND Duration > 0",
                params![lo, hi],
                |r| r.get(0),
            )?,
        };
        let mut sums: HashMap<i64, ([i64; 24], i64)> = ids.iter().map(|&id| (id, ([0; 24], 0))).collect();
        for (id, t, v) in hour_rows(&c, kind, &lo, &hi, Some(ids))? {
            if let Some(e) = sums.get_mut(&id) {
                e.0[t.hour() as usize] += v;
                e.1 += v;
            }
        }
        let div = days.max(1) as f64;
        let rows = ids
            .iter()
            .filter_map(|id| {
                let (h, total) = sums.remove(id)?;
                Some(HourProfileRow { id: *id, hours: h.iter().map(|&s| s as f64 / div).collect(), total })
            })
            .collect();
        Ok(HourProfiles { days, rows })
    }

    /// 24 values for sites, like [`Db::hour_profile`] for apps: seconds per hour of day summed over the range
    /// divided by its calendar day count. `site_id` None = all sites.
    pub fn web_hour_profile(&self, start: NaiveDate, end: NaiveDate, site_id: Option<i64>) -> Result<Vec<f64>> {
        if end < start {
            return Ok(vec![0.0; 24]);
        }
        let days = (end - start).num_days() + 1;
        let c = self.conn();
        let ids = site_id.map(|i| vec![i]);
        let mut sums = [0i64; 24];
        for (_, t, v) in site_hours(&c, &ds(start), &de(end), ids.as_deref())? {
            sums[t.hour() as usize] += v;
        }
        Ok(sums.iter().map(|&s| s as f64 / days as f64).collect())
    }

    /// 常一起用的: per clock hour the items with >= `min_secs`; nodes = the `top` items with the most such hours,
    /// pairs = shared hours of every node pair (and inside `[sub_start, sub_end]`). `include_hidden` = false drops
    /// background apps / local sites (the list's default).
    #[allow(clippy::too_many_arguments)]
    pub fn co_use(
        &self,
        kind: Kind,
        start: NaiveDate,
        end: NaiveDate,
        sub_start: NaiveDate,
        sub_end: NaiveDate,
        min_secs: i64,
        top: usize,
        include_hidden: bool,
    ) -> Result<CoUse> {
        if end < start || top == 0 {
            return Ok(CoUse::default());
        }
        let c = self.conn();
        let hidden = if include_hidden { HashSet::new() } else { hidden_ids(&c, kind)? };
        let mut act: HashMap<i64, HashSet<i64>> = HashMap::new();
        let mut any: HashSet<i64> = HashSet::new();
        let base = start.and_hms_opt(0, 0, 0).expect("midnight");
        for (id, t, v) in hour_rows(&c, kind, &ds(start), &de(end), None)? {
            if v < min_secs.max(1) || hidden.contains(&id) {
                continue;
            }
            let k = (t - base).num_hours();
            act.entry(id).or_default().insert(k);
            any.insert(k);
        }
        let mut order: Vec<(i64, usize)> = act.iter().map(|(&id, s)| (id, s.len())).collect();
        order.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        order.truncate(top);
        let (s_lo, s_hi) = ((sub_start - start).num_days() * 24, (sub_end - start).num_days() * 24 + 23);
        let mut pairs = Vec::new();
        for i in 0..order.len() {
            for j in i + 1..order.len() {
                let (a, b) = (&act[&order[i].0], &act[&order[j].0]);
                let both: Vec<i64> = a.intersection(b).copied().collect();
                if !both.is_empty() {
                    pairs.push((
                        i,
                        j,
                        CoPair {
                            a: order[i].0,
                            b: order[j].0,
                            hours: both.len() as i64,
                            hours_in: both.iter().filter(|&&k| k >= s_lo && k <= s_hi).count() as i64,
                        },
                    ));
                }
            }
        }
        pairs.sort_by(|x, y| y.2.hours.cmp(&x.2.hours).then(x.0.cmp(&y.0)).then(x.1.cmp(&y.1)));
        let ids: Vec<i64> = order.iter().map(|o| o.0).collect();
        let (mut apps, mut sites) = match kind {
            Kind::App => (apps_of(&c, &ids)?, HashMap::new()),
            Kind::Site => (HashMap::new(), sites_of(&c, &ids)?),
        };
        Ok(CoUse {
            nodes: order
                .iter()
                .map(|&(id, n)| CoNode { id, hours: n as i64, app: apps.remove(&id), site: sites.remove(&id) })
                .collect(),
            pairs: pairs.into_iter().map(|p| p.2).collect(),
            active_hours: any.len() as i64,
        })
    }

    /// 从哪天开始用的: first / last active day, active days, total, seconds per month and gaps (>= 45 days)
    /// for each id, using data up to `end` only. Ids without data are skipped.
    pub fn lifelines(&self, kind: Kind, ids: &[i64], end: NaiveDate) -> Result<Lifelines> {
        let c = self.conn();
        let month0 = first_month(&c, kind)?;
        let Some(m0) = month0 else { return Ok(Lifelines::default()) };
        if ids.is_empty() {
            return Ok(Lifelines { month0: m0.format("%Y-%m").to_string(), rows: Vec::new() });
        }
        let nm = months_between(m0, end);
        let mut per: HashMap<i64, Vec<(NaiveDate, i64)>> = HashMap::new();
        for (id, d, v) in day_rows(&c, kind, "0000", &de(end), Some(ids))? {
            per.entry(id).or_default().push((d, v));
        }
        let (mut apps, mut sites) = match kind {
            Kind::App => (apps_of(&c, ids)?, HashMap::new()),
            Kind::Site => (HashMap::new(), sites_of(&c, ids)?),
        };
        let mut rows = Vec::new();
        for &id in ids {
            let Some(mut days) = per.remove(&id) else { continue };
            days.sort_unstable();
            let mut months = vec![0i64; nm];
            for &(d, v) in &days {
                let i = month_index(m0, d);
                if i >= 0 && (i as usize) < nm {
                    months[i as usize] += v;
                }
            }
            let gaps = days
                .windows(2)
                .filter_map(|w| {
                    let n = (w[1].0 - w[0].0).num_days();
                    (n >= LIFELINE_GAP_DAYS).then(|| Gap { from: ymd(w[0].0), to: ymd(w[1].0), days: n })
                })
                .collect();
            rows.push(Lifeline {
                id,
                first: ymd(days[0].0),
                last: ymd(days[days.len() - 1].0),
                days: days.len() as i64,
                total: days.iter().map(|x| x.1).sum(),
                months,
                gaps,
                app: apps.remove(&id),
                site: sites.remove(&id),
            });
        }
        Ok(Lifelines { month0: m0.format("%Y-%m").to_string(), rows })
    }

    /// 很久没用 rows of the lifeline chart: items (background apps / local sites excluded) whose last active day
    /// is more than 60 days before `end` and whose total up to `end` is >= `min_total` seconds, biggest first.
    pub fn stopped_items(&self, kind: Kind, end: NaiveDate, min_total: i64, take: usize) -> Result<Lifelines> {
        let ids = {
            let c = self.conn();
            let hidden = hidden_ids(&c, kind)?;
            // (id, last active day, total) up to `end`, aggregated in SQL.
            let sql = match kind {
                Kind::App => format!(
                    "SELECT AppModelID, MAX(Date), SUM(Time) FROM (
                       SELECT Date, AppModelID, MIN(SUM(Time), {DAY_CAP}) Time FROM DailyLogModels
                       WHERE Date <= ?1 AND AppModelID <> 0 AND Time > 0 GROUP BY Date, AppModelID)
                     GROUP BY AppModelID"
                ),
                Kind::Site => format!(
                    "SELECT SiteId, MAX(LogTime), SUM(s) FROM (
                       SELECT SiteId, LogTime, MIN(SUM(COALESCE(Duration,0)), {HOUR_CAP}) s FROM WebBrowseLogModels
                       WHERE LogTime <= ?1 AND SiteId <> 0 GROUP BY SiteId, LogTime HAVING s > 0)
                     GROUP BY SiteId"
                ),
            };
            let mut last: HashMap<i64, (NaiveDate, i64)> = HashMap::new();
            let mut s = c.prepare(&sql)?;
            let mut q = s.query([de(end)])?;
            while let Some(r) = q.next()? {
                if let Some(d) = r.get::<_, Option<String>>(1)?.as_deref().and_then(day_of) {
                    last.insert(r.get(0)?, (d, r.get::<_, Option<i64>>(2)?.unwrap_or(0)));
                }
            }
            let mut v: Vec<(i64, i64)> = last
                .into_iter()
                .filter(|(id, (l, t))| !hidden.contains(id) && (end - *l).num_days() > STALE_DAYS && *t >= min_total)
                .map(|(id, (_, t))| (id, t))
                .collect();
            v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            v.truncate(take);
            v.into_iter().map(|x| x.0).collect::<Vec<_>>()
        };
        self.lifelines(kind, &ids, end)
    }
}

pub(crate) fn first_month(c: &Connection, kind: Kind) -> Result<Option<NaiveDate>> {
    let sql = match kind {
        Kind::App => "SELECT MIN(Date) FROM DailyLogModels WHERE AppModelID <> 0 AND Time > 0",
        Kind::Site => "SELECT MIN(LogTime) FROM WebBrowseLogModels WHERE SiteId <> 0 AND Duration > 0",
    };
    let v: Option<String> = c.query_row(sql, [], |r| r.get(0))?;
    Ok(v.as_deref().and_then(day_of).and_then(|d| d.with_day(1)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Behavior;

    fn dt(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").unwrap()
    }
    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }
    fn rec(db: &Db, app: &str, secs: i64, at: &str) {
        assert!(db.record_app_duration(app, secs, dt(at)).unwrap());
    }

    /// a(1) normal, b(2) "ChromeSetup" (background), c(3) never used, d(4) "Service Host" used 60 h.
    fn db4() -> Db {
        let db = Db::open_in_memory().unwrap();
        db.ensure_app("a", "Editor", r"C:\a.exe", "").unwrap();
        db.ensure_app("ChromeSetup", "", r"C:\b.exe", "").unwrap();
        db.ensure_app("c", "", r"C:\c.exe", "").unwrap();
        db.ensure_app("svc", "Service Host", r"C:\d.exe", "").unwrap();
        rec(&db, "a", 3600, "2025-10-01 10:00:00");
        rec(&db, "a", 600, "2026-01-04 09:00:00");
        rec(&db, "a", 1200, "2026-01-05 09:30:00"); // 09:30-09:50
        rec(&db, "a", 900, "2026-01-05 14:00:00");
        rec(&db, "ChromeSetup", 120, "2026-01-05 10:00:00");
        for i in 0..3 {
            // 60 h in total over three days (20 h each, split across days at midnight).
            rec(&db, "svc", 20 * 3600, &format!("2025-12-0{} 02:00:00", i + 1));
        }
        db
    }

    #[test]
    fn background_rule() {
        assert!(is_background_app("ChromeSetup", "", 0));
        assert!(is_background_app("x", "Microsoft Edge Update", 100));
        assert!(is_background_app("msedgewebview2", "Microsoft Edge WebView2", 49 * 3600));
        assert!(!is_background_app("msedgewebview2", "Microsoft Edge WebView2", 50 * 3600), ">= 50 h is never background");
        assert!(is_background_app("steamwebhelper", "Steam Client WebHelper", 500 * 3600), "always background");
        assert!(!is_background_app("WeChatAppEx", "", 0) && !is_background_app("WeChatAppEx", "WeChatAppEx", 500 * 3600), "mini programs (#161)");
        assert!(!is_background_app("chrome", "Google Chrome", 10));
        // Case-sensitive like the mock: "SERVICE" is not a match, "Service" is.
        assert!(!is_background_app("x", "SERVICE", 10));
        assert!(is_background_app("x", "Some Service", 10));
    }

    #[test]
    fn local_rule() {
        for l in ["", "localhost", "localhost:5173", "127.0.0.1:8080", "192.168.1.2", "10.0.0.1", "124.221.7.201:8888", "chrome-extensionabc", "edge-x", "about:blank", "file", "[::1]:3000"] {
            assert!(is_local_site(l), "{l}");
        }
        for r in ["github.com", "www.bilibili.com", "10.example.com", "1.2.3.example.com", "filecr.com", "data.bilibili.com"] {
            assert!(!is_local_site(r), "{r}");
        }
    }

    #[test]
    fn app_catalog_fields() {
        let db = db4();
        let f = Filter::new(&Behavior { ignore_process_list: vec!["ChromeSetup".into()], ..Default::default() });
        let day = d(2026, 1, 5);
        let rows = db.app_catalog(day, day, d(2026, 1, 4), d(2026, 1, 4), None, Some(&f)).unwrap();
        assert_eq!(rows.len(), 3, "c has no logs");
        let a = rows.iter().find(|r| r.app.name == "a").unwrap();
        assert_eq!((a.first_day.as_str(), a.last_day.as_str()), ("2025-10-01", "2026-01-05"));
        assert_eq!(a.days, 3);
        assert_eq!(a.total, 3600 + 600 + 1200 + 900);
        assert_eq!(a.app.total_time, a.total);
        assert_eq!((a.period, a.prev), (2100, 600));
        assert_eq!(a.last_used, "2026-01-05 14:15");
        assert!(!a.background && !a.ignored);
        let b = rows.iter().find(|r| r.app.name == "ChromeSetup").unwrap();
        assert!(b.background && b.ignored);
        assert_eq!(b.last_used, "2026-01-05 10:02");
        let s = rows.iter().find(|r| r.app.name == "svc").unwrap();
        assert_eq!(s.total, 60 * 3600);
        assert!(!s.background, "60 h > 50 h");
        // Newest first.
        assert_eq!(rows[0].app.name, "a");
        assert_eq!(rows[2].app.name, "svc");
        // Cut previous day at 10:00 -> only 09:xx counts; cut at 0 -> nothing.
        let rows = db.app_catalog(day, day, d(2026, 1, 4), d(2026, 1, 4), Some(10), None).unwrap();
        assert_eq!(rows.iter().find(|r| r.app.name == "a").unwrap().prev, 600);
        let rows = db.app_catalog(day, day, d(2026, 1, 4), d(2026, 1, 4), Some(9), None).unwrap();
        assert_eq!(rows.iter().find(|r| r.app.name == "a").unwrap().prev, 0);
        // Two-day previous range, last day cut at 10: 01-04 whole + 01-05 hours < 10 (1200).
        let rows = db.app_catalog(day, day, d(2026, 1, 4), d(2026, 1, 5), Some(10), None).unwrap();
        assert_eq!(rows.iter().find(|r| r.app.name == "a").unwrap().prev, 600 + 1200);
        // Empty / future period.
        let rows = db.app_catalog(d(2030, 1, 1), d(2030, 1, 1), d(2029, 12, 31), d(2029, 12, 31), None, None).unwrap();
        assert!(rows.iter().all(|r| r.period == 0 && r.prev == 0));
    }

    #[test]
    fn site_catalog_fields() {
        let db = Db::open_in_memory().unwrap();
        db.record_web_duration("https://github.com/a", "A", 600, dt("2026-01-04 09:00:00")).unwrap();
        db.record_web_duration("https://github.com/b", "B", 300, dt("2026-01-05 10:00:00")).unwrap();
        db.record_web_duration("https://github.com/a", "A", 3000, dt("2026-01-05 10:10:00")).unwrap(); // hour sum 3300
        db.record_web_duration("https://github.com/c", "C", 900, dt("2026-01-05 10:20:00")).unwrap(); // capped at 3600
        db.record_web_duration("http://localhost:5173/", "dev", 60, dt("2026-01-05 11:00:00")).unwrap();
        let f = Filter::new(&Behavior { ignore_url_list: vec!["localhost:5173".into()], ..Default::default() });
        let day = d(2026, 1, 5);
        let rows = db.site_catalog(day, day, d(2026, 1, 4), d(2026, 1, 4), None, Some(&f)).unwrap();
        assert_eq!(rows.len(), 2);
        let g = rows.iter().find(|r| r.site.domain == "github.com").unwrap();
        assert_eq!((g.total, g.period, g.prev, g.days), (600 + 3600, 3600, 600, 2));
        assert_eq!(g.site.duration, g.total);
        assert_eq!(g.last_used, "2026-01-05 11:00");
        assert!(!g.local && !g.ignored);
        let l = rows.iter().find(|r| r.site.domain == "localhost:5173").unwrap();
        assert!(l.local && l.ignored);
        assert_eq!(rows[0].site.domain, "localhost:5173", "newest first");
        let rows = db.site_catalog(day, day, d(2026, 1, 4), d(2026, 1, 4), Some(9), None).unwrap();
        assert_eq!(rows.iter().find(|r| r.site.domain == "github.com").unwrap().prev, 0);
        // Best title = the most-visited page (A: 3600 s), not the newest one.
        assert_eq!(rows.iter().find(|r| r.site.domain == "github.com").unwrap().top_title, "A");
        assert_eq!(rows.iter().find(|r| r.site.domain == "localhost:5173").unwrap().top_title, "dev");
    }

    #[test]
    fn app_hour_cells_feed() {
        let db = db4();
        let v = db.app_hour_cells(d(2026, 1, 5), d(2026, 1, 5)).unwrap();
        let got: Vec<(&str, i64, i64)> = v.iter().map(|c| (c.hour.as_str(), c.id, c.seconds)).collect();
        assert_eq!(
            got,
            [("2026-01-05 14:00", 1, 900), ("2026-01-05 10:00", 2, 120), ("2026-01-05 09:00", 1, 1200)],
            "newest hour first"
        );
        assert!(db.app_hour_cells(d(2026, 1, 6), d(2026, 1, 5)).unwrap().is_empty());
    }

    #[test]
    fn sparks_and_profiles() {
        let db = db4();
        let sp = db.catalog_sparks(Kind::App, &[1, 99], d(2026, 1, 5)).unwrap();
        assert_eq!(sp.len(), 2);
        assert_eq!(sp[0].id, 1);
        assert_eq!(sp[0].d30.len(), 30);
        assert_eq!(sp[0].d30[29], 2100);
        assert_eq!(sp[0].d30[28], 600);
        assert_eq!(sp[0].d30.iter().sum::<i64>(), 2700, "2025-10-01 is outside the 30 days");
        assert_eq!(sp[0].hours[10], 3600);
        assert_eq!(sp[0].hours[9], 1800);
        assert_eq!(sp[0].hours[14], 900);
        assert!(sp[1].d30.iter().all(|&v| v == 0));
        // Two recorded days (01-04, 01-05) in a 3-day window.
        let p = db.hour_profiles(Kind::App, &[1], d(2026, 1, 3), d(2026, 1, 5)).unwrap();
        assert_eq!(p.days, 2);
        assert_eq!(p.rows[0].total, 2700);
        assert_eq!(p.rows[0].hours[9], 900.0);
    }

    #[test]
    fn web_profile_matches_site_hours() {
        let db = Db::open_in_memory().unwrap();
        db.record_web_duration("https://github.com/a", "A", 1800, dt("2026-01-05 10:00:00")).unwrap();
        db.record_web_duration("https://docs.rs/x", "X", 600, dt("2026-01-06 10:00:00")).unwrap();
        let p = db.web_hour_profile(d(2026, 1, 5), d(2026, 1, 6), None).unwrap();
        assert_eq!(p[10], 1200.0);
        let p = db.web_hour_profile(d(2026, 1, 5), d(2026, 1, 6), Some(1)).unwrap();
        assert_eq!(p[10], 900.0);
        assert_eq!(db.web_hour_profile(d(2026, 1, 6), d(2026, 1, 5), None).unwrap(), vec![0.0; 24]);
    }

    #[test]
    fn co_use_pairs() {
        let db = Db::open_in_memory().unwrap();
        for n in ["a", "b", "c", "ChromeSetup"] {
            db.ensure_app(n, "", "", "").unwrap();
        }
        // a + b together at 01-05 10h and 01-06 10h; c alone; a + ChromeSetup (hidden) at 11h.
        rec(&db, "a", 600, "2026-01-05 10:00:00");
        rec(&db, "b", 400, "2026-01-05 10:20:00");
        rec(&db, "a", 900, "2026-01-06 10:00:00");
        rec(&db, "b", 900, "2026-01-06 10:30:00");
        rec(&db, "b", 100, "2026-01-06 12:00:00"); // < 5 min: does not count
        rec(&db, "c", 900, "2026-01-06 15:00:00");
        rec(&db, "a", 900, "2026-01-06 11:00:00");
        rec(&db, "ChromeSetup", 900, "2026-01-06 11:20:00");
        let u = db.co_use(Kind::App, d(2026, 1, 5), d(2026, 1, 6), d(2026, 1, 6), d(2026, 1, 6), 300, 8, false).unwrap();
        let ids: Vec<i64> = u.nodes.iter().map(|n| n.id).collect();
        assert_eq!(ids, [1, 2, 3]);
        assert_eq!(u.nodes[0].hours, 3);
        assert_eq!(u.nodes[0].app.as_ref().unwrap().name, "a");
        assert_eq!(u.pairs, vec![CoPair { a: 1, b: 2, hours: 2, hours_in: 1 }]);
        assert_eq!(u.active_hours, 4);
        let u = db.co_use(Kind::App, d(2026, 1, 5), d(2026, 1, 6), d(2026, 1, 6), d(2026, 1, 6), 300, 8, true).unwrap();
        assert_eq!(u.nodes.len(), 4);
        assert_eq!(u.pairs.len(), 2);
        let u = db.co_use(Kind::App, d(2026, 1, 5), d(2026, 1, 6), d(2026, 1, 5), d(2026, 1, 5), 300, 2, false).unwrap();
        assert_eq!(u.nodes.len(), 2);
        assert_eq!(u.pairs[0].hours_in, 1);
        // Sites.
        db.record_web_duration("https://github.com/a", "A", 400, dt("2026-01-05 10:00:00")).unwrap();
        db.record_web_duration("https://docs.rs/x", "X", 400, dt("2026-01-05 10:10:00")).unwrap();
        db.record_web_duration("http://localhost:1/", "L", 400, dt("2026-01-05 10:10:00")).unwrap();
        let u = db.co_use(Kind::Site, d(2026, 1, 5), d(2026, 1, 6), d(2026, 1, 5), d(2026, 1, 5), 180, 8, false).unwrap();
        assert_eq!(u.nodes.len(), 2);
        assert!(u.nodes[0].site.is_some());
        assert_eq!(u.pairs[0].hours, 1);
    }

    #[test]
    fn lifelines_months_gaps_and_stopped() {
        let db = db4();
        let l = db.lifelines(Kind::App, &[1, 3, 4], d(2026, 1, 5)).unwrap();
        assert_eq!(l.month0, "2025-10");
        assert_eq!(l.rows.len(), 2, "c has no data");
        let a = &l.rows[0];
        assert_eq!((a.first.as_str(), a.last.as_str(), a.days, a.total), ("2025-10-01", "2026-01-05", 3, 6300));
        assert_eq!(a.months, vec![3600, 0, 0, 2700]);
        assert_eq!(a.gaps, vec![Gap { from: "2025-10-01".into(), to: "2026-01-04".into(), days: 95 }]);
        assert_eq!(a.app.as_ref().unwrap().name, "a");
        // Cut at end: data after `end` is ignored.
        let l = db.lifelines(Kind::App, &[1], d(2025, 12, 31)).unwrap();
        assert_eq!((l.rows[0].last.as_str(), l.rows[0].total, l.rows[0].months.len()), ("2025-10-01", 3600, 3));
        // Stopped: a last used 2025-10-01 as of 2025-12-31 (91 days); svc last 2025-12-04 (27 days) is not.
        let s = db.stopped_items(Kind::App, d(2025, 12, 31), 1800, 3).unwrap();
        assert_eq!(s.rows.iter().map(|r| r.id).collect::<Vec<_>>(), [1]);
        assert!(db.stopped_items(Kind::App, d(2025, 12, 31), 7200, 3).unwrap().rows.is_empty());
        // Sites.
        db.record_web_duration("https://github.com/a", "A", 600, dt("2026-01-04 09:00:00")).unwrap();
        let l = db.lifelines(Kind::Site, &[1], d(2026, 1, 5)).unwrap();
        assert_eq!(l.month0, "2026-01");
        assert_eq!(l.rows[0].months, vec![600]);
        assert!(l.rows[0].site.is_some());
    }
}
