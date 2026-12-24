//! App usage insights (owned by the backend-app agent).
//!
//! Frontend contract: `app/src/lib/insights.ts` (app section). Ranges are inclusive
//! local dates. Hour-level insights read `HoursLogModels` (one row per app per clock
//! hour), day-level ones read `DailyLogModels`. The placeholder app id 0 is always
//! excluded. Every query is a range scan on the existing `(Date|DataTime, AppModelID)`
//! or `AppModelID` indexes, so years of data stay cheap.

use std::collections::HashMap;

use anyhow::{anyhow, Result};
use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime, Timelike};
use rusqlite::{params, Connection, Row};
use serde::{Deserialize, Serialize};

use crate::db::{fmt_dt, parse_dt, Db};
use crate::models::{App, Bucket, WebSite};
use crate::web::{row_site, SITE_COLS};
use crate::store::{app_cols, merged_days, merged_hours};
use crate::timeutil::{hour_floor, year_range};

/// An hour counts towards a focus block when it has at least this much usage.
pub const FOCUS_HOUR_MIN_SECONDS: i64 = 20 * 60;
/// "Late night" is `00:00 ..< LATE_NIGHT_END_HOUR:00`.
pub const LATE_NIGHT_END_HOUR: usize = 5;
/// Log rows with this app id are placeholders, never a real app: always excluded,
/// and an explicit `app_id = Some(0)` yields no usage instead of leaking them.
const PLACEHOLDER_APP_ID: i64 = 0;

// ------------------------------------------------------------------ types

/// 7*24 punchcard cell. `weekday` 0 = Monday … 6 = Sunday.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PunchCell {
    pub weekday: u32,
    pub hour: u32,
    pub seconds: i64,
}

/// Activity shape of one day. `first_hour`/`last_hour` are inclusive hour indexes
/// (0..=23) of the first/last hour with usage, `None` on an empty day.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DayRhythm {
    /// `yyyy-MM-dd`.
    pub date: String,
    pub first_hour: Option<u32>,
    pub last_hour: Option<u32>,
    pub active_hours: u32,
    pub seconds: i64,
    pub late_night_seconds: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppTrend {
    pub app: App,
    pub total: i64,
    /// One value per day of the range (zero-filled).
    pub series: Vec<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppCompare {
    pub app: App,
    pub current: i64,
    pub previous: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppStreak {
    pub app: App,
    pub active_days: i64,
    /// Consecutive active days ending today (or yesterday if today has no usage yet).
    pub current_streak: i64,
    pub longest_streak: i64,
    /// `yyyy-MM-dd`.
    pub first_seen: Option<String>,
    /// `yyyy-MM-dd`.
    pub last_seen: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NewApp {
    pub app: App,
    /// `yyyy-MM-dd`.
    pub first_seen: String,
    /// Seconds inside the requested range.
    pub seconds: i64,
}

/// A run of consecutive hours of one day, each with >= [`FOCUS_HOUR_MIN_SECONDS`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FocusBlock {
    /// `yyyy-MM-dd`.
    pub date: String,
    pub start_hour: u32,
    /// Exclusive (9..12 = 09:00-12:00); at most 24.
    pub end_hour: u32,
    pub seconds: i64,
    pub top_app: Option<App>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CategoryAppLink {
    /// 0 = uncategorized (also used for apps pointing at a deleted category).
    pub category_id: i64,
    pub app: App,
    pub seconds: i64,
}

/// Top item of one heatmap cell: the item with the most seconds and the sum over all items.
/// For apps `total` can exceed 3600: each app-hour is capped at 1 h, their sum is not.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TopCell {
    pub id: i64,
    pub seconds: i64,
    pub total: i64,
    /// The top items of the cell as `[id, seconds]`, most seconds first (ties: lowest id), at most
    /// [`HOUR_TOPS_K`]. `top[0]` is `(id, seconds)`.
    pub top: Vec<[i64; 2]>,
}

/// How many items [`TopCell::top`] keeps per cell.
pub const HOUR_TOPS_K: usize = 3;

/// One heatmap row (a day, a Monday-based week or a calendar month).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TopRow {
    /// Calendar start of the bucket, `yyyy-MM-dd` (the day, its Monday, or the 1st of the month).
    pub key: String,
    /// First in-range day of the row.
    pub from: String,
    /// Last in-range day of the row (inclusive).
    pub to: String,
    /// Always 24 entries; `None` = no usage in that hour.
    pub hours: Vec<Option<TopCell>>,
}

/// Result of [`Db::hour_tops`]: the rows plus the details of every winning item
/// (`apps` for kind "app", `sites` for kind "site"; the other list is empty).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HourTops {
    pub rows: Vec<TopRow>,
    pub apps: Vec<App>,
    pub sites: Vec<WebSite>,
}

// ------------------------------------------------------------------ helpers

fn ds(d: NaiveDate) -> String {
    fmt_dt(d.and_hms_opt(0, 0, 0).expect("midnight"))
}

fn de(d: NaiveDate) -> String {
    fmt_dt(d.and_hms_opt(23, 59, 59).expect("end of day"))
}

fn ymd(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

fn day_count(start: NaiveDate, end: NaiveDate) -> usize {
    if end < start {
        0
    } else {
        (end - start).num_days() as usize + 1
    }
}

fn range_days(start: NaiveDate, end: NaiveDate) -> Vec<NaiveDate> {
    (0..day_count(start, end) as i64).map(|i| start + Duration::days(i)).collect()
}

/// Index of `d` in the range starting at `start` with `len` days.
fn day_index(start: NaiveDate, d: NaiveDate, len: usize) -> Option<usize> {
    let i = (d - start).num_days();
    (i >= 0 && (i as usize) < len).then_some(i as usize)
}


/// Calendar start of the heatmap bucket containing `d`.
fn bucket_key(d: NaiveDate, bucket: &str) -> NaiveDate {
    match bucket {
        "week" => d - Duration::days(d.weekday().num_days_from_monday() as i64),
        "month" => d.with_day(1).expect("day 1"),
        "quarter" => NaiveDate::from_ymd_opt(d.year(), (d.month0() / 3) * 3 + 1, 1).expect("quarter start"),
        _ => d,
    }
}

fn row_app(r: &Row, at: usize) -> rusqlite::Result<App> {
    Ok(App {
        id: r.get(at)?,
        name: r.get::<_, Option<String>>(at + 1)?.unwrap_or_default(),
        alias: r.get::<_, Option<String>>(at + 2)?.unwrap_or_default(),
        description: r.get::<_, Option<String>>(at + 3)?.unwrap_or_default(),
        file: r.get::<_, Option<String>>(at + 4)?.unwrap_or_default(),
        category_id: r.get::<_, Option<i64>>(at + 5)?.unwrap_or_default(),
        icon_file: r.get::<_, Option<String>>(at + 6)?.unwrap_or_default(),
        total_time: r.get::<_, Option<i64>>(at + 7)?.unwrap_or_default(),
    })
}

/// `1,2,3` for an `IN (...)` clause (integers only, so no injection risk).
fn id_list(ids: &[i64]) -> String {
    ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
}

fn apps_by_ids(c: &Connection, ids: &[i64]) -> rusqlite::Result<HashMap<i64, App>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let mut s = c.prepare(&format!("SELECT {} FROM AppModels a WHERE a.ID IN ({})", app_cols("a"), id_list(ids)))?;
    let v = s.query_map([], |r| row_app(r, 0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(v.into_iter().map(|a| (a.id, a)).collect())
}

/// Per-hour seconds in range: all apps (`app_id` None) or one app. Duplicate legacy rows of
/// one app-hour are merged and capped (see [`merged_hours`]).
/// `excl` = [`Db::stats_excl`] for the all-apps sums.
fn hour_sums(c: &Connection, start: NaiveDate, end: NaiveDate, app_id: Option<i64>, excl: &str) -> Result<Vec<(NaiveDateTime, i64)>> {
    if app_id == Some(PLACEHOLDER_APP_ID) {
        return Ok(Vec::new());
    }
    let filter = if app_id.is_some() { "AND AppModelID = ?3".to_string() } else { format!("AND AppModelID <> ?3{}", excl) };
    let mut s = c.prepare(&format!("SELECT DataTime, SUM(Time) FROM ({}) GROUP BY DataTime", merged_hours(&filter)))?;
    let mut rows = s.query(params![ds(start), de(end), app_id.unwrap_or(0)])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        let t: Option<String> = r.get(0)?;
        if let Some(dt) = t.as_deref().and_then(parse_dt) {
            out.push((hour_floor(dt), r.get::<_, Option<i64>>(1)?.unwrap_or(0)));
        }
    }
    Ok(out)
}

/// Total seconds per app in range (apps with a positive total only). `excl` = [`Db::stats_excl`].
fn app_sums(c: &Connection, start: NaiveDate, end: NaiveDate, excl: &str) -> Result<HashMap<i64, i64>> {
    let mut s = c.prepare(&format!(
        "SELECT AppModelID, SUM(Time) AS secs FROM ({}) GROUP BY AppModelID HAVING secs > 0",
        merged_days(&format!("AND AppModelID <> 0{excl}"))
    ))?;
    let v = s
        .query_map(params![ds(start), de(end)], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?
        .collect::<rusqlite::Result<HashMap<_, _>>>()?;
    Ok(v)
}

/// Sorted, de-duplicated active days (any row with Time > 0) for each app.
fn active_days_of(c: &Connection, ids: &[i64]) -> Result<HashMap<i64, Vec<NaiveDate>>> {
    let mut out: HashMap<i64, Vec<NaiveDate>> = HashMap::new();
    if ids.is_empty() {
        return Ok(out);
    }
    let mut s = c.prepare(&format!(
        "SELECT AppModelID, Date FROM DailyLogModels WHERE AppModelID IN ({}) AND Time > 0",
        id_list(ids)
    ))?;
    let mut rows = s.query([])?;
    while let Some(r) = rows.next()? {
        let t: Option<String> = r.get(1)?;
        if let Some(dt) = t.as_deref().and_then(parse_dt) {
            out.entry(r.get(0)?).or_default().push(dt.date());
        }
    }
    for v in out.values_mut() {
        v.sort_unstable();
        v.dedup();
    }
    Ok(out)
}

/// `(current, longest)` streaks from sorted unique active days.
fn streaks(days: &[NaiveDate], today: NaiveDate) -> (i64, i64) {
    let mut longest = 0;
    let mut run = 0;
    let mut prev: Option<NaiveDate> = None;
    for &d in days {
        run = if prev == Some(d - Duration::days(1)) { run + 1 } else { 1 };
        longest = longest.max(run);
        prev = Some(d);
    }
    let anchor = days
        .binary_search(&today)
        .or_else(|_| days.binary_search(&(today - Duration::days(1))));
    let current = match anchor {
        Ok(mut i) => {
            let mut n = 1;
            while i > 0 && days[i - 1] == days[i] - Duration::days(1) {
                n += 1;
                i -= 1;
            }
            n
        }
        Err(_) => 0,
    };
    (current, longest)
}

fn streak_of(app: App, days: &[NaiveDate], today: NaiveDate) -> AppStreak {
    let (current_streak, longest_streak) = streaks(days, today);
    AppStreak {
        app,
        active_days: days.len() as i64,
        current_streak,
        longest_streak,
        first_seen: days.first().copied().map(ymd),
        last_seen: days.last().copied().map(ymd),
    }
}

fn today() -> NaiveDate {
    Local::now().date_naive()
}

// ------------------------------------------------------------------ queries

impl Db {
    /// 168 cells (weekday × hour, Monday first), zero-filled.
    pub fn punchcard(&self, start: NaiveDate, end: NaiveDate) -> Result<Vec<PunchCell>> {
        let c = self.conn();
        let rows = hour_sums(&c, start, end, None, &self.stats_excl(&c, "AppModelID")?)?;
        let mut out: Vec<PunchCell> = (0..7)
            .flat_map(|weekday| (0..24).map(move |hour| PunchCell { weekday, hour, seconds: 0 }))
            .collect();
        for (t, secs) in rows {
            out[t.weekday().num_days_from_monday() as usize * 24 + t.hour() as usize].seconds += secs;
        }
        Ok(out)
    }

    /// One entry per day of the range (zero-filled).
    pub fn daily_rhythm(&self, start: NaiveDate, end: NaiveDate) -> Result<Vec<DayRhythm>> {
        let days = range_days(start, end);
        let mut grid = vec![[0i64; 24]; days.len()];
        let c = self.conn();
        for (t, secs) in hour_sums(&c, start, end, None, &self.stats_excl(&c, "AppModelID")?)? {
            if let Some(i) = day_index(start, t.date(), days.len()) {
                grid[i][t.hour() as usize] += secs;
            }
        }
        Ok(days
            .iter()
            .zip(grid)
            .map(|(d, hours)| DayRhythm {
                date: ymd(*d),
                first_hour: hours.iter().position(|&s| s > 0).map(|h| h as u32),
                last_hour: hours.iter().rposition(|&s| s > 0).map(|h| h as u32),
                active_hours: hours.iter().filter(|&&s| s > 0).count() as u32,
                seconds: hours.iter().sum(),
                late_night_seconds: hours[..LATE_NIGHT_END_HOUR].iter().sum(),
            })
            .collect())
    }

    /// Top `top` apps of the range with their zero-filled daily series.
    pub fn app_trends(&self, start: NaiveDate, end: NaiveDate, top: usize) -> Result<Vec<AppTrend>> {
        let days = day_count(start, end);
        if days == 0 || top == 0 {
            return Ok(Vec::new());
        }
        let c = self.conn();
        let mut s = c.prepare(&format!(
            "SELECT {cols}, t.secs FROM (
                SELECT AppModelID, SUM(Time) AS secs FROM ({days})
                GROUP BY AppModelID HAVING secs > 0) t
             JOIN AppModels a ON a.ID = t.AppModelID
             ORDER BY t.secs DESC, a.ID LIMIT ?3",
            cols = app_cols("a"),
            days = merged_days(&format!("AND AppModelID <> 0{}", self.stats_excl(&c, "AppModelID")?))
        ))?;
        let mut out = s
            .query_map(params![ds(start), de(end), top as i64], |r| {
                Ok(AppTrend { app: row_app(r, 0)?, total: r.get(8)?, series: vec![0; days] })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if out.is_empty() {
            return Ok(out);
        }
        let pos: HashMap<i64, usize> = out.iter().enumerate().map(|(i, t)| (t.app.id, i)).collect();
        let ids: Vec<i64> = pos.keys().copied().collect();
        let mut s = c.prepare(&format!(
            "SELECT AppModelID, Date, Time FROM ({})",
            merged_days(&format!("AND AppModelID IN ({})", id_list(&ids)))
        ))?;
        let mut rows = s.query(params![ds(start), de(end)])?;
        while let Some(r) = rows.next()? {
            let t: Option<String> = r.get(1)?;
            let (Some(dt), Some(&i)) = (t.as_deref().and_then(parse_dt), pos.get(&r.get::<_, i64>(0)?)) else {
                continue;
            };
            if let Some(di) = day_index(start, dt.date(), days) {
                out[i].series[di] += r.get::<_, Option<i64>>(2)?.unwrap_or(0);
            }
        }
        Ok(out)
    }

    /// Union of apps used in either range, by |current - previous| desc, truncated to `top`.
    pub fn period_compare(
        &self,
        start: NaiveDate,
        end: NaiveDate,
        prev_start: NaiveDate,
        prev_end: NaiveDate,
        top: usize,
    ) -> Result<Vec<AppCompare>> {
        let c = self.conn();
        let excl = self.stats_excl(&c, "AppModelID")?;
        let cur = app_sums(&c, start, end, &excl)?;
        let prev = app_sums(&c, prev_start, prev_end, &excl)?;
        let mut ids: Vec<i64> = cur.keys().chain(prev.keys()).copied().collect();
        ids.sort_unstable();
        ids.dedup();
        let mut apps = apps_by_ids(&c, &ids)?;
        let mut out: Vec<AppCompare> = ids
            .iter()
            .filter_map(|id| {
                Some(AppCompare {
                    app: apps.remove(id)?,
                    current: cur.get(id).copied().unwrap_or(0),
                    previous: prev.get(id).copied().unwrap_or(0),
                })
            })
            .collect();
        out.sort_by(|a, b| {
            (b.current - b.previous)
                .abs()
                .cmp(&(a.current - a.previous).abs())
                .then(b.current.cmp(&a.current))
                .then(a.app.id.cmp(&b.app.id))
        });
        out.truncate(top);
        Ok(out)
    }

    /// Day-level activity stats for one app, relative to today.
    pub fn app_streak(&self, app_id: i64) -> Result<AppStreak> {
        self.app_streak_at(app_id, today())
    }

    /// [`Db::app_streak`] with an explicit "today".
    pub fn app_streak_at(&self, app_id: i64, today: NaiveDate) -> Result<AppStreak> {
        let c = self.conn();
        let app = apps_by_ids(&c, &[app_id])?.remove(&app_id).ok_or_else(|| anyhow!("app {app_id} not found"))?;
        let days = active_days_of(&c, &[app_id])?.remove(&app_id).unwrap_or_default();
        Ok(streak_of(app, &days, today))
    }

    /// Apps with the longest current streaks (`current_streak >= 2`), desc.
    pub fn top_streaks(&self, top: usize) -> Result<Vec<AppStreak>> {
        self.top_streaks_at(top, today())
    }

    /// [`Db::top_streaks`] with an explicit "today".
    pub fn top_streaks_at(&self, top: usize, today: NaiveDate) -> Result<Vec<AppStreak>> {
        let c = self.conn();
        // Only apps active today or yesterday can have a current streak.
        let mut s = c.prepare(
            "SELECT DISTINCT AppModelID FROM DailyLogModels
             WHERE Date >= ?1 AND Date <= ?2 AND AppModelID <> 0 AND Time > 0",
        )?;
        let ids = s
            .query_map(params![ds(today - Duration::days(1)), de(today)], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut apps = apps_by_ids(&c, &ids)?;
        let days = active_days_of(&c, &ids)?;
        let mut out: Vec<AppStreak> = ids
            .iter()
            .filter_map(|id| Some(streak_of(apps.remove(id)?, days.get(id).map_or(&[][..], Vec::as_slice), today)))
            .filter(|s| s.current_streak >= 2)
            .collect();
        out.sort_by(|a, b| {
            b.current_streak
                .cmp(&a.current_streak)
                .then(b.longest_streak.cmp(&a.longest_streak))
                .then(b.active_days.cmp(&a.active_days))
                .then(a.app.id.cmp(&b.app.id))
        });
        out.truncate(top);
        Ok(out)
    }

    /// Apps whose first-ever active day falls inside the range; newest first.
    pub fn new_apps(&self, start: NaiveDate, end: NaiveDate) -> Result<Vec<NewApp>> {
        let c = self.conn();
        let mut s = c.prepare(&format!(
            "SELECT {cols}, t.first, t.secs FROM (
                SELECT AppModelID, MIN(Date) AS first, SUM(Time) AS secs FROM ({days})
                GROUP BY AppModelID) t
             JOIN AppModels a ON a.ID = t.AppModelID
             WHERE NOT EXISTS (
                SELECT 1 FROM DailyLogModels p
                WHERE p.AppModelID = t.AppModelID AND p.Date < ?1 AND p.Time > 0)
             ORDER BY t.first DESC, t.secs DESC, a.ID",
            cols = app_cols("a"),
            days = merged_days(&format!("AND AppModelID <> 0 AND Time > 0{}", self.stats_excl(&c, "AppModelID")?))
        ))?;
        let rows = s
            .query_map(params![ds(start), de(end)], |r| {
                Ok((row_app(r, 0)?, r.get::<_, Option<String>>(8)?, r.get::<_, i64>(9)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows
            .into_iter()
            .filter_map(|(app, first, seconds)| {
                let first = first.as_deref().and_then(parse_dt)?;
                Some(NewApp { app, first_seen: ymd(first.date()), seconds })
            })
            .collect())
    }

    /// Zero-filled day totals for the whole year, optionally for one app.
    pub fn year_calendar(&self, year: i32, app_id: Option<i64>) -> Result<Vec<Bucket>> {
        // `year_range` panics outside chrono's range; the year comes straight from the frontend.
        if NaiveDate::from_ymd_opt(year, 1, 1).is_none() || NaiveDate::from_ymd_opt(year, 12, 31).is_none() {
            return Err(anyhow!("year {year} out of range"));
        }
        let (s, e) = year_range(year);
        let mut out = self.daily(s, e, app_id)?;
        if app_id == Some(PLACEHOLDER_APP_ID) {
            out.iter_mut().for_each(|b| b.seconds = 0);
        }
        Ok(out)
    }

    /// 24 values: seconds per hour of day summed over the range, divided by its day count.
    pub fn hour_profile(&self, start: NaiveDate, end: NaiveDate, app_id: Option<i64>) -> Result<Vec<f64>> {
        let days = day_count(start, end);
        let mut sums = [0i64; 24];
        if days > 0 {
            let c = self.conn();
            let excl = if app_id.is_none() { self.stats_excl(&c, "AppModelID")? } else { String::new() };
            for (t, secs) in hour_sums(&c, start, end, app_id, &excl)? {
                sums[t.hour() as usize] += secs;
            }
        }
        Ok(sums.iter().map(|&s| if days == 0 { 0.0 } else { s as f64 / days as f64 }).collect())
    }

    /// Runs of consecutive hours (within one day) each having >= 20 min of usage.
    pub fn focus_blocks(&self, start: NaiveDate, end: NaiveDate) -> Result<Vec<FocusBlock>> {
        let days = range_days(start, end);
        if days.is_empty() {
            return Ok(Vec::new());
        }
        let c = self.conn();
        let mut grid = vec![[0i64; 24]; days.len()];
        // (day index, hour) -> [(app, seconds)]
        let mut per_app: HashMap<(usize, usize), Vec<(i64, i64)>> = HashMap::new();
        let mut s = c.prepare(&merged_hours(&format!("AND AppModelID <> 0{}", self.stats_excl(&c, "AppModelID")?)))?;
        let mut rows = s.query(params![ds(start), de(end)])?;
        while let Some(r) = rows.next()? {
            let t: Option<String> = r.get(0)?;
            let Some(dt) = t.as_deref().and_then(parse_dt) else { continue };
            let Some(di) = day_index(start, dt.date(), days.len()) else { continue };
            let secs = r.get::<_, Option<i64>>(2)?.unwrap_or(0);
            let h = dt.hour() as usize;
            grid[di][h] += secs;
            per_app.entry((di, h)).or_default().push((r.get(1)?, secs));
        }

        // (day index, start, end exclusive, seconds, top app id)
        let mut found: Vec<(usize, usize, usize, i64, Option<i64>)> = Vec::new();
        for (di, hours) in grid.iter().enumerate() {
            let mut h = 0;
            while h < 24 {
                if hours[h] < FOCUS_HOUR_MIN_SECONDS {
                    h += 1;
                    continue;
                }
                let from = h;
                while h < 24 && hours[h] >= FOCUS_HOUR_MIN_SECONDS {
                    h += 1;
                }
                let mut by_app: HashMap<i64, i64> = HashMap::new();
                for hour in from..h {
                    for &(app, secs) in per_app.get(&(di, hour)).map_or(&[][..], Vec::as_slice) {
                        *by_app.entry(app).or_insert(0) += secs;
                    }
                }
                let top = by_app
                    .into_iter()
                    .filter(|&(_, s)| s > 0)
                    .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)))
                    .map(|(id, _)| id);
                found.push((di, from, h, hours[from..h].iter().sum(), top));
            }
        }
        let mut ids: Vec<i64> = found.iter().filter_map(|f| f.4).collect();
        ids.sort_unstable();
        ids.dedup();
        let apps = apps_by_ids(&c, &ids)?;
        Ok(found
            .into_iter()
            .map(|(di, from, to, seconds, top)| FocusBlock {
                date: ymd(days[di]),
                start_hour: from as u32,
                end_hour: to as u32,
                seconds,
                top_app: top.and_then(|id| apps.get(&id).cloned()),
            })
            .collect())
    }

    /// Category → app links: categories by total desc, then each category's top
    /// `per_category` apps (0 = all) by seconds desc.
    pub fn category_apps(&self, start: NaiveDate, end: NaiveDate, per_category: usize) -> Result<Vec<CategoryAppLink>> {
        let c = self.conn();
        let mut s = c.prepare(&format!(
            "SELECT CASE WHEN c.ID IS NULL THEN 0 ELSE a.CategoryID END, {cols}, t.secs FROM (
                SELECT AppModelID, SUM(Time) AS secs FROM ({days})
                GROUP BY AppModelID HAVING secs > 0) t
             JOIN AppModels a ON a.ID = t.AppModelID
             LEFT JOIN CategoryModels c ON c.ID = a.CategoryID
             ORDER BY t.secs DESC, a.ID",
            cols = app_cols("a"),
            days = merged_days(&format!("AND AppModelID <> 0{}", self.stats_excl(&c, "AppModelID")?))
        ))?;
        let rows = s
            .query_map(params![ds(start), de(end)], |r| {
                Ok(CategoryAppLink { category_id: r.get(0)?, app: row_app(r, 1)?, seconds: r.get(9)? })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut groups: HashMap<i64, (i64, Vec<CategoryAppLink>)> = HashMap::new();
        for link in rows {
            let g = groups.entry(link.category_id).or_default();
            g.0 += link.seconds;
            if per_category == 0 || g.1.len() < per_category {
                g.1.push(link);
            }
        }
        let mut groups: Vec<(i64, (i64, Vec<CategoryAppLink>))> = groups.into_iter().collect();
        groups.sort_by(|a, b| b.1 .0.cmp(&a.1 .0).then(a.0.cmp(&b.0)));
        Ok(groups.into_iter().flat_map(|(_, (_, links))| links).collect())
    }

    /// Per-hour top items for a heatmap. `kind`: "app" | "site"; `bucket`: "day" | "week"
    /// (Monday-based) | "month" | "quarter". Every row in range is returned (24 hours each, `None`
    /// when empty); `end < start` gives no rows. A partial first / last bucket shorter than a
    /// stub (week < 3 days, month < 7, quarter < 30) joins its neighbour, as the front end's
    /// `bucketsOf` does; the joined row keeps the earlier key. App hours are merged and capped like
    /// [`Db::app_usage_in_hour`], site hours summed and capped like [`Db::site_usage_in_hour`]; ties go to
    /// the lowest id, the same order those lists use. One range scan, folded here.
    pub fn hour_tops(&self, kind: &str, start: NaiveDate, end: NaiveDate, bucket: &str) -> Result<HourTops> {
        let sql = match kind {
            "app" => merged_hours(&format!("AND AppModelID <> 0{}", self.stats_excl(&self.conn(), "AppModelID")?)),
            "site" => "SELECT LogTime, SiteId, MIN(SUM(COALESCE(Duration,0)), 3600) FROM WebBrowseLogModels \
                       WHERE LogTime >= ?1 AND LogTime <= ?2 AND SiteId <> 0 \
                       GROUP BY LogTime, SiteId HAVING SUM(COALESCE(Duration,0)) > 0"
                .to_string(),
            _ => return Err(anyhow!("bad kind: {kind}")),
        };
        let stub = match bucket {
            "day" => 1,
            "week" => 3,
            "month" => 7,
            "quarter" => 30,
            _ => return Err(anyhow!("bad bucket: {bucket}")),
        };
        let days = range_days(start, end);
        // Rows as (key, first day, last day) and day index -> row index.
        let mut rows: Vec<(NaiveDate, NaiveDate, NaiveDate)> = Vec::new();
        for &d in &days {
            let k = bucket_key(d, bucket);
            match rows.last_mut() {
                Some(r) if r.0 == k => r.2 = d,
                _ => rows.push((k, d, d)),
            }
        }
        if rows.is_empty() {
            return Ok(HourTops::default());
        }
        let len = |r: &(NaiveDate, NaiveDate, NaiveDate)| (r.2 - r.1).num_days() + 1;
        if rows.len() > 1 && len(&rows[0]) < stub {
            let first = rows.remove(0);
            rows[0].0 = first.0;
            rows[0].1 = first.1;
        }
        if rows.len() > 1 && len(&rows[rows.len() - 1]) < stub {
            let last = rows.pop().expect("len > 1");
            rows.last_mut().expect("len > 0").2 = last.2;
        }
        let mut row_of = Vec::with_capacity(days.len());
        let mut ri = 0;
        for &d in &days {
            while d > rows[ri].2 {
                ri += 1;
            }
            row_of.push(ri);
        }

        let c = self.conn();
        // (row, hour) -> item id -> seconds
        let mut acc: Vec<[Option<HashMap<i64, i64>>; 24]> = (0..rows.len()).map(|_| Default::default()).collect();
        {
            let mut s = c.prepare(&sql)?;
            let mut q = s.query(params![ds(start), de(end)])?;
            while let Some(r) = q.next()? {
                let secs = r.get::<_, Option<i64>>(2)?.unwrap_or(0);
                if secs <= 0 {
                    continue;
                }
                let t: Option<String> = r.get(0)?;
                let Some(dt) = t.as_deref().and_then(parse_dt) else { continue };
                let Some(di) = day_index(start, dt.date(), days.len()) else { continue };
                let id: i64 = r.get(1)?;
                *acc[row_of[di]][dt.hour() as usize].get_or_insert_with(HashMap::new).entry(id).or_insert(0) += secs;
            }
        }

        let mut ids: Vec<i64> = Vec::new();
        let out_rows: Vec<TopRow> = rows
            .iter()
            .zip(acc)
            .map(|(&(key, from, to), hours)| TopRow {
                key: ymd(key),
                from: ymd(from),
                to: ymd(to),
                hours: hours
                    .into_iter()
                    .map(|m| {
                        let m = m?;
                        let total = m.values().sum();
                        let mut v: Vec<(i64, i64)> = m.into_iter().collect();
                        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
                        v.truncate(HOUR_TOPS_K);
                        let (id, seconds) = *v.first()?;
                        ids.extend(v.iter().map(|x| x.0));
                        Some(TopCell { id, seconds, total, top: v.into_iter().map(|(i, s)| [i, s]).collect() })
                    })
                    .collect(),
            })
            .collect();
        ids.sort_unstable();
        ids.dedup();

        let mut res = HourTops { rows: out_rows, ..Default::default() };
        if ids.is_empty() {
            return Ok(res);
        }
        if kind == "app" {
            let mut apps: Vec<App> = apps_by_ids(&c, &ids)?.into_values().collect();
            apps.sort_by_key(|a| a.id);
            res.apps = apps;
        } else {
            let mut s = c.prepare(&format!("SELECT {SITE_COLS} FROM WebSiteModels s WHERE s.ID IN ({}) ORDER BY s.ID", id_list(&ids)))?;
            res.sites = s.query_map([], row_site)?.collect::<rusqlite::Result<Vec<_>>>()?;
        }
        Ok(res)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Category;

    fn dt(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").unwrap()
    }
    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }
    fn rec(db: &Db, app: &str, secs: i64, at: &str) {
        assert!(db.record_app_duration(app, secs, dt(at)).unwrap());
    }

    /// Apps a(1), b(2), c(3). 2026-01-05 is a Monday.
    fn db3() -> Db {
        let db = Db::open_in_memory().unwrap();
        for n in ["a", "b", "c"] {
            db.ensure_app(n, "", "", "").unwrap();
        }
        db
    }

    /// Rows for the placeholder app 0 must never show up.
    fn add_app0_noise(db: &Db) {
        let c = db.conn();
        c.execute("INSERT INTO HoursLogModels (DataTime, Time, AppModelID) VALUES ('2026-01-05 10:00:00', 3000, 0)", []).unwrap();
        c.execute("INSERT INTO DailyLogModels (Date, Time, AppModelID) VALUES ('2026-01-05 00:00:00', 3000, 0)", []).unwrap();
    }

    #[test]
    fn punchcard_zero_filled_monday_first() {
        let db = db3();
        add_app0_noise(&db);
        rec(&db, "a", 600, "2026-01-05 10:00:00"); // Monday 10h
        rec(&db, "b", 300, "2026-01-05 10:30:00");
        rec(&db, "a", 120, "2026-01-11 23:00:00"); // Sunday 23h
        rec(&db, "a", 999, "2026-01-12 09:00:00"); // outside
        let p = db.punchcard(d(2026, 1, 5), d(2026, 1, 11)).unwrap();
        assert_eq!(p.len(), 168);
        assert_eq!(p[10], PunchCell { weekday: 0, hour: 10, seconds: 900 });
        assert_eq!(p[6 * 24 + 23], PunchCell { weekday: 6, hour: 23, seconds: 120 });
        assert_eq!(p.iter().map(|c| c.seconds).sum::<i64>(), 1020);
        assert!(p.iter().enumerate().all(|(i, c)| c.weekday as usize == i / 24 && c.hour as usize == i % 24));
        // Empty range still yields 168 cells.
        assert_eq!(db.punchcard(d(2020, 1, 1), d(2020, 1, 1)).unwrap().len(), 168);
    }

    #[test]
    fn daily_rhythm_zero_fill_and_cross_midnight() {
        let db = db3();
        add_app0_noise(&db);
        rec(&db, "a", 1800, "2026-01-05 09:00:00");
        rec(&db, "b", 600, "2026-01-05 14:10:00");
        // 23:30 -> 01:30 crosses midnight into the 6th.
        rec(&db, "a", 7200, "2026-01-05 23:30:00");
        let r = db.daily_rhythm(d(2026, 1, 4), d(2026, 1, 7)).unwrap();
        assert_eq!(r.len(), 4);
        assert_eq!(r[0], DayRhythm { date: "2026-01-04".into(), first_hour: None, last_hour: None, active_hours: 0, seconds: 0, late_night_seconds: 0 });
        assert_eq!(r[1].date, "2026-01-05");
        assert_eq!((r[1].first_hour, r[1].last_hour, r[1].active_hours), (Some(9), Some(23), 3));
        assert_eq!(r[1].seconds, 1800 + 600 + 1800);
        assert_eq!(r[1].late_night_seconds, 0);
        assert_eq!((r[2].first_hour, r[2].last_hour, r[2].active_hours), (Some(0), Some(1), 2));
        assert_eq!(r[2].seconds, 5400);
        assert_eq!(r[2].late_night_seconds, 5400);
        assert_eq!(r[3].first_hour, None);
        assert!(db.daily_rhythm(d(2026, 1, 7), d(2026, 1, 5)).unwrap().is_empty());
    }

    #[test]
    fn late_night_is_before_five() {
        let db = db3();
        rec(&db, "a", 600, "2026-01-05 04:50:00"); // 600 in hour 4
        rec(&db, "a", 600, "2026-01-05 05:00:00"); // hour 5: not late night
        let r = db.daily_rhythm(d(2026, 1, 5), d(2026, 1, 5)).unwrap();
        assert_eq!(r[0].late_night_seconds, 600);
        assert_eq!(r[0].seconds, 1200);
    }

    #[test]
    fn app_trends_top_and_series() {
        let db = db3();
        add_app0_noise(&db);
        rec(&db, "a", 100, "2026-01-05 08:00:00");
        rec(&db, "a", 300, "2026-01-07 08:00:00");
        rec(&db, "b", 200, "2026-01-06 08:00:00");
        rec(&db, "c", 50, "2026-01-05 08:00:00");
        rec(&db, "c", 5000, "2026-01-09 08:00:00"); // outside range
        let t = db.app_trends(d(2026, 1, 5), d(2026, 1, 7), 2).unwrap();
        assert_eq!(t.len(), 2);
        assert_eq!((t[0].app.name.as_str(), t[0].total, t[0].series.clone()), ("a", 400, vec![100, 0, 300]));
        assert_eq!((t[1].app.name.as_str(), t[1].total, t[1].series.clone()), ("b", 200, vec![0, 200, 0]));
        assert!(db.app_trends(d(2026, 1, 5), d(2026, 1, 7), 0).unwrap().is_empty());
        assert!(db.app_trends(d(2027, 1, 5), d(2027, 1, 7), 5).unwrap().is_empty());
    }

    #[test]
    fn period_compare_union_sorted_by_delta() {
        let db = db3();
        add_app0_noise(&db);
        // current week 2026-01-12..18, previous 2026-01-05..11
        rec(&db, "a", 1000, "2026-01-13 08:00:00");
        rec(&db, "a", 900, "2026-01-06 08:00:00"); // delta 100
        rec(&db, "b", 50, "2026-01-07 08:00:00"); // only previous: delta 50
        rec(&db, "c", 400, "2026-01-14 08:00:00"); // only current: delta 400
        let v = db.period_compare(d(2026, 1, 12), d(2026, 1, 18), d(2026, 1, 5), d(2026, 1, 11), 10).unwrap();
        let got: Vec<_> = v.iter().map(|x| (x.app.name.as_str(), x.current, x.previous)).collect();
        assert_eq!(got, [("c", 400, 0), ("a", 1000, 900), ("b", 0, 50)]);
        let v = db.period_compare(d(2026, 1, 12), d(2026, 1, 18), d(2026, 1, 5), d(2026, 1, 11), 1).unwrap();
        assert_eq!(v.len(), 1);
    }

    fn rec_days(db: &Db, app: &str, days: &[NaiveDate]) {
        for day in days {
            db.record_app_duration(app, 60, day.and_hms_opt(12, 0, 0).unwrap()).unwrap();
        }
    }

    #[test]
    fn streak_logic() {
        let db = db3();
        let today = d(2026, 3, 10);
        // a: 3-day run long ago (Jan 1-3) + active Mar 7, 8, 9, 10.
        rec_days(&db, "a", &[d(2026, 1, 1), d(2026, 1, 2), d(2026, 1, 3), d(2026, 3, 7), d(2026, 3, 8), d(2026, 3, 9), d(2026, 3, 10)]);
        let s = db.app_streak_at(1, today).unwrap();
        assert_eq!((s.active_days, s.current_streak, s.longest_streak), (7, 4, 4));
        assert_eq!(s.first_seen.as_deref(), Some("2026-01-01"));
        assert_eq!(s.last_seen.as_deref(), Some("2026-03-10"));

        // b: today empty, run ending yesterday still counts.
        rec_days(&db, "b", &[d(2026, 3, 8), d(2026, 3, 9)]);
        let s = db.app_streak_at(2, today).unwrap();
        assert_eq!((s.current_streak, s.longest_streak), (2, 2));

        // c: last active two days ago -> streak broken; longest is the old run of 5.
        rec_days(&db, "c", &[d(2026, 2, 1), d(2026, 2, 2), d(2026, 2, 3), d(2026, 2, 4), d(2026, 2, 5), d(2026, 3, 8)]);
        let s = db.app_streak_at(3, today).unwrap();
        assert_eq!((s.current_streak, s.longest_streak, s.active_days), (0, 5, 6));
    }

    #[test]
    fn streak_cross_midnight_and_empty() {
        let db = db3();
        // One session 23:00 -> 01:00 makes both days active.
        rec(&db, "a", 7200, "2026-03-09 23:00:00");
        let s = db.app_streak_at(1, d(2026, 3, 10)).unwrap();
        assert_eq!((s.active_days, s.current_streak), (2, 2));
        // Never used app.
        let s = db.app_streak_at(2, d(2026, 3, 10)).unwrap();
        assert_eq!((s.active_days, s.current_streak, s.longest_streak), (0, 0, 0));
        assert!(s.first_seen.is_none() && s.last_seen.is_none());
        assert!(db.app_streak_at(999, d(2026, 3, 10)).is_err());
    }

    #[test]
    fn streak_relative_to_real_today() {
        let db = db3();
        let t = today();
        rec_days(&db, "a", &[t - Duration::days(2), t - Duration::days(1), t]);
        assert_eq!(db.app_streak(1).unwrap().current_streak, 3);
        assert_eq!(db.top_streaks(5).unwrap().len(), 1);
    }

    #[test]
    fn top_streaks_filters_and_sorts() {
        let db = db3();
        let today = d(2026, 3, 10);
        let back = |n: i64| today - Duration::days(n);
        rec_days(&db, "a", &[back(2), back(1), back(0)]); // 3
        rec_days(&db, "b", &[back(5), back(4), back(3), back(2), back(1)]); // 5, today empty
        rec_days(&db, "c", &[back(0)]); // 1 -> excluded
        let v = db.top_streaks_at(10, today).unwrap();
        let got: Vec<_> = v.iter().map(|s| (s.app.name.as_str(), s.current_streak)).collect();
        assert_eq!(got, [("b", 5), ("a", 3)]);
        assert_eq!(db.top_streaks_at(1, today).unwrap().len(), 1);
    }

    #[test]
    fn new_apps_first_seen_in_range() {
        let db = db3();
        add_app0_noise(&db);
        rec(&db, "a", 100, "2025-12-20 08:00:00"); // old app
        rec(&db, "a", 100, "2026-01-06 08:00:00");
        rec(&db, "b", 300, "2026-01-06 08:00:00");
        rec(&db, "b", 200, "2026-01-08 08:00:00");
        rec(&db, "b", 999, "2026-01-20 08:00:00"); // after range: not counted
        rec(&db, "c", 50, "2026-01-09 08:00:00");
        let v = db.new_apps(d(2026, 1, 5), d(2026, 1, 11)).unwrap();
        let got: Vec<_> = v.iter().map(|n| (n.app.name.as_str(), n.first_seen.as_str(), n.seconds)).collect();
        assert_eq!(got, [("c", "2026-01-09", 50), ("b", "2026-01-06", 500)]);
        // c is not new the week after.
        assert!(db.new_apps(d(2026, 1, 12), d(2026, 1, 18)).unwrap().is_empty());
    }

    #[test]
    fn year_calendar_full_year() {
        let db = db3();
        rec(&db, "a", 100, "2024-02-29 08:00:00");
        rec(&db, "b", 50, "2024-02-29 09:00:00");
        let y = db.year_calendar(2024, None).unwrap();
        assert_eq!(y.len(), 366);
        assert_eq!(y[59], Bucket { time: "2024-02-29 00:00:00".into(), seconds: 150 });
        assert_eq!(db.year_calendar(2024, Some(2)).unwrap()[59].seconds, 50);
        assert_eq!(db.year_calendar(2026, None).unwrap().len(), 365);
    }

    #[test]
    fn hour_profile_averages_over_days() {
        let db = db3();
        add_app0_noise(&db);
        rec(&db, "a", 1200, "2026-01-05 10:00:00");
        rec(&db, "b", 600, "2026-01-06 10:00:00");
        let p = db.hour_profile(d(2026, 1, 5), d(2026, 1, 8), None).unwrap();
        assert_eq!(p.len(), 24);
        assert_eq!(p[10], 1800.0 / 4.0);
        assert_eq!(p.iter().sum::<f64>(), 450.0);
        let p = db.hour_profile(d(2026, 1, 5), d(2026, 1, 8), Some(2)).unwrap();
        assert_eq!(p[10], 150.0);
        assert_eq!(db.hour_profile(d(2026, 1, 8), d(2026, 1, 5), None).unwrap(), vec![0.0; 24]);
    }

    #[test]
    fn focus_blocks_threshold_and_runs() {
        let db = db3();
        add_app0_noise(&db); // 3000s in 10h for app 0 must not create a block
        // 09:00-12:00 continuous; a dominates.
        rec(&db, "a", 3 * 3600 - 600, "2026-01-05 09:00:00"); // 9:3600 10:3600 11:3000
        rec(&db, "b", 600, "2026-01-05 11:50:00"); // 11: +600
        // 14h: 19m59s across two apps -> below threshold.
        rec(&db, "a", 600, "2026-01-05 14:00:00");
        rec(&db, "b", 599, "2026-01-05 14:20:00");
        // 16h exactly 20 min (two apps) -> single-hour block, top app b.
        rec(&db, "a", 500, "2026-01-05 16:00:00");
        rec(&db, "b", 700, "2026-01-05 16:10:00");
        // 23:00-01:00 crosses midnight: split into blocks per day.
        rec(&db, "c", 7200, "2026-01-05 23:00:00");
        let v = db.focus_blocks(d(2026, 1, 5), d(2026, 1, 6)).unwrap();
        let got: Vec<_> = v
            .iter()
            .map(|b| (b.date.as_str(), b.start_hour, b.end_hour, b.seconds, b.top_app.as_ref().map(|a| a.name.as_str())))
            .collect();
        assert_eq!(
            got,
            [
                ("2026-01-05", 9, 12, 3 * 3600, Some("a")),
                ("2026-01-05", 16, 17, 1200, Some("b")),
                ("2026-01-05", 23, 24, 3600, Some("c")),
                ("2026-01-06", 0, 1, 3600, Some("c")),
            ]
        );
        assert!(db.focus_blocks(d(2026, 1, 7), d(2026, 1, 7)).unwrap().is_empty());
    }

    #[test]
    fn category_apps_grouped_and_truncated() {
        let db = db3();
        add_app0_noise(&db);
        db.ensure_app("d", "", "", "").unwrap();
        let work = db.create_category(&Category { name: "Work".into(), ..Default::default() }).unwrap();
        db.set_app_category(&[1, 2], work).unwrap();
        db.set_app_category(&[4], 777).unwrap(); // dangling category -> 0
        rec(&db, "a", 100, "2026-01-05 08:00:00");
        rec(&db, "b", 300, "2026-01-05 08:00:00");
        rec(&db, "c", 200, "2026-01-05 08:00:00"); // uncategorized
        rec(&db, "d", 250, "2026-01-05 08:00:00"); // dangling -> uncategorized
        let v = db.category_apps(d(2026, 1, 5), d(2026, 1, 5), 1).unwrap();
        let got: Vec<_> = v.iter().map(|l| (l.category_id, l.app.name.as_str(), l.seconds)).collect();
        // Uncategorized total 450 > Work 400.
        assert_eq!(got, [(0, "d", 250), (work, "b", 300)]);
        let all = db.category_apps(d(2026, 1, 5), d(2026, 1, 5), 0).unwrap();
        assert_eq!(all.len(), 4);
        assert_eq!(all.iter().map(|l| l.seconds).sum::<i64>(), 850);
    }

    /// The placeholder app id 0 must not leak through an explicit `appId = 0`
    /// (e.g. a stale `#/app/0` route): it is not a real app, so it has no usage.
    #[test]
    fn explicit_app_id_zero_does_not_leak_placeholder_rows() {
        let db = db3();
        add_app0_noise(&db); // 3000s for app 0 on 2026-01-05 10h
        let p = db.hour_profile(d(2026, 1, 5), d(2026, 1, 5), Some(0)).unwrap();
        assert_eq!(p, vec![0.0; 24]);
        let y = db.year_calendar(2026, Some(0)).unwrap();
        assert_eq!(y.len(), 365);
        assert!(y.iter().all(|b| b.seconds == 0));
    }

    /// An out-of-range year from the frontend must be an error, not a panic
    /// (a panic inside a Tauri command takes the whole app down).
    #[test]
    fn year_calendar_rejects_out_of_range_year() {
        let db = db3();
        assert!(db.year_calendar(i32::MAX, None).is_err());
        assert!(db.year_calendar(i32::MIN, Some(1)).is_err());
    }

    /// Duplicate legacy hour rows (old C# race) must not push an app-hour past 60 min in any
    /// hour-level insight. Real case: 2025-06-15 20:00 chrome stored as 3600 + 325.
    #[test]
    fn hour_insights_merge_and_cap_duplicate_legacy_rows() {
        let db = db3();
        {
            let c = db.conn();
            for (t, app) in [(3600, 1), (325, 1), (300, 2)] {
                c.execute("INSERT INTO HoursLogModels (DataTime, Time, AppModelID) VALUES ('2026-01-05 20:00:00', ?1, ?2)", [t, app]).unwrap();
            }
            c.execute("INSERT INTO DailyLogModels (Date, Time, AppModelID) VALUES ('2026-01-05 00:00:00', 3925, 1)", []).unwrap();
            c.execute("INSERT INTO DailyLogModels (Date, Time, AppModelID) VALUES ('2026-01-05 00:00:00', 300, 2)", []).unwrap();
        }
        let (s, e) = (d(2026, 1, 5), d(2026, 1, 5));
        assert_eq!(db.punchcard(s, e).unwrap()[20].seconds, 3900);
        let r = db.daily_rhythm(s, e).unwrap();
        assert_eq!(r[0].seconds, 3900);
        assert_eq!(db.hour_profile(s, e, None).unwrap()[20], 3900.0);
        assert_eq!(db.hour_profile(s, e, Some(1)).unwrap()[20], 3600.0);
        let f = db.focus_blocks(s, e).unwrap();
        assert_eq!((f[0].start_hour, f[0].end_hour, f[0].seconds), (20, 21, 3900));
        assert_eq!(f[0].top_app.as_ref().unwrap().name, "a");
    }

    fn hl(db: &Db, at: &str, secs: i64, app: i64) {
        db.conn()
            .execute("INSERT INTO HoursLogModels (DataTime, Time, AppModelID) VALUES (?1, ?2, ?3)", params![at, secs, app])
            .unwrap();
    }

    #[test]
    fn hour_tops_apps_top_total_cap_and_ties() {
        let db = db3();
        add_app0_noise(&db);
        hl(&db, "2026-01-05 10:00:00", 600, 1);
        hl(&db, "2026-01-05 10:00:00", 300, 2);
        // Duplicate legacy rows of one app-hour: 3000 + 1000 merge and cap at 3600.
        hl(&db, "2026-01-06 09:00:00", 3000, 3);
        hl(&db, "2026-01-06 09:00:00", 1000, 3);
        hl(&db, "2026-01-06 09:00:00", 3500, 2);
        // Tie: lowest id wins. Zero rows never win or count.
        hl(&db, "2026-01-07 23:00:00", 120, 3);
        hl(&db, "2026-01-07 23:00:00", 120, 2);
        hl(&db, "2026-01-07 22:00:00", 0, 1);
        let t = db.hour_tops("app", d(2026, 1, 5), d(2026, 1, 8), "day").unwrap();
        assert_eq!(t.rows.len(), 4);
        assert!(t.rows.iter().all(|r| r.hours.len() == 24 && r.from == r.key && r.to == r.key));
        assert_eq!(t.rows[0].key, "2026-01-05");
        // App 0 noise at 10:00 is ignored.
        assert_eq!(t.rows[0].hours[10], Some(TopCell { id: 1, seconds: 600, total: 900, top: vec![[1, 600], [2, 300]] }));
        assert_eq!(t.rows[1].hours[9], Some(TopCell { id: 3, seconds: 3600, total: 7100, top: vec![[3, 3600], [2, 3500]] }));
        assert_eq!(t.rows[2].hours[23], Some(TopCell { id: 2, seconds: 120, total: 240, top: vec![[2, 120], [3, 120]] }));
        assert_eq!(t.rows[2].hours[22], None);
        assert!(t.rows[3].hours.iter().all(Option::is_none));
        assert_eq!(t.apps.iter().map(|a| a.id).collect::<Vec<_>>(), vec![1, 2, 3]);
        assert!(t.sites.is_empty());
        // Same answer as the per-hour list.
        let h = db.app_usage_in_hour(dt("2026-01-06 09:00:00")).unwrap();
        assert_eq!((h[0].app.id, h[0].seconds), (3, 3600));
    }

    #[test]
    fn hour_tops_week_and_month_buckets() {
        let db = db3();
        // 2026-01-01 is a Thursday; its week starts Monday 2025-12-29.
        hl(&db, "2026-01-01 08:00:00", 100, 1);
        hl(&db, "2026-01-02 08:00:00", 150, 2);
        hl(&db, "2026-01-05 08:00:00", 50, 3);
        hl(&db, "2026-02-03 08:00:00", 70, 3);
        let w = db.hour_tops("app", d(2026, 1, 1), d(2026, 1, 11), "week").unwrap();
        let keys: Vec<_> = w.rows.iter().map(|r| (r.key.as_str(), r.from.as_str(), r.to.as_str())).collect();
        assert_eq!(keys, vec![("2025-12-29", "2026-01-01", "2026-01-04"), ("2026-01-05", "2026-01-05", "2026-01-11")]);
        assert_eq!(w.rows[0].hours[8], Some(TopCell { id: 2, seconds: 150, total: 250, top: vec![[2, 150], [1, 100]] }));
        assert_eq!(w.rows[1].hours[8], Some(TopCell { id: 3, seconds: 50, total: 50, top: vec![[3, 50]] }));
        let m = db.hour_tops("app", d(2025, 12, 20), d(2026, 2, 10), "month").unwrap();
        let keys: Vec<_> = m.rows.iter().map(|r| (r.key.as_str(), r.from.as_str(), r.to.as_str())).collect();
        assert_eq!(
            keys,
            vec![("2025-12-01", "2025-12-20", "2025-12-31"), ("2026-01-01", "2026-01-01", "2026-01-31"), ("2026-02-01", "2026-02-01", "2026-02-10")]
        );
        assert_eq!(m.rows[1].hours[8], Some(TopCell { id: 2, seconds: 150, total: 300, top: vec![[2, 150], [1, 100], [3, 50]] }));
        assert_eq!(m.rows[2].hours[8], Some(TopCell { id: 3, seconds: 70, total: 70, top: vec![[3, 70]] }));
        assert!(db.hour_tops("app", d(2026, 1, 2), d(2026, 1, 1), "day").unwrap().rows.is_empty());
        assert!(db.hour_tops("x", d(2026, 1, 1), d(2026, 1, 1), "day").is_err());
        assert!(db.hour_tops("app", d(2026, 1, 1), d(2026, 1, 1), "year").is_err());
        // Stubs join their neighbour: Sun 2026-01-04 (1 day) joins the next week, 02-01..02-03 the month before.
        let w = db.hour_tops("app", d(2026, 1, 4), d(2026, 1, 12), "week").unwrap();
        let keys: Vec<_> = w.rows.iter().map(|r| (r.key.as_str(), r.from.as_str(), r.to.as_str())).collect();
        assert_eq!(keys, vec![("2025-12-29", "2026-01-04", "2026-01-12")]);
        let m = db.hour_tops("app", d(2025, 12, 30), d(2026, 2, 3), "month").unwrap();
        let keys: Vec<_> = m.rows.iter().map(|r| (r.key.as_str(), r.from.as_str(), r.to.as_str())).collect();
        assert_eq!(keys, vec![("2025-12-01", "2025-12-30", "2026-02-03")]);
        assert_eq!(m.rows[0].hours[8].as_ref().map(|c| c.total), Some(370));
        let q = db.hour_tops("app", d(2025, 11, 1), d(2026, 2, 10), "quarter").unwrap();
        let keys: Vec<_> = q.rows.iter().map(|r| (r.key.as_str(), r.from.as_str(), r.to.as_str())).collect();
        assert_eq!(keys, vec![("2025-10-01", "2025-11-01", "2025-12-31"), ("2026-01-01", "2026-01-01", "2026-02-10")]);
        assert_eq!(q.rows[1].hours[8].as_ref().map(|c| (c.id, c.total)), Some((2, 370)));
    }

    #[test]
    fn hour_tops_sites() {
        let db = db3();
        db.record_web_duration("https://github.com/a", "A", 400, dt("2026-01-05 10:00:00")).unwrap();
        db.record_web_duration("https://github.com/b", "B", 300, dt("2026-01-05 10:20:00")).unwrap();
        db.record_web_duration("https://docs.rs/x", "X", 500, dt("2026-01-05 10:40:00")).unwrap();
        let t = db.hour_tops("site", d(2026, 1, 5), d(2026, 1, 5), "day").unwrap();
        let c = t.rows[0].hours[10].clone().unwrap();
        // github's two pages add up to 700 and beat docs.rs.
        assert_eq!((c.seconds, c.total), (700, 1200));
        // The top list names both sites, so both are in `sites`.
        assert_eq!(c.top.len(), 2);
        assert_eq!(c.top[0], [c.id, 700]);
        assert_eq!(c.top[1][1], 500);
        assert_eq!(t.sites.len(), 2);
        assert!(t.sites.iter().find(|s| s.id == c.id).unwrap().domain.contains("github"));
        assert!(t.apps.is_empty());
        let h = db.site_usage_in_hour(dt("2026-01-05 10:00:00")).unwrap();
        assert_eq!((h[0].site.id, h[0].seconds), (c.id, 700));
        let j = serde_json::to_value(&t).unwrap();
        assert!(j["rows"][0]["hours"][0].is_null() && j["rows"][0]["hours"][10]["total"] == 1200);
    }

    #[test]
    fn serializes_camel_case() {
        let b = FocusBlock { date: "2026-01-05".into(), start_hour: 9, end_hour: 12, seconds: 1, top_app: None };
        let j = serde_json::to_value(&b).unwrap();
        assert!(j.get("startHour").is_some() && j.get("endHour").is_some() && j["topApp"].is_null());
        let r = DayRhythm { date: "x".into(), first_hour: None, last_hour: Some(3), active_hours: 1, seconds: 2, late_night_seconds: 2 };
        let j = serde_json::to_value(&r).unwrap();
        assert!(j["firstHour"].is_null() && j["lastHour"] == 3 && j.get("lateNightSeconds").is_some());
        let s = streak_of(App::default(), &[], d(2026, 1, 1));
        let j = serde_json::to_value(&s).unwrap();
        for k in ["activeDays", "currentStreak", "longestStreak", "firstSeen", "lastSeen"] {
            assert!(j.get(k).is_some(), "{k}");
        }
    }
}
