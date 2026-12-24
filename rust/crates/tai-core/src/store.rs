//! Data access for apps, categories and app usage statistics.
//!
//! Ported from the C# `Data`, `AppData` and `Categorys` services with the same
//! semantics, minus their bugs (hour buckets are keyed by their own time and the
//! per-bucket caps are applied consistently).

use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;
use std::sync::Arc;

use anyhow::Result;
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime};
use rusqlite::{params, Connection, OptionalExtension, Row};

use crate::app_names::{find_app, same_name};
use crate::cleared::{Cleared, Writes};
use crate::db::{fmt_dt, parse_dt, Db};
use crate::filter::Filter;
use crate::ledger::{clear_slots, id_csv, rows_text, Items};
use crate::models::*;
use crate::rules::{category_for, RuleKind};
use crate::site_share::moved;
use crate::timeutil::{day_floor, split_days, split_hours};

/// `(bucket time, app, seconds)` rows for export.
pub type ExportRow = (String, App, i64);

pub const HOUR_CAP: i64 = 3600;
pub const DAY_CAP: i64 = 86_400;

fn date_start(d: NaiveDate) -> String {
    fmt_dt(d.and_hms_opt(0, 0, 0).expect("midnight"))
}

fn date_end(d: NaiveDate) -> String {
    fmt_dt(d.and_hms_opt(23, 59, 59).expect("end of day"))
}

pub(crate) fn row_app(r: &Row) -> rusqlite::Result<App> {
    Ok(App {
        id: r.get(0)?,
        name: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
        alias: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
        description: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
        file: r.get::<_, Option<String>>(4)?.unwrap_or_default(),
        category_id: r.get::<_, Option<i64>>(5)?.unwrap_or_default(),
        icon_file: r.get::<_, Option<String>>(6)?.unwrap_or_default(),
        total_time: r.get::<_, Option<i64>>(7)?.unwrap_or_default(),
    })
}

/// The 8 columns [`row_app`] reads, for `AppModels` aliased as `alias`.
///
/// `TotalTime` is derived from the daily rows instead of the stored column: the C# app
/// overwrote that column from a cache loaded at startup whenever it refreshed an app's
/// icon/description, so on long-lived databases it lags far behind (on a 2.5-year real
/// database Chrome showed 1747 h instead of 3272 h). The daily rows are the source of truth.
pub(crate) fn app_cols(alias: &str) -> String {
    format!(
        "{a}.ID, {a}.Name, {a}.Alias, {a}.Description, {a}.File, {a}.CategoryID, {a}.IconFile, \
         (SELECT COALESCE(SUM(x),0) FROM (SELECT MIN(SUM(COALESCE(dl.Time,0)), {DAY_CAP}) x FROM DailyLogModels dl \
          WHERE dl.AppModelID = {a}.ID GROUP BY dl.Date))",
        a = alias
    )
}

/// Day rows merged per `(Date, AppModelID)` and capped at one day, binding `?1`/`?2` = range bounds.
///
/// The writer caps each app-day at 86400 s ([`upsert_capped`]), but 1.x wrote duplicate / oversized day rows
/// (issue #375: "设置" with 10000 h in one month); reads apply the same cap so imported data cannot show more than
/// 24 h per app per day. `extra` is an additional `AND` condition applied before grouping. Same shape as
/// [`merged_hours`].
pub(crate) fn merged_days(extra: &str) -> String {
    format!(
        "SELECT Date, AppModelID, MIN(SUM(COALESCE(Time,0)), {DAY_CAP}) AS Time FROM DailyLogModels \
         WHERE Date >= ?1 AND Date <= ?2 {extra} GROUP BY Date, AppModelID"
    )
}

/// Bounds that cover every stored date, for all-time reads through [`merged_days`] / [`merged_hours`]. Full
/// date-times: the columns are declared `datetime` (NUMERIC affinity), so a bare "9999" would be compared as a number
/// and every text date would sort after it.
pub(crate) const ALL_LO: &str = "0000-01-01 00:00:00";
pub(crate) const ALL_HI: &str = "9999-12-31 23:59:59";

/// Set the stored totals of all apps and websites to what their rows add up to.
pub(crate) const RECOUNT_TOTALS: &str = "
UPDATE AppModels SET TotalTime=(SELECT COALESCE(SUM(Time),0) FROM DailyLogModels WHERE AppModelID=AppModels.ID);
UPDATE WebSiteModels SET Duration=(SELECT COALESCE(SUM(Duration),0) FROM WebBrowseLogModels WHERE SiteId=WebSiteModels.ID);
";

/// `((stats_gen, epoch), app ids left out of statistics)`.
pub(crate) type StatsMemo = ((u64, u64), Arc<HashSet<i64>>);

/// Hour rows merged per `(DataTime, AppModelID)`, binding `?1`/`?2` = range bounds.
///
/// The C# writer could insert several rows for one app-hour (its find-or-insert raced on the
/// thread pool); they are summed and capped at one hour, which is exactly what
/// `upsert_capped` turns them into the next time the bucket is written. `extra` is an
/// additional `AND` condition (e.g. an app filter) applied before grouping.
pub(crate) fn merged_hours(extra: &str) -> String {
    format!(
        "SELECT DataTime, AppModelID, MIN(SUM(COALESCE(Time,0)), {HOUR_CAP}) AS Time FROM HoursLogModels \
         WHERE DataTime >= ?1 AND DataTime <= ?2 {extra} GROUP BY DataTime, AppModelID"
    )
}

fn row_category(r: &Row) -> rusqlite::Result<Category> {
    let dirs: String = r.get::<_, Option<String>>(5)?.unwrap_or_default();
    Ok(Category {
        id: r.get(0)?,
        name: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
        icon_file: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
        color: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
        is_directory_match: r.get::<_, Option<i64>>(4)?.unwrap_or_default() != 0,
        directories: serde_json::from_str(&dirs).unwrap_or_default(),
    })
}

impl Db {
    // ---------------------------------------------------------- statistics filter

    /// Set the rule for apps left out of statistics (`General.HideIgnoredInStats` + the ignore list).
    /// `None` = count every app. Invalidates the memo of matched ids.
    pub fn set_stats_filter(&self, rule: Option<Filter>) {
        // Bump the generation inside the write guard: a reader takes the rule and the generation under one read
        // guard, so it can never pair the old rule with the new generation (and memoise stale ids under it).
        let mut g = self.stats_rule.write();
        *g = rule.map(Arc::new);
        self.stats_gen.fetch_add(1, Ordering::Relaxed);
    }

    /// Ids of the apps left out of statistics (matched by the ignore list on process name / path). Memoised until the
    /// rule changes, an app row is added or edited, or the content is replaced.
    pub(crate) fn stats_hidden(&self, c: &Connection) -> Result<Arc<HashSet<i64>>> {
        // Rule and generation from one read guard (see `set_stats_filter`). App-row changes bump the generation under
        // the connection lock, which the caller holds (`c`), so they cannot interleave either.
        let (rule, gen) = {
            let g = self.stats_rule.read();
            (g.clone(), self.stats_gen.load(Ordering::Relaxed))
        };
        let Some(rule) = rule else { return Ok(Arc::default()) };
        let key = (gen, self.epoch.load(Ordering::Relaxed));
        if let Some((k, ids)) = self.stats_memo.lock().as_ref() {
            if *k == key {
                return Ok(ids.clone());
            }
        }
        let mut s = c.prepare("SELECT ID, Name, File FROM AppModels")?;
        let mut rows = s.query([])?;
        let mut ids = HashSet::new();
        while let Some(r) = rows.next()? {
            let name = r.get::<_, Option<String>>(1)?.unwrap_or_default();
            let file = r.get::<_, Option<String>>(2)?.unwrap_or_default();
            if rule.is_app_ignored(&name, &file) {
                ids.insert(r.get::<_, i64>(0)?);
            }
        }
        let ids = Arc::new(ids);
        *self.stats_memo.lock() = Some((key, ids.clone()));
        Ok(ids)
    }

    /// ` AND <col> NOT IN (...)` for the apps left out of statistics, "" when none are.
    pub(crate) fn stats_excl(&self, c: &Connection, col: &str) -> Result<String> {
        let ids = self.stats_hidden(c)?;
        if ids.is_empty() {
            return Ok(String::new());
        }
        let mut v: Vec<i64> = ids.iter().copied().collect();
        v.sort_unstable();
        Ok(format!(" AND {col} NOT IN ({})", v.iter().map(i64::to_string).collect::<Vec<_>>().join(",")))
    }

    pub(crate) fn apps_changed(&self) {
        self.stats_gen.fetch_add(1, Ordering::Relaxed);
    }

    // ---------------------------------------------------------------- apps

    pub fn all_apps(&self) -> Result<Vec<App>> {
        let c = self.conn();
        let mut s = c.prepare(&format!("SELECT {} FROM AppModels a ORDER BY a.ID", app_cols("a")))?;
        let v = s.query_map([], row_app)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    pub fn app_by_name(&self, name: &str) -> Result<Option<App>> {
        let c = self.conn();
        Ok(app_by_name(&c, name)?)
    }

    pub fn app_by_id(&self, id: i64) -> Result<Option<App>> {
        let c = self.conn();
        let v = c
            .query_row(&format!("SELECT {} FROM AppModels a WHERE a.ID=?1", app_cols("a")), [id], row_app)
            .optional()?;
        Ok(v)
    }

    pub fn apps_by_category(&self, category_id: i64) -> Result<Vec<App>> {
        let c = self.conn();
        let mut s =
            c.prepare(&format!("SELECT {} FROM AppModels a WHERE a.CategoryID=?1 ORDER BY a.ID", app_cols("a")))?;
        let v = s.query_map([category_id], row_app)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    /// Insert if no app with this process name exists (the category rules sort it then); returns the stored app. A row
    /// whose name differs only by case takes this name: 1.x finds no other.
    pub fn ensure_app(&self, name: &str, description: &str, file: &str, icon_file: &str) -> Result<App> {
        let c = self.conn();
        if let Some(a) = app_by_name(&c, name)? {
            if a.name == name || !same_name(&a.name, name) {
                return Ok(a);
            }
            c.execute("UPDATE AppModels SET Name=?2 WHERE ID=?1", params![a.id, name])?;
            self.apps_changed();
            return Ok(App { name: name.into(), ..a });
        }
        let category = category_for(&c, RuleKind::App, name, file);
        c.execute(
            "INSERT INTO AppModels (Name, Alias, Description, File, CategoryID, IconFile, TotalTime) VALUES (?1,'',?2,?3,?5,?4,0)",
            params![name, description, file, icon_file, category],
        )?;
        self.apps_changed();
        Ok(app_by_name(&c, name)?.expect("just inserted"))
    }

    /// Store what Windows says about an app; an empty value keeps the stored one. Alias and category belong to the
    /// user: only an app without a category whose path is read for the first time goes through the rules again.
    pub fn set_app_meta(&self, id: i64, description: &str, file: &str, icon_file: &str) -> Result<()> {
        let c = self.conn();
        let row: Option<(String, bool)> = c
            .query_row(
                "SELECT COALESCE(Name,''), COALESCE(File,'')='' AND COALESCE(CategoryID,0) NOT IN (SELECT ID FROM CategoryModels) FROM AppModels WHERE ID=?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let category = match row {
            Some((name, true)) if !file.is_empty() => category_for(&c, RuleKind::App, &name, file),
            _ => 0,
        };
        c.execute(
            "UPDATE AppModels SET Description=COALESCE(NULLIF(?2,''),Description), File=COALESCE(NULLIF(?3,''),File),
             IconFile=COALESCE(NULLIF(?4,''),IconFile), CategoryID=CASE WHEN ?5>0 THEN ?5 ELSE CategoryID END WHERE ID=?1",
            params![id, description, file, icon_file, category],
        )?;
        self.apps_changed();
        Ok(())
    }

    pub fn set_app_category(&self, app_ids: &[i64], category_id: i64) -> Result<()> {
        let mut c = self.conn();
        let tx = c.transaction()?;
        for id in app_ids {
            tx.execute("UPDATE AppModels SET CategoryID=?2 WHERE ID=?1", params![id, category_id])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn set_app_alias(&self, app_id: i64, alias: &str) -> Result<()> {
        self.conn().execute("UPDATE AppModels SET Alias=?2 WHERE ID=?1", params![app_id, alias])?;
        Ok(())
    }

    // ---------------------------------------------------------- categories

    pub fn categories(&self) -> Result<Vec<Category>> {
        self.categories_in(&self.conn())
    }

    pub(crate) fn categories_in(&self, c: &Connection) -> Result<Vec<Category>> {
        let mut s = c.prepare(
            "SELECT ID, Name, IconFile, Color, IsDirectoryMath, Directories FROM CategoryModels ORDER BY ID",
        )?;
        let v = s.query_map([], row_category)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    /// [`Db::save_category`] for a new category without rules.
    pub fn create_category(&self, cat: &Category) -> Result<i64> {
        Ok(self.save_category(&Category { id: 0, ..cat.clone() }, None, &[])?.id)
    }

    /// Delete a category with its rules and websites and move its apps back to "uncategorized".
    pub fn delete_category(&self, id: i64) -> Result<()> {
        let mut c = self.conn();
        let tx = c.transaction()?;
        let moved = forget_category(&tx, id)?;
        let n = tx.execute("DELETE FROM CategoryModels WHERE ID=?1", [id])?;
        tx.commit()?;
        self.titles_changed();
        log::info!("delete app category {id}: {n} deleted, {moved} app(s) moved to uncategorized");
        Ok(())
    }

    // ---------------------------------------------------------- recording

    /// Record `seconds` of use of `process` starting at `start`.
    ///
    /// Splits across hour and day boundaries; caps each hour at 3600 s and each
    /// day at 86400 s. Leaves out what was cleared since ([`crate::cleared`]). Returns false if the app is unknown.
    pub fn record_app_duration(&self, process: &str, seconds: i64, start: NaiveDateTime) -> Result<bool> {
        if process.is_empty() || seconds <= 0 {
            return Ok(false);
        }
        let mut c = self.conn();
        let Some(app) = app_by_name(&c, process)? else {
            return Ok(false);
        };
        let parts = self.cleared.lock().keep(Writes::App(app.id), start, seconds);
        let tx = c.transaction()?;
        for (start, seconds) in parts {
            tx.execute("UPDATE AppModels SET TotalTime = COALESCE(TotalTime,0) + ?2 WHERE ID=?1", params![app.id, seconds])?;
            for (day, secs) in split_days(start, seconds) {
                upsert_capped(&tx, "DailyLogModels", "Date", app.id, day, secs, DAY_CAP)?;
            }
            for (hour, secs) in split_hours(start, seconds) {
                upsert_capped(&tx, "HoursLogModels", "DataTime", app.id, hour, secs, HOUR_CAP)?;
            }
        }
        tx.commit()?;
        Ok(true)
    }

    /// Record `seconds` credited to `process` through a 关联 group (another app of the group was in the foreground)
    /// starting at `start`. Goes to `LinkLogModels` (one row per app-hour, capped at 3600 s), never to the hour / day
    /// tables, so it does not add to screen time, bars, category totals or rankings (issues #323 / #407). Returns
    /// false if the app is unknown.
    pub fn record_link_duration(&self, process: &str, seconds: i64, start: NaiveDateTime) -> Result<bool> {
        if process.is_empty() || seconds <= 0 {
            return Ok(false);
        }
        let mut c = self.conn();
        let Some(app) = app_by_name(&c, process)? else {
            return Ok(false);
        };
        let parts = self.cleared.lock().keep(Writes::App(app.id), start, seconds);
        let tx = c.transaction()?;
        for (hour, secs) in parts.into_iter().flat_map(|(start, seconds)| split_hours(start, seconds)) {
            upsert_capped(&tx, "LinkLogModels", "DataTime", app.id, hour, secs, HOUR_CAP)?;
        }
        tx.commit()?;
        Ok(true)
    }

    /// Linked seconds of one app per clock hour in `[start, end]` (see [`Db::record_link_duration`]).
    pub fn link_hours(&self, app_id: i64, start: NaiveDate, end: NaiveDate) -> Result<Vec<(NaiveDateTime, i64)>> {
        let c = self.conn();
        link_hour_rows(&c, app_id, &date_start(start), &date_end(end))
    }

    // ---------------------------------------------------------- statistics

    /// Apps with their total seconds between two dates (inclusive), most used first.
    pub fn app_usage(&self, start: NaiveDate, end: NaiveDate, take: Option<usize>, skip: usize) -> Result<Vec<AppUsage>> {
        self.app_usage_with(start, end, take, skip, false)
    }

    /// [`Db::app_usage`] with `include_ignored` = also the apps left out of statistics (the 明细 charts, which follow
    /// the list's own switches like `co_use` / `lifelines` / `hour_profiles`, not the statistics rule).
    pub fn app_usage_with(&self, start: NaiveDate, end: NaiveDate, take: Option<usize>, skip: usize, include_ignored: bool) -> Result<Vec<AppUsage>> {
        self.app_usage_in(&self.conn(), start, end, take, skip, include_ignored)
    }

    pub(crate) fn app_usage_in(&self, c: &Connection, start: NaiveDate, end: NaiveDate, take: Option<usize>, skip: usize, include_ignored: bool) -> Result<Vec<AppUsage>> {
        let excl = if include_ignored { String::new() } else { self.stats_excl(c, "AppModelID")? };
        let limit = take.map(|t| t as i64).unwrap_or(-1);
        let mut s = c.prepare(&format!(
            "SELECT {cols}, t.secs FROM (
                SELECT AppModelID, SUM(Time) AS secs FROM ({days})
                GROUP BY AppModelID HAVING secs > 0) t
             JOIN AppModels a ON a.ID = t.AppModelID
             ORDER BY t.secs DESC, a.ID LIMIT ?3 OFFSET ?4",
            cols = app_cols("a"),
            days = merged_days(&format!("AND AppModelID <> 0{excl}"))
        ))?;
        let v = s
            .query_map(params![date_start(start), date_end(end), limit, skip as i64], |r| {
                Ok(AppUsage::new(row_app(r)?, r.get(8)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    /// Apps used during one clock hour.
    pub fn app_usage_in_hour(&self, hour: NaiveDateTime) -> Result<Vec<AppUsage>> {
        let c = self.conn();
        let mut s = c.prepare(&format!(
            "SELECT {cols}, h.Time FROM ({hours}) h JOIN AppModels a ON a.ID = h.AppModelID
             WHERE h.Time > 0 ORDER BY h.Time DESC, a.ID",
            cols = app_cols("a"),
            hours = merged_hours(&format!("AND AppModelID <> 0{}", self.stats_excl(&c, "AppModelID")?))
        ))?;
        let key = fmt_dt(crate::timeutil::hour_floor(hour));
        let v = s
            .query_map([&key, &key], |r| {
                Ok(AppUsage::new(row_app(r)?, r.get(8)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    pub fn app_count(&self, start: NaiveDate, end: NaiveDate) -> Result<i64> {
        self.app_count_in(&self.conn(), start, end)
    }

    pub(crate) fn app_count_in(&self, c: &Connection, start: NaiveDate, end: NaiveDate) -> Result<i64> {
        let v = c.query_row(
            &format!(
                "SELECT COUNT(DISTINCT AppModelID) FROM DailyLogModels WHERE Date >= ?1 AND Date <= ?2 AND AppModelID <> 0 AND Time > 0{}",
                self.stats_excl(c, "AppModelID")?
            ),
            params![date_start(start), date_end(end)],
            |r| r.get(0),
        )?;
        Ok(v)
    }

    /// Screen time of a range: per-app days capped at 24 h ([`merged_days`]), ignored apps left out when
    /// `HideIgnoredInStats` is on. Linked-app time (`LinkLogModels`) is never part of it.
    pub fn total_seconds(&self, start: NaiveDate, end: NaiveDate) -> Result<i64> {
        self.total_seconds_in(&self.conn(), start, end)
    }

    pub(crate) fn total_seconds_in(&self, c: &Connection, start: NaiveDate, end: NaiveDate) -> Result<i64> {
        let v: Option<i64> = c.query_row(
            &format!("SELECT SUM(Time) FROM ({})", merged_days(&format!("AND AppModelID <> 0{}", self.stats_excl(c, "AppModelID")?))),
            params![date_start(start), date_end(end)],
            |r| r.get(0),
        )?;
        Ok(v.unwrap_or(0))
    }

    /// One app's seconds on one day, capped at 24 h; 0 when it is left out of statistics.
    pub fn app_day_seconds(&self, app_id: i64, day: NaiveDate) -> Result<i64> {
        self.app_day_seconds_in(&self.conn(), app_id, day)
    }

    fn app_day_seconds_in(&self, c: &Connection, app_id: i64, day: NaiveDate) -> Result<i64> {
        let days = merged_days(&format!("AND AppModelID = ?3{}", self.stats_excl(c, "AppModelID")?));
        let v: Option<i64> =
            c.query_row(&format!("SELECT SUM(Time) FROM ({days})"), params![date_start(day), date_end(day), app_id], |r| r.get(0))?;
        Ok(v.unwrap_or(0))
    }

    /// Seconds recorded on `day`: of the app with this process name, and of all apps. None when the database is busy:
    /// the taskbar timer asks every second and must not wait for a long query.
    pub fn live_totals(&self, process: &str, day: NaiveDate) -> Result<Option<(i64, i64)>> {
        let Some(c) = self.conn_within(std::time::Duration::from_millis(50)) else {
            return Ok(None);
        };
        let app = find_app(&c, process)?.map_or(Ok(0), |id| self.app_day_seconds_in(&c, id, day))?;
        Ok(Some((app, self.total_seconds_in(&c, day, day)?)))
    }

    /// 24 hourly buckets for `date`, optionally for a single app.
    pub fn hourly(&self, date: NaiveDate, app_id: Option<i64>) -> Result<Vec<Bucket>> {
        let c = self.conn();
        let mut map = HashMap::new();
        let (sql, has_app) = match app_id {
            Some(_) => (format!("SELECT DataTime, SUM(Time) FROM ({}) GROUP BY DataTime", merged_hours("AND AppModelID = ?3")), true),
            None => {
                let extra = format!("AND AppModelID <> 0{}", self.stats_excl(&c, "AppModelID")?);
                (format!("SELECT DataTime, SUM(Time) FROM ({}) GROUP BY DataTime", merged_hours(&extra)), false)
            }
        };
        let mut s = c.prepare(&sql)?;
        let mut rows = if has_app {
            s.query(params![date_start(date), date_end(date), app_id.unwrap()])?
        } else {
            s.query(params![date_start(date), date_end(date)])?
        };
        while let Some(r) = rows.next()? {
            let t: String = r.get(0)?;
            if let Some(dt) = parse_dt(&t) {
                map.insert(fmt_dt(crate::timeutil::hour_floor(dt)), r.get::<_, i64>(1)?);
            }
        }
        Ok((0..24)
            .map(|h| {
                let key = fmt_dt(date.and_hms_opt(h, 0, 0).expect("hour"));
                Bucket { seconds: *map.get(&key).unwrap_or(&0), time: key }
            })
            .collect())
    }

    /// One bucket per day between `start` and `end`, optionally for a single app.
    pub fn daily(&self, start: NaiveDate, end: NaiveDate, app_id: Option<i64>) -> Result<Vec<Bucket>> {
        let map = self.daily_map(start, end, app_id)?;
        let mut out = Vec::new();
        let mut d = start;
        while d <= end {
            let key = date_start(d);
            out.push(Bucket { seconds: *map.get(&key).unwrap_or(&0), time: key });
            d += Duration::days(1);
        }
        Ok(out)
    }

    /// 12 monthly buckets for `year`, optionally for a single app.
    pub fn monthly(&self, year: i32, app_id: Option<i64>) -> Result<Vec<Bucket>> {
        let (s, e) = crate::timeutil::year_range(year);
        let map = self.daily_map(s, e, app_id)?;
        let mut months = [0i64; 12];
        for (k, v) in map {
            if let Some(dt) = parse_dt(&k) {
                months[dt.month0() as usize] += v;
            }
        }
        Ok((1..=12)
            .map(|m| Bucket {
                time: date_start(NaiveDate::from_ymd_opt(year, m, 1).expect("month")),
                seconds: months[(m - 1) as usize],
            })
            .collect())
    }

    fn daily_map(&self, start: NaiveDate, end: NaiveDate, app_id: Option<i64>) -> Result<HashMap<String, i64>> {
        let c = self.conn();
        let mut map = HashMap::new();
        let mut push = |t: String, v: i64| {
            if let Some(dt) = parse_dt(&t) {
                *map.entry(fmt_dt(day_floor(dt))).or_insert(0) += v;
            }
        };
        match app_id {
            Some(id) => {
                let mut s = c.prepare(&format!("SELECT Date, SUM(Time) FROM ({}) GROUP BY Date", merged_days("AND AppModelID = ?3")))?;
                let mut rows = s.query(params![date_start(start), date_end(end), id])?;
                while let Some(r) = rows.next()? {
                    push(r.get(0)?, r.get(1)?);
                }
            }
            None => {
                let extra = format!("AND AppModelID <> 0{}", self.stats_excl(&c, "AppModelID")?);
                let mut s = c.prepare(&format!("SELECT Date, SUM(Time) FROM ({}) GROUP BY Date", merged_days(&extra)))?;
                let mut rows = s.query(params![date_start(start), date_end(end)])?;
                while let Some(r) = rows.next()? {
                    push(r.get(0)?, r.get(1)?);
                }
            }
        }
        Ok(map)
    }

    /// Per-category seconds for each hour of `date` (stacked day chart).
    pub fn category_hourly(&self, date: NaiveDate) -> Result<Vec<CategoryBucket>> {
        self.category_hourly_in(&self.conn(), date)
    }

    pub(crate) fn category_hourly_in(&self, c: &Connection, date: NaiveDate) -> Result<Vec<CategoryBucket>> {
        let mut s = c.prepare(&format!(
            "SELECT h.DataTime, COALESCE(a.CategoryID,0), SUM(h.Time) FROM ({}) h
             JOIN AppModels a ON a.ID = h.AppModelID
             GROUP BY h.DataTime, a.CategoryID",
            merged_hours(&format!("AND AppModelID <> 0{}", self.stats_excl(c, "AppModelID")?))
        ))?;
        let mut map: HashMap<String, Vec<(i64, i64)>> = HashMap::new();
        let mut rows = s.query(params![date_start(date), date_end(date)])?;
        while let Some(r) = rows.next()? {
            let t: String = r.get(0)?;
            if let Some(dt) = parse_dt(&t) {
                map.entry(fmt_dt(crate::timeutil::hour_floor(dt))).or_default().push((r.get(1)?, r.get(2)?));
            }
        }
        let at = |h: u32| date.and_hms_opt(h, 0, 0).expect("hour");
        let moves = self.hour_moves(c, at(0), at(23))?;
        Ok((0..24)
            .map(|h| {
                let key = fmt_dt(at(h));
                let own = moves.iter().filter(|m| m.hour == at(h)).map(|m| (m.from, m.to, m.secs));
                CategoryBucket { values: moved(map.remove(&key).unwrap_or_default(), own), time: key }
            })
            .collect())
    }

    /// Per-category seconds for each day in a range (stacked week/month chart).
    pub fn category_daily(&self, start: NaiveDate, end: NaiveDate) -> Result<Vec<CategoryBucket>> {
        let c = self.conn();
        let mut s = c.prepare(&format!(
            "SELECT d.Date, COALESCE(a.CategoryID,0), SUM(d.Time) FROM ({}) d
             JOIN AppModels a ON a.ID = d.AppModelID
             GROUP BY d.Date, a.CategoryID",
            merged_days(&self.stats_excl(&c, "AppModelID")?)
        ))?;
        let mut map: HashMap<String, Vec<(i64, i64)>> = HashMap::new();
        let mut rows = s.query(params![date_start(start), date_end(end)])?;
        while let Some(r) = rows.next()? {
            let t: String = r.get(0)?;
            if let Some(dt) = parse_dt(&t) {
                map.entry(fmt_dt(day_floor(dt))).or_default().push((r.get(1)?, r.get(2)?));
            }
        }
        let mut moves: HashMap<NaiveDate, Vec<(i64, i64, i64)>> = HashMap::new();
        for m in self.day_moves(&c, start, end)? {
            moves.entry(m.day).or_default().push((m.from, m.to, m.secs));
        }
        let mut out = Vec::new();
        let mut d = start;
        while d <= end {
            let key = date_start(d);
            out.push(CategoryBucket { values: moved(map.remove(&key).unwrap_or_default(), moves.remove(&d).unwrap_or_default()), time: key });
            d += Duration::days(1);
        }
        Ok(out)
    }

    /// Per-category seconds for each month of `year` (stacked year chart).
    pub fn category_monthly(&self, year: i32) -> Result<Vec<CategoryBucket>> {
        let (s, e) = crate::timeutil::year_range(year);
        let days = self.category_daily(s, e)?;
        let mut months: Vec<HashMap<i64, i64>> = vec![HashMap::new(); 12];
        for b in days {
            if let Some(dt) = parse_dt(&b.time) {
                for (cat, secs) in b.values {
                    *months[dt.month0() as usize].entry(cat).or_insert(0) += secs;
                }
            }
        }
        Ok(months
            .into_iter()
            .enumerate()
            .map(|(i, m)| CategoryBucket {
                time: date_start(NaiveDate::from_ymd_opt(year, i as u32 + 1, 1).expect("month")),
                values: m.into_iter().collect(),
            })
            .collect())
    }

    /// Total seconds per category in a range (radar / pie).
    pub fn category_totals(&self, start: NaiveDate, end: NaiveDate) -> Result<Vec<CategoryTotal>> {
        self.category_totals_in(&self.conn(), start, end)
    }

    pub(crate) fn category_totals_in(&self, c: &Connection, start: NaiveDate, end: NaiveDate) -> Result<Vec<CategoryTotal>> {
        let mut s = c.prepare(&format!(
            "SELECT COALESCE(a.CategoryID,0), SUM(d.Time) FROM ({}) d
             JOIN AppModels a ON a.ID = d.AppModelID
             GROUP BY a.CategoryID ORDER BY 2 DESC, 1",
            merged_days(&self.stats_excl(c, "AppModelID")?)
        ))?;
        let v = s
            .query_map(params![date_start(start), date_end(end)], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<Vec<(i64, i64)>>>()?;
        let moves = self.day_moves(c, start, end)?;
        let any = !moves.is_empty();
        let mut v: Vec<CategoryTotal> =
            moved(v, moves.iter().map(|m| (m.from, m.to, m.secs))).into_iter().map(|(category_id, seconds)| CategoryTotal { category_id, seconds }).collect();
        if any {
            v.sort_by(|a, b| b.seconds.cmp(&a.seconds).then(a.category_id.cmp(&b.category_id)));
        }
        Ok(v)
    }

    // ---------------------------------------------------------- clearing

    /// What [`Db::clear_app`] would remove.
    pub fn app_clear_preview(&self, app_id: i64, r: DateRange) -> Result<AppClear> {
        app_clear_counts(&self.conn(), app_id, r)
    }

    /// Delete the time of one app in `r` and fix its total. Returns what was removed.
    pub fn clear_app(&self, app_id: i64, r: DateRange) -> Result<AppClear> {
        self.clear_app_at(app_id, r, chrono::Local::now().naive_local())
    }

    pub(crate) fn clear_app_at(&self, app_id: i64, r: DateRange, now: NaiveDateTime) -> Result<AppClear> {
        let mut c = self.conn();
        let tx = c.transaction()?;
        let name: String = tx.query_row("SELECT Name FROM AppModels WHERE ID=?1", [app_id], |r| r.get(0)).unwrap_or_default();
        let out = app_clear_counts(&tx, app_id, r)?;
        let rows = clear_slots(&tx, Items::Apps(&[app_id]), r)?;
        tx.execute(
            "UPDATE AppModels SET TotalTime=(SELECT COALESCE(SUM(Time),0) FROM DailyLogModels WHERE AppModelID=?1) WHERE ID=?1",
            [app_id],
        )?;
        tx.commit()?;
        self.cleared.lock().add(Cleared::Apps([app_id].into()), r, now);
        self.titles_changed();
        log::info!("clear app {app_id} ({name}), {}: rows deleted: {}", range_text(r), rows_text(&rows));
        Ok(out)
    }

    /// Delete all app and web statistics between two dates (inclusive).
    pub fn clear_range(&self, start: NaiveDate, end: NaiveDate) -> Result<()> {
        self.clear_range_at(start, end, chrono::Local::now().naive_local())
    }

    pub(crate) fn clear_range_at(&self, start: NaiveDate, end: NaiveDate, now: NaiveDateTime) -> Result<()> {
        let mut c = self.conn();
        let tx = c.transaction()?;
        let r = Some((start, end));
        let rows = clear_slots(&tx, Items::All, r)?;
        tx.execute_batch(RECOUNT_TOTALS)?;
        tx.commit()?;
        self.cleared.lock().add(Cleared::All, r, now);
        drop(c);
        log::info!("clear {}: rows deleted: {}", range_text(r), rows_text(&rows));
        self.web_deleted();
        self.titles_changed();
        Ok(())
    }

    /// Ids of the apps the ignore list matches (by process name or path), whatever `HideIgnoredInStats` says.
    fn ignored_app_ids(c: &Connection, rule: &Filter) -> Result<Vec<i64>> {
        let mut s = c.prepare("SELECT ID, Name, File FROM AppModels ORDER BY ID")?;
        let mut rows = s.query([])?;
        let mut ids = Vec::new();
        while let Some(r) = rows.next()? {
            let name = r.get::<_, Option<String>>(1)?.unwrap_or_default();
            let file = r.get::<_, Option<String>>(2)?.unwrap_or_default();
            if !name.is_empty() && rule.is_app_ignored(&name, &file) {
                ids.push(r.get::<_, i64>(0)?);
            }
        }
        Ok(ids)
    }

    /// Url ids matched by the user's URL ignore list, with their site ids (built-in rules like `chrome://` left out).
    fn ignored_url_ids(c: &Connection, rule: &Filter) -> Result<Vec<i64>> {
        if !rule.has_user_url_rules() {
            return Ok(Vec::new());
        }
        let mut s = c.prepare("SELECT ID, Url FROM WebUrlModels ORDER BY ID")?;
        let mut rows = s.query([])?;
        let mut ids = Vec::new();
        while let Some(r) = rows.next()? {
            let url = r.get::<_, Option<String>>(1)?.unwrap_or_default();
            if rule.is_url_ignored_by_user(&url) {
                ids.push(r.get::<_, i64>(0)?);
            }
        }
        Ok(ids)
    }

    /// What [`Db::clear_ignored`] would remove with this rule (`Filter::new(&config.behavior)`), without changing
    /// anything: apps with recorded time and their seconds (per-day capped, like every read), sites with browse
    /// rows of ignored URLs and those seconds.
    pub fn ignored_data(&self, rule: &Filter) -> Result<IgnoredData> {
        let c = self.conn();
        let apps = Self::ignored_app_ids(&c, rule)?;
        let urls = Self::ignored_url_ids(&c, rule)?;
        Self::ignored_counts(&c, rule, &apps, &urls)
    }

    /// The counts of [`Db::ignored_data`] for already matched app / URL ids.
    fn ignored_counts(c: &Connection, rule: &Filter, apps: &[i64], urls: &[i64]) -> Result<IgnoredData> {
        let mut out = IgnoredData { url_rules: rule.has_user_url_rules(), ..Default::default() };
        if !apps.is_empty() {
            let sql = format!(
                "SELECT COUNT(DISTINCT AppModelID), COALESCE(SUM(Time),0) FROM ({}) WHERE Time > 0",
                merged_days(&format!("AND AppModelID IN ({})", id_csv(apps)))
            );
            let (n, secs): (i64, i64) = c.query_row(&sql, params![ALL_LO, ALL_HI], |r| Ok((r.get(0)?, r.get(1)?)))?;
            out.apps = n as usize;
            out.app_seconds = secs;
        }
        if !urls.is_empty() {
            let (n, secs): (i64, i64) = c.query_row(
                &format!(
                    "SELECT COUNT(DISTINCT SiteId), COALESCE(SUM(Duration),0) FROM WebBrowseLogModels WHERE UrlId IN ({}) AND Duration > 0",
                    id_csv(urls)
                ),
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            out.sites = n as usize;
            out.site_seconds = secs;
        }
        Ok(out)
    }

    /// Delete the statistics of every app matched by the ignore list (day, hour and linked rows; the app rows and
    /// their categories stay) and the browse rows of every URL matched by the user's URL ignore list (#383). Totals
    /// are recomputed. Returns what was removed (see [`Db::ignored_data`]).
    pub fn clear_ignored(&self, rule: &Filter) -> Result<IgnoredData> {
        self.clear_ignored_at(rule, chrono::Local::now().naive_local())
    }

    pub(crate) fn clear_ignored_at(&self, rule: &Filter, now: NaiveDateTime) -> Result<IgnoredData> {
        // One connection lock for match, count and delete: the counts are those of the rows deleted, and the app /
        // URL scan runs once.
        let mut c = self.conn();
        let tx = c.transaction()?;
        let apps = Self::ignored_app_ids(&tx, rule)?;
        let urls = Self::ignored_url_ids(&tx, rule)?;
        let before = Self::ignored_counts(&tx, rule, &apps, &urls)?;
        let app_rows = clear_slots(&tx, Items::Apps(&apps), None)?;
        let web_rows = clear_slots(&tx, Items::Urls(&urls), None)?;
        if !apps.is_empty() {
            tx.execute(&format!("UPDATE AppModels SET TotalTime=0 WHERE ID IN ({})", id_csv(&apps)), [])?;
        }
        if !urls.is_empty() {
            tx.execute(
                "UPDATE WebSiteModels SET Duration=(SELECT COALESCE(SUM(Duration),0) FROM WebBrowseLogModels WHERE SiteId=WebSiteModels.ID)",
                [],
            )?;
        }
        tx.commit()?;
        {
            let mut m = self.cleared.lock();
            m.add(Cleared::Apps(apps.iter().copied().collect()), None, now);
            m.add(Cleared::Urls(urls.iter().copied().collect()), None, now);
        }
        drop(c);
        log::info!(
            "clear ignored: {} app(s) matched ({} with time, {} s), rows deleted: {}; {} url(s) matched ({} site(s), {} s), rows deleted: {}",
            apps.len(),
            before.apps,
            before.app_seconds,
            rows_text(&app_rows),
            urls.len(),
            before.sites,
            before.site_seconds,
            rows_text(&web_rows)
        );
        if !urls.is_empty() {
            self.web_deleted();
        }
        self.titles_changed();
        Ok(before)
    }

    /// Daily and hourly rows for export, capped like every read (#375).
    pub fn export_rows(&self, start: NaiveDate, end: NaiveDate) -> Result<(Vec<ExportRow>, Vec<ExportRow>)> {
        let c = self.conn();
        let cols = app_cols("a");
        let q = |rows: String, col: &str| -> Result<Vec<ExportRow>> {
            let mut s = c.prepare(&format!(
                "SELECT {cols}, l.{col}, l.Time FROM ({rows}) l JOIN AppModels a ON a.ID=l.AppModelID
                 WHERE l.Time>0 ORDER BY l.{col}, l.Time DESC, a.ID"
            ))?;
            let v = s
                .query_map(params![date_start(start), date_end(end)], |r| Ok((r.get(8)?, row_app(r)?, r.get(9)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(v)
        };
        Ok((q(merged_days(""), "Date")?, q(merged_hours(""), "DataTime")?))
    }

    /// `(yyyy-MM-dd, app id, seconds)` per app and day, each capped at one day like every read. Like the export, with
    /// the apps left out of statistics.
    pub(crate) fn app_day_rows(&self, start: NaiveDate, end: NaiveDate) -> Result<Vec<(String, i64, i64)>> {
        let c = self.conn();
        let mut s = c.prepare(&format!(
            "SELECT substr(Date,1,10) d, AppModelID, Time FROM ({}) WHERE Time > 0 ORDER BY d, Time DESC, AppModelID",
            merged_days("AND AppModelID <> 0")
        ))?;
        let v = s
            .query_map(params![date_start(start), date_end(end)], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }
}

/// `(clock hour, seconds)` of one app's linked time in `[lo, hi]`, merged per hour and capped.
pub(crate) fn link_hour_rows(c: &Connection, app_id: i64, lo: &str, hi: &str) -> Result<Vec<(NaiveDateTime, i64)>> {
    let mut s = c.prepare(&format!(
        "SELECT DataTime, MIN(SUM(COALESCE(Time,0)), {HOUR_CAP}) FROM LinkLogModels
         WHERE AppModelID = ?1 AND DataTime >= ?2 AND DataTime <= ?3 GROUP BY DataTime"
    ))?;
    let mut rows = s.query(params![app_id, lo, hi])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        let t: Option<String> = r.get(0)?;
        let v = r.get::<_, Option<i64>>(1)?.unwrap_or(0);
        if let (Some(t), true) = (t.as_deref().and_then(parse_dt), v > 0) {
            out.push((crate::timeutil::hour_floor(t), v));
        }
    }
    Ok(out)
}

/// The time of one app in `r` as its page counts it: every day and every linked hour capped.
fn app_clear_counts(c: &Connection, app_id: i64, r: DateRange) -> Result<AppClear> {
    let (lo, hi) = r.map_or_else(|| (ALL_LO.to_string(), ALL_HI.to_string()), |(a, b)| (date_start(a), date_end(b)));
    let (seconds, days) = c.query_row(
        &format!("SELECT COALESCE(SUM(Time),0), COUNT(*) FROM ({}) WHERE Time>0", merged_days("AND AppModelID=?3")),
        params![lo, hi, app_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let link_seconds = c.query_row(
        &format!(
            "SELECT COALESCE(SUM(x),0) FROM (SELECT MIN(SUM(COALESCE(Time,0)), {HOUR_CAP}) x FROM LinkLogModels
             WHERE DataTime>=?1 AND DataTime<=?2 AND AppModelID=?3 GROUP BY DataTime)"
        ),
        params![lo, hi, app_id],
        |r| r.get(0),
    )?;
    Ok(AppClear { seconds, link_seconds, days })
}

/// For the log.
pub(crate) fn range_text(r: DateRange) -> String {
    r.map_or_else(|| "all time".into(), |(a, b)| format!("{a}..{b}"))
}

/// Nothing belongs to the app category `id` any more. Returns the number of apps it had.
pub(crate) fn forget_category(tx: &Connection, id: i64) -> Result<usize> {
    let apps = tx.execute("UPDATE AppModels SET CategoryID=0 WHERE CategoryID=?1", [id])?;
    tx.execute("DELETE FROM CategoryRuleModels WHERE Kind IN ('app','title') AND CategoryID=?1", [id])?;
    tx.execute("DELETE FROM SiteAppCategoryModels WHERE CategoryID=?1", [id])?;
    Ok(apps)
}

fn app_by_name(c: &Connection, name: &str) -> rusqlite::Result<Option<App>> {
    let Some(id) = find_app(c, name)? else { return Ok(None) };
    c.query_row(&format!("SELECT {} FROM AppModels a WHERE a.ID=?1", app_cols("a")), [id], row_app).optional()
}

/// Add `secs` to the row for `(app, bucket)`, creating it if needed, capped at `cap`.
/// If duplicate rows already exist for the bucket (left by the old C# bug), they are
/// merged into one so totals stay correct.
fn upsert_capped(
    tx: &rusqlite::Transaction,
    table: &str,
    col: &str,
    app_id: i64,
    bucket: NaiveDateTime,
    secs: i64,
    cap: i64,
) -> Result<()> {
    let key = fmt_dt(bucket);
    let mut s = tx.prepare(&format!("SELECT ID, Time FROM {table} WHERE AppModelID=?1 AND {col}=?2 ORDER BY ID"))?;
    let rows: Vec<(i64, i64)> = s
        .query_map(params![app_id, key], |r| Ok((r.get(0)?, r.get::<_, Option<i64>>(1)?.unwrap_or(0))))?
        .collect::<rusqlite::Result<_>>()?;
    match rows.split_first() {
        None => {
            tx.execute(
                &format!("INSERT INTO {table} ({col}, Time, AppModelID) VALUES (?1, ?2, ?3)"),
                params![key, secs.min(cap), app_id],
            )?;
        }
        Some(((keep, _), rest)) => {
            let existing: i64 = rows.iter().map(|(_, t)| t).sum();
            tx.execute(&format!("UPDATE {table} SET Time=?2 WHERE ID=?1"), params![keep, (existing + secs).min(cap)])?;
            for (id, _) in rest {
                tx.execute(&format!("DELETE FROM {table} WHERE ID=?1"), [id])?;
            }
        }
    }
    Ok(())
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

    /// #383: clearing the ignored apps / sites removes their rows (and only theirs), reports what it removed and
    /// leaves the app / site rows in place. Built-in URL rules (chrome://) are not part of it.
    #[test]
    fn clear_ignored_removes_only_matched_apps_and_urls() {
        use crate::config::Behavior;
        let db = Db::open_in_memory().unwrap();
        for (n, f) in [("steam", r"C:\s\steam.exe"), ("game", r"C:\Games\game.exe"), ("code", r"C:\code.exe"), ("idle", r"C:\Games\idle.exe")] {
            db.ensure_app(n, "", f, "").unwrap();
        }
        db.record_app_duration("steam", 3600, dt("2026-01-05 10:00:00")).unwrap();
        db.record_app_duration("game", 1800, dt("2026-01-06 10:00:00")).unwrap();
        db.record_app_duration("code", 600, dt("2026-01-05 10:00:00")).unwrap();
        db.record_link_duration("steam", 60, dt("2026-01-05 12:00:00")).unwrap();
        db.record_web_duration("https://ads.example.com/a", "", 120, dt("2026-01-05 10:00:00")).unwrap();
        db.record_web_duration("https://github.com/x", "", 300, dt("2026-01-05 10:00:00")).unwrap();
        db.record_web_duration("chrome://settings", "", 30, dt("2026-01-05 10:00:00")).unwrap();
        let b = Behavior {
            ignore_process_list: vec!["steam".into(), r"^C:\\Games\\.*".into()],
            ignore_url_list: vec!["ads.example.com".into()],
            ..Default::default()
        };
        let rule = Filter::new(&b);
        let want = IgnoredData { apps: 2, app_seconds: 5400, sites: 1, site_seconds: 120, url_rules: true };
        assert_eq!(db.ignored_data(&rule).unwrap(), want, "idle has no time, so 2 apps");
        assert_eq!(db.clear_ignored(&rule).unwrap(), want);
        assert_eq!(db.ignored_data(&rule).unwrap(), IgnoredData { url_rules: true, ..Default::default() });
        assert_eq!(db.total_seconds(d(2026, 1, 1), d(2026, 1, 31)).unwrap(), 600, "only code is left");
        let steam = db.app_by_name("steam").unwrap().unwrap();
        assert_eq!(steam.total_time, 0);
        assert!(db.link_hours(steam.id, d(2026, 1, 5), d(2026, 1, 5)).unwrap().is_empty());
        assert_eq!(db.all_apps().unwrap().len(), 4, "app rows stay");
        let (web, sites, _) = db.web_totals(d(2026, 1, 5), d(2026, 1, 5)).unwrap();
        assert_eq!((web, sites), (330, 2), "github + chrome:// stay");
        assert_eq!(db.all_sites().unwrap().iter().find(|s| s.domain == "ads.example.com").unwrap().duration, 0);
        // no URL rules: sites are not touched and not counted
        let none = Filter::new(&Behavior { ignore_process_list: vec!["code".into()], ..Default::default() });
        assert_eq!(db.ignored_data(&none).unwrap(), IgnoredData { apps: 1, app_seconds: 600, ..Default::default() });
    }

    fn db_with_app() -> Db {
        let db = Db::open_in_memory().unwrap();
        db.ensure_app("testproc", "Test", r"C:\t.exe", "").unwrap();
        db
    }

    #[test]
    fn records_across_hours_correctly() {
        let db = db_with_app();
        db.record_app_duration("testproc", 5400, dt("2026-01-05 10:30:00")).unwrap();
        db.record_app_duration("testproc", 600, dt("2026-01-05 11:10:00")).unwrap();
        db.record_app_duration("testproc", 300, dt("2026-01-05 10:50:00")).unwrap();
        let h = db.hourly(d(2026, 1, 5), None).unwrap();
        assert_eq!(h[10].seconds, 2100);
        assert_eq!(h[11].seconds, 3600);
        assert!(h.iter().all(|b| b.seconds <= 3600));
        assert_eq!(db.total_seconds(d(2026, 1, 5), d(2026, 1, 5)).unwrap(), 6300);
    }

    /// The scenario that broke the C# version: an hour row exists, then a session spanning it.
    #[test]
    fn spanning_session_keeps_hours_separate() {
        let db = db_with_app();
        db.record_app_duration("testproc", 1800, dt("2026-01-06 11:20:00")).unwrap();
        db.record_app_duration("testproc", 5400, dt("2026-01-06 10:30:00")).unwrap();
        let h = db.hourly(d(2026, 1, 6), None).unwrap();
        assert_eq!(h[10].seconds, 1800);
        assert_eq!(h[11].seconds, 3600);
    }

    #[test]
    fn merges_duplicate_rows_left_by_old_bug() {
        let db = db_with_app();
        {
            let c = db.conn();
            c.execute("INSERT INTO HoursLogModels (DataTime, Time, AppModelID) VALUES ('2026-01-07 09:00:00', 1000, 1)", []).unwrap();
            c.execute("INSERT INTO HoursLogModels (DataTime, Time, AppModelID) VALUES ('2026-01-07 09:00:00', 500, 1)", []).unwrap();
        }
        db.record_app_duration("testproc", 100, dt("2026-01-07 09:30:00")).unwrap();
        let n: i64 = db.conn().query_row("SELECT COUNT(*) FROM HoursLogModels WHERE DataTime='2026-01-07 09:00:00'", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
        assert_eq!(db.hourly(d(2026, 1, 7), None).unwrap()[9].seconds, 1600);
    }

    /// Legacy C# databases hold several rows for one (DataTime, app) (247 such groups in a
    /// real 2.5-year database, e.g. chrome 3600+3600 at 2024-08-23 18:00). Reads must merge
    /// them into one capped app-hour, without needing a write to that bucket first.
    fn insert_dup_hour_rows(db: &Db) {
        let c = db.conn();
        for t in [3600, 3600] {
            c.execute("INSERT INTO HoursLogModels (DataTime, Time, AppModelID) VALUES ('2024-08-23 18:00:00', ?1, 1)", [t]).unwrap();
        }
        c.execute("INSERT INTO HoursLogModels (DataTime, Time, AppModelID) VALUES ('2024-08-23 19:00:00', 2189, 1)", []).unwrap();
        c.execute("INSERT INTO HoursLogModels (DataTime, Time, AppModelID) VALUES ('2024-08-23 19:00:00', 1000, 1)", []).unwrap();
        c.execute("INSERT INTO HoursLogModels (DataTime, Time, AppModelID) VALUES ('2024-08-23 19:00:00', 300, 2)", []).unwrap();
    }

    #[test]
    fn duplicate_legacy_hour_rows_read_as_one_capped_app_hour() {
        let db = db_with_app();
        db.ensure_app("other", "", "", "").unwrap();
        insert_dup_hour_rows(&db);
        let in_hour = db.app_usage_in_hour(dt("2024-08-23 18:30:00")).unwrap();
        assert_eq!(in_hour.len(), 1, "one app must be listed once per hour");
        assert_eq!(in_hour[0].seconds, 3600);
        let in_hour = db.app_usage_in_hour(dt("2024-08-23 19:00:00")).unwrap();
        assert_eq!(in_hour.iter().map(|u| (u.app.id, u.seconds)).collect::<Vec<_>>(), [(1, 3189), (2, 300)]);
        let h = db.hourly(d(2024, 8, 23), None).unwrap();
        assert_eq!(h[18].seconds, 3600, "7200 of duplicates is not 2 hours of use in one hour");
        assert_eq!(h[19].seconds, 3489);
        assert_eq!(db.hourly(d(2024, 8, 23), Some(1)).unwrap()[18].seconds, 3600);
        let cat = db.category_hourly(d(2024, 8, 23)).unwrap();
        assert_eq!(cat[18].values, vec![(0, 3600)]);
    }

    /// The C# app overwrote `TotalTime` from a stale startup cache, so the stored column lags
    /// (Chrome: 1747 h stored vs 3272 h of daily rows on the real database). The all-time
    /// total shown as "累计" is derived from the daily rows.
    #[test]
    fn total_time_is_derived_from_daily_rows_not_stale_column() {
        let db = db_with_app();
        db.record_app_duration("testproc", 500, dt("2026-01-05 08:00:00")).unwrap();
        db.record_app_duration("testproc", 700, dt("2026-02-05 08:00:00")).unwrap();
        db.conn().execute("UPDATE AppModels SET TotalTime = 42 WHERE ID = 1", []).unwrap();
        assert_eq!(db.app_by_id(1).unwrap().unwrap().total_time, 1200);
        assert_eq!(db.all_apps().unwrap()[0].total_time, 1200);
        assert_eq!(db.app_by_name("testproc").unwrap().unwrap().total_time, 1200);
        let u = db.app_usage(d(2026, 1, 1), d(2026, 1, 31), None, 0).unwrap();
        assert_eq!((u[0].seconds, u[0].app.total_time), (500, 1200));
        assert_eq!(db.app_usage_in_hour(dt("2026-02-05 08:00:00")).unwrap()[0].app.total_time, 1200);
    }

    /// Ties in seconds must not reorder between calls (take/skip pages and top-N lists).
    #[test]
    fn usage_ranking_ties_break_by_id() {
        let db = db_with_app();
        db.ensure_app("b", "", "", "").unwrap();
        db.ensure_app("c", "", "", "").unwrap();
        let t = dt("2026-01-05 08:00:00");
        for n in ["c", "testproc", "b"] {
            db.record_app_duration(n, 100, t).unwrap();
        }
        let ids: Vec<i64> = db.app_usage(d(2026, 1, 5), d(2026, 1, 5), None, 0).unwrap().iter().map(|u| u.app.id).collect();
        assert_eq!(ids, [1, 2, 3]);
        assert_eq!(db.app_usage(d(2026, 1, 5), d(2026, 1, 5), Some(1), 1).unwrap()[0].app.id, 2);
    }

    /// #375: 1.x left several / oversized day rows for one app-day ("设置" with 10000 h in a month). Every daily read
    /// caps an app-day at 24 h, like the hour reads cap an app-hour at 1 h.
    #[test]
    fn oversized_legacy_day_rows_are_capped_on_read() {
        let db = db_with_app();
        db.ensure_app("other", "", r"C:\o.exe", "").unwrap();
        {
            let c = db.conn();
            for t in [80_000, 80_000, 500_000] {
                c.execute("INSERT INTO DailyLogModels (Date, Time, AppModelID) VALUES ('2025-02-03 00:00:00', ?1, 1)", [t]).unwrap();
            }
            c.execute("INSERT INTO DailyLogModels (Date, Time, AppModelID) VALUES ('2025-02-04 00:00:00', 3600, 1)", []).unwrap();
            c.execute("INSERT INTO DailyLogModels (Date, Time, AppModelID) VALUES ('2025-02-03 00:00:00', 1200, 2)", []).unwrap();
        }
        let (s, e) = (d(2025, 2, 1), d(2025, 2, 28));
        assert_eq!(db.total_seconds(s, e).unwrap(), DAY_CAP + 3600 + 1200);
        let u = db.app_usage(s, e, None, 0).unwrap();
        assert_eq!(u.iter().map(|x| (x.app.id, x.seconds)).collect::<Vec<_>>(), [(1, DAY_CAP + 3600), (2, 1200)]);
        assert_eq!(u[0].app.total_time, DAY_CAP + 3600, "all-time total is capped per day too");
        assert_eq!(db.app_by_id(1).unwrap().unwrap().total_time, DAY_CAP + 3600);
        let days = db.daily(s, e, None).unwrap();
        assert_eq!(days[2].seconds, DAY_CAP + 1200);
        assert_eq!(db.daily(s, e, Some(1)).unwrap()[2].seconds, DAY_CAP);
        assert_eq!(db.monthly(2025, Some(1)).unwrap()[1].seconds, DAY_CAP + 3600);
        assert_eq!(db.category_daily(s, e).unwrap()[2].values, vec![(0, DAY_CAP + 1200)]);
        assert_eq!(db.category_totals(s, e).unwrap()[0].seconds, DAY_CAP + 3600 + 1200);
        let cat = db.app_catalog(s, e, s, e, None, None).unwrap();
        let big = cat.iter().find(|r| r.app.id == 1).unwrap();
        assert_eq!((big.total, big.period, big.days), (DAY_CAP + 3600, DAY_CAP + 3600, 2));
        let tl = db.category_timeline(crate::catalog::Kind::App, e, 1).unwrap();
        assert_eq!(tl.cats[0].total, DAY_CAP + 3600 + 1200);
    }

    /// #352 / #375: with HideIgnoredInStats on, apps on the ignore list are left out of totals, rankings, charts and
    /// category totals; the 明细 catalogue still lists them (flagged `ignored`).
    #[test]
    fn ignored_apps_are_left_out_of_statistics() {
        use crate::config::{Behavior, Config};
        let db = db_with_app();
        db.ensure_app("SystemSettings", "设置", r"C:\Windows\ImmersiveControlPanel\SystemSettings.exe", "").unwrap();
        let t = dt("2026-01-05 10:00:00");
        db.record_app_duration("testproc", 600, t).unwrap();
        db.record_app_duration("SystemSettings", 900, t).unwrap();
        let day = d(2026, 1, 5);
        let mut cfg = Config { behavior: Behavior { ignore_process_list: vec!["SystemSettings".into()], ..Default::default() }, ..Default::default() };
        assert!(cfg.general.hide_ignored_in_stats);
        db.set_stats_filter(cfg.stats_filter());
        assert_eq!(db.total_seconds(day, day).unwrap(), 600);
        assert_eq!(db.app_count(day, day).unwrap(), 1);
        assert_eq!(db.app_usage(day, day, None, 0).unwrap().len(), 1);
        assert_eq!(db.app_usage_with(day, day, None, 0, true).unwrap().len(), 2, "明细 charts include ignored apps");
        assert_eq!(db.app_usage_in_hour(t).unwrap().len(), 1);
        assert_eq!(db.hourly(day, None).unwrap()[10].seconds, 600);
        assert_eq!(db.hourly(day, Some(2)).unwrap()[10].seconds, 900, "the app's own series stays");
        assert_eq!(db.daily(day, day, None).unwrap()[0].seconds, 600);
        assert_eq!(db.category_totals(day, day).unwrap()[0].seconds, 600);
        assert_eq!(db.category_hourly(day).unwrap()[10].values, vec![(0, 600)]);
        assert_eq!(db.category_timeline(crate::catalog::Kind::App, day, 1).unwrap().cats[0].total, 600);
        assert_eq!(db.app_trends(day, day, 5).unwrap().len(), 1);
        let cat = db.app_catalog(day, day, day, day, None, Some(&crate::filter::Filter::new(&cfg.behavior))).unwrap();
        assert_eq!(cat.len(), 2, "明细 keeps ignored apps");
        assert!(cat.iter().any(|r| r.ignored));
        // a regex entry matching the path works the same, and a new matching app is picked up
        cfg.behavior.ignore_process_list = vec![r"^C:\\Games\\.*".into()];
        db.set_stats_filter(cfg.stats_filter());
        assert_eq!(db.total_seconds(day, day).unwrap(), 1500);
        db.ensure_app("game", "", r"C:\Games\game.exe", "").unwrap();
        db.record_app_duration("game", 300, t).unwrap();
        assert_eq!(db.total_seconds(day, day).unwrap(), 1500);
        // switched off: everything counts again
        cfg.general.hide_ignored_in_stats = false;
        db.set_stats_filter(cfg.stats_filter());
        assert_eq!(db.total_seconds(day, day).unwrap(), 1800);
    }

    #[test]
    fn unknown_app_is_ignored() {
        let db = Db::open_in_memory().unwrap();
        assert!(!db.record_app_duration("nope", 10, dt("2026-01-05 10:00:00")).unwrap());
    }

    #[test]
    fn usage_ranking_take_skip() {
        let db = db_with_app();
        db.ensure_app("b", "", "", "").unwrap();
        db.ensure_app("c", "", "", "").unwrap();
        let t = dt("2026-01-05 08:00:00");
        db.record_app_duration("testproc", 300, t).unwrap();
        db.record_app_duration("b", 200, t).unwrap();
        db.record_app_duration("c", 100, t).unwrap();
        let all = db.app_usage(d(2026, 1, 5), d(2026, 1, 5), None, 0).unwrap();
        assert_eq!(all.iter().map(|u| u.app.name.as_str()).collect::<Vec<_>>(), ["testproc", "b", "c"]);
        let more = db.app_usage(d(2026, 1, 5), d(2026, 1, 5), Some(1), 1).unwrap();
        assert_eq!(more[0].app.name, "b");
        assert_eq!(db.app_count(d(2026, 1, 5), d(2026, 1, 5)).unwrap(), 3);
    }

    #[test]
    fn category_totals_and_delete() {
        let db = db_with_app();
        let cat = db.create_category(&Category { name: "Work".into(), ..Default::default() }).unwrap();
        db.set_app_category(&[1], cat).unwrap();
        db.record_app_duration("testproc", 120, dt("2026-01-05 08:00:00")).unwrap();
        let t = db.category_totals(d(2026, 1, 5), d(2026, 1, 5)).unwrap();
        assert_eq!(t[0].category_id, cat);
        db.delete_category(cat).unwrap();
        assert_eq!(db.app_by_id(1).unwrap().unwrap().category_id, 0);
    }

    #[test]
    fn clear_app_fixes_total() {
        let db = db_with_app();
        db.record_app_duration("testproc", 100, dt("2026-01-05 08:00:00")).unwrap();
        db.record_app_duration("testproc", 50, dt("2026-02-05 08:00:00")).unwrap();
        db.clear_app(1, Some(crate::timeutil::month_range(2026, 1))).unwrap();
        assert_eq!(db.app_by_id(1).unwrap().unwrap().total_time, 50);
    }

    #[test]
    fn monthly_and_daily_series() {
        let db = db_with_app();
        db.record_app_duration("testproc", 100, dt("2026-03-05 08:00:00")).unwrap();
        let m = db.monthly(2026, Some(1)).unwrap();
        assert_eq!(m.len(), 12);
        assert_eq!(m[2].seconds, 100);
        let days = db.daily(d(2026, 3, 1), d(2026, 3, 31), None).unwrap();
        assert_eq!(days.len(), 31);
        assert_eq!(days[4].seconds, 100);
    }
}
