//! Merging another Tai database into this one without counting any time twice.
//!
//! The other database is taken apart into *parts*, one per place its time comes from: its own recording, and what it
//! got by merging itself. Every part is looked up among the sources known here (`ledger.rs`), and only what that
//! source has not reported before is added. A database of 1.x or an older 2.0 has no source keys; it is recognised by
//! its content, and history that both databases started with is found by comparing them ([`Side::shared_until`]).
//!
//! Terms: `now` = seconds a slot has here, `given` = those that came from merges, `own` = the rest, `seen` = what a
//! source reported for the slot so far.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use anyhow::Result;
use rusqlite::{params, params_from_iter, Connection};
use serde::Serialize;

use crate::app_names::{find_app, Names};
use crate::cat_add::{folders_of, Adder, NewCategory};
use crate::ledger::{day_text, read_slots_as, slot_text, SlotItem, SlotKind, Slots, DAILY, SLOT_KINDS};
use crate::rules::RuleKind;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeReport {
    /// App time without linked time.
    pub added_seconds: i64,
    pub added_web_seconds: i64,
    /// Days with added app or website time.
    pub added_days: i64,
    pub new_apps: i64,
    pub new_sites: i64,
    pub new_categories: i64,
    /// Rules and folders another category here has already.
    pub skipped_rules: i64,
    /// A backup of this very database.
    pub own_backup: bool,
    /// It was imported before.
    pub seen_before: bool,
    /// Both have the same history up to this day (`yyyy-MM-dd`), or "all".
    pub same_until: Option<String>,
    /// Apps that were joined with another one here: their names differ only by case, or one of the two databases has
    /// merged them. Their ids are gone.
    #[serde(skip)]
    pub joined: i64,
    /// Rows without a readable date or an owner.
    #[serde(skip)]
    pub skipped_rows: i64,
    /// Something was written at all.
    #[serde(skip)]
    pub written: bool,
    /// More was written than what the sources reported.
    #[serde(skip)]
    pub changed: bool,
}

/// `(item, slot)`
type Slot = (i64, u32);

fn day_of(slot: &Slot) -> u32 {
    slot.1 / 100
}

fn sorted<V: Copy>(m: &HashMap<Slot, V>) -> Vec<(Slot, V)> {
    let mut v: Vec<(Slot, V)> = m.iter().map(|(k, v)| (*k, *v)).collect();
    v.sort_unstable_by_key(|(k, _)| *k);
    v
}

/// The same stretch of use, measured twice.
fn near(p: i64, x: i64) -> bool {
    (p - x).abs() <= (p * 15 / 100).max(30)
}

/// Seconds a source may report less than before and still be the same one.
const SLACK: i64 = 30;

/// Merge everything in `src` into `work`, in one transaction. Both have all tables ([`crate::db::complete_tables`]).
pub(crate) fn merge_into(work: &mut Connection, src: &Connection) -> Result<MergeReport> {
    let tx = work.transaction()?;
    let mut rep = MergeReport::default();
    let before = tx.total_changes();
    let ids = Ids::match_up(&tx, src, &mut rep)?;
    add_categories(&tx, src, &ids, &mut rep)?;
    rep.changed = tx.total_changes() > before;

    let theirs = Side::read(src, Some(&ids), &mut rep.skipped_rows)?;
    let here = Side::read(&tx, None, &mut 0)?;
    let own_backup = matches!((here.current(), theirs.current()), (Some(a), Some(b)) if a.key == b.key);
    let mut m = Merge { tx: &tx, here, gains: vec![Slots::new(); SLOT_KINDS.len()] };
    if own_backup {
        rep.own_backup = true;
        m.fill_up(&theirs)?;
    } else {
        m.add_parts(&theirs, &mut rep)?;
    }
    m.write_gains(&ids, &mut rep)?;
    crate::title_store::merge_titles(&tx, src, &ids.apps, &m.gains[hours()])?;
    rep.written = tx.total_changes() > before;
    tx.commit()?;
    Ok(rep)
}

// ------------------------------------------------------------------ apps, websites, pages, categories

/// Ids of the other database -> ids here.
struct Ids {
    apps: HashMap<i64, i64>,
    sites: HashMap<i64, i64>,
    urls: HashMap<i64, i64>,
    /// The website of a page, both with their ids here. A page that has none is left out.
    url_site: HashMap<i64, i64>,
}

impl Ids {
    fn match_up(tx: &Connection, src: &Connection, rep: &mut MergeReport) -> Result<Self> {
        let apps = match_apps(tx, src, rep)?;
        let (sites, new_sites) = match_items(tx, src, "WebSiteModels", "Domain", &["Title", "Alias", "IconFile"])?;
        let (urls, _) = match_items(tx, src, "WebUrlModels", "Url", &["Title", "IconFile"])?;
        rep.new_sites = new_sites;
        let mut url_site: HashMap<i64, i64> = HashMap::new();
        let mut s = src.prepare("SELECT DISTINCT UrlId, SiteId FROM WebBrowseLogModels WHERE UrlId>0 AND SiteId>0")?;
        let mut rows = s.query([])?;
        while let Some(r) = rows.next()? {
            if let (Some(url), Some(site)) = (urls.get(&r.get(0)?), sites.get(&r.get(1)?)) {
                let e = url_site.entry(*url).or_insert(*site);
                *e = (*e).min(*site);
            }
        }
        Ok(Ids { apps, sites, urls, url_site })
    }

    fn owner(&self, of: SlotItem, id: i64) -> Option<i64> {
        match of {
            SlotItem::App => self.apps.get(&id).copied(),
            SlotItem::Url => self.urls.get(&id).copied().filter(|u| self.url_site.contains_key(u)),
        }
    }
}

/// Names that mean one app over two databases: they differ only by case, or one of the databases has merged one into the
/// other. Every name leads to the one that stands for its group, in lower case.
#[derive(Default)]
struct SameApp(HashMap<String, String>);

impl SameApp {
    fn group(&self, name: &str) -> String {
        let mut n = name.to_lowercase();
        while let Some(up) = self.0.get(&n) {
            n.clone_from(up);
        }
        n
    }

    fn join(&mut self, a: &str, b: &str) {
        let (a, b) = (self.group(a), self.group(b));
        if a != b {
            self.0.insert(a, b);
        }
    }
}

/// [`match_items`] for apps. Rows here that are one app are joined first: the other database counts its time once, and
/// so must this one, or the same file would add it again.
fn match_apps(tx: &Connection, src: &Connection, rep: &mut MergeReport) -> Result<HashMap<i64, i64>> {
    let (ours, theirs) = (Names::load(tx)?, Names::load(src)?);
    let mut same = SameApp::default();
    // Names that were merged away somewhere.
    let mut old: HashSet<&str> = HashSet::new();
    for names in [&ours, &theirs] {
        for (name, id) in &names.aliases {
            let Some(to) = names.of(*id) else { continue };
            same.join(name, to);
            if name != to {
                old.insert(name);
            }
        }
    }

    let mut here: BTreeMap<String, Vec<(bool, i64)>> = BTreeMap::new();
    for (id, name) in &ours.rows {
        here.entry(same.group(name)).or_default().push((old.contains(name.as_str()), *id));
    }
    let mut app_of: HashMap<String, i64> = HashMap::new();
    for (group, mut rows) in here {
        // a name that is still in use, then the oldest row
        rows.sort_unstable();
        let keep = rows[0].1;
        for (_, id) in &rows[1..] {
            crate::app_merge::apply(tx, *id, keep)?;
            rep.joined += 1;
        }
        app_of.insert(group, keep);
    }

    let texts = |c: &Connection, id: i64| {
        c.prepare_cached("SELECT COALESCE(Alias,''), COALESCE(Description,''), COALESCE(File,''), COALESCE(IconFile,'') FROM AppModels WHERE ID=?1")?
            .query_row([id], |r| Ok([r.get::<_, String>(0)?, r.get(1)?, r.get(2)?, r.get(3)?]))
    };
    let mut ids = HashMap::new();
    // A new app gets the name that is still in use there.
    for merged_away in [false, true] {
        for (id, name) in theirs.rows.iter().filter(|r| old.contains(r.1.as_str()) == merged_away) {
            let new = texts(src, *id)?;
            let app = match app_of.get(&same.group(name)) {
                Some(app) => {
                    let had = texts(tx, *app)?;
                    let v: [&String; 4] = std::array::from_fn(|i| if had[i].is_empty() { &new[i] } else { &had[i] });
                    if (0..4).any(|i| *v[i] != had[i]) {
                        tx.execute("UPDATE AppModels SET Alias=?2, Description=?3, File=?4, IconFile=?5 WHERE ID=?1", params![app, v[0], v[1], v[2], v[3]])?;
                    }
                    *app
                }
                None => {
                    tx.execute("INSERT INTO AppModels (Name, Alias, Description, File, IconFile) VALUES (?1,?2,?3,?4,?5)", params![name, new[0], new[1], new[2], new[3]])?;
                    rep.new_apps += 1;
                    let app = tx.last_insert_rowid();
                    app_of.insert(same.group(name), app);
                    app
                }
            };
            ids.insert(*id, app);
        }
    }
    // What is recorded or imported later under a name that was merged away there goes to the same app.
    for name in theirs.aliases.iter().map(|a| &a.0).chain(theirs.rows.iter().map(|r| &r.1)) {
        if let Some(app) = app_of.get(&same.group(name)) {
            if find_app(tx, name)?.is_none() {
                tx.execute("INSERT INTO AppAliasModels (Name, AppID) VALUES (?1,?2)", params![name, app])?;
            }
        }
    }
    Ok(ids)
}

/// Find every named row of `table` here, or add it; of a row that is here only the empty `fill` columns are written.
/// Returns the ids and the number of new rows.
fn match_items(tx: &Connection, src: &Connection, table: &str, key: &str, fill: &[&str]) -> Result<(HashMap<i64, i64>, i64)> {
    let cols = fill.join(", ");
    let text = fill.iter().map(|c| format!("COALESCE({c},'')")).collect::<Vec<_>>().join(", ");
    let mut read = src.prepare(&format!("SELECT ID, {key}, {text} FROM {table} WHERE ID>0 AND COALESCE({key},'')<>'' ORDER BY ID"))?;
    // The same id first: a database can hold two rows of one name, and its own backup must not mix them up.
    let mut find = tx.prepare(&format!(
        "SELECT COALESCE((SELECT ID FROM {table} WHERE ID=?1 AND {key}=?2), (SELECT MIN(ID) FROM {table} WHERE {key}=?2))"
    ))?;
    let marks = (0..fill.len()).map(|i| format!("?{}", i + 2)).collect::<Vec<_>>().join(",");
    let mut insert = tx.prepare(&format!("INSERT INTO {table} ({key}, {cols}) VALUES (?1,{marks})"))?;
    let set = fill.iter().enumerate().map(|(i, c)| format!("{c}=COALESCE(NULLIF({c},''),?{})", i + 2)).collect::<Vec<_>>().join(", ");
    let empty = fill.iter().enumerate().map(|(i, c)| format!("(COALESCE({c},'')='' AND ?{}<>'')", i + 2)).collect::<Vec<_>>().join(" OR ");
    let mut update = tx.prepare(&format!("UPDATE {table} SET {set} WHERE ID=?1 AND ({empty})"))?;
    let (mut map, mut new) = (HashMap::new(), 0);
    let mut rows = read.query([])?;
    while let Some(r) = rows.next()? {
        let (id, name): (i64, String) = (r.get(0)?, r.get(1)?);
        let values = (0..fill.len()).map(|i| r.get::<_, String>(i + 2)).collect::<rusqlite::Result<Vec<_>>>()?;
        let here = match find.query_row(params![id, name], |r| r.get::<_, Option<i64>>(0))? {
            Some(here) => {
                if values.iter().any(|v| !v.is_empty()) {
                    let here = here.to_string();
                    update.execute(params_from_iter(std::iter::once(&here).chain(&values)))?;
                }
                here
            }
            None => {
                insert.execute(params_from_iter(std::iter::once(&name).chain(&values)))?;
                new += 1;
                tx.last_insert_rowid()
            }
        };
        map.insert(id, here);
    }
    Ok((map, new))
}

fn add_categories(tx: &Connection, src: &Connection, ids: &Ids, rep: &mut MergeReport) -> Result<()> {
    let mut to = Adder::new(tx)?;
    let read = |kind: RuleKind| -> Result<HashMap<i64, NewCategory>> {
        let mut s = src.prepare(&format!("SELECT ID, COALESCE(Name,''), COALESCE(Color,''), COALESCE(IconFile,'') FROM {}", kind.categories()))?;
        let v = s
            .query_map([], |r| Ok((r.get(0)?, NewCategory { name: r.get(1)?, color: r.get(2)?, icon_file: r.get(3)? })))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(v)
    };
    let app_cats = read(RuleKind::App)?;
    let site_cats = read(RuleKind::Site)?;
    for (kind, cats, items) in [(RuleKind::App, &app_cats, &ids.apps), (RuleKind::Site, &site_cats, &ids.sites)] {
        let mut s = src.prepare(&format!("SELECT ID, CategoryID FROM {} WHERE COALESCE(CategoryID,0)<>0 ORDER BY ID", kind.items()))?;
        let mut rows = s.query([])?;
        while let Some(r) = rows.next()? {
            if let (Some(item), Some(cat)) = (items.get(&r.get(0)?), cats.get(&r.get(1)?)) {
                to.sort(kind, *item, cat)?;
            }
        }
        let mut s = src.prepare("SELECT CategoryID, Pattern FROM CategoryRuleModels WHERE Kind=?1 ORDER BY ID")?;
        let mut rows = s.query([kind.name()])?;
        while let Some(r) = rows.next()? {
            if let Some(cat) = cats.get(&r.get(0)?) {
                to.rule(kind, cat, &r.get::<_, String>(1)?)?;
            }
        }
    }
    let mut s = src.prepare("SELECT ID, COALESCE(IsDirectoryMath,0)<>0, Directories FROM CategoryModels ORDER BY ID")?;
    let mut rows = s.query([])?;
    while let Some(r) = rows.next()? {
        if let Some(cat) = app_cats.get(&r.get(0)?) {
            for dir in folders_of(r.get(2)?) {
                to.folder(cat, &dir, r.get(1)?)?;
            }
        }
    }
    let mut s = src.prepare("SELECT Process, Pattern, CategoryID FROM CategoryRuleModels WHERE Kind='title' ORDER BY ID")?;
    let mut rows = s.query([])?;
    while let Some(r) = rows.next()? {
        let cat: i64 = r.get(2)?;
        if cat == 0 || app_cats.contains_key(&cat) {
            to.window_rule(&r.get::<_, String>(0)?, &r.get::<_, String>(1)?, app_cats.get(&cat))?;
        }
    }
    let mut s = src.prepare("SELECT SiteID, CategoryID FROM SiteAppCategoryModels ORDER BY SiteID")?;
    let mut rows = s.query([])?;
    while let Some(r) = rows.next()? {
        if let (Some(site), Some(cat)) = (ids.sites.get(&r.get(0)?), app_cats.get(&r.get(1)?)) {
            to.count_site_in(*site, cat)?;
        }
    }
    (rep.new_categories, rep.skipped_rules) = (to.created as i64, to.skipped as i64);
    Ok(())
}

// ------------------------------------------------------------------ the time of one database

/// A row of `ImportSourceModels`. Days are `yyyyMMdd`.
#[derive(Debug, Clone)]
struct SourceRow {
    id: i64,
    /// "t…" = recorded by a version with sources, "o…" = older.
    key: String,
    /// First day of an own stretch; None = came in with a merge.
    since: Option<u32>,
    shared: u32,
}

/// `(seen, given)` per slot.
type Book = HashMap<Slot, (i64, i64)>;

/// All recorded time of a database, under the ids here. The lists are parallel to [`SLOT_KINDS`].
struct Side {
    sources: Vec<SourceRow>,
    now: Vec<Slots>,
    given: Vec<Slots>,
    books: HashMap<i64, Vec<Book>>,
}

impl Side {
    /// `ids` None: the database here.
    fn read(c: &Connection, ids: Option<&Ids>, lost: &mut i64) -> Result<Self> {
        let sources = c
            .prepare("SELECT ID, Key, SinceDay, SharedUntil FROM ImportSourceModels ORDER BY ID")?
            .query_map([], |r| Ok(SourceRow { id: r.get(0)?, key: r.get(1)?, since: r.get(2)?, shared: r.get(3)? }))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let n = SLOT_KINDS.len();
        let mut out = Side { sources, now: Vec::with_capacity(n), given: vec![Slots::new(); n], books: HashMap::new() };
        for (k, kind) in SLOT_KINDS.iter().enumerate() {
            let owner = |id: i64| ids.map_or(Some(id), |ids| ids.owner(kind.of, id));
            out.now.push(read_slots_as(c, kind, None, &owner, lost)?);
            let mut s = c.prepare("SELECT ItemID, Slot, SourceID, Seen, Given FROM ImportSlotModels WHERE Kind=?1")?;
            let mut rows = s.query([kind.id])?;
            while let Some(r) = rows.next()? {
                let Some(item) = owner(r.get(0)?) else { continue };
                let slot = (item, r.get(1)?);
                let (seen, given): (i64, i64) = (r.get(3)?, r.get(4)?);
                let e = out.books.entry(r.get(2)?).or_insert_with(|| vec![Book::new(); n])[k].entry(slot).or_default();
                // two apps there can be one here
                *e = ((e.0 + seen).min(kind.cap), (e.1 + given).min(kind.cap));
                if given != 0 {
                    *out.given[k].entry(slot).or_default() += given;
                }
            }
        }
        Ok(out)
    }

    fn now(&self, k: usize, slot: &Slot) -> i64 {
        self.now[k].get(slot).copied().unwrap_or(0)
    }

    fn given(&self, k: usize, slot: &Slot) -> i64 {
        self.given[k].get(slot).copied().unwrap_or(0)
    }

    fn own(&self, k: usize, slot: &Slot) -> i64 {
        (self.now(k, slot) - self.given(k, slot)).max(0)
    }

    /// The own stretch recording goes on in.
    fn current(&self) -> Option<&SourceRow> {
        self.sources.iter().rev().find(|s| s.since.is_some())
    }

    /// The own stretch a day belongs to.
    fn stretch(&self, day: u32) -> Option<&SourceRow> {
        self.sources.iter().rev().find(|s| s.since.is_some_and(|d| d <= day))
    }

    /// Every slot with its place in [`SLOT_KINDS`] and its seconds.
    fn slots(&self) -> impl Iterator<Item = (usize, &Slot, i64)> {
        all(&self.now)
    }

    /// The time by where it comes from.
    fn parts(&self) -> Vec<Part> {
        let mut out: BTreeMap<i64, Part> = BTreeMap::new();
        let mut put = |source: Option<&SourceRow>, k: usize, slot: Slot, secs: i64| {
            let part = out.entry(source.map_or(0, |s| s.id)).or_insert_with(|| Part {
                key: source.map(|s| s.key.clone()).unwrap_or_default(),
                recorded: source.is_none_or(|s| s.since.is_some()),
                slots: vec![Slots::new(); SLOT_KINDS.len()],
            });
            *part.slots[k].entry(slot).or_default() += secs;
        };
        for (k, slot, secs) in self.slots() {
            let mut left = secs;
            if self.given[k].contains_key(slot) {
                for s in &self.sources {
                    let given = self.books.get(&s.id).and_then(|b| b[k].get(slot)).map_or(0, |r| r.1).min(left);
                    if given > 0 {
                        put(Some(s), k, *slot, given);
                        left -= given;
                    }
                }
            }
            if left > 0 {
                put(self.stretch(day_of(slot)), k, *slot, left);
            }
        }
        out.into_values().collect()
    }

    /// The last day up to which `part` and the own time here are the same history (both began with a copy of one
    /// database, or recorded side by side on one computer); 0 = none. `after`: the days up to this one are known to be
    /// shared; what follows needs evidence of its own, as one hour can agree by chance.
    fn shared_until(&self, part: &Part, after: u32) -> u32 {
        // day -> (comparable slots, the same to the second, about the same)
        let mut days: BTreeMap<u32, (i32, i32, i32)> = BTreeMap::new();
        let mut n = 0;
        // Hours first; the others only where there are few of them.
        for id in [1, 4, DAILY] {
            let (k, kind) = SLOT_KINDS.iter().enumerate().find(|(_, x)| x.id == id).expect("a kind");
            for (slot, p) in part.slots[k].iter().filter(|(slot, _)| day_of(slot) > after) {
                let own = self.own(k, slot);
                if (60..kind.cap).contains(p) && own > 0 {
                    let d = days.entry(day_of(slot)).or_default();
                    *d = (d.0 + 1, d.1 + ((p - own).abs() <= 1) as i32, d.2 + near(*p, own) as i32);
                    n += 1;
                }
            }
            if n >= 20 {
                break;
            }
        }
        // The day where the slots that agree outnumber the others most.
        let best = |from: u32, least: i32, agree: fn(&(i32, i32, i32)) -> i32| {
            let (mut sum, mut top, mut at) = (0, least, 0);
            for (day, d) in days.range(from..) {
                sum += 2 * agree(d) - d.0;
                if sum >= top {
                    (top, at) = (sum, *day);
                }
            }
            at
        };
        let copied = best(0, 2, |d| d.1);
        let until = copied.max(best(copied + 1, 5, |d| d.2));
        if until == 0 {
            return 0;
        }
        // Hardly anything to compare after that day, and nothing that is not here: the same to the end.
        let rest = days.range(until + 1..).count();
        let mut later = all(&part.slots).filter(|(_, slot, _)| day_of(slot) > until);
        if rest < 2 && later.all(|(k, slot, p)| p <= self.own(k, slot) + SLACK) {
            return part.last_day();
        }
        until
    }

    /// `part` is an older copy of the own stretch with `book`, which ended on the day `next`: it has nothing that is not
    /// here. `sure`: something else says already that both belong together; without it only its last day may differ.
    fn has_older(&self, part: &Part, book: &[Book], next: u32, sure: bool) -> bool {
        let last = part.last_day();
        let mut same = false;
        let fits = all(&part.slots).all(|(k, slot, p)| {
            let here = if day_of(slot) < next { self.own(k, slot) } else { book[k].get(slot).map_or(0, |r| r.0) };
            same |= (p - here).abs() <= 1;
            p <= here + SLACK && (sure || day_of(slot) == last || p >= here - SLACK)
        });
        fits && (sure || same)
    }

    /// `part` and the own time here do not differ before the day `next`.
    fn same_before(&self, part: &Part, next: u32) -> bool {
        self.slots().chain(all(&part.slots)).filter(|(_, slot, _)| day_of(slot) < next).all(|(k, slot, _)| {
            (self.own(k, slot) - part.at(k, slot)).abs() <= SLACK
        })
    }
}

fn all(slots: &[Slots]) -> impl Iterator<Item = (usize, &Slot, i64)> {
    slots.iter().enumerate().flat_map(|(k, s)| s.iter().map(move |(slot, secs)| (k, slot, *secs)))
}

/// The time of one source in the other database.
struct Part {
    /// "" = the database keeps no sources.
    key: String,
    /// Recorded there, not merged into it.
    recorded: bool,
    slots: Vec<Slots>,
}

impl Part {
    fn last_day(&self) -> u32 {
        all(&self.slots).map(|(_, slot, _)| day_of(slot)).max().unwrap_or(0)
    }

    fn at(&self, k: usize, slot: &Slot) -> i64 {
        self.slots[k].get(slot).copied().unwrap_or(0)
    }

    /// How well this part, whose key is not known here, fits `book`, what an imported source reported so far: the number
    /// of slots with about the same time. None = it is another one.
    ///
    /// The last day of the book is left out, as the source may have gone on since. When there is no other day, nothing
    /// may have become less.
    fn fits(&self, book: &[Book]) -> Option<usize> {
        let last = book.iter().flat_map(|b| b.keys()).map(day_of).max()?;
        // An older copy of it: nearly all it has is in the book to the second.
        let (mut mine, mut same) = (0, 0);
        for (k, slot, p) in all(&self.slots).filter(|(_, _, p)| *p >= 60) {
            mine += 1;
            same += book[k].get(slot).is_some_and(|(seen, _)| (p - seen).abs() <= 1) as usize;
        }
        if same >= 2 && same * 4 >= mine * 3 || same > 0 && same == mine {
            return Some(same);
        }
        let (mut all, mut both, mut close) = (0, 0, 0);
        for (k, b) in book.iter().enumerate() {
            for (slot, (seen, _)) in b.iter().filter(|(slot, (seen, _))| day_of(slot) < last && *seen >= 60) {
                all += 1;
                if let Some(p) = self.slots[k].get(slot) {
                    both += 1;
                    close += near(*p, *seen) as usize;
                }
            }
        }
        if all == 0 {
            return self.covers(book).then_some(0);
        }
        (close > 0 && close * 2 >= both && close * 4 >= all).then_some(close)
    }

    /// It has everything that is in `book`.
    fn covers(&self, book: &[Book]) -> bool {
        book.iter().enumerate().all(|(k, b)| b.iter().all(|(slot, (seen, _))| self.at(k, slot) >= seen - SLACK))
    }
}

// ------------------------------------------------------------------ merging

/// The source here a part belongs to.
struct Found {
    id: i64,
    shared: u32,
    /// The last day of the same history, when it was looked for now.
    compared: u32,
    /// Its time came in with an import before.
    known: bool,
}

struct Merge<'a> {
    tx: &'a Connection,
    here: Side,
    gains: Vec<Slots>,
}

impl Merge<'_> {
    fn add_parts(&mut self, theirs: &Side, rep: &mut MergeReport) -> Result<()> {
        let parts = theirs.parts();
        let mut found: Vec<Option<Found>> = Vec::new();
        // A source here stands for one part at most. Those with a known key come first.
        let mut used: HashSet<i64> = HashSet::new();
        for p in &parts {
            let s = self.here.sources.iter().find(|s| s.key == p.key);
            used.extend(s.map(|s| s.id));
            found.push(s.map(|s| Found { id: s.id, shared: s.shared, compared: 0, known: s.since.is_none() }));
        }
        let last = theirs.slots().map(|(_, slot, _)| day_of(slot)).max().unwrap_or(0);
        let mut same = 0;
        for (p, f) in parts.iter().zip(found) {
            let f = match f {
                Some(f) => f,
                None => self.find_source(p, &used)?,
            };
            used.insert(f.id);
            rep.seen_before |= f.known && p.recorded;
            same = same.max(f.compared);
            self.add_part(p, &f)?;
        }
        if same > 0 {
            rep.same_until = Some(if same >= last { "all".into() } else { day_text(same) });
        }
        Ok(())
    }

    /// The source for a part whose key is not known here; a new one when it was never merged.
    fn find_source(&self, part: &Part, used: &HashSet<i64>) -> Result<Found> {
        if part.key.starts_with('t') {
            return self.new_source(&part.key, 0);
        }
        let old = |s: &&SourceRow| s.key.starts_with('o') && !used.contains(&s.id);
        let book = |s: &SourceRow| self.here.books.get(&s.id);
        let best = self
            .here
            .sources
            .iter()
            .filter(|s| s.since.is_none())
            .filter(old)
            .filter_map(|s| Some((part.fits(book(s)?)?, s)))
            .max_by_key(|(close, s)| (*close, -s.id));
        if let Some((_, s)) = best {
            // Two versions that go on recording side by side share more and more.
            let shared = self.share(s, self.here.shared_until(part, s.shared))?;
            return Ok(Found { id: s.id, shared, compared: 0, known: true });
        }
        let compared = self.here.shared_until(part, 0);
        // The old database this one began with. The last day before the switch is in the book.
        for s in self.here.sources.iter().filter(|s| s.since.is_some()).filter(old) {
            let next = self.here.sources.iter().find(|n| n.id > s.id && n.since.is_some()).and_then(|n| n.since).unwrap_or(u32::MAX);
            let Some(b) = book(s).filter(|b| b.iter().any(|b| !b.is_empty())) else { continue };
            // A short history has too few hours to compare: then it must be the same throughout.
            let newer = || part.covers(b) && (compared > 0 || self.here.same_before(part, next));
            if newer() || self.here.has_older(part, b, next, compared > 0) {
                let shared = self.share(s, self.here.shared_until(part, s.shared.max(next - 1)))?;
                return Ok(Found { id: s.id, shared, compared, known: true });
            }
        }
        self.new_source(&part.key, compared)
    }

    /// Both have the same history up to `day`.
    fn share(&self, s: &SourceRow, day: u32) -> Result<u32> {
        if day > s.shared {
            self.tx.execute("UPDATE ImportSourceModels SET SharedUntil=?2 WHERE ID=?1", params![s.id, day])?;
        }
        Ok(day.max(s.shared))
    }

    fn new_source(&self, key: &str, shared: u32) -> Result<Found> {
        self.tx.execute(
            "INSERT INTO ImportSourceModels (Key, SharedUntil) VALUES (CASE WHEN ?1='' THEN 'o'||lower(hex(randomblob(16))) ELSE ?1 END, ?2)",
            params![key, shared],
        )?;
        Ok(Found { id: self.tx.last_insert_rowid(), shared, compared: shared, known: false })
    }

    fn add_part(&mut self, part: &Part, f: &Found) -> Result<()> {
        let own = self.here.sources.iter().any(|s| s.id == f.id && s.since.is_some());
        let book = self.here.books.remove(&f.id);
        for (k, kind) in SLOT_KINDS.iter().enumerate() {
            let mut rows = Vec::new();
            for (slot, p) in sorted(&part.slots[k]) {
                let day = day_of(&slot);
                if own && self.here.stretch(day).is_some_and(|s| s.id == f.id) {
                    continue; // recorded here
                }
                let seen = book.as_ref().and_then(|b| b[k].get(&slot)).map(|r| r.0);
                let mut new = p - seen.unwrap_or(0);
                if day <= f.shared {
                    // Only what is missing. `given` is more than the slot has after 1.x cleared it, which leaves the
                    // ledger alone.
                    new = new.min(p - self.here.now(k, &slot).max(self.here.given(k, &slot)));
                }
                let add = self.gain(k, kind, slot, new);
                if seen.is_none_or(|s| s < p) || add > 0 {
                    rows.push((slot, p, add));
                }
            }
            self.book(kind, f.id, &rows)?;
        }
        Ok(())
    }

    /// A backup of this database: every slot gets the larger value, the ledger what it had then.
    fn fill_up(&mut self, theirs: &Side) -> Result<()> {
        let mut sources: Vec<(i64, i64)> = Vec::new();
        for s in &theirs.sources {
            let id = match self.here.sources.iter().find(|h| h.key == s.key) {
                Some(h) => h.id,
                None => self.new_source(&s.key, s.shared)?.id,
            };
            sources.push((s.id, id));
        }
        for (k, kind) in SLOT_KINDS.iter().enumerate() {
            let mut left = Slots::new();
            for (slot, p) in sorted(&theirs.now[k]) {
                let new = p - self.here.now(k, &slot);
                left.insert(slot, self.gain(k, kind, slot, new));
            }
            for (theirs_id, id) in &sources {
                let Some(book) = theirs.books.get(theirs_id) else { continue };
                let mut rows = Vec::new();
                for (slot, (seen, given)) in sorted(&book[k]) {
                    let have = self.here.books.get(id).and_then(|b| b[k].get(&slot)).copied();
                    let (had_seen, had) = have.unwrap_or((0, 0));
                    let rest = left.entry(slot).or_default();
                    let back = (given - had).clamp(0, *rest);
                    *rest -= back;
                    if have.is_none() || seen > had_seen || back > 0 {
                        rows.push((slot, seen, back));
                    }
                }
                self.book(kind, *id, &rows)?;
            }
        }
        Ok(())
    }

    /// Add up to `new` seconds to a slot; returns how many fit.
    fn gain(&mut self, k: usize, kind: &SlotKind, slot: Slot, new: i64) -> i64 {
        let add = new.min(kind.cap - self.here.now(k, &slot));
        if add <= 0 {
            return 0;
        }
        *self.here.now[k].entry(slot).or_default() += add;
        *self.here.given[k].entry(slot).or_default() += add;
        *self.gains[k].entry(slot).or_default() += add;
        add
    }

    /// Write `(slot, seen, added)` of a source into the ledger.
    fn book(&self, kind: &SlotKind, source: i64, rows: &[(Slot, i64, i64)]) -> Result<()> {
        let mut s = self.tx.prepare_cached(
            "INSERT INTO ImportSlotModels (Kind, ItemID, Slot, SourceID, Seen, Given) VALUES (?1,?2,?3,?4,?5,?6)
             ON CONFLICT (Kind, ItemID, Slot, SourceID) DO UPDATE SET Seen=MAX(Seen,?5), Given=Given+?6",
        )?;
        for ((item, slot), seen, add) in rows {
            s.execute(params![kind.id, item, slot, source, seen, add])?;
        }
        Ok(())
    }

    /// Write the added time. A day row also gets what was added to the hours of the day.
    fn write_gains(&mut self, ids: &Ids, rep: &mut MergeReport) -> Result<()> {
        let daily = SLOT_KINDS.iter().position(|k| k.id == DAILY).expect("days");
        for ((item, slot), add) in self.gains[hours()].clone() {
            *self.gains[daily].entry((item, slot / 100 * 100)).or_default() += add;
        }
        let mut days: BTreeSet<u32> = BTreeSet::new();
        for (kind, gains) in SLOT_KINDS.iter().zip(&self.gains) {
            if gains.is_empty() {
                continue;
            }
            let added = write_slots(self.tx, kind, gains, ids)?;
            if kind.id == DAILY {
                rep.added_seconds = added;
            } else if kind.of == SlotItem::Url {
                rep.added_web_seconds = added;
            }
            if kind.id == DAILY || kind.of == SlotItem::Url {
                days.extend(gains.keys().map(day_of));
            }
            rep.changed = true;
        }
        rep.added_days = days.len() as i64;
        if self.gains.iter().any(|g| !g.is_empty()) {
            self.tx.execute_batch(crate::store::RECOUNT_TOTALS)?;
        }
        Ok(())
    }
}

/// The place of the hours of apps in [`SLOT_KINDS`].
fn hours() -> usize {
    SLOT_KINDS.iter().position(|k| k.id == 1).expect("hours")
}

/// Add seconds to the rows of a table; returns how many were added. Several rows of one slot become one.
fn write_slots(tx: &Connection, kind: &SlotKind, gains: &Slots, ids: &Ids) -> Result<i64> {
    let SlotKind { table, time, secs, item, .. } = kind;
    let mut read = tx.prepare(&format!("SELECT ID, COALESCE({secs},0) FROM {table} WHERE {item}=?1 AND {time}=?2 ORDER BY ID"))?;
    let mut update = tx.prepare(&format!("UPDATE {table} SET {secs}=?2 WHERE ID=?1"))?;
    let mut delete = tx.prepare(&format!("DELETE FROM {table} WHERE ID=?1"))?;
    let web = kind.of == SlotItem::Url;
    let mut insert = tx.prepare(&if web {
        format!("INSERT INTO {table} ({time}, {secs}, {item}, SiteId) VALUES (?1,?2,?3,?4)")
    } else {
        format!("INSERT INTO {table} ({time}, {secs}, {item}) VALUES (?1,?2,?3)")
    })?;
    let mut total = 0;
    for ((id, slot), add) in sorted(gains) {
        let at = slot_text(slot);
        let rows: Vec<(i64, i64)> = read.query_map(params![id, at], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        let had = rows.iter().map(|r| r.1).sum::<i64>().clamp(0, kind.cap);
        let has = (had + add).min(kind.cap);
        match rows.split_first() {
            Some(((keep, _), more)) => {
                update.execute([*keep, has])?;
                for (row, _) in more {
                    delete.execute([row])?;
                }
            }
            None if web => {
                insert.execute(params![at, has, id, ids.url_site.get(&id).copied().unwrap_or(0)])?;
            }
            None => {
                insert.execute(params![at, has, id])?;
            }
        }
        total += has - had;
    }
    Ok(total)
}

#[cfg(test)]
#[path = "merge_tests.rs"]
mod tests;
