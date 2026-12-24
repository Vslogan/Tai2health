//! Window titles in the database: `WindowTitleModels` (the texts, per app) and `TitleHourLogModels` (seconds per app,
//! clock hour and title). 1.x never reads them.
//!
//! They only say what an app's time was made of: the titles of an hour never add up to more than the app has there, and
//! what is missing has no title. `Hour` is the number yyyyMMddHH, `TitleID` 0 = other windows. The tables have no lines
//! in the ledger (`ledger.rs`), so they are not in its list of time tables; clearing goes through [`clear_title_rows`].

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::Ordering;

use anyhow::Result;
use chrono::{Local, NaiveDate, NaiveDateTime, Timelike};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::app_names::find_app;
use crate::cleared::{Cleared, Writes};
use crate::db::{fmt_dt, Db};
use crate::ledger::{day_slot, slot_text, Items, SlotItem, Slots};
use crate::models::DateRange;
use crate::session::TitleSpan;
use crate::store::{merged_hours, HOUR_CAP};
use crate::timeutil::split_hours;
use crate::web_insights::is_browser_process;
use crate::window_rules::TitleRules;

/// Different titles an app keeps per day. A program that writes something new into its title all the time would fill
/// the database otherwise; the shortest one makes room and counts as other windows.
pub const TITLES_PER_DAY: i64 = 200;

/// `TitleHourLogModels.TitleID` of windows without a title of their own.
pub(crate) const OTHER: i64 = 0;

/// `(clock hour, app id, title, seconds)`; no title = other windows.
pub(crate) type WindowHour = (String, i64, Option<String>, i64);

/// Rows of each list of [`AppWindows`].
const MAX_WINDOWS: usize = 1000;

/// One window of an app; windows with the same title are one.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowRow {
    pub name: String,
    pub secs: i64,
    /// The last hour it was used in, `yyyy-MM-dd HH:00:00`.
    pub last: String,
    /// The category its rule puts it into; None = it counts with the app.
    pub cat_id: Option<i64>,
    pub rule_id: Option<i64>,
    /// The text of the rule.
    pub rule: Option<String>,
}

/// What an app's time in a period was made of ([`Db::app_windows`]).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppWindows {
    /// Used in the period, the longest first, at most [`MAX_WINDOWS`].
    pub rows: Vec<WindowRow>,
    /// Windows from before or after the period only, with their time of all records; as many.
    pub older: Vec<WindowRow>,
    /// All of them, also those that are not in the lists.
    pub count: usize,
    pub older_count: usize,
    /// The app's time in the period. What `named_secs` and `other_secs` leave of it has no title recorded.
    pub app_secs: i64,
    pub named_secs: i64,
    pub other_secs: i64,
}

/// Seconds of a window and the last hour they are from.
#[derive(Default, Clone, Copy)]
struct Used {
    secs: i64,
    last: u32,
}

impl Used {
    fn add(&mut self, secs: i64, hour: u32) {
        self.secs += secs;
        self.last = self.last.max(hour);
    }
}

fn hour_key(t: NaiveDateTime) -> i64 {
    i64::from(day_slot(t.date()) + t.hour())
}

/// What the titles of an hour count for when the app has `app_secs` there: the same, or less in proportion when they
/// add up to more (an hour that was changed by an import or by 1.x).
pub(crate) fn fit_hour(app_secs: i64, titles: &[i64]) -> Vec<i64> {
    let sum: i64 = titles.iter().sum();
    let app = app_secs.max(0);
    titles.iter().map(|t| if sum <= app { *t } else { t * app / sum }).collect()
}

/// Delete the texts no hour uses any more. `cond` is a condition on `AppModelID`.
pub(crate) fn drop_unused(c: &Connection, cond: &str) -> Result<usize> {
    Ok(c.execute(
        &format!("DELETE FROM WindowTitleModels WHERE {cond} AND ID NOT IN (SELECT TitleID FROM TitleHourLogModels WHERE {cond})"),
        [],
    )?)
}

/// Delete the titles of `items` in `r`, part of every clear. Returns the deleted hour rows, None when this is not about
/// apps.
pub(crate) fn clear_title_rows(tx: &Connection, items: Items, r: DateRange) -> Result<Option<usize>> {
    let Some(cond) = items.sql(SlotItem::App, "AppModelID") else { return Ok(None) };
    let hours = r.map(|(a, b)| format!(" AND Hour>={} AND Hour<={}", day_slot(a), day_slot(b) + 99)).unwrap_or_default();
    // Overwrite what is deleted. Copies in free pages of the past can stay, so no text of the app promises more.
    tx.execute_batch("PRAGMA secure_delete=ON")?;
    let out = (|| {
        let n = tx.execute(&format!("DELETE FROM TitleHourLogModels WHERE {cond}{hours}"), [])?;
        drop_unused(tx, &cond)?;
        Ok(Some(n))
    })();
    tx.execute_batch("PRAGMA secure_delete=OFF")?;
    out
}

/// Delete the titles of hours that have less app time than titles, and texts nobody uses: clearing in 1.x leaves them
/// behind. Returns the deleted hour rows and texts.
pub(crate) fn repair(c: &Connection) -> Result<(usize, usize)> {
    let n = c.execute(
        "DELETE FROM TitleHourLogModels WHERE (AppModelID, Hour) IN (
            SELECT t.AppModelID, t.Hour FROM TitleHourLogModels t GROUP BY t.AppModelID, t.Hour
            HAVING SUM(t.Time) > COALESCE((SELECT MIN(?1, SUM(h.Time)) FROM HoursLogModels h WHERE h.AppModelID=t.AppModelID
              AND h.DataTime=printf('%04d-%02d-%02d %02d:00:00', t.Hour/1000000, t.Hour/10000%100, t.Hour/100%100, t.Hour%100)), 0))",
        [HOUR_CAP],
    )?;
    Ok((n, drop_unused(c, "1")?))
}

/// Which titles an hour gets that a merge made `gain` seconds longer. `titles`: `(title, seconds there, seconds here)`,
/// "" = other windows. First every title up to what it has there, then the rest by what was not given yet; the longest
/// first, other windows last.
fn share_out<'a>(mut gain: i64, titles: &[(&'a str, i64, i64)]) -> Vec<(&'a str, i64)> {
    let mut given = vec![0; titles.len()];
    for first in [true, false] {
        let mut want: Vec<(usize, i64)> =
            titles.iter().enumerate().map(|(i, (_, there, here))| (i, there - if first { *here } else { given[i] })).filter(|w| w.1 > 0).collect();
        want.sort_by_key(|&(i, secs)| (titles[i].0.is_empty(), -secs, titles[i].0));
        for (i, secs) in want {
            let add = secs.min(gain);
            given[i] += add;
            gain -= add;
        }
    }
    titles.iter().zip(given).filter(|(_, n)| *n > 0).map(|(t, n)| (t.0, n)).collect()
}

/// Part of a merge: the hours that got longer by `gains` (keys with the app ids here) get titles from `src`, whose app
/// ids `apps` translates. Hours that gained nothing get none, so cleared titles do not come back.
pub(crate) fn merge_titles(tx: &Connection, src: &Connection, apps: &HashMap<i64, i64>, gains: &Slots) -> Result<()> {
    if gains.is_empty() {
        return Ok(());
    }
    let texts: HashMap<i64, String> =
        src.prepare("SELECT ID, Title FROM WindowTitleModels")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    let mut theirs: BTreeMap<(i64, u32), BTreeMap<&str, i64>> = BTreeMap::new();
    let mut s = src.prepare("SELECT AppModelID, Hour, TitleID, Time FROM TitleHourLogModels WHERE Time>0 AND Hour BETWEEN 0 AND 4294967295")?;
    let mut rows = s.query([])?;
    while let Some(r) = rows.next()? {
        let Some(app) = apps.get(&r.get(0)?) else { continue };
        let slot: (i64, u32) = (*app, r.get(1)?);
        if gains.get(&slot).is_some_and(|g| *g > 0) {
            let title = texts.get(&r.get(2)?).map_or("", String::as_str);
            *theirs.entry(slot).or_default().entry(title).or_default() += r.get::<_, i64>(3)?;
        }
    }
    let mut read = tx.prepare(
        "SELECT COALESCE(t.Title,''), SUM(l.Time) FROM TitleHourLogModels l LEFT JOIN WindowTitleModels t ON t.ID=l.TitleID
         WHERE l.AppModelID=?1 AND l.Hour=?2 GROUP BY 1",
    )?;
    let mut find = tx.prepare("SELECT ID FROM WindowTitleModels WHERE AppModelID=?1 AND Title=?2")?;
    let mut text = tx.prepare("INSERT INTO WindowTitleModels (AppModelID, Title) VALUES (?1, ?2)")?;
    let mut put = tx.prepare(
        "INSERT INTO TitleHourLogModels (AppModelID, Hour, TitleID, Time) VALUES (?1,?2,?3,?4)
         ON CONFLICT (AppModelID, Hour, TitleID) DO UPDATE SET Time=Time+excluded.Time",
    )?;
    for ((app, hour), there) in theirs {
        let here: HashMap<String, i64> = read.query_map(params![app, hour], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        let titles: Vec<_> = there.into_iter().map(|(t, secs)| (t, secs, here.get(t).copied().unwrap_or(0))).collect();
        for (title, secs) in share_out(gains[&(app, hour)], &titles) {
            let id = if title.is_empty() {
                OTHER
            } else {
                match find.query_row(params![app, title], |r| r.get(0)).optional()? {
                    Some(id) => id,
                    None => text.insert(params![app, title])?,
                }
            };
            put.execute(params![app, hour, id, secs])?;
        }
    }
    Ok(())
}

/// The id of a text; new ones are added, and make room first when the app has its number of titles for the day.
fn title_id(tx: &Connection, app: i64, hour: i64, title: &str, per_day: i64) -> Result<i64> {
    let known: Option<i64> =
        tx.query_row("SELECT ID FROM WindowTitleModels WHERE AppModelID=?1 AND Title=?2", params![app, title], |r| r.get(0)).optional()?;
    let day = hour / 100 * 100;
    let in_day = params![app, day, day + 99];
    let today = "FROM TitleHourLogModels WHERE AppModelID=?1 AND Hour>=?2 AND Hour<=?3";
    if let Some(id) = known {
        let used: bool =
            tx.query_row(&format!("SELECT EXISTS (SELECT 1 {today} AND TitleID=?4)"), params![app, day, day + 99, id], |r| r.get(0))?;
        if used {
            return Ok(id);
        }
    }
    let n: i64 = tx.query_row(&format!("SELECT COUNT(DISTINCT TitleID) {today} AND TitleID<>0"), in_day, |r| r.get(0))?;
    if n >= per_day {
        let least: i64 = tx.query_row(
            &format!("SELECT TitleID {today} AND TitleID<>0 GROUP BY TitleID ORDER BY SUM(Time), MAX(Hour), TitleID LIMIT 1"),
            in_day,
            |r| r.get(0),
        )?;
        tx.execute(
            "INSERT INTO TitleHourLogModels (AppModelID, Hour, TitleID, Time)
               SELECT AppModelID, Hour, 0, Time FROM TitleHourLogModels WHERE AppModelID=?1 AND Hour>=?2 AND Hour<=?3 AND TitleID=?4
             ON CONFLICT (AppModelID, Hour, TitleID) DO UPDATE SET Time=Time+excluded.Time",
            params![app, day, day + 99, least],
        )?;
        tx.execute(
            "DELETE FROM TitleHourLogModels WHERE AppModelID=?1 AND Hour>=?2 AND Hour<=?3 AND TitleID=?4",
            params![app, day, day + 99, least],
        )?;
        // the text only when no other day uses it, and never the one that is about to be written
        tx.execute(
            "DELETE FROM WindowTitleModels WHERE ID=?1 AND ID IS NOT ?3 AND NOT EXISTS (SELECT 1 FROM TitleHourLogModels WHERE AppModelID=?2 AND TitleID=?1)",
            params![least, app, known],
        )?;
    }
    if let Some(id) = known {
        return Ok(id);
    }
    tx.execute("INSERT INTO WindowTitleModels (AppModelID, Title) VALUES (?1, ?2)", params![app, title])?;
    Ok(tx.last_insert_rowid())
}

impl Db {
    pub(crate) fn titles_changed(&self) {
        self.title_gen.fetch_add(1, Ordering::Relaxed);
    }

    /// Record how the time of apps splits into windows. Call it after the time itself is recorded: a title never gets
    /// more than what its app has in that hour.
    pub fn record_title_spans(&self, spans: &[TitleSpan]) -> Result<()> {
        self.record_title_spans_at(spans, TITLES_PER_DAY, Local::now().date_naive())
    }

    fn record_title_spans_at(&self, spans: &[TitleSpan], per_day: i64, today: NaiveDate) -> Result<()> {
        if spans.is_empty() {
            return Ok(());
        }
        let mut c = self.conn();
        let tx = c.transaction()?;
        let mut past = false;
        for s in spans {
            let Some(app) = find_app(&tx, &s.process)? else { continue };
            let parts = self.cleared.lock().keep(Writes::Titles(app), s.start, s.seconds);
            for (at, secs) in parts.into_iter().flat_map(|(start, seconds)| split_hours(start, seconds)) {
                let hour = hour_key(at);
                let have: i64 =
                    tx.query_row("SELECT COALESCE(SUM(Time),0) FROM HoursLogModels WHERE AppModelID=?1 AND DataTime=?2", params![app, fmt_dt(at)], |r| r.get(0))?;
                let given: i64 =
                    tx.query_row("SELECT COALESCE(SUM(Time),0) FROM TitleHourLogModels WHERE AppModelID=?1 AND Hour=?2", params![app, hour], |r| r.get(0))?;
                let secs = secs.min(have.min(HOUR_CAP) - given);
                if secs <= 0 {
                    continue;
                }
                let id = match &s.title {
                    Some(t) => title_id(&tx, app, hour, t.as_str(), per_day)?,
                    None => OTHER,
                };
                tx.execute(
                    "INSERT INTO TitleHourLogModels (AppModelID, Hour, TitleID, Time) VALUES (?1,?2,?3,?4)
                     ON CONFLICT (AppModelID, Hour, TitleID) DO UPDATE SET Time=Time+excluded.Time",
                    params![app, hour, id, secs],
                )?;
                past |= at.date() < today;
            }
        }
        tx.commit()?;
        drop(c);
        if past {
            self.titles_changed();
        }
        Ok(())
    }

    /// Delete the window titles of one app, or of all (None). The time of the apps stays. Returns the deleted hour rows.
    pub fn clear_titles(&self, app_id: Option<i64>) -> Result<usize> {
        self.clear_titles_at(app_id, Local::now().naive_local())
    }

    pub(crate) fn clear_titles_at(&self, app_id: Option<i64>, now: NaiveDateTime) -> Result<usize> {
        let mut c = self.conn();
        let tx = c.transaction()?;
        let ids: Vec<i64> = app_id.into_iter().collect();
        let n = clear_title_rows(&tx, if app_id.is_some() { Items::Apps(&ids) } else { Items::All }, None)?.unwrap_or(0);
        tx.commit()?;
        // what the tracker has not written yet belongs to the cleared time too
        self.cleared.lock().add(Cleared::Titles(app_id), None, now);
        drop(c);
        log::info!("clear window titles of {}: {n} row(s)", app_id.map_or("all apps".into(), |id| format!("app {id}")));
        self.titles_changed();
        Ok(n)
    }

    /// Delete one window of an app: its title and what belongs to it. The time stays with the app, without a title.
    /// Returns the deleted hour rows. A window that is still open is recorded again from now on.
    pub fn delete_window(&self, app_id: i64, name: &str) -> Result<usize> {
        self.delete_window_at(app_id, name, Local::now().naive_local())
    }

    fn delete_window_at(&self, app_id: i64, name: &str, now: NaiveDateTime) -> Result<usize> {
        let mut c = self.conn();
        let tx = c.transaction()?;
        tx.execute_batch("PRAGMA secure_delete=ON")?;
        let out = (|| -> Result<usize> {
            let n = tx.execute(
                "DELETE FROM TitleHourLogModels WHERE AppModelID=?1 AND TitleID IN (SELECT ID FROM WindowTitleModels WHERE AppModelID=?1 AND Title=?2)",
                params![app_id, name],
            )?;
            tx.execute("DELETE FROM WindowTitleModels WHERE AppModelID=?1 AND Title=?2", params![app_id, name])?;
            Ok(n)
        })();
        tx.execute_batch("PRAGMA secure_delete=OFF")?;
        let n = out?;
        tx.commit()?;
        // The marks know apps, not titles: up to a minute of the app's other windows goes without a title as well.
        self.cleared.lock().add(Cleared::Titles(Some(app_id)), None, now);
        drop(c);
        log::info!("delete one window of app {app_id}: {n} row(s)");
        self.titles_changed();
        Ok(n)
    }

    /// The windows of an app, those of the period first.
    pub fn app_windows(&self, app_id: i64, start: NaiveDate, end: NaiveDate) -> Result<AppWindows> {
        let (lo, hi) = (day_slot(start), day_slot(end) + 23);
        let c = self.conn();
        let titles: Vec<(u32, String, i64)> = c
            .prepare(
                "SELECT l.Hour, COALESCE(t.Title,''), l.Time FROM TitleHourLogModels l LEFT JOIN WindowTitleModels t ON t.ID=l.TitleID
                 WHERE l.AppModelID=?1 AND l.Time>0 AND l.Hour BETWEEN 0 AND 4294967295 ORDER BY l.Hour, l.Time DESC",
            )?
            .query_map([app_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let from = titles.first().map_or(lo, |t| t.0.min(lo));
        let to = titles.last().map_or(hi, |t| t.0.max(hi));
        let hours: HashMap<String, i64> = c
            .prepare(&merged_hours("AND AppModelID=?3"))?
            .query_map(params![slot_text(from), slot_text(to), app_id], |r| Ok((r.get(0)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let process: String = c.query_row("SELECT COALESCE(Name,'') FROM AppModels WHERE ID=?1", [app_id], |r| r.get(0)).optional()?.unwrap_or_default();
        let rules = if is_browser_process(&process) { TitleRules::default() } else { TitleRules::load(&c)? };
        drop(c);

        let (first, last) = (slot_text(lo), slot_text(hi));
        let mut out = AppWindows { app_secs: hours.iter().filter(|(h, _)| **h >= first && **h <= last).map(|(_, s)| s).sum(), ..Default::default() };
        // title -> in the period, in all records
        let mut used: HashMap<&str, (Used, Used)> = HashMap::new();
        for g in titles.chunk_by(|a, b| a.0 == b.0) {
            let hour = g[0].0;
            let app_secs = hours.get(&slot_text(hour)).copied().unwrap_or(0);
            for (t, secs) in g.iter().zip(fit_hour(app_secs, &g.iter().map(|t| t.2).collect::<Vec<_>>())) {
                if secs <= 0 {
                    continue;
                }
                let (now, ever) = used.entry(&t.1).or_default();
                ever.add(secs, hour);
                if (lo..=hi).contains(&hour) {
                    now.add(secs, hour);
                }
            }
        }
        let row = |name: &str, u: Used| {
            let rule = rules.best(&process, name);
            WindowRow {
                name: name.into(),
                secs: u.secs,
                last: slot_text(u.last),
                cat_id: rule.map(|r| r.category_id).filter(|id| *id != 0),
                rule_id: rule.map(|r| r.id),
                rule: rule.map(|r| r.pattern.clone()),
            }
        };
        for (name, (now, ever)) in used {
            if name.is_empty() {
                out.other_secs = now.secs;
            } else if now.secs > 0 {
                out.named_secs += now.secs;
                out.rows.push(row(name, now));
            } else {
                out.older.push(row(name, ever));
            }
        }
        (out.count, out.older_count) = (out.rows.len(), out.older.len());
        for list in [&mut out.rows, &mut out.older] {
            list.sort_by(|a, b| b.secs.cmp(&a.secs).then_with(|| b.last.cmp(&a.last)).then_with(|| a.name.cmp(&b.name)));
            list.truncate(MAX_WINDOWS);
        }
        Ok(out)
    }

    /// How many different windows are recorded, over all apps.
    pub fn title_count(&self) -> Result<i64> {
        Ok(self.conn().query_row("SELECT COUNT(*) FROM WindowTitleModels", [], |r| r.get(0))?)
    }

    /// The rows of the export, by hour, the app used most first.
    pub(crate) fn title_export_rows(&self, start: NaiveDate, end: NaiveDate) -> Result<Vec<WindowHour>> {
        let (lo, hi) = (day_slot(start), day_slot(end) + 23);
        let c = self.conn();
        let rows: Vec<(u32, i64, Option<String>, i64)> = c
            .prepare(
                "SELECT l.Hour, l.AppModelID, t.Title, l.Time FROM TitleHourLogModels l LEFT JOIN WindowTitleModels t ON t.ID=l.TitleID
                 WHERE l.Hour>=?1 AND l.Hour<=?2 AND l.Time>0 ORDER BY l.Hour, l.AppModelID, t.Title IS NULL, l.Time DESC, t.Title",
            )?
            .query_map([lo, hi], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<rusqlite::Result<_>>()?;
        if rows.is_empty() {
            return Ok(vec![]);
        }
        let hours: HashMap<(String, i64), i64> = c
            .prepare(&merged_hours(""))?
            .query_map([slot_text(lo), slot_text(hi)], |r| Ok(((r.get(0)?, r.get(1)?), r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut groups: Vec<_> = rows
            .chunk_by(|a, b| (a.0, a.1) == (b.0, b.1))
            .map(|g| (hours.get(&(slot_text(g[0].0), g[0].1)).copied().unwrap_or(0), g))
            .collect();
        groups.sort_by_key(|(app_secs, g)| (g[0].0, -app_secs, g[0].1));
        let mut out = Vec::with_capacity(rows.len());
        for (app_secs, g) in groups {
            let secs = fit_hour(app_secs, &g.iter().map(|r| r.3).collect::<Vec<_>>());
            out.extend(g.iter().zip(secs).filter(|(_, s)| *s > 0).map(|((hour, app, title, _), s)| (slot_text(*hour), *app, title.clone(), s)));
        }
        Ok(out)
    }

    /// [`repair`] of this database. Returns the deleted hour rows.
    pub fn repair_titles(&self) -> Result<usize> {
        let mut c = self.conn();
        let tx = c.transaction()?;
        let (n, texts) = repair(&tx)?;
        tx.commit()?;
        drop(c);
        if n + texts > 0 {
            self.titles_changed();
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::db::parse_dt;
    use crate::filter::Filter;

    fn at(s: &str) -> NaiveDateTime {
        parse_dt(&format!("2026-01-{s}")).unwrap()
    }

    fn day(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 1, d).unwrap()
    }

    fn span(process: &str, title: &str, start: &str, seconds: i64) -> TitleSpan {
        TitleSpan { process: process.into(), start: at(start), seconds, title: Some(title).filter(|t| !t.is_empty()).map(Into::into) }
    }

    /// Apps 1 and 2.
    fn with_apps() -> Db {
        let db = Db::open_in_memory().unwrap();
        for a in ["word", "chat"] {
            db.ensure_app(a, "", "", "").unwrap();
        }
        db
    }

    /// The app's time and all of it with one title.
    fn write(db: &Db, process: &str, title: &str, start: &str, seconds: i64) {
        db.record_app_duration(process, seconds, at(start)).unwrap();
        db.record_title_spans(&[span(process, title, start, seconds)]).unwrap();
    }

    /// `word 05 10 a 60`: every row, `?` for other windows.
    fn rows(db: &Db) -> Vec<String> {
        let c = db.conn();
        let mut s = c
            .prepare(
                "SELECT a.Name, l.Hour, COALESCE(t.Title,'?'), l.Time FROM TitleHourLogModels l JOIN AppModels a ON a.ID=l.AppModelID
                 LEFT JOIN WindowTitleModels t ON t.ID=l.TitleID ORDER BY 1, 2, 3",
            )
            .unwrap();
        let row = |r: &rusqlite::Row| -> rusqlite::Result<String> {
            let hour: i64 = r.get(1)?;
            Ok(format!("{} {:02} {:02} {} {}", r.get::<_, String>(0)?, hour / 100 % 100, hour % 100, r.get::<_, String>(2)?, r.get::<_, i64>(3)?))
        };
        s.query_map([], row).unwrap().map(Result::unwrap).collect()
    }

    fn texts(db: &Db) -> Vec<String> {
        let c = db.conn();
        let mut s = c.prepare("SELECT Title FROM WindowTitleModels ORDER BY 1").unwrap();
        s.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
    }

    #[test]
    fn an_hour_never_holds_more_than_its_app() {
        let db = with_apps();
        db.record_app_duration("word", 600, at("05 10:00:00")).unwrap();
        let spans = [span("word", "a", "05 10:00:00", 400), span("word", "b", "05 10:10:00", 400), span("word", "c", "05 10:20:00", 5)];
        db.record_title_spans(&spans).unwrap();
        assert_eq!(rows(&db), ["word 05 10 a 400", "word 05 10 b 200"]);
        assert_eq!(texts(&db), ["a", "b"], "no text for nothing");
        // no app time, no app
        db.record_title_spans(&[span("chat", "x", "05 10:00:00", 60), span("nobody", "x", "05 10:00:00", 60)]).unwrap();
        assert_eq!(rows(&db).len(), 2);
    }

    #[test]
    fn a_span_over_the_hour_is_split() {
        let db = with_apps();
        write(&db, "word", "a", "05 10:59:30", 60);
        write(&db, "word", "", "05 11:30:00", 10);
        write(&db, "word", "a", "05 11:40:00", 5);
        assert_eq!(rows(&db), ["word 05 10 a 30", "word 05 11 ? 10", "word 05 11 a 35"]);
        assert_eq!(db.title_count().unwrap(), 1);
    }

    #[test]
    fn a_day_keeps_the_longest_titles() {
        let db = with_apps();
        let put = |title: &str, start: &str, secs: i64| {
            db.record_app_duration("word", secs, at(start)).unwrap();
            db.record_title_spans_at(&[span("word", title, start, secs)], 3, day(5)).unwrap();
        };
        put("a", "05 10:00:00", 300);
        put("b", "05 10:10:00", 5);
        put("c", "05 10:20:00", 40);
        for m in 0..5 {
            put("late", &format!("05 11:{m:02}:00"), 60);
        }
        assert_eq!(rows(&db), ["word 05 10 ? 5", "word 05 10 a 300", "word 05 10 c 40", "word 05 11 late 300"]);
        assert_eq!(db.app_day_seconds(1, day(5)).unwrap(), 645);
        assert_eq!(texts(&db), ["a", "c", "late"]);
        // another day has room, and a text used there stays when its day before makes room
        put("c", "06 09:00:00", 10);
        put("b", "05 12:00:00", 50);
        assert_eq!(texts(&db), ["a", "b", "c", "late"]);
        assert_eq!(rows(&db).last().unwrap(), "word 06 09 c 10");
        // one that is known from another day but new in this one
        put("a", "06 09:10:00", 10);
        put("b", "06 09:20:00", 10);
        put("late", "06 09:30:00", 10);
        assert_eq!(rows(&db).iter().filter(|r| r.starts_with("word 06")).count(), 4, "{:?}", rows(&db));
        assert_eq!(texts(&db), ["a", "b", "c", "late"]);
    }

    #[test]
    fn clearing_time_takes_its_titles() {
        let db = with_apps();
        for d in ["04", "05", "06"] {
            write(&db, "word", "every day", &format!("{d} 10:00:00"), 60);
            write(&db, "word", &format!("only {d}"), &format!("{d} 11:00:00"), 60);
            write(&db, "chat", "x", &format!("{d} 10:00:00"), 60);
        }
        let gen = db.title_gen.load(Ordering::Relaxed);
        db.clear_app_at(1, Some((day(5), day(5))), at("07 09:00:00")).unwrap();
        assert!(db.title_gen.load(Ordering::Relaxed) > gen);
        assert_eq!(rows(&db).len(), 7);
        assert_eq!(texts(&db), ["every day", "only 04", "only 06", "x"]);
        db.clear_range_at(day(4), day(4), at("07 09:00:00")).unwrap();
        assert_eq!(rows(&db), ["chat 05 10 x 60", "chat 06 10 x 60", "word 06 10 every day 60", "word 06 11 only 06 60"]);
        let mut c = Config::default();
        c.behavior.ignore_process_list = vec!["chat".into()];
        db.clear_ignored_at(&Filter::new(&c.behavior), at("07 09:00:00")).unwrap();
        assert_eq!(texts(&db), ["every day", "only 06"]);
        // a website clear leaves them alone
        db.record_web_duration("https://a.com/x", "", 60, at("06 08:00:00")).unwrap();
        db.clear_site_at(&[1], None, at("07 09:00:00")).unwrap();
        assert_eq!(rows(&db).len(), 2);
        // what comes late for cleared time stays away
        write(&db, "chat", "x", "05 10:00:00", 60);
        assert_eq!(rows(&db).len(), 2);
    }

    #[test]
    fn clearing_titles_keeps_the_time() {
        let db = with_apps();
        write(&db, "word", "a", "05 10:00:00", 60);
        write(&db, "chat", "x", "05 10:00:00", 60);
        let totals = |db: &Db| {
            let d = day(5);
            format!("{} {:?} {:?}", db.total_seconds(d, d).unwrap(), db.hourly(d, None).unwrap(), db.category_totals(d, d).unwrap())
        };
        let before = totals(&db);
        assert_eq!(db.clear_titles_at(Some(2), at("05 10:05:00")).unwrap(), 1);
        assert_eq!((rows(&db), texts(&db)), (vec!["word 05 10 a 60".to_string()], vec!["a".to_string()]));
        assert_eq!(db.clear_titles_at(None, at("05 10:05:00")).unwrap(), 1);
        assert_eq!((rows(&db).len(), db.title_count().unwrap()), (0, 0));
        assert_eq!(totals(&db), before);
        // the minute that was not written yet: the app counts, its titles only after the clear
        write(&db, "word", "a", "05 10:04:30", 60);
        assert_eq!(rows(&db), ["word 05 10 a 30"]);
        assert_eq!(db.app_day_seconds(1, day(5)).unwrap(), 120);
    }

    #[test]
    fn one_window_can_be_deleted() {
        let db = with_apps();
        write(&db, "word", "a", "05 10:00:00", 60);
        write(&db, "word", "a", "05 11:00:00", 60);
        write(&db, "word", "b", "05 11:10:00", 60);
        write(&db, "chat", "a", "05 10:00:00", 60);
        assert_eq!(db.delete_window_at(1, "a", at("05 12:00:00")).unwrap(), 2);
        assert_eq!(db.delete_window_at(1, "nothing", at("05 12:00:00")).unwrap(), 0);
        assert_eq!(rows(&db), ["chat 05 10 a 60", "word 05 11 b 60"]);
        assert_eq!(texts(&db), ["a", "b"]);
        assert_eq!(db.app_day_seconds(1, day(5)).unwrap(), 180);
    }

    /// 1.x cleared time and left the titles.
    #[test]
    fn titles_without_time_are_removed() {
        let db = with_apps();
        db.conn()
            .execute_batch(
                "INSERT INTO HoursLogModels (DataTime, Time, AppModelID) VALUES ('2026-01-05 10:00:00',600,1),('2026-01-05 11:00:00',100,1);
                 INSERT INTO WindowTitleModels (ID, AppModelID, Title) VALUES (1,1,'a'),(2,1,'b'),(3,1,'c'),(4,2,'x');
                 INSERT INTO TitleHourLogModels VALUES (1,2026010510,1,400),(1,2026010510,2,200),(1,2026010511,3,150),(2,2026010510,4,5);",
            )
            .unwrap();
        assert_eq!(db.repair_titles().unwrap(), 2);
        assert_eq!(rows(&db), ["word 05 10 a 400", "word 05 10 b 200"]);
        assert_eq!(texts(&db), ["a", "b"]);
        assert_eq!(db.repair_titles().unwrap(), 0);
    }

    #[test]
    fn added_time_is_shared_out() {
        let share = |gain, titles: &[(&'static str, i64, i64)]| {
            share_out(gain, titles).iter().map(|(t, n)| format!("{}{n}", if t.is_empty() { "?" } else { t })).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(share(100, &[("a", 80, 0), ("b", 50, 0)]), "a80 b20");
        assert_eq!(share(100, &[("a", 900, 900), ("b", 100, 0)]), "b100");
        assert_eq!(share(600, &[("a", 600, 600)]), "a600");
        assert_eq!(share(700, &[("", 100, 0), ("a", 900, 300)]), "?100 a600");
        assert_eq!(share(300, &[("", 900, 0), ("a", 100, 0), ("b", 150, 0)]), "?50 a100 b150");
        assert_eq!(share(500, &[("a", 100, 0)]), "a100", "never more than there is");
        assert_eq!(share(0, &[("a", 100, 0)]), "");
    }

    #[test]
    fn titles_fit_into_their_hour() {
        assert_eq!(fit_hour(1000, &[900, 600]), [600, 400]);
        assert_eq!(fit_hour(100, &[50, 50, 50]), [33, 33, 33]);
        assert_eq!(fit_hour(0, &[50]), [0]);
        assert_eq!(fit_hour(2400, &[900, 1200]), [900, 1200]);
        assert!(fit_hour(10, &[]).is_empty());
    }

    /// `name secs last` of a list, `yyyy-MM-dd HH`.
    fn list(rows: &[WindowRow]) -> Vec<String> {
        rows.iter().map(|r| format!("{} {} {}", r.name, r.secs, &r.last[..13])).collect()
    }

    #[test]
    fn windows_of_an_app() {
        let db = with_apps();
        write(&db, "word", "年会.docx", "03 09:00:00", 700);
        write(&db, "word", "合同.docx", "03 10:00:00", 60);
        write(&db, "word", "娱乐稿.docx", "05 10:00:00", 900);
        write(&db, "word", "合同.docx", "05 10:20:00", 1200);
        db.record_app_duration("word", 300, at("05 10:50:00")).unwrap();
        write(&db, "word", "娱乐稿.docx", "05 11:00:00", 900);
        write(&db, "word", "合同.docx", "05 11:20:00", 600);
        write(&db, "chat", "群聊", "05 10:00:00", 500);
        // an hour that has less app time than titles now
        db.conn().execute("UPDATE HoursLogModels SET Time=1000 WHERE AppModelID=1 AND DataTime='2026-01-05 11:00:00'", []).unwrap();

        let w = db.app_windows(1, day(5), day(5)).unwrap();
        assert_eq!(list(&w.rows), ["合同.docx 1600 2026-01-05 11", "娱乐稿.docx 1500 2026-01-05 11"]);
        assert_eq!(list(&w.older), ["年会.docx 700 2026-01-03 09"]);
        assert_eq!((w.count, w.older_count), (2, 1));
        assert_eq!((w.app_secs, w.named_secs, w.other_secs), (3400, 3100, 0));

        // both days; a window without a title is no row
        write(&db, "word", "", "04 08:00:00", 50);
        let w = db.app_windows(1, day(3), day(5)).unwrap();
        assert_eq!(list(&w.rows), ["合同.docx 1660 2026-01-05 11", "娱乐稿.docx 1500 2026-01-05 11", "年会.docx 700 2026-01-03 09"]);
        assert!(w.older.is_empty());
        assert_eq!((w.app_secs, w.named_secs, w.other_secs), (4210, 3860, 50));

        // a day without any, and an app without any
        let w = db.app_windows(1, day(6), day(6)).unwrap();
        assert_eq!((w.count, w.older_count, w.app_secs), (0, 3, 0));
        db.ensure_app("game", "", "", "").unwrap();
        db.record_app_duration("game", 90, at("05 10:00:00")).unwrap();
        assert_eq!(db.app_windows(3, day(5), day(5)).unwrap(), AppWindows { app_secs: 90, ..Default::default() });

        // deleting one window leaves the app's time
        db.delete_window(1, "合同.docx").unwrap();
        let w = db.app_windows(1, day(5), day(5)).unwrap();
        assert_eq!(list(&w.rows), ["娱乐稿.docx 1800 2026-01-05 11"], "it no longer shares the hour");
        assert_eq!((w.app_secs, w.named_secs), (3400, 1800));
        assert_eq!(texts(&db), ["娱乐稿.docx", "年会.docx", "群聊"]);
    }

    #[test]
    fn long_lists_are_cut_but_counted() {
        let db = with_apps();
        db.record_app_duration("word", 3000, at("05 10:00:00")).unwrap();
        db.conn()
            .execute_batch(
                "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<1200)
                   INSERT INTO WindowTitleModels (ID, AppModelID, Title) SELECT i, 1, 'w' || i FROM n;
                 INSERT INTO TitleHourLogModels (AppModelID, Hour, TitleID, Time) SELECT 1, 2026010510, ID, 1 + (ID>1190) FROM WindowTitleModels;",
            )
            .unwrap();
        let w = db.app_windows(1, day(5), day(5)).unwrap();
        assert_eq!((w.rows.len(), w.count, w.named_secs), (1000, 1200, 1210));
        assert_eq!((w.rows[0].secs, w.rows[10].secs), (2, 1));
        let w = db.app_windows(1, day(6), day(6)).unwrap();
        assert_eq!((w.older.len(), w.older_count), (1000, 1200));
    }

    /// The day an app has its number of titles is asked for with every new one: the key must answer it.
    #[test]
    fn title_questions_use_the_key() {
        let db = with_apps();
        let c = db.conn();
        for sql in [
            "SELECT COUNT(DISTINCT TitleID) FROM TitleHourLogModels WHERE AppModelID=1 AND Hour>=2026010500 AND Hour<=2026010599",
            "SELECT ID FROM WindowTitleModels WHERE AppModelID=1 AND Title='a'",
            "SELECT Hour, Time FROM TitleHourLogModels WHERE AppModelID=1 AND Time>0 ORDER BY Hour",
        ] {
            let mut s = c.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
            let plan: Vec<String> = s.query_map([], |r| r.get(3)).unwrap().map(Result::unwrap).collect();
            assert!(plan.iter().any(|p| p.contains("SEARCH")) && !plan.iter().any(|p| p.starts_with("SCAN")), "{plan:?}");
        }
    }
}
