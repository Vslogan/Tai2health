//! Rules that count windows of an app in another category than the app itself, by their title: the entertainment document
//! in Word, one mini program of WeChat, one of two emulators.
//!
//! They are rows of `CategoryRuleModels` with `Kind` 'title'; `Process` is the app, `CategoryID` 0 = stays with the app
//! (an exception from a wider rule). A rule holds for all recorded time, before and after it was made. It only changes
//! the numbers per category: like websites in app categories ([`crate::site_share`]) the time is taken out of the
//! category of the app and added to the other one, so the sum of all categories stays the screen time.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::Ordering;
use std::sync::Arc;

use anyhow::{anyhow, Result};
use chrono::{Local, NaiveDate, NaiveDateTime, Timelike};
use rusqlite::{params, Connection};
use serde::Serialize;

use crate::catalog::{app_hours, id_list};
use crate::db::Db;
use crate::filter::process_key;
use crate::ledger::{day_slot, slot_text};
use crate::rules::{has_word, wild};
use crate::site_share::{day_end, fold_days, midnight, BrowserTaken, HourMove, Part, DIRECT_DAYS};
use crate::title_store::fit_hour;
use crate::titles::TITLE_MAX_CHARS;
use crate::web_insights::is_browser_process;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TitleRule {
    pub id: i64,
    pub process: String,
    /// `*` = any text, `?` = one character.
    pub pattern: String,
    /// 0 = with the app.
    pub category_id: i64,
}

#[derive(Debug, Clone)]
struct Compiled {
    rule: TitleRule,
    /// In lower case.
    text: Vec<char>,
    /// Without a letter or digit it would match everything: it is the title of one window then, no pattern.
    wide: bool,
}

/// The rules of all apps by [`process_key`], the one that wins first.
#[derive(Debug, Default)]
pub struct TitleRules(HashMap<String, Vec<Compiled>>);

fn lower(s: &str) -> Vec<char> {
    s.to_lowercase().chars().collect()
}

impl TitleRules {
    pub fn load(c: &Connection) -> Result<Self> {
        let mut s = c.prepare(
            "SELECT r.ID, r.Process, r.Pattern, r.CategoryID FROM CategoryRuleModels r LEFT JOIN CategoryModels c ON c.ID=r.CategoryID
             WHERE r.Kind='title' AND r.Process<>'' AND (r.CategoryID=0 OR c.ID IS NOT NULL)",
        )?;
        let rules = s.query_map([], |r| Ok(TitleRule { id: r.get(0)?, process: r.get(1)?, pattern: r.get(2)?, category_id: r.get(3)? }))?;
        let mut out: HashMap<String, Vec<Compiled>> = HashMap::new();
        for rule in rules {
            let rule = rule?;
            let text = lower(&rule.pattern);
            out.entry(process_key(&rule.process)).or_default().push(Compiled { wide: !has_word(&rule.pattern), text, rule });
        }
        for v in out.values_mut() {
            let weight = |r: &Compiled| r.text.iter().filter(|c| !matches!(c, '*' | '?')).count();
            v.sort_by_key(|r| (Reverse(weight(r)), r.rule.category_id, r.rule.id));
        }
        Ok(TitleRules(out))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The rule for a window: the one with exactly its title, else the longest that matches. None for a window without
    /// a title of its own.
    pub fn best(&self, process: &str, title: &str) -> Option<&TitleRule> {
        let rules = self.0.get(&process_key(process)).filter(|_| !title.is_empty())?;
        let title = lower(title);
        let same = rules.iter().find(|r| r.text == title);
        same.or_else(|| rules.iter().find(|r| !r.wide && wild(&r.text, &title))).map(|r| &r.rule)
    }
}

/// Time of an app's windows in one clock hour that a rule puts into `cat`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TitleMove {
    hour: NaiveDateTime,
    app: i64,
    cat: i64,
    secs: i64,
}

/// `((title_gen, data_version, today), everything before today)`. Moves into the category of the app itself and those
/// of apps left out of statistics are in here: neither changing it makes the rest wrong.
pub(crate) type TitleMemo = ((u64, i64, NaiveDate), Arc<Vec<TitleMove>>);

/// An app with rules.
struct Ruled {
    process: String,
    /// As stored.
    category: i64,
}

/// Browsers are left out: their time is split by website.
fn ruled_apps(c: &Connection, rules: &TitleRules) -> Result<BTreeMap<i64, Ruled>> {
    let mut out = BTreeMap::new();
    if rules.is_empty() {
        return Ok(out);
    }
    let mut s = c.prepare("SELECT ID, COALESCE(Name,''), COALESCE(CategoryID,0) FROM AppModels")?;
    let mut rows = s.query([])?;
    while let Some(r) = rows.next()? {
        let process: String = r.get(1)?;
        if rules.0.contains_key(&process_key(&process)) && !is_browser_process(&process) {
            out.insert(r.get(0)?, Ruled { process, category: r.get(2)? });
        }
    }
    Ok(out)
}

#[cfg(test)]
thread_local! {
    /// How often the titles were read.
    static TITLE_READS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// `(app, title) -> category` of the windows that a rule puts into one.
fn placed(c: &Connection, rules: &TitleRules, apps: &BTreeMap<i64, Ruled>) -> Result<HashMap<(i64, i64), i64>> {
    #[cfg(test)]
    TITLE_READS.with(|n| n.set(n.get() + 1));
    let mut out = HashMap::new();
    let mut s = c.prepare("SELECT ID, Title FROM WindowTitleModels WHERE AppModelID=?1")?;
    for (&app, x) in apps {
        let mut rows = s.query([app])?;
        while let Some(r) = rows.next()? {
            let rusqlite::types::ValueRef::Text(title) = r.get_ref(1)? else { continue };
            if let Some(rule) = rules.best(&x.process, &String::from_utf8_lossy(title)).filter(|r| r.category_id != 0) {
                out.insert((app, r.get(0)?), rule.category_id);
            }
        }
    }
    Ok(out)
}

fn slot(t: NaiveDateTime) -> u32 {
    day_slot(t.date()) + t.hour()
}

fn slot_time(slot: u32) -> Option<NaiveDateTime> {
    let day = NaiveDate::from_ymd_opt((slot / 1_000_000) as i32, slot / 10_000 % 100, slot / 100 % 100)?;
    day.and_hms_opt(slot % 100, 0, 0)
}

/// The hours `lo..=hi` (`yyyyMMddHH`), by app, oldest first.
fn read_moves(c: &Connection, rules: &TitleRules, apps: &BTreeMap<i64, Ruled>, lo: u32, hi: u32) -> Result<Vec<TitleMove>> {
    let to = placed(c, rules, apps)?;
    let mut ids: Vec<i64> = to.keys().map(|k| k.0).collect();
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() || hi < lo {
        return Ok(Vec::new());
    }
    let titles: Vec<(i64, u32, i64, i64)> = c
        .prepare(&format!(
            "SELECT AppModelID, Hour, TitleID, Time FROM TitleHourLogModels
             WHERE AppModelID IN ({}) AND Hour>=?1 AND Hour<=?2 AND Time>0 ORDER BY AppModelID, Hour",
            id_list(&ids)
        ))?
        .query_map([lo, hi], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let (Some(first), Some(last)) = (titles.iter().map(|t| t.1).min(), titles.iter().map(|t| t.1).max()) else { return Ok(Vec::new()) };
    let mut have: HashMap<(i64, u32), i64> = HashMap::new();
    for (app, t, v) in app_hours(c, &slot_text(first), &slot_text(last), Some(&ids))? {
        *have.entry((app, slot(t))).or_default() += v;
    }
    let mut out = Vec::new();
    for g in titles.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)) {
        let (app, at) = (g[0].0, g[0].1);
        let (Some(hour), Some(&app_secs)) = (slot_time(at), have.get(&(app, at))) else { continue };
        let mut sums: BTreeMap<i64, i64> = BTreeMap::new();
        for (t, secs) in g.iter().zip(fit_hour(app_secs, &g.iter().map(|t| t.3).collect::<Vec<_>>())) {
            if let Some(&cat) = to.get(&(app, t.2)).filter(|_| secs > 0) {
                *sums.entry(cat).or_default() += secs;
            }
        }
        out.extend(sums.into_iter().map(|(cat, secs)| TitleMove { hour, app, cat, secs }));
    }
    Ok(out)
}

// ------------------------------------------------------------------ results

/// The windows of one app that count in one category.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowCatRow {
    pub app: i64,
    pub cat_id: i64,
    pub seconds: i64,
}

/// Windows in other categories than their app over a period, most time first; and what each app gave.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowUsage {
    pub windows: Vec<WindowCatRow>,
    pub hosts: Vec<BrowserTaken>,
}

/// Why a rule was not saved. The text of the rule is not in here: it can be a title.
#[derive(Debug, thiserror::Error)]
pub enum RuleError {
    #[error("the rule would match every window")]
    TooWide,
    #[error("the rule is too long")]
    TooLong,
    #[error("{0:#}")]
    Other(anyhow::Error),
}

impl From<anyhow::Error> for RuleError {
    fn from(e: anyhow::Error) -> Self {
        RuleError::Other(e)
    }
}

impl From<rusqlite::Error> for RuleError {
    fn from(e: rusqlite::Error) -> Self {
        RuleError::Other(e.into())
    }
}

/// The rules of an app with exactly this text, in whatever case, as `(id, category)`.
fn rules_with(tx: &Connection, process: &str, text: &str) -> Result<Vec<(i64, i64)>> {
    let (key, text) = (process_key(process), text.to_lowercase());
    let mut s = tx.prepare("SELECT ID, CategoryID, Process, Pattern FROM CategoryRuleModels WHERE Kind='title' ORDER BY ID")?;
    let mut rows = s.query([])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        if process_key(&r.get::<_, String>(2)?) == key && r.get::<_, String>(3)?.to_lowercase() == text {
            out.push((r.get(0)?, r.get(1)?));
        }
    }
    Ok(out)
}

pub(crate) fn add_rule(tx: &Connection, process: &str, text: &str, category: i64) -> Result<i64> {
    tx.execute("INSERT INTO CategoryRuleModels (Kind, CategoryID, Pattern, Process) VALUES ('title',?1,?2,?3)", params![category, text, process])?;
    Ok(tx.last_insert_rowid())
}

fn process_of(c: &Connection, app_id: i64) -> Result<String> {
    c.query_row("SELECT COALESCE(Name,'') FROM AppModels WHERE ID=?1", [app_id], |r| r.get(0)).map_err(|e| anyhow!("app {app_id}: {e}"))
}

fn check_category(c: &Connection, id: i64) -> Result<()> {
    let there = id == 0 || c.query_row("SELECT EXISTS(SELECT 1 FROM CategoryModels WHERE ID=?1)", [id], |r| r.get::<_, bool>(0))?;
    there.then_some(()).ok_or_else(|| anyhow!("there is no app category {id}"))
}

/// How many windows of an app count in each category other than its own, by `(app, category)`. Apps left out of
/// statistics have none.
pub(crate) type WindowCounts = BTreeMap<(i64, i64), i64>;

impl Db {
    /// Moves by rules in each clock hour of `[lo, hi]`, by app, oldest first. Without a rule this reads one small table.
    pub(crate) fn window_moves(&self, c: &Connection, lo: NaiveDateTime, hi: NaiveDateTime) -> Result<Vec<HourMove>> {
        let rules = TitleRules::load(c)?;
        let apps = ruled_apps(c, &rules)?;
        if apps.is_empty() || hi < lo {
            return Ok(Vec::new());
        }
        let today = Local::now().date_naive();
        let (first, last, now) = (slot(lo), slot(hi), day_slot(today));
        let mut all: Vec<TitleMove> = Vec::new();
        if (hi - lo).num_days() <= DIRECT_DAYS {
            all = read_moves(c, &rules, &apps, first, last)?;
        } else {
            all.extend(self.moves_before(c, &rules, &apps, today)?.iter().filter(|m| lo <= m.hour && m.hour <= hi));
            if last >= now {
                all.extend(read_moves(c, &rules, &apps, first.max(now), last)?);
            }
        }
        let hidden = self.stats_hidden(c)?;
        Ok(all
            .into_iter()
            .filter(|m| !hidden.contains(&m.app))
            .filter_map(|m| {
                let from = apps.get(&m.app)?.category;
                (from != m.cat).then_some(HourMove { hour: m.hour, app: m.app, part: Part::Title(m.cat), secs: m.secs, from, to: m.cat })
            })
            .collect())
    }

    fn moves_before(&self, c: &Connection, rules: &TitleRules, apps: &BTreeMap<i64, Ruled>, today: NaiveDate) -> Result<Arc<Vec<TitleMove>>> {
        let version = c.query_row("PRAGMA data_version", [], |r| r.get::<_, i64>(0))?;
        let key = (self.title_gen.load(Ordering::Relaxed), version, today);
        let mut memo = self.title_moves.lock();
        if let Some((k, v)) = memo.as_ref() {
            if *k == key {
                return Ok(v.clone());
            }
        }
        let v = Arc::new(read_moves(c, rules, apps, 0, day_slot(today) - 1)?);
        *memo = Some((key, v.clone()));
        Ok(v)
    }

    pub(crate) fn window_counts(&self, c: &Connection) -> Result<WindowCounts> {
        let rules = TitleRules::load(c)?;
        let apps = ruled_apps(c, &rules)?;
        let mut out = WindowCounts::new();
        if apps.is_empty() {
            return Ok(out);
        }
        let hidden = self.stats_hidden(c)?;
        for ((app, _), cat) in placed(c, &rules, &apps)? {
            if !hidden.contains(&app) && apps[&app].category != cat {
                *out.entry((app, cat)).or_default() += 1;
            }
        }
        Ok(out)
    }

    pub fn window_usage(&self, start: NaiveDate, end: NaiveDate) -> Result<WindowUsage> {
        let c = self.conn();
        let (mut windows, mut hosts): (BTreeMap<(i64, i64), i64>, BTreeMap<i64, i64>) = Default::default();
        for m in fold_days(&c, &self.window_moves(&c, midnight(start), day_end(end))?)? {
            let Part::Title(cat) = m.part else { continue };
            *windows.entry((m.app, cat)).or_default() += m.secs;
            *hosts.entry(m.app).or_default() += m.secs;
        }
        let mut out = WindowUsage {
            windows: windows.into_iter().map(|((app, cat_id), seconds)| WindowCatRow { app, cat_id, seconds }).collect(),
            hosts: hosts.into_iter().map(|(id, seconds)| BrowserTaken { id, seconds }).collect(),
        };
        out.windows.sort_by_key(|w| Reverse(w.seconds));
        Ok(out)
    }

    // -------------------------------------------------------------- editing

    pub fn window_rules(&self) -> Result<Vec<TitleRule>> {
        let mut v: Vec<TitleRule> = TitleRules::load(&self.conn())?.0.into_values().flatten().map(|r| r.rule).collect();
        v.sort_by_key(|r| r.id);
        Ok(v)
    }

    /// How many windows of an app a rule with this text matches, and their time of all records.
    pub fn window_rule_preview(&self, app_id: i64, pattern: &str) -> Result<(i64, i64)> {
        let c = self.conn();
        let (text, wide) = (lower(pattern.trim()), !has_word(pattern));
        let ids: std::collections::HashSet<i64> = c
            .prepare("SELECT ID, Title FROM WindowTitleModels WHERE AppModelID=?1")?
            .query_map([app_id], |r| Ok((r.get(0)?, r.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .into_iter()
            .filter(|(_, t)| !wide && wild(&text, &lower(t)))
            .map(|x| x.0)
            .collect();
        if ids.is_empty() {
            return Ok((0, 0));
        }
        let titles: Vec<(u32, i64, i64)> = c
            .prepare("SELECT Hour, TitleID, Time FROM TitleHourLogModels WHERE AppModelID=?1 AND Time>0 AND Hour BETWEEN 0 AND 4294967295 ORDER BY Hour")?
            .query_map([app_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let (Some(first), Some(last)) = (titles.first(), titles.last()) else { return Ok((ids.len() as i64, 0)) };
        let mut have: HashMap<u32, i64> = HashMap::new();
        for (_, t, v) in app_hours(&c, &slot_text(first.0), &slot_text(last.0), Some(&[app_id]))? {
            *have.entry(slot(t)).or_default() += v;
        }
        let mut sum = 0;
        for g in titles.chunk_by(|a, b| a.0 == b.0) {
            let app_secs = have.get(&g[0].0).copied().unwrap_or(0);
            let fit = fit_hour(app_secs, &g.iter().map(|t| t.2).collect::<Vec<_>>());
            sum += g.iter().zip(fit).filter(|(t, _)| ids.contains(&t.1)).map(|x| x.1).sum::<i64>();
        }
        Ok((ids.len() as i64, sum))
    }

    /// Count one window in a category; None = with its app. Leaves no rule behind that is not needed.
    pub fn set_window_category(&self, app_id: i64, name: &str, category: Option<i64>) -> Result<()> {
        let want = category.unwrap_or(0);
        let mut c = self.conn();
        let tx = c.transaction()?;
        check_category(&tx, want)?;
        let process = process_of(&tx, app_id)?;
        for (id, _) in rules_with(&tx, &process, name)? {
            tx.execute("DELETE FROM CategoryRuleModels WHERE ID=?1", [id])?;
        }
        if TitleRules::load(&tx)?.best(&process, name).map_or(0, |r| r.category_id) != want {
            add_rule(&tx, &process, name, want)?;
        }
        tx.commit()?;
        drop(c);
        log::info!("one window of app {app_id} counts in category {want}");
        self.titles_changed();
        Ok(())
    }

    /// Add a rule, or change the one with `id`. One with the same text is changed instead of adding a second. Returns
    /// its id.
    pub fn save_window_rule(&self, id: Option<i64>, app_id: i64, pattern: &str, category_id: i64) -> Result<i64, RuleError> {
        let text = pattern.trim();
        if !has_word(text) {
            return Err(RuleError::TooWide);
        }
        if text.chars().count() > TITLE_MAX_CHARS {
            return Err(RuleError::TooLong);
        }
        let mut c = self.conn();
        let tx = c.transaction()?;
        check_category(&tx, category_id)?;
        let process = process_of(&tx, app_id)?;
        let same = rules_with(&tx, &process, text)?;
        let old = id.or(same.first().map(|r| r.0)).unwrap_or(0);
        for (other, _) in same.iter().filter(|r| r.0 != old) {
            tx.execute("DELETE FROM CategoryRuleModels WHERE ID=?1", [other])?;
        }
        let changed = tx.execute(
            "UPDATE CategoryRuleModels SET Pattern=?2, CategoryID=?3, Process=?4 WHERE ID=?1 AND Kind='title'",
            params![old, text, category_id, process],
        )?;
        let id = if changed > 0 { old } else { add_rule(&tx, &process, text, category_id)? };
        tx.commit()?;
        drop(c);
        log::info!("window rule {id} of app {app_id}: category {category_id}");
        self.titles_changed();
        Ok(id)
    }

    pub fn delete_window_rule(&self, id: i64) -> Result<()> {
        self.conn().execute("DELETE FROM CategoryRuleModels WHERE ID=?1 AND Kind='title'", [id])?;
        log::info!("window rule {id} deleted");
        self.titles_changed();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Kind;
    use crate::config::Behavior;
    use crate::filter::Filter;
    use crate::models::Category;
    use crate::site_share::{code_site, code_title, title_code, ShareArgs};

    const WORK: i64 = 1;
    const FUN: i64 = 2;
    const SOCIAL: i64 = 3;
    const LIFE: i64 = 4;
    const STUDY: i64 = 5;
    /// The apps.
    const WORD: i64 = 1;
    const CHAT: i64 = 2;
    const EMU: i64 = 3;

    fn d(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 1, day).unwrap()
    }
    fn at(day: u32, hour: u32) -> NaiveDateTime {
        d(day).and_hms_opt(hour, 0, 0).unwrap()
    }
    /// Seconds of a window, written past the checks of the recorder.
    fn title(db: &Db, app: i64, when: NaiveDateTime, title: &str, secs: i64) {
        let c = db.conn();
        c.execute("INSERT OR IGNORE INTO WindowTitleModels (AppModelID, Title) VALUES (?1,?2)", params![app, title]).unwrap();
        c.execute(
            "INSERT INTO TitleHourLogModels (AppModelID, Hour, TitleID, Time) SELECT ?1, ?2, ID, ?4 FROM WindowTitleModels WHERE AppModelID=?1 AND Title=?3",
            params![app, slot(when), title, secs],
        )
        .unwrap();
    }

    /// The day of the spec. Word is in Work, the mini programs in Social, the emulator in Fun, Chrome in none; one of
    /// its websites counts in Study.
    fn day() -> Db {
        let db = Db::open_in_memory().unwrap();
        for n in ["work", "fun", "social", "life", "study"] {
            db.create_category(&Category { name: n.into(), ..Default::default() }).unwrap();
        }
        for n in ["WINWORD", "WeChatAppEx", "dnplayer", "chrome"] {
            db.ensure_app(n, "", "", "").unwrap();
        }
        for (app, cat) in [(WORD, WORK), (CHAT, SOCIAL), (EMU, FUN)] {
            db.set_app_category(&[app], cat).unwrap();
        }
        for (app, hour, secs) in [("WINWORD", 10, 2400), ("chrome", 10, 1200), ("WINWORD", 11, 1000), ("WeChatAppEx", 12, 1800), ("dnplayer", 13, 3600)] {
            db.record_app_duration(app, secs, at(5, hour)).unwrap();
        }
        for (app, hour, name, secs) in [
            (WORD, 10, "娱乐稿.docx", 900),
            (WORD, 10, "合同.docx", 1200),
            (WORD, 11, "娱乐稿.docx", 900),
            (WORD, 11, "合同.docx", 600),
            (CHAT, 12, "瑞幸咖啡", 500),
            (CHAT, 12, "滴滴出行", 1300),
            (EMU, 13, "雷电模拟器", 2400),
            (EMU, 13, "雷电模拟器-1", 1200),
        ] {
            title(&db, app, at(5, hour), name, secs);
        }
        db.record_web_duration("https://a.com/", "", 600, at(5, 10)).unwrap();
        db.set_app_category_members(&[], &[1], STUDY).unwrap();
        db
    }

    fn ruled() -> Db {
        let db = day();
        for (app, pattern, cat) in [(WORD, "*娱乐*", FUN), (WORD, "合同.docx", WORK), (CHAT, "瑞幸咖啡", LIFE), (EMU, "雷电模拟器-1", WORK)] {
            db.save_window_rule(None, app, pattern, cat).unwrap();
        }
        db
    }

    /// Work, Fun, Social, Life, Study, none.
    fn totals(db: &Db) -> [i64; 6] {
        let v = db.category_totals(d(5), d(5)).unwrap();
        [WORK, FUN, SOCIAL, LIFE, STUDY, 0].map(|id| v.iter().find(|t| t.category_id == id).map_or(0, |t| t.seconds))
    }

    fn without_word(db: &Db) {
        db.set_stats_filter(Some(Filter::new(&Behavior { ignore_process_list: vec!["WINWORD".into()], ..Default::default() })));
    }

    fn rules(db: &Db) -> Vec<(String, i64)> {
        db.window_rules().unwrap().into_iter().map(|r| (r.pattern, r.category_id)).collect()
    }

    #[test]
    fn windows_count_where_their_rule_says() {
        assert_eq!(totals(&day()), [3400, 3600, 1800, 0, 600, 600]);
        let db = ruled();
        assert_eq!(totals(&db), [3100, 3900, 1300, 500, 600, 600]);
        let hours = db.category_hourly(d(5)).unwrap();
        assert_eq!(hours[10].values, [(0, 600), (WORK, 1500), (FUN, 900), (STUDY, 600)]);
        assert_eq!(hours[11].values, [(WORK, 400), (FUN, 600)]);
        assert_eq!(db.category_monthly(2026).unwrap()[0].values.iter().map(|v| v.1).sum::<i64>(), 10_000);
        assert_eq!(db.total_seconds(d(5), d(5)).unwrap(), 10_000);
        // the day row of 1.x is shorter than its hours
        db.conn().execute("UPDATE DailyLogModels SET Time=1200 WHERE AppModelID=?1", [WORD]).unwrap();
        assert_eq!(totals(&db), [1200, 3600, 1300, 500, 600, 600]);
        without_word(&db);
        assert_eq!(totals(&db), [1200, 2400, 1300, 500, 600, 600]);
    }

    #[test]
    fn category_lines_and_days() {
        let db = ruled();
        let y = db.category_year(Kind::App, 2026, d(5)).unwrap();
        assert_eq!((y.days[0].total, y.days[0].top, y.days[0].top_secs), (10_000, FUN, 3900));
        let h = db.category_hours(Kind::App, FUN, d(5), d(5)).unwrap();
        assert_eq!((h.cat[10], h.cat[13], h.all[13]), (900.0, 2400.0, 3600.0));
        let t = db.category_timeline(Kind::App, d(5), 1).unwrap();
        let of = |id: i64| t.cats.iter().find(|x| x.id == id).map(|x| (x.total, x.members, x.windows, x.top_first)).unwrap();
        assert_eq!(of(LIFE), (500, 0, 1, title_code(CHAT)));
        assert_eq!(of(FUN), (3900, 1, 1, EMU));
        assert_eq!(of(WORK), (3100, 1, 1, WORD));
        assert_eq!(of(SOCIAL), (1300, 1, 0, CHAT));
        assert_eq!(t.items.iter().find(|i| i.ids == [WORD]).unwrap().total, 3400, "an app keeps its own time");
        assert_eq!((code_title(title_code(7)), code_site(title_code(7)), code_title(-1_000_000_007), code_title(7)), (Some(7), None, None, None));
    }

    #[test]
    fn deleting_a_category_gives_the_time_back() {
        let db = ruled();
        db.delete_category(FUN).unwrap();
        assert_eq!(totals(&db), [4600, 0, 1300, 500, 600, 3000]);
        assert_eq!(rules(&db), [("合同.docx".into(), WORK), ("瑞幸咖啡".into(), LIFE), ("雷电模拟器-1".into(), WORK)]);
    }

    #[test]
    fn rules_outlive_their_titles() {
        let db = ruled();
        db.clear_titles(Some(WORD)).unwrap();
        assert_eq!(totals(&db), [4600, 2400, 1300, 500, 600, 600]);
        assert_eq!(rules(&db).len(), 4);
        db.clear_titles(None).unwrap();
        assert_eq!(totals(&db), [3400, 3600, 1800, 0, 600, 600]);
    }

    #[test]
    fn the_closest_rule_wins() {
        let db = ruled();
        db.save_window_rule(None, WORD, "*娱乐*.docx", STUDY).unwrap();
        db.set_window_category(WORD, "年会娱乐.docx", None).unwrap();
        let r = TitleRules::load(&db.conn()).unwrap();
        let of = |process: &str, title: &str| r.best(process, title).map(|r| (r.pattern.clone(), r.category_id));
        assert_eq!(of("winword.exe", "年会娱乐.docx"), Some(("年会娱乐.docx".into(), 0)));
        assert_eq!(of("WINWORD", "娱乐稿.DOCX"), Some(("*娱乐*.docx".into(), STUDY)));
        assert_eq!(of("WINWORD", "娱乐稿.txt"), Some(("*娱乐*".into(), FUN)));
        assert_eq!((of("WINWORD", ""), of("WINWORD", "别的"), of("EXCEL", "娱乐")), (None, None, None));
    }

    /// Titles can look like patterns.
    #[test]
    fn a_title_of_signs_is_only_itself() {
        let db = day();
        db.set_window_category(WORD, "***", Some(FUN)).unwrap();
        db.set_window_category(WORD, "What?", Some(LIFE)).unwrap();
        db.save_window_rule(None, WORD, "Wha*", STUDY).unwrap();
        let r = TitleRules::load(&db.conn()).unwrap();
        let of = |title: &str| r.best("WINWORD", title).map(|r| r.category_id);
        assert_eq!((of("***"), of("合同.docx"), of("What?"), of("what now")), (Some(FUN), None, Some(LIFE), Some(STUDY)));
    }

    #[test]
    fn setting_a_window_leaves_no_needless_rule() {
        let db = day();
        db.save_window_rule(None, WORD, "*娱乐*", FUN).unwrap();
        let wide = ("*娱乐*".to_string(), FUN);
        db.set_window_category(WORD, "娱乐稿.docx", None).unwrap();
        assert_eq!(rules(&db), [wide.clone(), ("娱乐稿.docx".into(), 0)]);
        assert_eq!(totals(&db)[1], 3600);
        db.set_window_category(WORD, "娱乐稿.docx", Some(FUN)).unwrap();
        assert_eq!(rules(&db), [wide.clone()]);
        db.set_window_category(WORD, "合同.docx", None).unwrap();
        assert_eq!(rules(&db), [wide.clone()], "it was with the app already");
        db.set_window_category(WORD, "合同.docx", Some(LIFE)).unwrap();
        db.set_window_category(WORD, "合同.docx", Some(STUDY)).unwrap();
        assert_eq!(rules(&db), [wide, ("合同.docx".into(), STUDY)]);
        assert!(db.set_window_category(WORD, "合同.docx", Some(99)).is_err() && db.set_window_category(99, "x", Some(FUN)).is_err());
    }

    #[test]
    fn saving_a_rule() {
        let db = day();
        for bad in ["*", "*.*", "  ", "?"] {
            assert!(matches!(db.save_window_rule(None, WORD, bad, FUN), Err(RuleError::TooWide)), "{bad}");
        }
        let long = "报".repeat(201);
        let e = db.save_window_rule(None, WORD, &long, FUN).unwrap_err();
        assert!(matches!(e, RuleError::TooLong) && !e.to_string().contains('报'));
        let id = db.save_window_rule(None, WORD, " *Plan* ", FUN).unwrap();
        assert_eq!(db.save_window_rule(None, WORD, "*plan*", LIFE).unwrap(), id, "the same text");
        assert_eq!(rules(&db), [("*plan*".into(), LIFE)]);
        assert_ne!(db.save_window_rule(None, EMU, "*plan*", FUN).unwrap(), id, "another app");
        let other = db.save_window_rule(None, WORD, "*娱乐*", FUN).unwrap();
        // changed into the text of another one: that one goes
        assert_eq!(db.save_window_rule(Some(other), WORD, "*PLAN*", WORK).unwrap(), other);
        assert_eq!(rules(&db), [("*plan*".into(), FUN), ("*PLAN*".into(), WORK)]);
        db.delete_window_rule(other).unwrap();
        assert_eq!(rules(&db), [("*plan*".into(), FUN)]);
        // gone in the meantime: it comes back
        db.save_window_rule(Some(other), WORD, "*娱乐*", FUN).unwrap();
        assert_eq!(rules(&db).len(), 2);
    }

    #[test]
    fn a_preview_counts_windows_and_time() {
        let db = day();
        assert_eq!(db.window_rule_preview(WORD, "*娱乐*").unwrap(), (1, 1500));
        assert_eq!(db.window_rule_preview(WORD, " *.DOCX ").unwrap(), (2, 3100));
        assert_eq!(db.window_rule_preview(WORD, "合同").unwrap(), (0, 0));
        assert_eq!(db.window_rule_preview(WORD, "*").unwrap(), (0, 0));
        let w = db.app_windows(WORD, d(5), d(5)).unwrap();
        assert!(w.rows.iter().all(|r| r.rule_id.is_none()));
        let id = db.save_window_rule(None, WORD, "*娱乐*", FUN).unwrap();
        db.set_window_category(WORD, "合同.docx", None).unwrap();
        let w = db.app_windows(WORD, d(5), d(5)).unwrap();
        let of = |n: &str| w.rows.iter().find(|r| r.name == n).map(|r| (r.cat_id, r.rule_id, r.rule.clone())).unwrap();
        assert_eq!(of("娱乐稿.docx"), (Some(FUN), Some(id), Some("*娱乐*".into())));
        assert_eq!(of("合同.docx"), (None, None, None));
    }

    #[test]
    fn the_app_list_with_its_windows() {
        let db = ruled();
        let args = ShareArgs { start: d(5), end: d(5), prev_start: d(4), prev_end: d(4), prev_cut_hour: None, data_end: d(5), months_end: d(5) };
        let r = db.app_catalog_shared(&args, None).unwrap();
        let w = |app: i64, cat: i64| r.windows.iter().find(|w| (w.app, w.cat_id) == (app, cat)).unwrap();
        assert_eq!(r.windows.len(), 3);
        let x = w(WORD, FUN);
        assert_eq!((x.count, x.sums.period, x.sums.prev, x.sums.total, x.sums.d30[29], x.sums.months.as_slice()), (1, 1500, 0, 1500, 1500, [1500].as_slice()));
        assert_eq!((x.first_day.as_str(), x.last_day.as_str(), x.last_used.as_str()), ("2026-01-05", "2026-01-05", "2026-01-05 11:10"));
        assert_eq!((w(CHAT, LIFE).sums.period, w(EMU, WORK).sums.period), (500, 1200));
        assert_eq!(r.hosts.iter().map(|h| (h.id, h.sums.period)).collect::<Vec<_>>(), [(WORD, 1500), (CHAT, 500), (EMU, 1200)]);
        assert_eq!((r.sites.len(), r.browsers.len(), r.browsers[0].sums.period), (1, 1, 600));
        // up to eleven o'clock of the day before
        let r = db.app_catalog_shared(&ShareArgs { start: d(6), end: d(6), prev_start: d(5), prev_end: d(5), prev_cut_hour: Some(11), ..args }, None).unwrap();
        let x = r.windows.iter().find(|w| w.app == WORD).unwrap();
        assert_eq!((x.sums.prev, x.sums.period, r.hosts[0].sums.prev), (900, 0, 900));

        let u = db.window_usage(d(5), d(5)).unwrap();
        assert_eq!(u.windows.iter().map(|w| (w.app, w.cat_id, w.seconds)).collect::<Vec<_>>(), [(WORD, FUN, 1500), (EMU, WORK, 1200), (CHAT, LIFE, 500)]);
        assert_eq!(u.hosts.iter().map(|h| h.seconds).sum::<i64>(), 3200);
        without_word(&db);
        assert!(db.app_catalog_shared(&args, None).unwrap().windows.iter().all(|w| w.app != WORD));
    }

    #[test]
    fn nothing_is_read_without_a_rule() {
        let db = day();
        TITLE_READS.with(|n| n.set(0));
        assert_eq!(totals(&db), [3400, 3600, 1800, 0, 600, 600]);
        db.category_hourly(d(5)).unwrap();
        db.category_timeline(Kind::App, d(5), 1).unwrap();
        assert_eq!(db.window_usage(d(5), d(5)).unwrap(), WindowUsage::default());
        assert_eq!(TITLE_READS.with(|n| n.get()), 0);
    }

    /// Browsers are split by website, never by title.
    #[test]
    fn a_browser_has_no_windows() {
        let db = day();
        title(&db, 4, at(5, 10), "娱乐新闻", 600);
        db.save_window_rule(None, 4, "*娱乐*", FUN).unwrap();
        assert_eq!(totals(&db), [3400, 3600, 1800, 0, 600, 600]);
    }

    /// Long ranges are answered from memory, apart from today.
    #[test]
    fn the_memo_follows_the_records() {
        let db = ruled();
        let today = Local::now().date_naive();
        let fun = || {
            let v = db.category_totals(d(1), today).unwrap();
            v.iter().find(|t| t.category_id == FUN).unwrap().seconds
        };
        TITLE_READS.with(|n| n.set(0));
        assert_eq!((fun(), fun()), (3900, 3900));
        assert_eq!(TITLE_READS.with(|n| n.get()), 3, "all of it once, today twice");
        let use_word = |day: NaiveDate| {
            let start = day.and_hms_opt(8, 0, 0).unwrap();
            db.record_app_duration("WINWORD", 60, start).unwrap();
            db.record_title_spans(&[crate::session::TitleSpan { process: "WINWORD".into(), start, seconds: 60, title: Some("娱乐稿.docx".into()) }]).unwrap();
        };
        use_word(today);
        assert_eq!(fun(), 3960);
        use_word(today.pred_opt().unwrap());
        assert_eq!(fun(), 4020);
        db.set_app_category(&[WORD], FUN).unwrap();
        assert_eq!(fun(), 3520 - 1600 + 2400, "the contract is still in Work");
        db.set_window_category(WORD, "娱乐稿.docx", Some(LIFE)).unwrap();
        assert_eq!(fun(), 4320 - 1620);
    }
}
