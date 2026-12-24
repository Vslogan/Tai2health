//! Websites counted in an app category (#400).
//!
//! A website can belong to one app category (`SiteAppCategoryModels`), whatever its own website category is. Its time
//! is then taken out of the browser it was seen in and added to that category, so nothing is counted twice and the sum
//! of all categories stays the screen time.
//!
//! The extension does not say which browser a page was open in, so a clock hour is split by how long each browser was
//! in the foreground ([`split_hour`]). Days are the sums of their hours, but never take more out of a browser than its
//! day row holds ([`fold_days`]). Only the per-category numbers change: screen time, rankings and the pages of an app
//! or a website do not.
//!
//! Windows that a rule counts in another category than their app ([`crate::window_rules`]) take the same way: they are
//! moves out of the app. Browsers only give to websites, other apps only to windows.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use anyhow::{bail, Result};
use chrono::{NaiveDate, NaiveDateTime, Timelike};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::catalog::{app_hours, de, ds, first_month, id_list, last_used_of, month_index, months_between, sites_of, ymd, CatalogRow, Kind};
use crate::db::{fmt_dt, parse_dt, Db};
use crate::filter::Filter;
use crate::models::WebSite;
use crate::store::{DAY_CAP, HOUR_CAP};
use crate::timeutil::hour_floor;
use crate::web_insights::is_browser_process;

/// Longer ranges use the memo of all recorded hours ([`ShareMemo`]).
pub(crate) const DIRECT_DAYS: i64 = 62;
const CODE_BASE: i64 = 1_000_000_000;

/// How a website is named where app ids are expected. Not simply `-id`: -1 is "the others" in the charts.
pub fn site_code(site_id: i64) -> i64 {
    -(CODE_BASE + site_id)
}

/// The website of a [`site_code`]; `None` for an app id and everything else.
pub fn code_site(code: i64) -> Option<i64> {
    (-2 * CODE_BASE < code && code < -CODE_BASE).then_some(-code - CODE_BASE)
}

/// The same for the windows of an app that count in another category.
pub fn title_code(app_id: i64) -> i64 {
    -(2 * CODE_BASE + app_id)
}

/// The app of a [`title_code`].
pub fn code_title(code: i64) -> Option<i64> {
    (code < -2 * CODE_BASE).then_some(-code - 2 * CODE_BASE)
}

/// One website, or the windows of an app in one category, while [`Db::app_catalog_shared`] adds up.
struct PartAcc {
    sums: ShareSums,
    days: Option<(NaiveDate, NaiveDate)>,
    /// Its last hour with the seconds counted in it.
    hour: Option<(NaiveDateTime, i64)>,
}

impl PartAcc {
    fn new(sums: ShareSums) -> Self {
        PartAcc { sums, days: None, hour: None }
    }

    /// First day, last day, last use, like in [`CatalogRow`]; "" when there is no time yet.
    fn dates(&self) -> (String, String, String) {
        let (first, last) = self.days.map(|(x, y)| (ymd(x), ymd(y))).unwrap_or_default();
        // like the apps: an hour before the last day is not the last use
        let used = match (self.hour, self.days) {
            (Some((h, v)), Some((_, last))) if h.date() >= last => last_used_of(h, v),
            (_, Some((_, last))) => format!("{} 00:00", ymd(last)),
            _ => String::new(),
        };
        (first, last, used)
    }
}

/// What takes time out of an app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Part {
    /// A website, out of a browser.
    Site(i64),
    /// The windows of the app that count in this category.
    Title(i64),
}

impl Part {
    /// `app`: what it is taken out of.
    pub fn code(self, app: i64) -> i64 {
        match self {
            Part::Site(id) => site_code(id),
            Part::Title(_) => title_code(app),
        }
    }

    /// What its time adds up under: a website is one whatever browser it was seen in.
    fn owner(self, app: i64) -> (i64, Part) {
        match self {
            Part::Site(_) => (0, self),
            Part::Title(_) => (app, self),
        }
    }
}

/// The websites of one clock hour: `all` = every website, `mine` = the ones in an app category, by id.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct HourWeb {
    hour: NaiveDateTime,
    all: i64,
    mine: Vec<(i64, i64)>,
}

/// `((web_gen, data_version, website -> category), hours of all time)`.
pub(crate) type ShareMemo = ((u64, i64, SiteCats), Arc<Vec<HourWeb>>);
type SiteCats = BTreeMap<i64, i64>;

/// `secs` go from `app` (category `from`, as stored: 0 or a deleted one = uncategorized) to category `to`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct HourMove {
    pub hour: NaiveDateTime,
    pub app: i64,
    pub part: Part,
    pub secs: i64,
    pub from: i64,
    pub to: i64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct DayMove {
    pub day: NaiveDate,
    pub app: i64,
    pub part: Part,
    pub secs: i64,
    pub from: i64,
    pub to: i64,
}

// ------------------------------------------------------------------ results

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SiteAppRow {
    pub site: WebSite,
    pub cat_id: i64,
    pub seconds: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BrowserTaken {
    pub id: i64,
    pub seconds: i64,
}

/// Websites in app categories over a period, all of them, most time first; and what each browser gave.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SiteAppUsage {
    pub sites: Vec<SiteAppRow>,
    pub browsers: Vec<BrowserTaken>,
}

/// The periods of [`Db::app_catalog_shared`].
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareArgs {
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub prev_start: NaiveDate,
    pub prev_end: NaiveDate,
    #[serde(default)]
    pub prev_cut_hour: Option<u32>,
    /// `d30` ends here.
    pub data_end: NaiveDate,
    /// `months` end with the month of this day.
    pub months_end: NaiveDate,
}

/// Time that moved, in the periods of a catalogue row. For an app: what was taken out of it.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ShareSums {
    pub period: i64,
    pub prev: i64,
    pub total: i64,
    /// 30 days ending `data_end`, oldest first.
    pub d30: Vec<i64>,
    /// Months from `SharedCatalog::month0`.
    pub months: Vec<i64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SiteShare {
    pub id: i64,
    pub cat_id: i64,
    pub site: WebSite,
    #[serde(flatten)]
    pub sums: ShareSums,
    /// Like in [`CatalogRow`]; "" when nothing of it was counted yet.
    pub first_day: String,
    pub last_day: String,
    pub last_used: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BrowserShare {
    pub id: i64,
    #[serde(flatten)]
    pub sums: ShareSums,
}

/// The windows of an app that count in another category than the app.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WindowShare {
    pub app: i64,
    pub cat_id: i64,
    /// How many windows.
    pub count: i64,
    #[serde(flatten)]
    pub sums: ShareSums,
    /// Like in [`SiteShare`].
    pub first_day: String,
    pub last_day: String,
    pub last_used: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SharedCatalog {
    /// [`Db::app_catalog`], untouched.
    pub items: Vec<CatalogRow>,
    /// `yyyy-MM` of the first recorded month ("" = no data).
    pub month0: String,
    /// Every website in an app category, also without any time.
    pub sites: Vec<SiteShare>,
    pub browsers: Vec<BrowserShare>,
    /// One per app and category.
    pub windows: Vec<WindowShare>,
    /// What the apps gave to their windows.
    pub hosts: Vec<BrowserShare>,
}

// ------------------------------------------------------------------ the split

/// One clock hour: how much of each website (`mine`: id, seconds) came out of which browser (id, seconds), as
/// `(browser, website, seconds)`. `all` = the seconds of every website in that hour.
///
/// Websites that together have more time than the browsers are scaled down to fit. A browser never gives more than it
/// has, and every website gets exactly its (scaled) time.
fn split_hour(browsers: &[(i64, i64)], all: i64, mine: &[(i64, i64)]) -> Vec<(i64, i64, i64)> {
    let mut b: Vec<(i64, i64)> = browsers.iter().copied().filter(|x| x.1 > 0).collect();
    b.sort_by(|x, y| y.1.cmp(&x.1).then(x.0.cmp(&y.0)));
    let have: i64 = b.iter().map(|x| x.1).sum();
    if have == 0 {
        return Vec::new();
    }
    let mut sites: Vec<(i64, i64)> = mine.iter().copied().filter(|x| x.1 > 0).collect();
    sites.sort_unstable();
    let all = all.max(sites.iter().map(|x| x.1).sum());
    let mut left: Vec<i64> = b.iter().map(|x| x.1).collect();
    let mut out = Vec::new();
    for (site, secs) in sites {
        let x = if all <= have { secs } else { secs * have / all };
        let mut give: Vec<i64> = b.iter().zip(&left).map(|(&(_, v), &l)| (x * v / have).min(l)).collect();
        let mut rest = x - give.iter().sum::<i64>();
        for (g, l) in give.iter_mut().zip(&left) {
            let more = rest.min(l - *g);
            *g += more;
            rest -= more;
        }
        for (i, g) in give.into_iter().enumerate().filter(|x| x.1 > 0) {
            left[i] -= g;
            out.push((b[i].0, site, g));
        }
    }
    out
}

/// Days of the hour moves. An app whose day row is shorter than what its hours gave (day and hour rows of 1.x do
/// not always agree) gives its whole day, split in the same proportions; without a day row it gives nothing.
pub(crate) fn fold_days(c: &Connection, hours: &[HourMove]) -> Result<Vec<DayMove>> {
    let (Some(first), Some(last)) = (hours.iter().map(|m| m.hour).min(), hours.iter().map(|m| m.hour).max()) else { return Ok(Vec::new()) };
    let mut per: BTreeMap<(NaiveDate, i64), BTreeMap<Part, DayMove>> = BTreeMap::new();
    for m in hours {
        let day = m.hour.date();
        per.entry((day, m.app))
            .or_default()
            .entry(m.part)
            .or_insert(DayMove { day, app: m.app, part: m.part, secs: 0, from: m.from, to: m.to })
            .secs += m.secs;
    }
    let mut ids: Vec<i64> = per.keys().map(|k| k.1).collect();
    ids.sort_unstable();
    ids.dedup();
    let mut s = c.prepare(&format!(
        "SELECT AppModelID, substr(Date,1,10), MIN(SUM(COALESCE(Time,0)), {DAY_CAP}) FROM DailyLogModels
         WHERE AppModelID IN ({}) AND Date >= ?1 AND Date <= ?2 GROUP BY 1, 2",
        id_list(&ids)
    ))?;
    let mut rows = s.query(params![ds(first.date()), de(last.date())])?;
    let mut have: HashMap<(NaiveDate, i64), i64> = HashMap::new();
    while let Some(r) = rows.next()? {
        if let Some(day) = r.get::<_, Option<String>>(1)?.and_then(|t| NaiveDate::parse_from_str(&t, "%Y-%m-%d").ok()) {
            have.insert((day, r.get(0)?), r.get(2)?);
        }
    }
    let mut out = Vec::new();
    for (key, parts) in per {
        let day = have.get(&key).copied().unwrap_or(0).max(0);
        let sum: i64 = parts.values().map(|m| m.secs).sum();
        for mut m in parts.into_values() {
            if sum > day {
                m.secs = m.secs * day / sum;
            }
            if m.secs > 0 {
                out.push(m);
            }
        }
    }
    Ok(out)
}

/// `values` = seconds per category, after the moves `(from, to, seconds)`: one entry per category that has time left,
/// by id. Unchanged without a move.
pub(crate) fn moved(values: Vec<(i64, i64)>, moves: impl IntoIterator<Item = (i64, i64, i64)>) -> Vec<(i64, i64)> {
    let mut moves = moves.into_iter().peekable();
    if moves.peek().is_none() {
        return values;
    }
    let mut m: BTreeMap<i64, i64> = BTreeMap::new();
    for (id, v) in values {
        *m.entry(id).or_default() += v;
    }
    for (from, to, v) in moves {
        *m.entry(from).or_default() -= v;
        *m.entry(to).or_default() += v;
    }
    m.into_iter().filter(|x| x.1 > 0).collect()
}

// ------------------------------------------------------------------ reading

/// Website -> app category.
fn site_cats(c: &Connection) -> Result<SiteCats> {
    let mut s = c.prepare(
        "SELECT m.SiteID, m.CategoryID FROM SiteAppCategoryModels m JOIN CategoryModels c ON c.ID=m.CategoryID JOIN WebSiteModels s ON s.ID=m.SiteID",
    )?;
    let v = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    Ok(v)
}

/// Known browsers -> their category as stored.
fn browsers(c: &Connection) -> Result<BTreeMap<i64, i64>> {
    let mut s = c.prepare("SELECT ID, COALESCE(Name,''), COALESCE(CategoryID,0) FROM AppModels")?;
    let mut rows = s.query([])?;
    let mut out = BTreeMap::new();
    while let Some(r) = rows.next()? {
        if is_browser_process(&r.get::<_, String>(1)?) {
            out.insert(r.get(0)?, r.get(2)?);
        }
    }
    Ok(out)
}

#[cfg(test)]
thread_local! {
    /// How often the browse rows were read.
    static WEB_READS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// The hours in `[lo, hi]` with a website of `cats`, oldest first. A website has at most an hour in a clock hour.
fn read_webs(c: &Connection, lo: NaiveDateTime, hi: NaiveDateTime, cats: &SiteCats) -> Result<Vec<HourWeb>> {
    #[cfg(test)]
    WEB_READS.with(|n| n.set(n.get() + 1));
    let mut s = c.prepare(
        "SELECT LogTime, SiteId, COALESCE(Duration,0) FROM WebBrowseLogModels
         WHERE LogTime >= ?1 AND LogTime <= ?2 AND SiteId <> 0 ORDER BY LogTime",
    )?;
    let mut rows = s.query(params![fmt_dt(lo), fmt_dt(hi)])?;
    let mut out = Vec::new();
    let mut flush = |hour: Option<NaiveDateTime>, sums: &mut BTreeMap<i64, i64>| {
        let sums = std::mem::take(sums);
        let Some(hour) = hour else { return };
        let of = |v: i64| v.clamp(0, HOUR_CAP);
        let mine: Vec<(i64, i64)> = sums.iter().filter(|x| cats.contains_key(x.0)).map(|(&id, &v)| (id, of(v))).filter(|x| x.1 > 0).collect();
        if !mine.is_empty() {
            out.push(HourWeb { hour, all: sums.values().map(|&v| of(v)).sum(), mine });
        }
    };
    let mut sums: BTreeMap<i64, i64> = BTreeMap::new();
    let mut text = String::new();
    let mut hour: Option<NaiveDateTime> = None;
    while let Some(r) = rows.next()? {
        let rusqlite::types::ValueRef::Text(t) = r.get_ref(0)? else { continue };
        if t != text.as_bytes() {
            text = String::from_utf8_lossy(t).into_owned();
            let h = parse_dt(&text).map(hour_floor);
            if h != hour {
                flush(hour, &mut sums);
                hour = h;
            }
        }
        *sums.entry(r.get(1)?).or_default() += r.get::<_, i64>(2)?;
    }
    flush(hour, &mut sums);
    Ok(out)
}

pub(crate) fn midnight(d: NaiveDate) -> NaiveDateTime {
    d.and_hms_opt(0, 0, 0).expect("midnight")
}

pub(crate) fn day_end(d: NaiveDate) -> NaiveDateTime {
    d.and_hms_opt(23, 59, 59).expect("end of day")
}

/// Every day a record can have.
fn all_days() -> (NaiveDate, NaiveDate) {
    (NaiveDate::from_ymd_opt(1, 1, 1).expect("date"), NaiveDate::from_ymd_opt(9999, 12, 31).expect("date"))
}

/// The 30 days ending `end`: position of `day`.
fn day30(end: NaiveDate, day: NaiveDate) -> Option<usize> {
    usize::try_from(29 - (end - day).num_days()).ok().filter(|&i| i < 30)
}

impl Db {
    fn hour_webs(&self, c: &Connection, lo: NaiveDateTime, hi: NaiveDateTime, cats: &SiteCats) -> Result<Arc<Vec<HourWeb>>> {
        if (hi - lo).num_days() <= DIRECT_DAYS {
            return Ok(Arc::new(read_webs(c, lo, hi, cats)?));
        }
        let version = c.query_row("PRAGMA data_version", [], |r| r.get::<_, i64>(0))?;
        let key = (self.web_gen.load(std::sync::atomic::Ordering::Relaxed), version, cats.clone());
        let mut memo = self.share_web.lock();
        if let Some((k, v)) = memo.as_ref() {
            if *k == key {
                return Ok(v.clone());
            }
        }
        let (a, b) = all_days();
        let v = Arc::new(read_webs(c, midnight(a), day_end(b), cats)?);
        *memo = Some((key, v.clone()));
        Ok(v)
    }

    /// What websites take out of browsers and windows out of other apps in each clock hour of `[lo, hi]`; of each of them
    /// oldest first. Nothing out of an app that is left out of statistics: its time is in no category.
    pub(crate) fn hour_moves(&self, c: &Connection, lo: NaiveDateTime, hi: NaiveDateTime) -> Result<Vec<HourMove>> {
        let mut out = self.site_moves(c, lo, hi)?;
        out.extend(self.window_moves(c, lo, hi)?);
        Ok(out)
    }

    /// Without a website in an app category this reads one small table.
    fn site_moves(&self, c: &Connection, lo: NaiveDateTime, hi: NaiveDateTime) -> Result<Vec<HourMove>> {
        let cats = site_cats(c)?;
        if cats.is_empty() || hi < lo {
            return Ok(Vec::new());
        }
        let browsers = browsers(c)?;
        if browsers.is_empty() {
            return Ok(Vec::new());
        }
        let webs = self.hour_webs(c, lo, hi, &cats)?;
        if webs.is_empty() {
            return Ok(Vec::new());
        }
        let ids: Vec<i64> = browsers.keys().copied().collect();
        let mut used: HashMap<NaiveDateTime, BTreeMap<i64, i64>> = HashMap::new();
        for (id, t, v) in app_hours(c, &fmt_dt(lo), &fmt_dt(hi), Some(&ids))? {
            *used.entry(hour_floor(t)).or_default().entry(id).or_default() += v;
        }
        let hidden = self.stats_hidden(c)?;
        let mut out = Vec::new();
        for w in webs.iter().filter(|w| lo <= w.hour && w.hour <= hi) {
            let Some(b) = used.get(&w.hour) else { continue };
            let b: Vec<(i64, i64)> = b.iter().map(|(&id, &v)| (id, v)).collect();
            for (app, site, secs) in split_hour(&b, w.all, &w.mine) {
                if !hidden.contains(&app) {
                    out.push(HourMove { hour: w.hour, app, part: Part::Site(site), secs, from: browsers[&app], to: cats[&site] });
                }
            }
        }
        Ok(out)
    }

    /// The same per day, for sums over day rows.
    pub(crate) fn day_moves(&self, c: &Connection, start: NaiveDate, end: NaiveDate) -> Result<Vec<DayMove>> {
        fold_days(c, &self.hour_moves(c, midnight(start), day_end(end))?)
    }

    /// Websites per app category, for the category lines.
    pub(crate) fn sites_per_app_category(&self, c: &Connection) -> Result<HashMap<i64, i64>> {
        let mut out = HashMap::new();
        for cat in site_cats(c)?.into_values() {
            *out.entry(cat).or_default() += 1;
        }
        Ok(out)
    }

    // -------------------------------------------------------------- the assignment

    /// `(website, app category)` of every website that is in one.
    pub fn site_app_categories(&self) -> Result<Vec<(i64, i64)>> {
        Ok(site_cats(&self.conn())?.into_iter().collect())
    }

    /// Put apps and websites into an app category, all or nothing. 0 = out of it: apps become uncategorized, websites
    /// count in no app category.
    pub fn set_app_category_members(&self, app_ids: &[i64], site_ids: &[i64], category_id: i64) -> Result<()> {
        let mut c = self.conn();
        let tx = c.transaction()?;
        if category_id != 0 && !tx.query_row("SELECT EXISTS(SELECT 1 FROM CategoryModels WHERE ID=?1)", [category_id], |r| r.get::<_, bool>(0))? {
            bail!("there is no app category {category_id}");
        }
        for id in app_ids {
            tx.execute("UPDATE AppModels SET CategoryID=?2 WHERE ID=?1", params![id, category_id])?;
        }
        for id in site_ids {
            if category_id == 0 {
                tx.execute("DELETE FROM SiteAppCategoryModels WHERE SiteID=?1", [id])?;
            } else {
                tx.execute(
                    "INSERT OR REPLACE INTO SiteAppCategoryModels (SiteID, CategoryID) SELECT ID, ?2 FROM WebSiteModels WHERE ID=?1",
                    params![id, category_id],
                )?;
            }
        }
        tx.commit()?;
        if !site_ids.is_empty() {
            log::info!("site app category: {} site(s) -> {category_id}", site_ids.len());
        }
        Ok(())
    }

    // -------------------------------------------------------------- reads for the pages

    pub fn site_app_usage(&self, start: NaiveDate, end: NaiveDate) -> Result<SiteAppUsage> {
        let c = self.conn();
        let cats = site_cats(&c)?;
        let (mut by_site, mut by_app): (HashMap<i64, i64>, BTreeMap<i64, i64>) = Default::default();
        for m in fold_days(&c, &self.site_moves(&c, midnight(start), day_end(end))?)? {
            let Part::Site(id) = m.part else { continue };
            *by_site.entry(id).or_default() += m.secs;
            *by_app.entry(m.app).or_default() += m.secs;
        }
        let ids: Vec<i64> = cats.keys().copied().collect();
        let mut sites: Vec<SiteAppRow> = sites_of(&c, &ids)?
            .into_values()
            .map(|site| SiteAppRow { cat_id: cats[&site.id], seconds: by_site.get(&site.id).copied().unwrap_or(0), site })
            .collect();
        sites.sort_by(|a, b| b.seconds.cmp(&a.seconds).then(a.site.id.cmp(&b.site.id)));
        let browsers = by_app.into_iter().map(|(id, seconds)| BrowserTaken { id, seconds }).collect();
        Ok(SiteAppUsage { sites, browsers })
    }

    /// The app list together with the websites and windows in other categories, read at one moment so that what an app
    /// gave and what they got always match.
    pub fn app_catalog_shared(&self, a: &ShareArgs, filter: Option<&Filter>) -> Result<SharedCatalog> {
        let c = self.conn();
        let items = self.app_catalog_on(&c, (a.start, a.end), (a.prev_start, a.prev_end), a.prev_cut_hour, filter)?;
        let month0 = first_month(&c, Kind::App)?;
        let mut out = SharedCatalog { items, month0: month0.map(|m| m.format("%Y-%m").to_string()).unwrap_or_default(), ..Default::default() };
        let cats = site_cats(&c)?;
        let windows = self.window_counts(&c)?;
        if cats.is_empty() && windows.is_empty() {
            return Ok(out);
        }
        let n_months = month0.map_or(0, |m| months_between(m, a.months_end));
        let empty = || ShareSums { d30: vec![0; 30], months: vec![0; n_months], ..Default::default() };
        let (first, last) = all_days();
        let hours = self.hour_moves(&c, midnight(first), day_end(last))?;
        // Before: whole days, but the last one only up to the cut (like the apps, whose cut day is read from the hours).
        let cut_day = a.prev_cut_hour.map(|_| a.prev_end);
        let mut parts: HashMap<(i64, Part), PartAcc> = HashMap::new();
        // what the browsers gave, what the other apps gave
        let mut gave: [BTreeMap<i64, ShareSums>; 2] = Default::default();
        let of = |p: Part| matches!(p, Part::Title(_)) as usize;
        for m in fold_days(&c, &hours)? {
            let acc = parts.entry(m.part.owner(m.app)).or_insert_with(|| PartAcc::new(empty()));
            acc.days = Some(acc.days.map_or((m.day, m.day), |(x, y)| (x.min(m.day), y.max(m.day))));
            for sums in [&mut acc.sums, gave[of(m.part)].entry(m.app).or_insert_with(empty)] {
                sums.total += m.secs;
                if (a.start..=a.end).contains(&m.day) {
                    sums.period += m.secs;
                }
                if (a.prev_start..=a.prev_end).contains(&m.day) && cut_day != Some(m.day) {
                    sums.prev += m.secs;
                }
                if let Some(i) = day30(a.data_end, m.day) {
                    sums.d30[i] += m.secs;
                }
                let month = month0.and_then(|m0| usize::try_from(month_index(m0, m.day)).ok());
                if let Some(v) = month.and_then(|i| sums.months.get_mut(i)) {
                    *v += m.secs;
                }
            }
        }
        for m in &hours {
            let acc = parts.entry(m.part.owner(m.app)).or_insert_with(|| PartAcc::new(empty()));
            acc.hour = match acc.hour {
                Some((h, v)) if h == m.hour => Some((h, v + m.secs)),
                _ => Some((m.hour, m.secs)),
            };
            let cut = a.prev_cut_hour.is_some_and(|h| m.hour.hour() < h);
            if cut && a.prev_start <= a.prev_end && cut_day == Some(m.hour.date()) {
                acc.sums.prev += m.secs;
                gave[of(m.part)].entry(m.app).or_insert_with(empty).prev += m.secs;
            }
        }
        let ids: Vec<i64> = cats.keys().copied().collect();
        let mut sites = sites_of(&c, &ids)?;
        for (id, cat_id) in cats {
            let Some(site) = sites.remove(&id) else { continue };
            let acc = parts.remove(&(0, Part::Site(id))).unwrap_or_else(|| PartAcc::new(empty()));
            let (first_day, last_day, last_used) = acc.dates();
            out.sites.push(SiteShare { id, cat_id, site, sums: acc.sums, first_day, last_day, last_used });
        }
        for ((app, cat_id), count) in windows {
            let acc = parts.remove(&(app, Part::Title(cat_id))).unwrap_or_else(|| PartAcc::new(empty()));
            let (first_day, last_day, last_used) = acc.dates();
            out.windows.push(WindowShare { app, cat_id, count, sums: acc.sums, first_day, last_day, last_used });
        }
        [out.browsers, out.hosts] = gave.map(|g| g.into_iter().map(|(id, sums)| BrowserShare { id, sums }).collect());
        Ok(out)
    }
}

/// Put the new website `id` into the app category its main domain is in (`t.bilibili.com` after `bilibili.com` or
/// `www.bilibili.com`). Otherwise a category would slowly lose time to new sub-domains.
pub(crate) fn inherit(c: &Connection, id: i64, domain: &str) -> Result<()> {
    let main = crate::detail::main_domain(domain);
    let category: Option<i64> = c.query_row(
        "SELECT MIN(m.CategoryID) FROM SiteAppCategoryModels m JOIN WebSiteModels s ON s.ID=m.SiteID JOIN CategoryModels c ON c.ID=m.CategoryID
         WHERE s.Domain IN (?1, ?2)",
        params![main, format!("www.{main}")],
        |r| r.get(0),
    )?;
    if let Some(category) = category {
        c.execute("INSERT OR REPLACE INTO SiteAppCategoryModels (SiteID, CategoryID) VALUES (?1,?2)", params![id, category])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Behavior;
    use crate::models::Category;

    const STUDY: i64 = 1;
    const FUN: i64 = 2;
    const DEV: i64 = 3;

    fn d(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 1, day).unwrap()
    }
    fn at(day: u32, hour: u32) -> NaiveDateTime {
        d(day).and_hms_opt(hour, 0, 0).unwrap()
    }
    fn site(db: &Db, domain: &str) -> i64 {
        db.site_id_by_domain(domain).unwrap().unwrap()
    }
    fn app(db: &Db, name: &str) -> i64 {
        db.app_by_name(name).unwrap().unwrap().id
    }
    fn use_app(db: &Db, name: &str, day: u32, hour: u32, secs: i64) {
        db.ensure_app(name, "", "", "").unwrap();
        assert!(db.record_app_duration(name, secs, at(day, hour)).unwrap());
    }
    fn browse(db: &Db, domain: &str, day: u32, hour: u32, secs: i64) {
        db.record_web_duration(&format!("https://{domain}/"), "", secs, at(day, hour)).unwrap();
    }
    fn ignore_firefox(db: &Db) {
        db.set_stats_filter(Some(Filter::new(&Behavior { ignore_process_list: vec!["firefox".into()], ..Default::default() })));
    }

    /// The day of the spec: Edge is in Study, VSCode in Dev, Chrome and cefclient (no known browser) in none, Firefox
    /// is ignored; website A counts in Study, B and D in Fun, C in none.
    fn day() -> Db {
        let db = Db::open_in_memory().unwrap();
        for n in ["study", "fun", "dev"] {
            db.create_category(&Category { name: n.into(), ..Default::default() }).unwrap();
        }
        for (name, hour, secs) in [
            ("chrome", 10, 2400),
            ("msedge", 10, 1200),
            ("chrome", 11, 1000),
            ("Code", 11, 2600),
            ("chrome", 12, 900),
            ("firefox", 12, 2700),
            ("firefox", 13, 1800),
            ("msedge", 14, 1800),
            ("chrome", 15, 1200),
            ("cefclient", 16, 1800),
        ] {
            use_app(&db, name, 5, hour, secs);
        }
        for (domain, hour, secs) in [
            ("a.com", 10, 1800),
            ("b.com", 10, 600),
            ("c.com", 10, 300),
            ("a.com", 11, 1200),
            ("b.com", 11, 600),
            ("c.com", 11, 200),
            ("a.com", 12, 1800),
            ("a.com", 13, 900),
            ("a.com", 14, 1200),
            ("d.com", 15, 600),
            ("a.com", 16, 900),
        ] {
            browse(&db, domain, 5, hour, secs);
        }
        db.set_app_category_members(&[app(&db, "msedge")], &[site(&db, "a.com")], STUDY).unwrap();
        db.set_app_category_members(&[], &[site(&db, "b.com"), site(&db, "d.com")], FUN).unwrap();
        db.set_app_category_members(&[app(&db, "Code")], &[], DEV).unwrap();
        ignore_firefox(&db);
        db
    }

    fn totals(db: &Db) -> Vec<(i64, i64)> {
        db.category_totals(d(5), d(5)).unwrap().into_iter().map(|t| (t.category_id, t.seconds)).collect()
    }

    #[test]
    fn hours_are_split_by_browser() {
        let (chrome, edge, firefox, a, b, dd) = (1, 2, 3, 11, 12, 14);
        assert_eq!(
            split_hour(&[(chrome, 2400), (edge, 1200)], 2700, &[(a, 1800), (b, 600)]),
            [(chrome, a, 1200), (edge, a, 600), (chrome, b, 400), (edge, b, 200)]
        );
        assert_eq!(split_hour(&[(chrome, 1000)], 2000, &[(a, 1200), (b, 600)]), [(chrome, a, 600), (chrome, b, 300)]);
        assert_eq!(split_hour(&[(chrome, 900), (firefox, 2700)], 1800, &[(a, 1800)]), [(firefox, a, 1350), (chrome, a, 450)]);
        assert_eq!(split_hour(&[(chrome, 1200)], 600, &[(dd, 600)]), [(chrome, dd, 600)]);
        assert!(split_hour(&[], 900, &[(a, 900)]).is_empty());
        // what does not divide evenly goes to the longest, then the first browser
        let v = split_hour(&[(1, 1000), (2, 1000), (3, 1000)], 200, &[(a, 100), (b, 100)]);
        assert_eq!(v, [(1, a, 34), (2, a, 33), (3, a, 33), (1, b, 34), (2, b, 33), (3, b, 33)]);
        // nobody gives more than they have, and all of it is used when the websites claim more
        let v = split_hour(&[(1, 7), (2, 5), (3, 1)], 9000, &[(a, 3600), (b, 3600), (dd, 1800)]);
        let of = |i: i64| v.iter().filter(|x| x.0 == i).map(|x| x.2).sum::<i64>();
        assert!(of(1) <= 7 && of(2) <= 5 && of(3) <= 1 && of(1) + of(2) + of(3) >= 11, "{v:?}");
    }

    #[test]
    fn codes_are_no_app_ids() {
        assert_eq!(code_site(site_code(1)), Some(1));
        assert_eq!(code_site(site_code(999_999_999)), Some(999_999_999));
        assert_ne!(site_code(1), -1);
        for other in [-1, 0, 7, -1_000_000_000, -2_000_000_000, -2_000_000_001] {
            assert_eq!(code_site(other), None, "{other}");
        }
    }

    #[test]
    fn a_website_has_at_most_an_hour_per_hour() {
        let db = Db::open_in_memory().unwrap();
        db.create_category(&Category { name: "study".into(), ..Default::default() }).unwrap();
        use_app(&db, "chrome", 5, 10, 3600);
        for u in ["1", "2"] {
            db.record_web_duration(&format!("https://a.com/{u}"), "", 3600, at(5, 10)).unwrap();
        }
        browse(&db, "c.com", 5, 10, 1800);
        db.set_app_category_members(&[], &[site(&db, "a.com")], STUDY).unwrap();
        assert_eq!(totals(&db), [(STUDY, 2400), (0, 1200)]);
    }

    #[test]
    fn categories_add_up_to_the_screen_time() {
        let db = day();
        assert_eq!(totals(&db), [(STUDY, 5050), (0, 3750), (DEV, 2600), (FUN, 1500)]);
        assert_eq!(db.total_seconds(d(5), d(5)).unwrap(), 12_900);
        let sum = |v: &[(i64, i64)]| v.iter().map(|x| x.1).sum::<i64>();
        let days = db.category_daily(d(4), d(6)).unwrap();
        assert_eq!(days.iter().map(|b| sum(&b.values)).collect::<Vec<_>>(), [0, 12_900, 0]);
        assert_eq!(days[1].values, [(0, 3750), (STUDY, 5050), (FUN, 1500), (DEV, 2600)]);
        assert_eq!(sum(&db.category_monthly(2026).unwrap()[0].values), 12_900);
        let hours = db.category_hourly(d(5)).unwrap();
        assert_eq!(hours[10].values, [(0, 800), (STUDY, 2200), (FUN, 600)]);
        assert_eq!(hours.iter().map(|b| sum(&b.values)).sum::<i64>(), 12_900);
        assert_eq!(hours[16].values, [(0, 1800)], "not a known browser");
    }

    /// Day and hour rows of 1.x do not always agree.
    #[test]
    fn a_browser_gives_no_more_than_its_day() {
        let db = day();
        let chrome = app(&db, "chrome");
        db.conn().execute("UPDATE DailyLogModels SET Time=1500 WHERE AppModelID=?1", [chrome]).unwrap();
        assert_eq!(totals(&db), [(STUDY, 3750), (DEV, 2600), (0, 1802), (FUN, 748)]);
        // no hour row: nothing moves
        db.conn().execute_batch("DELETE FROM HoursLogModels; DELETE FROM DailyLogModels").unwrap();
        db.conn().execute("INSERT INTO DailyLogModels (Date, Time, AppModelID) VALUES ('2026-01-05 00:00:00', 5000, ?1)", [chrome]).unwrap();
        assert_eq!(totals(&db), [(0, 5000)]);
        // no day row: the days stay, the hours move
        db.conn().execute_batch("DELETE FROM DailyLogModels").unwrap();
        db.conn().execute("INSERT INTO HoursLogModels (DataTime, Time, AppModelID) VALUES ('2026-01-05 10:00:00', 3600, ?1)", [chrome]).unwrap();
        assert!(totals(&db).is_empty());
        assert_eq!(db.category_hourly(d(5)).unwrap()[10].values, [(0, 1200), (STUDY, 1800), (FUN, 600)]);
    }

    #[test]
    fn an_ignored_browser_counts_again_when_statistics_keep_it() {
        let db = day();
        assert_eq!(db.category_hourly(d(5)).unwrap()[12].values, [(0, 450), (STUDY, 450)]);
        db.set_stats_filter(None);
        assert_eq!(db.category_hourly(d(5)).unwrap()[12].values, [(0, 1800), (STUDY, 1800)]);
    }

    #[test]
    fn category_lines_count_websites() {
        let db = day();
        let (a, b) = (site(&db, "a.com"), site(&db, "b.com"));
        let t = db.category_timeline(Kind::App, d(5), 1).unwrap();
        let line = |id: i64| t.cats.iter().find(|x| x.id == id).unwrap();
        let of = |id: i64| (line(id).total, line(id).members, line(id).sites, line(id).top_first);
        assert_eq!(of(STUDY), (5050, 1, 1, site_code(a)));
        assert_eq!(of(FUN), (1500, 0, 2, site_code(b)));
        assert_eq!((line(0).total, line(0).sites), (3750, 0));
        assert_eq!(line(FUN).last_any, "2026-01-05");
        assert_eq!(line(FUN).months, [1500]);
        assert_eq!(t.items.iter().find(|i| i.ids == [app(&db, "chrome")]).unwrap().total, 5500, "an app keeps its own time");
        let y = db.category_year(Kind::App, 2026, d(5)).unwrap();
        assert_eq!((y.days[0].total, y.days[0].top, y.days[0].top_secs), (12_900, STUDY, 5050));
        let h = db.category_hours(Kind::App, STUDY, d(5), d(5)).unwrap();
        assert_eq!((h.cat[10], h.cat[11], h.cat[12]), (2200.0, 600.0, 450.0));
        assert_eq!((h.all[10], h.all[12]), (3600.0, 900.0));
    }

    #[test]
    fn the_app_list_with_its_websites() {
        let db = day();
        let args = ShareArgs { start: d(5), end: d(5), prev_start: d(4), prev_end: d(4), prev_cut_hour: None, data_end: d(5), months_end: d(5) };
        let f = Filter::new(&Behavior::default());
        let r = db.app_catalog_shared(&args, Some(&f)).unwrap();
        assert_eq!(r.items, db.app_catalog(d(5), d(5), d(4), d(4), None, Some(&f)).unwrap());
        assert_eq!(r.month0, "2026-01");
        let s = |r: &SharedCatalog, n: &str| r.sites.iter().find(|x| x.site.domain == n).unwrap().clone();
        let b = |r: &SharedCatalog, n: &str| r.browsers.iter().find(|x| x.id == app(&db, n)).map(|x| x.sums.clone()).unwrap();
        let a = s(&r, "a.com");
        assert_eq!((a.cat_id, a.sums.period, a.sums.prev, a.sums.total), (STUDY, 4050, 0, 4050));
        assert_eq!((a.first_day.as_str(), a.last_day.as_str(), a.last_used.as_str()), ("2026-01-05", "2026-01-05", "2026-01-05 14:20"));
        assert_eq!((a.sums.d30[29], a.sums.d30[28], a.sums.months.as_slice()), (4050, 0, [4050].as_slice()));
        assert_eq!((b(&r, "chrome").period, b(&r, "msedge").period), (3550, 2000));
        assert!(r.sites.iter().all(|x| x.site.domain != "c.com") && r.browsers.len() == 2, "the ignored browser gives nothing");
        // the day as the one before, up to noon
        let r = db.app_catalog_shared(&ShareArgs { start: d(6), end: d(6), prev_start: d(5), prev_end: d(5), prev_cut_hour: Some(12), ..args }, None).unwrap();
        assert_eq!((s(&r, "a.com").sums.prev, s(&r, "b.com").sums.prev, s(&r, "d.com").sums.prev), (2400, 900, 0));
        assert_eq!((b(&r, "chrome").prev, b(&r, "msedge").prev, b(&r, "chrome").period), (2500, 800, 0));
        // without any time it is still listed
        browse(&db, "e.com", 5, 20, 60);
        db.set_app_category_members(&[], &[site(&db, "e.com")], DEV).unwrap();
        let r = db.app_catalog_shared(&args, None).unwrap();
        assert_eq!((s(&r, "e.com").sums.total, s(&r, "e.com").last_used.as_str()), (0, ""));

        let u = db.site_app_usage(d(5), d(5)).unwrap();
        let of = |n: &str| u.sites.iter().find(|x| x.site.domain == n).map(|x| (x.cat_id, x.seconds));
        assert_eq!((of("a.com"), of("b.com"), of("d.com"), of("e.com"), of("c.com")), (Some((STUDY, 4050)), Some((FUN, 900)), Some((FUN, 600)), Some((DEV, 0)), None));
        assert_eq!(u.browsers.iter().map(|x| x.seconds).sum::<i64>(), 5550);
        assert_eq!(u.sites[0].site.domain, "a.com");
    }

    #[test]
    fn nothing_changes_without_such_a_website() {
        let db = day();
        for (id, _) in db.site_app_categories().unwrap() {
            db.set_app_category_members(&[], &[id], 0).unwrap();
        }
        WEB_READS.with(|n| n.set(0));
        assert_eq!(totals(&db), [(0, 7300), (STUDY, 3000), (DEV, 2600)]);
        assert_eq!(db.category_hourly(d(5)).unwrap()[10].values, [(0, 2400), (STUDY, 1200)]);
        assert_eq!(db.category_daily(d(5), d(5)).unwrap()[0].values, [(0, 7300), (STUDY, 3000), (DEV, 2600)]);
        assert_eq!(db.category_timeline(Kind::App, d(5), 1).unwrap().cats[1].total, 3000);
        assert_eq!(db.category_year(Kind::App, 2026, d(5)).unwrap().days[0].top_secs, 7300);
        assert_eq!(db.category_hours(Kind::App, STUDY, d(5), d(5)).unwrap().cat[10], 1200.0);
        let args = ShareArgs { start: d(5), end: d(5), prev_start: d(4), prev_end: d(4), prev_cut_hour: None, data_end: d(5), months_end: d(5) };
        let r = db.app_catalog_shared(&args, None).unwrap();
        assert!(r.sites.is_empty() && r.browsers.is_empty());
        assert!(db.site_app_usage(d(5), d(5)).unwrap().sites.is_empty());
        assert_eq!(WEB_READS.with(|n| n.get()), 0);
    }

    #[test]
    fn assigning_is_all_or_nothing() {
        let db = day();
        let (a, c, code) = (site(&db, "a.com"), site(&db, "c.com"), app(&db, "Code"));
        let of = |id: i64| db.site_app_categories().unwrap().into_iter().find(|x| x.0 == id).map(|x| x.1);
        db.set_app_category_members(&[], &[a], FUN).unwrap();
        assert_eq!(of(a), Some(FUN), "one category at a time");
        assert!(db.set_app_category_members(&[code], &[c], 99).is_err());
        assert_eq!((of(c), db.app_by_id(code).unwrap().unwrap().category_id), (None, DEV));
        db.set_app_category_members(&[code], &[c, 12_345], STUDY).unwrap();
        assert_eq!((of(c), of(12_345), db.app_by_id(code).unwrap().unwrap().category_id), (Some(STUDY), None, STUDY));
        db.set_app_category_members(&[code], &[c], 0).unwrap();
        assert_eq!((of(c), db.app_by_id(code).unwrap().unwrap().category_id), (None, 0));
    }

    #[test]
    fn a_deleted_category_gives_the_time_back() {
        let db = day();
        db.delete_category(STUDY).unwrap();
        assert_eq!(db.site_app_categories().unwrap().len(), 2);
        assert_eq!(totals(&db), [(0, 8800), (DEV, 2600), (FUN, 1500)]);
    }

    /// Long ranges are answered from memory until something about websites changes.
    #[test]
    fn the_memo_follows_the_records() {
        let db = day();
        let study = |db: &Db| {
            let v = db.category_totals(NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(), d(31)).unwrap();
            v.iter().find(|t| t.category_id == STUDY).map_or(0, |t| t.seconds)
        };
        WEB_READS.with(|n| n.set(0));
        assert_eq!((study(&db), study(&db)), (5050, 5050));
        assert_eq!(WEB_READS.with(|n| n.get()), 1);
        browse(&db, "a.com", 5, 15, 600);
        assert_eq!(study(&db), 5650);
        db.set_app_category_members(&[], &[site(&db, "d.com")], STUDY).unwrap();
        assert_eq!(study(&db), 6250);
        assert_eq!(WEB_READS.with(|n| n.get()), 3);
        db.replace_with_empty().unwrap();
        assert!(db.site_app_categories().unwrap().is_empty());
        assert_eq!(study(&db), 0);
    }

    #[test]
    fn new_sub_domains_follow_their_main_domain() {
        let db = Db::open_in_memory().unwrap();
        for n in ["study", "fun"] {
            db.create_category(&Category { name: n.into(), ..Default::default() }).unwrap();
        }
        for s in ["bilibili.com", "github.com", "www.zhihu.com", "127.0.0.1:80"] {
            browse(&db, s, 5, 10, 60);
        }
        db.set_app_category_members(&[], &[site(&db, "bilibili.com"), site(&db, "127.0.0.1:80")], FUN).unwrap();
        db.set_app_category_members(&[], &[site(&db, "www.zhihu.com")], STUDY).unwrap();
        for s in ["t.bilibili.com", "gist.github.com", "zhuanlan.zhihu.com", "127.0.0.1:81"] {
            browse(&db, s, 5, 11, 60);
        }
        let of = |n: &str| db.site_app_categories().unwrap().into_iter().find(|x| x.0 == site(&db, n)).map(|x| x.1);
        assert_eq!((of("t.bilibili.com"), of("gist.github.com"), of("zhuanlan.zhihu.com"), of("127.0.0.1:81")), (Some(FUN), None, Some(STUDY), None));
        // taken out on purpose: another visit does not bring it back
        db.set_app_category_members(&[], &[site(&db, "t.bilibili.com")], 0).unwrap();
        browse(&db, "t.bilibili.com", 5, 12, 60);
        assert_eq!(of("t.bilibili.com"), None);
    }
}
