//! Where recorded time comes from (`ImportSourceModels`, `ImportSlotModels`; 1.x never reads them).
//!
//! A *source* is one stretch of recording: this computer's own ones (`SinceDay` set, the first day of the stretch) and
//! the ones that came in with an import. A new own stretch begins when the database moves to another computer or
//! folder and after its content was replaced ([`Db::ensure_segment`]). The *ledger* says how many seconds of a slot
//! (one item in one clock hour, or one day) a source reported (`Seen`) and how many of them were added here (`Given`).
//! Merging uses both to add nothing twice; clearing sets `Given` to 0 and keeps `Seen`, so cleared time does not come
//! back from another computer.
//!
//! `Host` tells computers and folders apart by a hash; no computer name and no path is stored.

use std::collections::HashMap;
use std::path::Path;

use anyhow::Result;
use chrono::{Datelike, NaiveDate, Timelike};
use rusqlite::{params, Connection, OptionalExtension};

use crate::db::{fmt_dt, parse_dt, Db};
use crate::models::DateRange;
use crate::store::{DAY_CAP, HOUR_CAP};

/// Tells this installation from others: a hash (FNV-1a, 64 bit) of the Windows installation, the computer's name and
/// the data folder `root`. A copied folder and a cloned disk with a new name get another one.
pub fn host_id(root: &Path) -> String {
    #[cfg(windows)]
    let machine = [crate::win::machine_guid(), crate::win::computer_name()];
    #[cfg(not(windows))]
    let machine = [String::new(), String::new()];
    let text = format!("{}\n{}\n{}", machine[0], machine[1], crate::legacy::path_key(root));
    let h = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    format!("{h:016x}")
}

/// What the rows of a time table belong to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SlotItem {
    App,
    Url,
}

/// One table that holds seconds per item and hour / day.
#[derive(Debug)]
pub(crate) struct SlotKind {
    /// `ImportSlotModels.Kind`.
    pub id: i64,
    pub table: &'static str,
    /// Column names.
    pub time: &'static str,
    pub secs: &'static str,
    pub item: &'static str,
    /// Most seconds one slot can hold.
    pub cap: i64,
    pub of: SlotItem,
}

/// `ImportSlotModels.Kind` of the day table. Its slots hold what the hour table lacks: the day's row less the hours of
/// that day.
pub(crate) const DAILY: i64 = 2;

/// Every table with recorded time. Clearing, the ledger and merging go through this list, so a new table needs only a
/// line here.
pub(crate) const SLOT_KINDS: &[SlotKind] = &[
    SlotKind { id: 1, table: "HoursLogModels", time: "DataTime", secs: "Time", item: "AppModelID", cap: HOUR_CAP, of: SlotItem::App },
    SlotKind { id: DAILY, table: "DailyLogModels", time: "Date", secs: "Time", item: "AppModelID", cap: DAY_CAP, of: SlotItem::App },
    SlotKind { id: 3, table: "LinkLogModels", time: "DataTime", secs: "Time", item: "AppModelID", cap: HOUR_CAP, of: SlotItem::App },
    SlotKind { id: 4, table: "WebBrowseLogModels", time: "LogTime", secs: "Duration", item: "UrlId", cap: HOUR_CAP, of: SlotItem::Url },
];

/// `(item, slot) -> seconds`; a slot is `yyyyMMddHH`, 00 in the day table.
pub(crate) type Slots = HashMap<(i64, u32), i64>;

/// Years past 4000 do not fit into the number (nor into any record): a typed range may still end there.
pub(crate) fn day_slot(d: NaiveDate) -> u32 {
    (d.year().clamp(0, 4000) as u32 * 10_000 + d.month() * 100 + d.day()) * 100
}

/// Slot of a stored date-time; None when it is not one.
pub(crate) fn slot_of(text: &str) -> Option<u32> {
    let t = parse_dt(text)?;
    (0..=4000).contains(&t.year()).then(|| day_slot(t.date()) + t.hour())
}

/// ` AND <time> between the first and last second of the range`, or nothing for all time.
pub(crate) fn range_sql(time: &str, r: DateRange) -> String {
    let Some((a, b)) = r else { return String::new() };
    let at = |d: NaiveDate, h, m, s| fmt_dt(d.and_hms_opt(h, m, s).expect("time of day"));
    format!(" AND {time}>='{}' AND {time}<='{}'", at(a, 0, 0, 0), at(b, 23, 59, 59))
}

/// `1,2,3` for an `IN (...)` clause (integers only, so no injection risk).
pub(crate) fn id_csv(ids: &[i64]) -> String {
    ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
}

/// A slot as it is stored: the first second of the hour or day.
pub(crate) fn slot_text(slot: u32) -> String {
    let (day, hour) = (slot / 100, slot % 100);
    format!("{} {hour:02}:00:00", day_text(day))
}

/// `yyyyMMdd` as `yyyy-MM-dd`.
pub(crate) fn day_text(day: u32) -> String {
    format!("{:04}-{:02}-{:02}", day / 10_000, day / 100 % 100, day % 100)
}

/// The rows of a table by the ids in it. Rows of items without an `owner` or a readable date are left out and counted in
/// `lost`.
fn read_table(c: &Connection, kind: &SlotKind, from: Option<NaiveDate>, owner: &dyn Fn(i64) -> Option<i64>, lost: &mut i64) -> Result<Slots> {
    let mut out = Slots::new();
    let since = from.map(|d| format!("WHERE {}>='{}'", kind.time, d.format("%Y-%m-%d"))).unwrap_or_default();
    let mut s = c.prepare(&format!("SELECT {}, {}, {} FROM {} {since}", kind.item, kind.time, kind.secs, kind.table))?;
    let mut rows = s.query([])?;
    while let Some(r) = rows.next()? {
        let item = Some(r.get::<_, Option<i64>>(0)?.unwrap_or(0)).filter(|i| *i > 0 && owner(*i).is_some());
        // A date the program cannot read is shown on no page either.
        let (Some(item), Some(slot)) = (item, r.get_ref(1)?.as_str().ok().and_then(slot_of)) else {
            *lost += 1;
            continue;
        };
        *out.entry((item, slot)).or_default() += r.get::<_, Option<i64>>(2)?.unwrap_or(0);
    }
    for v in out.values_mut() {
        *v = (*v).clamp(0, kind.cap);
    }
    Ok(out)
}

/// The seconds of every slot of `kind` with recorded time, from the day `from` on (None = all time).
pub(crate) fn read_slots(c: &Connection, kind: &SlotKind, from: Option<NaiveDate>) -> Result<Slots> {
    read_slots_as(c, kind, from, &Some, &mut 0)
}

/// [`read_slots`] with other ids for the items: `owner` gives the id to count an item under, None leaves its rows out.
pub(crate) fn read_slots_as(
    c: &Connection,
    kind: &SlotKind,
    from: Option<NaiveDate>,
    owner: &dyn Fn(i64) -> Option<i64>,
    lost: &mut i64,
) -> Result<Slots> {
    let mut out = read_table(c, kind, from, owner, lost)?;
    if kind.id == DAILY {
        for ((item, slot), secs) in read_table(c, &SLOT_KINDS[0], from, owner, &mut 0)? {
            if let Some(v) = out.get_mut(&(item, slot / 100 * 100)) {
                *v -= secs;
            }
        }
    }
    out.retain(|_, v| *v > 0);
    // Only now: two apps that become one can have used the same hour. Their hours are more than fits then, and what the
    // day has beyond them would come out too large.
    let mut owned = Slots::with_capacity(out.len());
    for ((item, slot), secs) in out {
        if let Some(id) = owner(item) {
            let v = owned.entry((id, slot)).or_default();
            *v = (*v + secs).min(kind.cap);
        }
    }
    Ok(owned)
}

/// Whose time is cleared.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Items<'a> {
    All,
    Apps(&'a [i64]),
    Urls(&'a [i64]),
}

impl Items<'_> {
    /// Condition on the item column `col` of a table of `of`; None when this does not concern the table.
    pub(crate) fn sql(&self, of: SlotItem, col: &str) -> Option<String> {
        match (self, of) {
            (Items::All, _) => Some("1".into()),
            (Items::Apps(ids), SlotItem::App) | (Items::Urls(ids), SlotItem::Url) if !ids.is_empty() => {
                Some(format!("{col} IN ({})", id_csv(ids)))
            }
            _ => None,
        }
    }
}

/// Mark the slots of `items` in `r` as cleared: nothing of what the sources gave is left, what they reported stays.
/// Part of every clear, in the same transaction. Returns the changed rows.
pub(crate) fn clear_ledger(tx: &Connection, items: Items, r: DateRange) -> Result<usize> {
    let slots = r.map(|(a, b)| format!(" AND Slot>={} AND Slot<={}", day_slot(a), day_slot(b) + 99)).unwrap_or_default();
    let mut n = 0;
    for k in SLOT_KINDS {
        if let Some(cond) = items.sql(k.of, "ItemID") {
            n += tx.execute(&format!("UPDATE ImportSlotModels SET Given=0 WHERE Kind={} AND {cond}{slots} AND Given<>0", k.id), [])?;
        }
    }
    Ok(n)
}

/// Delete the time of `items` in `r` from every time table, the window titles included, and mark it in the ledger.
/// Returns the deleted rows per table. The stored totals (`TotalTime`, `Duration`) are the caller's.
pub(crate) fn clear_slots(tx: &Connection, items: Items, r: DateRange) -> Result<Vec<(&'static str, usize)>> {
    let mut out = Vec::new();
    for k in SLOT_KINDS {
        if let Some(cond) = items.sql(k.of, k.item) {
            let n = tx.execute(&format!("DELETE FROM {} WHERE {cond}{}", k.table, range_sql(k.time, r)), [])?;
            out.push((k.table, n));
        }
    }
    if let Some(n) = crate::title_store::clear_title_rows(tx, items, r)? {
        out.push(("TitleHourLogModels", n));
    }
    clear_ledger(tx, items, r)?;
    Ok(out)
}

/// `HoursLogModels 12, DailyLogModels 3` for the log.
pub(crate) fn rows_text(rows: &[(&str, usize)]) -> String {
    rows.iter().map(|(t, n)| format!("{t} {n}")).collect::<Vec<_>>().join(", ")
}

impl Db {
    /// Which computer and folder this is ([`host_id`]). Without it (tests, examples) no sources are kept.
    pub fn set_host(&self, host: &str) {
        let _ = self.host.set(host.to_string());
    }

    /// Make sure that what is recorded from now on belongs to a stretch of this computer and folder. Called before
    /// recording starts, and with `force` after the content was replaced.
    ///
    /// When a new stretch begins on a day that already has time, that time is booked in the ledger for the stretch
    /// before it, so both can share the day.
    pub fn ensure_segment(&self, today: NaiveDate, force: bool) -> Result<()> {
        let Some(host) = self.host.get() else { return Ok(()) };
        let mut c = self.conn();
        let cur: Option<(i64, String)> = c
            .query_row("SELECT ID, Host FROM ImportSourceModels WHERE SinceDay IS NOT NULL ORDER BY ID DESC LIMIT 1", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?;
        if !force && cur.as_ref().is_some_and(|(_, h)| h == host) {
            return Ok(());
        }
        let tx = c.transaction()?;
        // `kind`: "t" = recorded by this version, "o" = by 1.x or a 2.0 without sources.
        let insert = |kind: &str, since: u32, host: &str| -> Result<i64> {
            tx.execute(
                "INSERT INTO ImportSourceModels (Key, SinceDay, Host) VALUES (?1||lower(hex(randomblob(16))), ?2, ?3)",
                params![kind, since, host],
            )?;
            Ok(tx.last_insert_rowid())
        };
        let mut last: Option<NaiveDate> = None;
        for k in SLOT_KINDS {
            // `< ':'` = starts with a digit
            let t: Option<String> = tx.query_row(&format!("SELECT MAX({0}) FROM {1} WHERE {0}<':'", k.time, k.table), [], |r| r.get(0))?;
            last = last.max(t.and_then(|t| parse_dt(&t)).map(|t| t.date()));
        }
        let (cur, since) = match (cur, last) {
            (None, None) => {
                insert("t", 0, host)?;
                tx.commit()?;
                log::info!("record sources: first stretch of a new database");
                return Ok(());
            }
            // Nothing is here, so all the time of the stretch before is missing, not only that of today.
            (Some(_), None) => {
                insert("t", 0, host)?;
                tx.commit()?;
                log::info!("record sources: new stretch, nothing recorded before");
                return Ok(());
            }
            (None, Some(d)) => (insert("o", 0, "")?, d.min(today)),
            (Some((id, _)), Some(d)) => (id, d.min(today)),
        };
        let from = day_slot(since);
        let mut booked = 0;
        for k in SLOT_KINDS {
            let mut left = read_slots(&tx, k, Some(since))?;
            let mut s = tx.prepare("SELECT ItemID, Slot, SUM(Given) FROM ImportSlotModels WHERE Kind=?1 AND Slot>=?2 GROUP BY ItemID, Slot")?;
            let mut rows = s.query(params![k.id, from])?;
            while let Some(r) = rows.next()? {
                let slot: (i64, u32) = (r.get(0)?, r.get(1)?);
                if let Some(v) = left.get_mut(&slot) {
                    *v -= r.get::<_, i64>(2)?;
                }
            }
            let mut add = tx.prepare(
                "INSERT INTO ImportSlotModels (Kind, ItemID, Slot, SourceID, Seen, Given) VALUES (?1,?2,?3,?4,?5,?5)
                 ON CONFLICT (Kind, ItemID, Slot, SourceID) DO UPDATE SET Seen=Seen+?5, Given=Given+?5",
            )?;
            for ((item, slot), secs) in left.into_iter().filter(|(_, v)| *v > 0) {
                add.execute(params![k.id, item, slot, cur, secs])?;
                booked += 1;
            }
        }
        insert("t", from / 100, host)?;
        tx.commit()?;
        log::info!("record sources: new stretch from {since}, {booked} slot(s) of that day booked for the one before");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{App, Category, WebCategory};

    fn day(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 1, d).unwrap()
    }

    fn q(db: &Db, sql: &str) -> i64 {
        db.conn().query_row(sql, [], |r| r.get::<_, Option<i64>>(0)).unwrap().unwrap_or(0)
    }

    fn run(db: &Db, sql: &str) {
        db.conn().execute_batch(sql).unwrap();
    }

    /// `(Key's first letter, SinceDay, Host)` of every source.
    fn sources(db: &Db) -> Vec<(String, i64, String)> {
        let c = db.conn();
        let mut s = c.prepare("SELECT substr(Key,1,1), SinceDay, Host FROM ImportSourceModels ORDER BY ID").unwrap();
        s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(Result::unwrap).collect()
    }

    fn src(kind: &str, since: i64, host: &str) -> (String, i64, String) {
        (kind.into(), since, host.into())
    }

    /// Apps 1 and 2 and pages 1 and 2 (of sites 1 and 2), each with time on 01-04 and 01-05 and a ledger row for all.
    fn filled() -> Db {
        let db = Db::open_in_memory().unwrap();
        run(
            &db,
            "INSERT INTO AppModels (ID, Name, File) VALUES (1,'code',''),(2,'game','');
             INSERT INTO WebSiteModels (ID, Title, Domain) VALUES (1,'a','a.com'),(2,'b','b.com');
             INSERT INTO WebUrlModels (ID, Url) VALUES (1,'https://a.com/x'),(2,'https://b.com/x');
             INSERT INTO HoursLogModels (DataTime, Time, AppModelID) SELECT d||' 10:00:00', 600, a FROM (SELECT '2026-01-04' d UNION SELECT '2026-01-05'), (SELECT 1 a UNION SELECT 2);
             INSERT INTO DailyLogModels (Date, Time, AppModelID) SELECT substr(DataTime,1,10)||' 00:00:00', 700, AppModelID FROM HoursLogModels;
             INSERT INTO LinkLogModels (DataTime, Time, AppModelID) SELECT DataTime, 60, AppModelID FROM HoursLogModels;
             INSERT INTO WebBrowseLogModels (LogTime, Duration, UrlId, SiteId) SELECT DataTime, 300, AppModelID, AppModelID FROM HoursLogModels;
             INSERT INTO ImportSlotModels (Kind, ItemID, Slot, SourceID, Seen, Given)
               SELECT k, i, s*100 + CASE k WHEN 2 THEN 0 ELSE 10 END, 9, 50, 40
               FROM (SELECT 1 k UNION SELECT 2 UNION SELECT 3 UNION SELECT 4), (SELECT 1 i UNION SELECT 2), (SELECT 20260104 s UNION SELECT 20260105);",
        );
        db
    }

    /// Ledger rows with nothing given, as `kind.item.day`.
    fn cleared(db: &Db) -> Vec<String> {
        assert_eq!(q(db, "SELECT COUNT(*) FROM ImportSlotModels WHERE Seen<>50"), 0, "what was reported stays");
        let c = db.conn();
        let mut s = c.prepare("SELECT Kind||'.'||ItemID||'.'||(Slot/100%100) FROM ImportSlotModels WHERE Given=0 ORDER BY 1").unwrap();
        s.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
    }

    #[test]
    fn each_clear_marks_only_its_own_ledger_rows() {
        let db = filled();
        let r = db.clear_app(1, Some((day(5), day(5)))).unwrap();
        assert_eq!((r.seconds, r.link_seconds, r.days), (700, 60, 1));
        assert_eq!(cleared(&db), ["1.1.5", "2.1.5", "3.1.5"]);
        assert_eq!(q(&db, "SELECT COUNT(*) FROM HoursLogModels"), 3);
        assert_eq!(q(&db, "SELECT TotalTime FROM AppModels WHERE ID=1"), 700);
        let again = db.clear_app(1, Some((day(5), day(5)))).unwrap();
        assert_eq!((again.seconds, again.link_seconds, again.days), (0, 0, 0));

        let db = filled();
        let r = db.clear_site(&[1], Some((day(5), day(5)))).unwrap();
        assert_eq!((r.seconds, r.site_ids.as_slice()), (300, &[1][..]));
        assert_eq!(cleared(&db), ["4.1.5"]);
        assert_eq!(q(&db, "SELECT Duration FROM WebSiteModels WHERE ID=1"), 300);
        assert_eq!(q(&db, "SELECT COUNT(*) FROM WebBrowseLogModels"), 3);

        let db = filled();
        db.clear_range(day(4), day(4)).unwrap();
        assert_eq!(cleared(&db), ["1.1.4", "1.2.4", "2.1.4", "2.2.4", "3.1.4", "3.2.4", "4.1.4", "4.2.4"]);

        let db = filled();
        let mut c = crate::config::Config::default();
        c.behavior.ignore_process_list = vec!["game".into()];
        c.behavior.ignore_url_list = vec!["a.com".into()];
        db.clear_ignored(&crate::filter::Filter::new(&c.behavior)).unwrap();
        assert_eq!(cleared(&db), ["1.2.4", "1.2.5", "2.2.4", "2.2.5", "3.2.4", "3.2.5", "4.1.4", "4.1.5"]);
    }

    /// All time also removes rows whose date is empty or unreadable.
    #[test]
    fn all_time_has_no_date_condition() {
        let db = filled();
        run(&db, "INSERT INTO DailyLogModels (Date, Time, AppModelID) VALUES ('', 5, 1), (NULL, 5, 1)");
        db.clear_app(1, None).unwrap();
        assert_eq!(q(&db, "SELECT COUNT(*) FROM DailyLogModels WHERE AppModelID=1"), 0);
        assert_eq!(cleared(&db).len(), 6);
    }

    /// A new time table must be added to `SLOT_KINDS`, or clearing would leave its rows.
    #[test]
    fn every_time_table_is_listed() {
        // the window titles only split the time of these tables, see `title_store.rs`
        let db = Db::open_in_memory().unwrap();
        let c = db.conn();
        let mut s = c
            .prepare(
                "SELECT m.name FROM sqlite_master m JOIN pragma_table_info(m.name) p
                 WHERE m.type='table' AND p.name IN ('AppModelID','UrlId') AND m.name NOT IN ('WindowTitleModels','TitleHourLogModels') ORDER BY 1",
            )
            .unwrap();
        let found: Vec<String> = s.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        let mut listed: Vec<&str> = SLOT_KINDS.iter().map(|k| k.table).collect();
        listed.sort();
        assert_eq!(found, listed);
    }

    #[test]
    fn slots_are_summed_capped_and_the_day_holds_the_rest() {
        let db = Db::open_in_memory().unwrap();
        run(
            &db,
            "INSERT INTO HoursLogModels (DataTime, Time, AppModelID) VALUES ('2026-01-05 10:00:00',3000,1),('2026-01-05 10:00:00',900,1),
               ('2026-01-05 11:00:00',-5,1),('2026-01-04 09:00:00',100,1),('',7,1),('2026-01-05 10:00:00',50,0),('2026-01-05 10:00:00',20,2);
             INSERT INTO DailyLogModels (Date, Time, AppModelID) VALUES ('2026-01-05 00:00:00',4000,1),('2026-01-05 00:00:00',10,2);",
        );
        let c = db.conn();
        let hours = read_slots(&c, &SLOT_KINDS[0], Some(day(5))).unwrap();
        assert_eq!(hours, Slots::from([((1, 2026010510), 3600), ((2, 2026010510), 20)]));
        assert_eq!(read_slots(&c, &SLOT_KINDS[0], None).unwrap().len(), 3);
        assert_eq!(read_slots(&c, &SLOT_KINDS[1], None).unwrap(), Slots::from([((1, 2026010500), 400)]), "4000 - 3600; app 2 has more hours than its day");
    }

    #[test]
    fn a_new_database_starts_one_stretch() {
        let db = Db::open_in_memory().unwrap();
        db.ensure_segment(day(5), false).unwrap();
        assert!(sources(&db).is_empty(), "no host, no sources");
        db.set_host("aaaa");
        for _ in 0..2 {
            db.ensure_segment(day(5), false).unwrap();
            assert_eq!(sources(&db), [src("t", 0, "aaaa")]);
        }
        assert_eq!(q(&db, "SELECT COUNT(*) FROM ImportSlotModels"), 0);
        assert_eq!(q(&db, "SELECT length(Key) FROM ImportSourceModels"), 33);
    }

    #[test]
    fn a_database_with_records_gets_an_old_and_an_own_stretch() {
        let db = filled();
        run(&db, "DELETE FROM ImportSlotModels");
        db.set_host("aaaa");
        db.ensure_segment(day(20), false).unwrap();
        assert_eq!(sources(&db), [src("o", 0, ""), src("t", 20260105, "aaaa")]);
        // the last day is booked for the old one: its hours, the rest of the day, linked time and pages
        let sum = |kind: i64| q(&db, &format!("SELECT SUM(Given) FROM ImportSlotModels WHERE Kind={kind} AND SourceID=1 AND Slot/100=20260105 AND Seen=Given"));
        assert_eq!([sum(1), sum(2), sum(3), sum(4)], [1200, 200, 120, 600]);
        assert_eq!(q(&db, "SELECT COUNT(*) FROM ImportSlotModels WHERE Slot/100<>20260105"), 0, "earlier days need no rows");

        // the same place goes on; after a replaced content a new stretch starts although the place is the same
        db.ensure_segment(day(20), false).unwrap();
        assert_eq!(sources(&db).len(), 2);
        run(&db, "UPDATE HoursLogModels SET Time=700 WHERE DataTime='2026-01-05 10:00:00' AND AppModelID=1; UPDATE DailyLogModels SET Time=800 WHERE Date='2026-01-05 00:00:00' AND AppModelID=1");
        db.ensure_segment(day(20), true).unwrap();
        assert_eq!(sources(&db)[2], src("t", 20260105, "aaaa"));
        assert_eq!(q(&db, "SELECT Given FROM ImportSlotModels WHERE Kind=1 AND ItemID=1 AND SourceID=2"), 100, "only what the first stretch had not");
        assert_eq!(q(&db, "SELECT COUNT(*) FROM ImportSlotModels WHERE SourceID=2"), 1);
    }

    #[test]
    fn host_id_follows_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("b");
        std::fs::create_dir_all(&sub).unwrap();
        let id = host_id(dir.path());
        assert_eq!((id.len(), &id), (16, &host_id(&sub.join(".."))));
        assert_ne!(id, host_id(&sub));
        #[cfg(windows)]
        assert!(!crate::win::machine_guid().is_empty() && !crate::win::computer_name().is_empty());
    }

    #[test]
    fn another_place_starts_a_stretch() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("data.db");
        let open = |host: &str| {
            let db = Db::open(&p).unwrap();
            db.set_host(host);
            db.ensure_segment(day(5), false).unwrap();
            sources(&db)
        };
        assert_eq!(open("aaaa").len(), 1);
        assert_eq!(open("aaaa").len(), 1);
        // Nothing was recorded so far: the new stretch has no day it begins on.
        assert_eq!(open("bbbb"), [src("t", 0, "aaaa"), src("t", 0, "bbbb")]);
        let db = Db::open(&p).unwrap();
        db.ensure_app("code", "", "", "").unwrap();
        db.record_app_duration("code", 60, day(4).and_hms_opt(9, 0, 0).unwrap()).unwrap();
        drop(db);
        assert_eq!(open("cccc")[2], src("t", 20260104, "cccc"));
    }

    /// A clock that was once wrong left a row in the future: the stretch still starts today.
    #[test]
    fn a_future_row_does_not_move_the_start() {
        let db = filled();
        run(&db, "DELETE FROM ImportSlotModels; INSERT INTO HoursLogModels (DataTime, Time, AppModelID) VALUES ('2030-06-01 08:00:00', 90, 1)");
        db.set_host("aaaa");
        db.ensure_segment(day(5), false).unwrap();
        assert_eq!(sources(&db)[1].1, 20260105);
        assert_eq!(q(&db, "SELECT Given FROM ImportSlotModels WHERE Slot=2030060108"), 90);
    }

    #[test]
    fn deleting_a_category_takes_its_rules_and_websites_along() {
        let db = Db::open_in_memory().unwrap();
        let cat = |n: &str| Category { name: n.into(), ..Default::default() };
        assert_eq!((db.create_category(&cat("a")).unwrap(), db.create_category(&cat("b")).unwrap()), (1, 2));
        assert_eq!(db.create_web_category(&WebCategory { name: "w".into(), ..Default::default() }).unwrap(), 1);
        run(
            &db,
            "INSERT INTO AppModels (ID, Name, CategoryID) VALUES (1,'code',1),(2,'game',2);
             INSERT INTO WebSiteModels (ID, Domain, CategoryID) VALUES (1,'a.com',1);
             INSERT INTO CategoryRuleModels (Kind, CategoryID, Pattern) VALUES ('app',1,'x*'),('app',1,'y*'),('app',2,'z*'),('site',1,'a.com');
             INSERT INTO SiteAppCategoryModels VALUES (1,1);",
        );
        db.delete_category(1).unwrap();
        assert_eq!(q(&db, "SELECT COUNT(*) FROM CategoryRuleModels WHERE Kind='app'"), 1, "the other category keeps its rule");
        assert_eq!(q(&db, "SELECT COUNT(*) FROM CategoryRuleModels WHERE Kind='site'"), 1, "website category 1 is another one");
        assert_eq!(q(&db, "SELECT COUNT(*) FROM SiteAppCategoryModels"), 0);
        assert_eq!(q(&db, "SELECT CategoryID FROM AppModels WHERE ID=1"), 0);
        assert_eq!(q(&db, "SELECT CategoryID FROM WebSiteModels WHERE ID=1"), 1);
        run(&db, "INSERT INTO SiteAppCategoryModels VALUES (1,2)");
        db.delete_web_category(1).unwrap();
        assert_eq!(q(&db, "SELECT COUNT(*) FROM CategoryRuleModels"), 1);
        assert_eq!(q(&db, "SELECT COUNT(*) FROM SiteAppCategoryModels"), 1, "belongs to app category 2");
        assert_eq!(q(&db, "SELECT CategoryID FROM WebSiteModels WHERE ID=1"), 0);
    }

    /// SQLite gives a deleted id out again; what still points at it (written by 1.x) must not join the new category.
    #[test]
    fn a_reused_id_starts_empty() {
        let db = Db::open_in_memory().unwrap();
        run(
            &db,
            "INSERT INTO CategoryModels (ID, Name) VALUES (4,'x'); INSERT INTO WebSiteCategoryModels (ID, Name) VALUES (4,'x');
             INSERT INTO AppModels (ID, Name, CategoryID) VALUES (1,'code',5); INSERT INTO WebSiteModels (ID, Domain, CategoryID) VALUES (1,'a.com',5);
             INSERT INTO CategoryRuleModels (Kind, CategoryID, Pattern) VALUES ('app',5,'x*'),('site',5,'a.com');
             INSERT INTO SiteAppCategoryModels VALUES (1,5);",
        );
        assert_eq!(db.create_category(&Category { name: "new".into(), ..Default::default() }).unwrap(), 5);
        assert_eq!(q(&db, "SELECT COUNT(*) FROM CategoryRuleModels WHERE Kind='site'"), 1);
        assert_eq!(db.create_web_category(&WebCategory { name: "new".into(), ..Default::default() }).unwrap(), 5);
        assert_eq!(q(&db, "SELECT COUNT(*) FROM CategoryRuleModels") + q(&db, "SELECT COUNT(*) FROM SiteAppCategoryModels"), 0);
        let apps: Vec<App> = db.apps_by_category(5).unwrap();
        assert!(apps.is_empty() && db.sites_by_category(5).unwrap().is_empty());
    }
}
