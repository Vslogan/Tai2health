//! Merging one app into another one (#440): a program that changed its name is one app again.
//!
//! The source's time, linked time, window titles, title rules and ledger rows go to the target, and its row is deleted.
//! Its name stays in `AppAliasModels` (`app_names.rs`), so what is recorded or imported under it later goes to the
//! target too. An hour both were used in never gets longer than an hour, nor a day longer than its hours allow: the
//! result can be less than the sum.
//!
//! [`plan`] only reads. A preview that wrote and rolled back would look like a new record to a running import
//! (`Db::begin_import`).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Result};
use chrono::NaiveDateTime;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::app_names::same_name;
use crate::config::Config;
use crate::db::Db;
use crate::filter::process_key;
use crate::ledger::{slot_of, slot_text, SlotItem, SlotKind, DAILY, SLOT_KINDS};
use crate::models::App;
use crate::store::{app_cols, row_app};
use crate::title_store::{drop_unused, fit_hour, OTHER};
use crate::web_insights::is_browser_process;

/// What a merge gives. `source + target - total` seconds were used in both at once.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppMerge {
    /// Seconds of the two apps before.
    pub source: i64,
    pub target: i64,
    pub total: i64,
    /// Window titles of the source.
    pub titles: i64,
    /// Of the target afterwards; 0 = none.
    pub category_id: i64,
    pub icon_file: String,
    /// Process names, for what follows in the settings ([`follow`]).
    #[serde(skip)]
    pub source_name: String,
    #[serde(skip)]
    pub target_name: String,
}

/// Why two apps were not merged. Nothing was changed.
#[derive(Debug, thiserror::Error)]
pub enum AppMergeError {
    /// Browsers are known by their name. As part of another app their websites would drop out of the categories.
    #[error("a browser goes only into another browser")]
    Browser,
    #[error("not enough disk space, {need} bytes needed")]
    NoSpace { need: u64 },
    #[error("{0:#}")]
    Failed(#[from] anyhow::Error),
}

impl From<rusqlite::Error> for AppMergeError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Failed(e.into())
    }
}

/// Seconds by slot, see `ledger.rs`.
type Secs = BTreeMap<u32, i64>;

/// What happens to one time table.
struct Table {
    kind: &'static SlotKind,
    /// Of every slot the source has, under the target.
    new: Secs,
    /// The rows this replaces.
    stale: Vec<i64>,
}

pub(crate) struct Plan {
    s: App,
    t: App,
    tables: Vec<Table>,
    /// The hours of the target afterwards.
    hours: Secs,
    pub result: AppMerge,
}

/// Rows of one app in one table: ids and seconds by slot. Rows without a readable date are left out.
fn read(c: &Connection, kind: &SlotKind, app: i64) -> Result<(HashMap<u32, Vec<i64>>, Secs)> {
    let SlotKind { table, time, secs, item, .. } = kind;
    let mut s = c.prepare_cached(&format!("SELECT ID, {time}, COALESCE({secs},0) FROM {table} WHERE {item}=?1"))?;
    let (mut ids, mut sums): (HashMap<u32, Vec<i64>>, Secs) = Default::default();
    let mut rows = s.query([app])?;
    while let Some(r) = rows.next()? {
        if let Some(slot) = r.get_ref(1)?.as_str().ok().and_then(slot_of) {
            ids.entry(slot).or_default().push(r.get(0)?);
            *sums.entry(slot).or_default() += r.get::<_, i64>(2)?;
        }
    }
    sums.values_mut().for_each(|v| *v = (*v).clamp(0, kind.cap));
    Ok((ids, sums))
}

fn of_day(m: &Secs, slot: u32) -> i64 {
    let day = slot / 100 * 100;
    m.range(day..day + 100).map(|(_, v)| v).sum()
}

fn row(c: &Connection, id: i64) -> Result<App> {
    c.query_row(&format!("SELECT {} FROM AppModels a WHERE a.ID=?1", app_cols("a")), [id], row_app).optional()?.ok_or_else(|| anyhow!("app {id} is not there"))
}

/// What merging the app `s` into `t` would do.
pub(crate) fn plan(c: &Connection, s: i64, t: i64) -> Result<Plan> {
    if s == t {
        bail!("app {s} into itself");
    }
    let (s, t) = (row(c, s)?, row(c, t)?);
    if t.name.is_empty() {
        bail!("app {} has no name", t.id);
    }
    let both = |kind: &SlotKind| -> Result<_> { Ok((read(c, kind, s.id)?, read(c, kind, t.id)?)) };
    let ((_, s_hours), (_, t_hours)) = both(&SLOT_KINDS[0])?;
    let mut hours = t_hours.clone();
    for (slot, v) in &s_hours {
        let e = hours.entry(*slot).or_default();
        *e = (*e + v).min(SLOT_KINDS[0].cap);
    }
    let mut out = AppMerge { source_name: s.name.clone(), target_name: t.name.clone(), ..Default::default() };
    let mut tables = Vec::new();
    for kind in SLOT_KINDS.iter().filter(|k| k.of == SlotItem::App) {
        let ((s_ids, s_secs), (t_ids, t_secs)) = both(kind)?;
        let get = |m: &Secs, slot: &u32| m.get(slot).copied().unwrap_or(0);
        let mut slots: HashSet<u32> = s_secs.keys().copied().collect();
        if kind.id == DAILY {
            // 1.x can have hours without the row of their day
            slots.extend(s_hours.keys().map(|h| h / 100 * 100));
        }
        let new: Secs = slots
            .iter()
            .map(|slot| {
                let (a, b) = (get(&s_secs, slot), get(&t_secs, slot));
                let mut v = (a + b).min(kind.cap);
                if kind.id == DAILY {
                    // the hours of the day, and what each day has beyond its hours
                    let rest = |day: i64, hours: &Secs| (day - of_day(hours, *slot)).max(0);
                    v = v.min(of_day(&hours, *slot) + rest(a, &s_hours) + rest(b, &t_hours));
                }
                (*slot, v)
            })
            .collect();
        if kind.id == DAILY {
            (out.source, out.target) = (s_secs.values().sum(), t_secs.values().sum());
            let before: i64 = slots.iter().map(|slot| get(&t_secs, slot)).sum();
            out.total = out.target - before + new.values().sum::<i64>();
        }
        let mut stale: Vec<i64> = s_ids.into_values().flatten().collect();
        stale.extend(t_ids.into_iter().filter(|(slot, _)| slots.contains(slot)).flat_map(|(_, ids)| ids));
        tables.push(Table { kind, new, stale });
    }
    let sorted = |a: &App| c.query_row("SELECT EXISTS(SELECT 1 FROM CategoryModels WHERE ID=?1)", [a.category_id], |r| r.get::<_, bool>(0));
    out.category_id = if sorted(&t)? {
        t.category_id
    } else if sorted(&s)? {
        s.category_id
    } else {
        0
    };
    out.icon_file = if t.icon_file.is_empty() { s.icon_file.clone() } else { t.icon_file.clone() };
    out.titles = c.query_row("SELECT COUNT(*) FROM WindowTitleModels WHERE AppModelID=?1", [s.id], |r| r.get(0))?;
    Ok(Plan { s, t, tables, hours, result: out })
}

/// Merge the app `s` into `t`, inside of a transaction.
pub(crate) fn apply(c: &Connection, s: i64, t: i64) -> Result<AppMerge> {
    write(c, plan(c, s, t)?)
}

fn write(c: &Connection, p: Plan) -> Result<AppMerge> {
    let (s, t) = (p.s.id, p.t.id);
    for Table { kind, new, stale } in &p.tables {
        let SlotKind { table, time, secs, item, cap, id, .. } = kind;
        let mut delete = c.prepare_cached(&format!("DELETE FROM {table} WHERE ID=?1"))?;
        for row in stale {
            delete.execute([row])?;
        }
        let mut insert = c.prepare_cached(&format!("INSERT INTO {table} ({time}, {secs}, {item}) VALUES (?1,?2,?3)"))?;
        for (slot, v) in new.iter().filter(|(_, v)| **v > 0) {
            insert.execute(params![slot_text(*slot), v, t])?;
        }
        // what is left has a date nobody can read
        c.execute(&format!("UPDATE {table} SET {item}=?2 WHERE {item}=?1"), [s, t])?;
        c.execute(
            "INSERT INTO ImportSlotModels (Kind, ItemID, Slot, SourceID, Seen, Given)
               SELECT Kind, ?3, Slot, SourceID, MIN(?4,Seen), MIN(?4,Given) FROM ImportSlotModels WHERE Kind=?1 AND ItemID=?2
             ON CONFLICT (Kind, ItemID, Slot, SourceID) DO UPDATE SET Seen=MIN(?4,Seen+excluded.Seen), Given=MIN(?4,Given+excluded.Given)",
            params![id, s, t, cap],
        )?;
        c.execute("DELETE FROM ImportSlotModels WHERE Kind=?1 AND ItemID=?2", params![id, s])?;
    }
    move_titles(c, &p)?;
    move_rules(c, &p)?;
    c.execute(
        "UPDATE AppModels SET Alias=COALESCE(NULLIF(Alias,''),?2), Description=COALESCE(NULLIF(Description,''),?3), File=COALESCE(NULLIF(File,''),?4),
         IconFile=?5, CategoryID=?6, TotalTime=(SELECT COALESCE(SUM(Time),0) FROM DailyLogModels WHERE AppModelID=?1) WHERE ID=?1",
        params![t, p.s.alias, p.s.description, p.s.file, p.result.icon_file, p.result.category_id],
    )?;
    c.execute("UPDATE AppAliasModels SET AppID=?2 WHERE AppID=?1", [s, t])?;
    // 1.x can have made its row again after it was merged away: now it is an app of its own.
    c.execute("DELETE FROM AppAliasModels WHERE Name=?1", [&p.t.name])?;
    if !p.s.name.is_empty() && p.s.name != p.t.name {
        c.execute("INSERT OR REPLACE INTO AppAliasModels (Name, AppID) VALUES (?1,?2)", params![p.s.name, t])?;
    }
    c.execute("DELETE FROM AppModels WHERE ID=?1", [s])?;
    Ok(p.result)
}

/// The window titles of the source. A text both have becomes one; in an hour that has less time than the titles of both
/// they count in proportion.
fn move_titles(c: &Connection, p: &Plan) -> Result<()> {
    let (s, t) = (p.s.id, p.t.id);
    let texts: Vec<(i64, Option<i64>)> = c
        .prepare("SELECT s.ID, t.ID FROM WindowTitleModels s LEFT JOIN WindowTitleModels t ON t.AppModelID=?2 AND t.Title=s.Title WHERE s.AppModelID=?1")?
        .query_map([s, t], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut now: HashMap<i64, i64> = HashMap::new();
    for (id, same) in texts {
        if same.is_none() {
            c.prepare_cached("UPDATE WindowTitleModels SET AppModelID=?2 WHERE ID=?1")?.execute([id, t])?;
        }
        now.insert(id, same.unwrap_or(id));
    }
    let rows: Vec<(i64, i64, i64)> = c
        .prepare("SELECT Hour, TitleID, Time FROM TitleHourLogModels WHERE AppModelID=?1 ORDER BY Hour")?
        .query_map([s], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut read = c.prepare("SELECT TitleID, Time FROM TitleHourLogModels WHERE AppModelID=?1 AND Hour=?2")?;
    let mut delete = c.prepare("DELETE FROM TitleHourLogModels WHERE AppModelID IN (?1,?2) AND Hour=?3")?;
    let mut insert = c.prepare("INSERT INTO TitleHourLogModels (AppModelID, Hour, TitleID, Time) VALUES (?1,?2,?3,?4)")?;
    for g in rows.chunk_by(|a, b| a.0 == b.0) {
        let hour = g[0].0;
        let mut all: BTreeMap<i64, i64> = read.query_map([t, hour], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        for (_, title, secs) in g {
            *all.entry(now.get(title).copied().unwrap_or(OTHER)).or_default() += secs.max(&0);
        }
        let app = u32::try_from(hour).ok().and_then(|h| p.hours.get(&h)).copied().unwrap_or(0);
        let fitted = fit_hour(app, &all.values().copied().collect::<Vec<_>>());
        delete.execute([s, t, hour])?;
        for (title, secs) in all.keys().zip(fitted).filter(|(_, v)| *v > 0) {
            insert.execute([t, hour, *title, secs])?;
        }
    }
    c.execute("DELETE FROM WindowTitleModels WHERE AppModelID=?1", [s])?;
    drop_unused(c, &format!("AppModelID={t}"))?;
    Ok(())
}

/// The rules for windows of the source ([`crate::window_rules`]); of two with one text that of the target stays.
fn move_rules(c: &Connection, p: &Plan) -> Result<()> {
    let (from, to) = (process_key(&p.s.name), process_key(&p.t.name));
    // Rules know no case: those of `telegram` are those of `Telegram` already.
    if from == to {
        return Ok(());
    }
    let rules: Vec<(i64, String, String)> = c
        .prepare("SELECT ID, Process, Pattern FROM CategoryRuleModels WHERE Kind='title' ORDER BY ID")?
        .query_map([], |r| Ok((r.get(0)?, process_key(&r.get::<_, String>(1)?), r.get::<_, String>(2)?.to_lowercase())))?
        .collect::<rusqlite::Result<_>>()?;
    let mut have: HashSet<&str> = rules.iter().filter(|r| r.1 == to).map(|r| r.2.as_str()).collect();
    for (id, _, text) in rules.iter().filter(|r| r.1 == from) {
        if have.insert(text) {
            c.execute("UPDATE CategoryRuleModels SET Process=?2 WHERE ID=?1", params![id, p.t.name])?;
        } else {
            c.execute("DELETE FROM CategoryRuleModels WHERE ID=?1", [id])?;
        }
    }
    Ok(())
}

/// Which merges the user cannot make.
fn allowed(p: Plan) -> Result<Plan, AppMergeError> {
    if is_browser_process(&p.s.name) && !is_browser_process(&p.t.name) {
        return Err(AppMergeError::Browser);
    }
    Ok(p)
}

impl Db {
    /// What [`Db::merge_apps`] would do.
    pub fn app_merge_preview(&self, source: i64, target: i64) -> Result<AppMerge, AppMergeError> {
        Ok(allowed(plan(&self.conn(), source, target)?)?.result)
    }

    /// Merge the app `source` into `target`; recording can go on meanwhile.
    pub fn merge_apps(&self, source: i64, target: i64) -> Result<AppMerge, AppMergeError> {
        let mut c = self.conn();
        let tx = c.transaction()?;
        let p = allowed(plan(&tx, source, target)?)?;
        let out = write(&tx, p)?;
        tx.commit()?;
        // While the connection is locked: nobody may write in between.
        self.cleared.lock().moved(source, target);
        self.apps_changed();
        self.titles_changed();
        drop(c);
        log::info!(
            "apps merged: {} -> {}, {} + {} s = {} s, {} window title(s)",
            out.source_name, out.target_name, out.source, out.target, out.total, out.titles
        );
        Ok(out)
    }
}

/// The settings after the app `source` was merged into `target`: link groups and reminders. The ignore list and the
/// whitelist stay as they are, they hold for both names ([`crate::filter::Filter::counts`]).
pub fn follow(cfg: &mut Config, m: &AppMerge, source: i64, target: i64) {
    for l in &mut cfg.links {
        if !l.process_list.iter().any(|p| same_name(p, &m.source_name)) {
            continue;
        }
        let mut there = false;
        l.process_list = std::mem::take(&mut l.process_list)
            .into_iter()
            .map(|p| if same_name(&p, &m.source_name) { m.target_name.clone() } else { p })
            .filter(|p| !same_name(p, &m.target_name) || !std::mem::replace(&mut there, true))
            .collect();
    }
    cfg.reminders = crate::reminders::app_merged(std::mem::take(&mut cfg.reminders), source, target);
}

const BEFORE_MERGE: &str = "data-before-merge-";

/// [`Db::merge_apps`] with a copy of the database in `root`'s `Data/backup` first, the way back.
pub fn merge_with_backup(db: &Db, root: &Path, source: i64, target: i64) -> Result<AppMerge, AppMergeError> {
    // Refused before anything is copied.
    db.app_merge_preview(source, target)?;
    // The copy, and room for the database to grow.
    let need = 2 * std::fs::metadata(db.path()).map(|m| m.len()).unwrap_or(0);
    if crate::backup::free_bytes(&root.join("Data")).is_some_and(|free| free < need) {
        return Err(AppMergeError::NoSpace { need });
    }
    let backup = crate::legacy::backup_path(root, BEFORE_MERGE);
    let done = db.backup_to(&backup).map_err(AppMergeError::from).and_then(|()| db.merge_apps(source, target));
    if done.is_ok() {
        for p in to_drop(&crate::legacy::own_backups(root, BEFORE_MERGE), &backup) {
            if let Err(e) = std::fs::remove_file(p) {
                log::warn!("old backup before a merge: {e}");
            }
        }
    } else {
        let _ = std::fs::remove_file(&backup);
    }
    done
}

/// Which of the backups made before a merge can go, `all` oldest first. The last two stay, and the first of the last
/// day: after ten merges in a row the records from before all of them are still there.
fn to_drop<'a>(all: &'a [((NaiveDateTime, u32), PathBuf)], new: &Path) -> Vec<&'a PathBuf> {
    let Some(last) = all.last().map(|b| b.0 .0.date()) else { return vec![] };
    let first = all.iter().position(|b| b.0 .0.date() == last);
    (0..all.len().saturating_sub(2)).filter(|i| Some(*i) != first && all[*i].1 != new).map(|i| &all[i].1).collect()
}

#[cfg(test)]
#[path = "app_merge_tests.rs"]
mod tests;
