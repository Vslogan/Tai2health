//! Categories page + category members page (design 16 §10).
//!
//! Frontend contract: `app/src/lib/categories.ts` + `app/src/lib/api.ts`. Dates are inclusive local `yyyy-MM-dd`,
//! durations are seconds. Period sums of the ledger / mekko / members table come from [`Db::app_catalog`] /
//! [`Db::site_catalog`] on the client; this module adds the all-time and rule-based parts:
//!
//! - [`Db::category_timeline`]: per category first / last day, monthly seconds, member counts + the big items (merged
//!   by display name) with their months. Feeds 分类大事记 (§6), 近 13 个月 (§5) and the unused-category grid (§2).
//! - [`Db::category_year`]: per day of one year the top category with and without 未分类 (§7).
//! - [`Db::uncategorized_hints`]: one row per uncategorised record with its merge group, installer / local flag and
//!   the 像 AI / 同目录 / 同域名 hints (§3.3, §3.5).
//! - [`Db::category_hours`]: the category's and everyone's average seconds per hour of day (§8.2).
//! - [`Db::category_near`]: apps in a member's program folder / sites on a member's domain (§8.3).
//! - [`Db::category_changes`]: 开始用 / 之后没再用 / 接替了 (§8.2).
//!
//! Rules shared by all of them: a category id that does not exist counts as 0 (未分类); app days come from
//! `DailyLogModels`, site days from `WebBrowseLogModels` summed per `(SiteId, LogTime)` and capped at one hour (the
//! catalogue's rule); "one item" = the records with the same display name ([`name_key`]). Seconds of an app category
//! include the websites and windows counted in it ([`crate::site_share`]), which are taken out of their app.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::OnceLock;

use anyhow::Result;
use chrono::{Duration, NaiveDate, NaiveDateTime, Timelike};
use regex::Regex;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::catalog::{app_hours, de, ds, first_month, month_index, months_between, site_hours, ymd, Kind};
use crate::db::Db;
use crate::filter::{is_installer, is_local_site};
use crate::models::{App, WebSite};
use crate::site_share::DayMove;
use crate::store::{row_app, DAY_CAP, HOUR_CAP};
use crate::web::{row_site, SITE_COLS};

/// A category "was used" on a day with at least this many seconds (§6.1, §7.1).
pub const USED_DAY_SECS: i64 = 60;
/// Upper bound for "all time". Not "9999": the date columns have NUMERIC affinity, so a numeric-looking bound is
/// compared as a number and every stored text date would be greater than it.
const ALL_TIME_HI: &str = "9999-12-31 23:59:59";
/// Items shorter than this (all time) are not candidates of the 同目录 list (§8.3).
pub const NEAR_MIN_SECS: i64 = 60;
/// Same-folder keys shared by more records than `max(KEY_CAP_MIN, records / KEY_CAP_DIV)` are not distinctive
/// (a personal root like `D:\abc` or `Downloads`) and are dropped.
const KEY_CAP_MIN: usize = 60;
const KEY_CAP_DIV: usize = 20;
/// 像 AI keywords (§3.3-2), matched in lower-case name + alias + description.
const AI_WORDS: &[&str] = &["agent", "coding", "claude", "codex", "chatgpt", "copilot", "deepseek", "gemini"];
/// Folder names that say nothing about the product (§3.3-3).
const GENERIC_DIRS: &[&str] = &[
    "program files", "program files (x86)", "windowsapps", "appdata", "local", "roaming", "programs", "users", "windows",
    "system32", "syswow64", "bin", "app", "application", "current", "main", "module", "common", "steamapps", "temp",
    "resources", "dist", "x64", "win64", "binaries", "tools", "microsoft",
];

// ------------------------------------------------------------------ types

/// One category (or 未分类 = id 0) over all recorded time up to `end`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CatLine {
    pub id: i64,
    /// First / last day with >= 60 s in this category ("" = never).
    pub first: String,
    pub last: String,
    /// Last day with any time (> 0 s) ("" = never): the "上次 12/6" of the unused grid.
    pub last_any: String,
    /// All-time seconds up to `end`.
    pub total: i64,
    /// Records filed here now (apps / sites, used or not). 未分类 = records with category 0 or a deleted one.
    pub members: i64,
    /// App categories: websites counted here.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub sites: i64,
    /// App categories: other apps with windows that count here ([`crate::window_rules`]).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub windows: i64,
    /// Seconds per calendar month from `CategoryTimeline::month0` through the month of `end`.
    pub months: Vec<i64>,
    /// The record with the most seconds in this category on `first` / `last` (0 = none); a website in an app category
    /// is its [`crate::site_share::site_code`], windows of an app are its [`crate::site_share::title_code`].
    pub top_first: i64,
    pub top_last: i64,
}

fn is_zero(n: &i64) -> bool {
    *n == 0
}

/// One item = the records with the same display name ([`name_key`]), all time up to `end`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ItemLine {
    /// Display name of the biggest record (apps: alias / description / process; sites: alias / title / domain).
    pub name: String,
    /// Records, most seconds first. `ids[0]` = the biggest one (its icon / category / detail page).
    pub ids: Vec<i64>,
    /// Category of the biggest record (0 = 未分类 / deleted).
    pub cat_id: i64,
    /// Every record of the item is uncategorised.
    pub all_unc: bool,
    pub first: String,
    pub last: String,
    pub total: i64,
    /// Seconds per month from `month0`, like [`CatLine::months`].
    pub months: Vec<i64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CategoryTimeline {
    /// First / last recorded day of this kind up to `end` ("" = no data).
    pub first: String,
    pub last: String,
    /// `yyyy-MM` of `first` ("" = no data).
    pub month0: String,
    /// 未分类 (id 0) first, then every existing category by id (unused ones too, with empty days).
    pub cats: Vec<CatLine>,
    /// Items with >= `min_item` seconds, most first.
    pub items: Vec<ItemLine>,
}

/// One day of [`CategoryYear`].
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DayTop {
    pub day: String,
    /// All seconds that day (< 60 = 没有记录).
    pub total: i64,
    /// Category with the most seconds, 未分类 included (ties: lower id, so 0 wins a tie).
    pub top: i64,
    pub top_secs: i64,
    /// The same among named categories; a day with only 未分类 keeps 0 here.
    pub named: i64,
    pub named_secs: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CategoryYear {
    pub year: i32,
    /// Every year with data of this kind, oldest first.
    pub years: Vec<i32>,
    /// First / last recorded day of this kind (all time, last <= `end`); "" = none.
    pub first: String,
    pub last: String,
    /// Days of `year` (up to `end`) with any time, in date order.
    pub days: Vec<DayTop>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LikeHint {
    /// The category named "AI".
    pub cat_id: i64,
    /// Its member with the most seconds (all time): "像 AI 里的 Cursor".
    pub example_id: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SameHint {
    /// Majority category of the categorised records that share a folder key / registrable domain.
    pub cat_id: i64,
    /// How many of them are in that category.
    pub n: i64,
    /// Sites: the registrable domain ("" for apps).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub domain: String,
}

/// One uncategorised record (§3).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UncHint {
    pub id: i64,
    /// Display name (same rule as [`ItemLine::name`]).
    pub name: String,
    /// All-time seconds up to `end`; 0 = never used.
    pub total: i64,
    /// Seconds in the 30 days ending `end` (`本周没用，但近 30 天用过`).
    pub recent: i64,
    /// First / last day with time ("" = never used).
    pub first: String,
    pub last: String,
    /// The uncategorised, non-installer, non-local records with the same display name (this one included), most
    /// seconds first; empty when it is alone. One row on screen; moving it moves them all.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub group: Vec<i64>,
    /// 安装 / 更新程序 (apps, [`is_installer`]): only counted in the foot, never listed.
    pub installer: bool,
    /// 本机地址 (sites, [`is_local_site`]).
    pub local: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub like: Option<LikeHint>,
    /// Apps: 同目录多在 X; sites: 同域名多在 X.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub same: Option<SameHint>,
    /// Only for never-used records (they are not in the catalogue).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<App>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<WebSite>,
}

/// §8.2: average seconds per hour of day over `[start, end]`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CategoryHours {
    /// Recorded days in the window (days with any time of this kind) — the divisor of both series.
    pub days: i64,
    /// 24 values: this category's seconds at that hour / `days`.
    pub cat: Vec<f64>,
    /// 24 values: everything of this kind / `days`. Clock hours whose sum exceeds 3600 s are scaled down to 3600 s
    /// (both series by the same factor).
    pub all: Vec<f64>,
}

/// §8.3: a record outside the category in a member's program folder (apps) / on a member's domain (sites).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NearItem {
    /// The biggest record of the row.
    pub id: i64,
    /// Records with the same display name that also qualify ("2 个程序"), most seconds first; `ids[0] = id`.
    pub ids: Vec<i64>,
    pub name: String,
    /// Its category now (0 = 未分类).
    pub cat_id: i64,
    /// The member whose folder / domain it is in ("在 企业微信 目录下").
    pub via_id: i64,
    /// Sites: the shared registrable domain ("" for apps).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub domain: String,
    /// All-time seconds of the row (all `ids`).
    pub total: i64,
    pub last_day: String,
}

/// §8.2 成员的变化.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MemberChange {
    /// "first" = 开始用, "last" = 之后没再用, "swap" = `id` 接替了 `old_id`.
    pub kind: String,
    /// The member (the biggest record of its display-name group).
    pub id: i64,
    /// "swap": the replaced member.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_id: Option<i64>,
    /// first: its first day; last: its last day; swap: the new member's first day.
    pub day: String,
}

// ------------------------------------------------------------------ naming / matching rules

/// Merge key of a display name: lower case, no whitespace ("T3 Code" == "t3code").
pub fn name_key(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase).collect()
}

/// App display name: alias, description, process name (trimmed; a description longer than 40 characters loses to
/// the process name) — same as `lib/catalog.ts` `appName`.
pub fn app_display(name: &str, alias: &str, description: &str) -> String {
    let n = [alias.trim(), description.trim()].into_iter().find(|s| !s.is_empty()).unwrap_or(name);
    if n.chars().count() > 40 { name.to_string() } else { n.to_string() }
}

/// Site display name (§12): alias, else the title unless it is junk, else the domain. A title is junk when it is
/// empty or the host is an IP / localhost (older builds stored "0 127" for `127.0.0.1:5173`, #220); real sites whose
/// title starts with a digit ("52pojie", "4399") keep it. Same as `lib/actions.ts` `siteName`.
pub fn site_display(title: &str, domain: &str, alias: &str) -> String {
    if !alias.trim().is_empty() {
        return alias.trim().to_string();
    }
    let t = title.trim();
    if t.is_empty() || crate::url::is_address_host(domain) { domain.to_string() } else { t.to_string() }
}

/// Registrable domain (§3.3-3): last two labels, three when the second-last is com / net / org / gov / edu and the
/// last has two letters (`bbc.co.uk` keeps two: `co` is not in the list). IPs / localhost / empty → None.
pub fn registrable_domain(domain: &str) -> Option<String> {
    let d = domain.trim().to_lowercase();
    let host = d.split([':', '/']).next().unwrap_or("");
    if host.is_empty() || host == "localhost" || is_local_site(host) {
        return None;
    }
    let p: Vec<&str> = host.split('.').filter(|s| !s.is_empty()).collect();
    if p.len() < 2 {
        return None;
    }
    let n = p.len();
    if n >= 3 && ["com", "net", "org", "gov", "edu"].contains(&p[n - 2]) && p[n - 1].len() == 2 {
        Some(p[n - 3..].join("."))
    } else {
        Some(p[n - 2..].join("."))
    }
}

fn re_version() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"[_\-. ]?v?\d[\w.\-]*$").expect("regex"))
}
fn re_hash() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"_[0-9a-z]{10,}$").expect("regex"))
}
fn re_publisher() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"windowsapps\\([a-z0-9]+)\.").expect("regex"))
}

/// Same-folder keys of an executable path (§3.3-3), before the frequency cap: every folder name (lower case,
/// version / WindowsApps hash suffix removed), minus generic names, names of <= 2 characters, drive letters and the
/// user name (the folder after `Users`); WindowsApps packages add `pub:<publisher>`.
pub fn dir_keys(file: &str) -> Vec<String> {
    let f = file.to_lowercase().replace('/', "\\");
    let segs: Vec<&str> = f.split('\\').collect();
    let mut out: Vec<String> = Vec::new();
    if segs.len() < 2 {
        return out;
    }
    for (i, s) in segs[..segs.len() - 1].iter().enumerate() {
        if s.is_empty() || (i > 0 && segs[i - 1] == "users") {
            continue;
        }
        let s2 = re_version().replace(s, "");
        let s2 = re_hash().replace(&s2, "").to_string();
        if s2.chars().count() <= 2 || s2.ends_with(':') || GENERIC_DIRS.contains(&s2.as_str()) {
            continue;
        }
        if !out.contains(&s2) {
            out.push(s2);
        }
    }
    if let Some(m) = re_publisher().captures(&f) {
        out.push(format!("pub:{}", &m[1]));
    }
    out
}

/// Stem of a process name for the 像 AI sibling rule: the part before the first space / `-` / `_` / `.` / `(`.
fn stem(process: &str) -> String {
    process.to_lowercase().split([' ', '-', '_', '.', '(']).next().unwrap_or("").to_string()
}

/// 后缀 "类": kept by the frontend; here only for tests of the naming helpers.
#[cfg(test)]
fn cat_word(name: &str) -> String {
    if name.chars().last().is_some_and(|c| (c as u32) < 0x2e80) { format!("{name} 类") } else { format!("{name}类") }
}

// ------------------------------------------------------------------ records

/// One app / site record with the fields every rule here needs.
#[derive(Debug, Clone, Default)]
struct Rec {
    id: i64,
    /// Process name (apps) / domain (sites).
    key: String,
    name: String,
    nkey: String,
    description: String,
    alias: String,
    file: String,
    /// Mapped: deleted categories → 0.
    cat: i64,
    installer: bool,
    local: bool,
}

/// Records of a kind plus the set of existing category ids.
fn records(c: &Connection, kind: Kind) -> Result<(Vec<Rec>, BTreeSet<i64>)> {
    let mut out = Vec::new();
    let known: BTreeSet<i64> = {
        let sql = match kind {
            Kind::App => "SELECT ID FROM CategoryModels",
            Kind::Site => "SELECT ID FROM WebSiteCategoryModels",
        };
        let mut s = c.prepare(sql)?;
        let v = s.query_map([], |r| r.get::<_, i64>(0))?.collect::<rusqlite::Result<BTreeSet<_>>>()?;
        v
    };
    let cat = |id: i64| if id != 0 && known.contains(&id) { id } else { 0 };
    match kind {
        Kind::App => {
            let mut s = c.prepare("SELECT ID, Name, Alias, Description, File, CategoryID FROM AppModels")?;
            let mut rows = s.query([])?;
            while let Some(r) = rows.next()? {
                let g = |i: usize| -> rusqlite::Result<String> { Ok(r.get::<_, Option<String>>(i)?.unwrap_or_default()) };
                let (proc_, alias, desc, file) = (g(1)?, g(2)?, g(3)?, g(4)?);
                let name = app_display(&proc_, &alias, crate::models::description_hint(&proc_).unwrap_or(&desc));
                out.push(Rec {
                    id: r.get(0)?,
                    nkey: name_key(&name),
                    installer: is_installer(&proc_, &desc, &file),
                    name,
                    key: proc_,
                    description: desc,
                    alias,
                    file,
                    cat: cat(r.get::<_, Option<i64>>(5)?.unwrap_or(0)),
                    local: false,
                });
            }
        }
        Kind::Site => {
            let mut s = c.prepare("SELECT ID, Title, Domain, Alias, CategoryID FROM WebSiteModels")?;
            let mut rows = s.query([])?;
            while let Some(r) = rows.next()? {
                let g = |i: usize| -> rusqlite::Result<String> { Ok(r.get::<_, Option<String>>(i)?.unwrap_or_default()) };
                let (title, domain, alias) = (g(1)?, g(2)?, g(3)?);
                let name = site_display(&title, &domain, &alias);
                out.push(Rec {
                    id: r.get(0)?,
                    nkey: name_key(&name),
                    local: is_local_site(&domain),
                    name,
                    key: domain,
                    description: title,
                    alias,
                    file: String::new(),
                    cat: cat(r.get::<_, Option<i64>>(4)?.unwrap_or(0)),
                    installer: false,
                });
            }
        }
    }
    Ok((out, known))
}

/// `(day, id, seconds > 0)` of every record in `[lo, hi]` (app daily rows / site hours capped and summed per day).
fn day_item_rows(c: &Connection, kind: Kind, lo: &str, hi: &str) -> Result<Vec<(NaiveDate, i64, i64)>> {
    match kind {
        Kind::App => app_day_rows(c, lo, hi),
        Kind::Site => site_day_rows(c, lo, hi),
    }
}

/// Memo of [`site_day_rows`] over all time: `(web_gen, data_version, rows)`. The site pass reads every browse row
/// (~250 ms on 300k rows) and the main page needs it three times (timeline, hints, near / changes); the key changes
/// with a browse-log write on this connection (`Db::web_changed`, not app writes) or any write by another one
/// (`PRAGMA data_version`).
pub(crate) type SiteDaysMemo = (u64, i64, std::sync::Arc<Vec<(NaiveDate, i64, i64)>>);

/// All-time `(day, id, seconds)` rows of a kind up to `hi` (inclusive). Sites go through the memo; rows after `hi` are
/// filtered out of the memoised all-time pass.
fn all_day_rows(db: &Db, c: &Connection, kind: Kind, hi: &str) -> Result<std::sync::Arc<Vec<(NaiveDate, i64, i64)>>> {
    if kind == Kind::App {
        return Ok(std::sync::Arc::new(app_day_rows(c, "0000", hi)?));
    }
    let key = (db.web_gen.load(std::sync::atomic::Ordering::Relaxed), c.query_row("PRAGMA data_version", [], |r| r.get::<_, i64>(0))?);
    let all = {
        let mut m = db.site_days.lock();
        match m.as_ref() {
            Some((a, b, rows)) if (*a, *b) == key => rows.clone(),
            _ => {
                let rows = std::sync::Arc::new(site_day_rows(c, "0000", ALL_TIME_HI)?);
                *m = Some((key.0, key.1, rows.clone()));
                rows
            }
        }
    };
    let Some(cut) = hi.get(..10).and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()) else { return Ok(all) };
    if all.iter().all(|r| r.0 <= cut) {
        return Ok(all);
    }
    Ok(std::sync::Arc::new(all.iter().filter(|r| r.0 <= cut).copied().collect()))
}

impl Db {
    /// `rows` without the apps left out of statistics (apps only); None when nothing is left out (use `rows`).
    fn without_stats_hidden(&self, c: &Connection, kind: Kind, rows: &[(NaiveDate, i64, i64)]) -> Result<Option<Vec<(NaiveDate, i64, i64)>>> {
        if kind != Kind::App {
            return Ok(None);
        }
        let hidden = self.stats_hidden(c)?;
        if hidden.is_empty() {
            return Ok(None);
        }
        Ok(Some(rows.iter().filter(|r| !hidden.contains(&r.1)).copied().collect()))
    }
}

/// `yyyy-MM-dd` prefix → date, parsing each distinct day once.
fn day_cached(cache: &mut HashMap<[u8; 10], Option<NaiveDate>>, ts: &[u8]) -> Option<NaiveDate> {
    let key: [u8; 10] = ts.get(..10)?.try_into().ok()?;
    *cache.entry(key).or_insert_with(|| std::str::from_utf8(&key).ok().and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()))
}

/// App day rows, each app-day capped at 24 h like [`crate::store::merged_days`] (1.x left oversized day rows, #375).
fn app_day_rows(c: &Connection, lo: &str, hi: &str) -> Result<Vec<(NaiveDate, i64, i64)>> {
    let mut s = c.prepare(&format!(
        "SELECT substr(Date,1,10), AppModelID, MIN(SUM(Time), {DAY_CAP}) FROM DailyLogModels
         WHERE Date >= ?1 AND Date <= ?2 AND AppModelID <> 0 AND Time > 0 GROUP BY 1, 2"
    ))?;
    let mut rows = s.query(params![lo, hi])?;
    let mut cache = HashMap::new();
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        let rusqlite::types::ValueRef::Text(t) = r.get_ref(0)? else { continue };
        let Some(d) = day_cached(&mut cache, t) else { continue };
        let v = r.get::<_, Option<i64>>(2)?.unwrap_or(0);
        if v > 0 {
            out.push((d, r.get(1)?, v));
        }
    }
    Ok(out)
}

/// Sites: one streaming pass in `(SiteId, LogTime)` order over the covering index (no temp sort): rows of one clock
/// hour are summed and capped at 3600 s, hours of one day are summed.
fn site_day_rows(c: &Connection, lo: &str, hi: &str) -> Result<Vec<(NaiveDate, i64, i64)>> {
    let mut s = c.prepare(
        "SELECT SiteId, LogTime, COALESCE(Duration,0) FROM WebBrowseLogModels
         WHERE SiteId <> 0 AND LogTime >= ?1 AND LogTime <= ?2 ORDER BY SiteId, LogTime",
    )?;
    let mut rows = s.query(params![lo, hi])?;
    let mut cache = HashMap::new();
    let mut out: Vec<(NaiveDate, i64, i64)> = Vec::new();
    // Current hour: (site, LogTime bytes, seconds); current day: (site, day, seconds).
    let mut hour: Option<(i64, Vec<u8>, i64)> = None;
    let mut day: Option<(i64, NaiveDate, i64)> = None;
    let mut flush_hour = |h: (i64, Vec<u8>, i64), day: &mut Option<(i64, NaiveDate, i64)>, out: &mut Vec<(NaiveDate, i64, i64)>| {
        let v = h.2.min(HOUR_CAP);
        let Some(d) = day_cached(&mut cache, &h.1) else { return };
        match day {
            Some((id, dd, acc)) if *id == h.0 && *dd == d => *acc += v,
            _ => {
                if let Some((id, dd, acc)) = day.take() {
                    if acc > 0 {
                        out.push((dd, id, acc));
                    }
                }
                *day = Some((h.0, d, v));
            }
        }
    };
    while let Some(r) = rows.next()? {
        let id: i64 = r.get(0)?;
        let rusqlite::types::ValueRef::Text(ts) = r.get_ref(1)? else { continue };
        let v: i64 = r.get(2)?;
        match &mut hour {
            Some((hid, hts, hv)) if *hid == id && hts.as_slice() == ts => *hv += v,
            _ => {
                let next = (id, ts.to_vec(), v);
                if let Some(h) = hour.replace(next) {
                    flush_hour(h, &mut day, &mut out);
                }
            }
        }
    }
    if let Some(h) = hour.take() {
        flush_hour(h, &mut day, &mut out);
    }
    if let Some((id, d, acc)) = day {
        if acc > 0 {
            out.push((d, id, acc));
        }
    }
    Ok(out)
}

/// Last recorded day of a kind (<= `end`).
fn last_day(c: &Connection, kind: Kind, end: NaiveDate) -> Result<Option<NaiveDate>> {
    let sql = match kind {
        Kind::App => "SELECT MAX(Date) FROM DailyLogModels WHERE Date <= ?1 AND AppModelID <> 0 AND Time > 0",
        Kind::Site => "SELECT MAX(LogTime) FROM WebBrowseLogModels WHERE LogTime <= ?1 AND SiteId <> 0 AND Duration > 0",
    };
    let v: Option<String> = c.query_row(sql, [de(end)], |r| r.get(0))?;
    Ok(v.as_deref().and_then(|s| s.get(..10)).and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()))
}

/// First recorded day of a kind.
fn first_day(c: &Connection, kind: Kind) -> Result<Option<NaiveDate>> {
    let sql = match kind {
        Kind::App => "SELECT MIN(Date) FROM DailyLogModels WHERE AppModelID <> 0 AND Time > 0",
        Kind::Site => "SELECT MIN(LogTime) FROM WebBrowseLogModels WHERE SiteId <> 0 AND Duration > 0",
    };
    let v: Option<String> = c.query_row(sql, [], |r| r.get(0))?;
    Ok(v.as_deref().and_then(|s| s.get(..10)).and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()))
}

/// Per record: (first day, last day, total).
fn spans(rows: &[(NaiveDate, i64, i64)]) -> HashMap<i64, (NaiveDate, NaiveDate, i64)> {
    let mut m: HashMap<i64, (NaiveDate, NaiveDate, i64)> = HashMap::new();
    for &(d, id, v) in rows {
        let e = m.entry(id).or_insert((d, d, 0));
        e.0 = e.0.min(d);
        e.1 = e.1.max(d);
        e.2 += v;
    }
    m
}

/// Folder keys of every app after the frequency cap; key → record indexes.
fn key_index(recs: &[Rec]) -> (Vec<Vec<String>>, HashMap<String, Vec<usize>>) {
    let keys: Vec<Vec<String>> = recs.iter().map(|r| dir_keys(&r.file)).collect();
    let mut idx: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, ks) in keys.iter().enumerate() {
        for k in ks {
            idx.entry(k.clone()).or_default().push(i);
        }
    }
    let cap = KEY_CAP_MIN.max(recs.len() / KEY_CAP_DIV);
    idx.retain(|_, v| v.len() <= cap);
    let keys = keys.into_iter().map(|ks| ks.into_iter().filter(|k| idx.contains_key(k)).collect()).collect();
    (keys, idx)
}

/// Majority category of `cats` (ties → None).
fn majority(cats: impl IntoIterator<Item = i64>) -> Option<(i64, i64)> {
    let mut n: BTreeMap<i64, i64> = BTreeMap::new();
    for c in cats {
        *n.entry(c).or_default() += 1;
    }
    let mut v: Vec<(i64, i64)> = n.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    match v.as_slice() {
        [] => None,
        [a, b, ..] if a.1 == b.1 => None,
        [a, ..] => Some(*a),
    }
}

/// `(day, category, item, seconds > 0)` of the app day rows `rows` as the categories count them: `moves` take time out of
/// the apps and add it as items of their own.
fn category_days(rows: &[(NaiveDate, i64, i64)], moves: &[DayMove], cat: impl Fn(i64) -> i64) -> Vec<(NaiveDate, i64, i64, i64)> {
    let mut taken: HashMap<(NaiveDate, i64), i64> = HashMap::new();
    let mut parts: BTreeMap<(NaiveDate, i64, i64), i64> = BTreeMap::new();
    for m in moves {
        *taken.entry((m.day, m.app)).or_default() += m.secs;
        *parts.entry((m.day, m.to, m.part.code(m.app))).or_default() += m.secs;
    }
    let mut out: Vec<_> = rows.iter().map(|&(d, id, v)| (d, cat(id), id, v - taken.get(&(d, id)).copied().unwrap_or(0))).filter(|r| r.3 > 0).collect();
    out.extend(parts.into_iter().map(|((d, cat, item), v)| (d, cat, item, v)));
    out
}

fn mstr(m0: NaiveDate) -> String {
    m0.format("%Y-%m").to_string()
}

/// `ymd` or "" for an optional day.
fn oday(d: Option<NaiveDate>) -> String {
    d.map(ymd).unwrap_or_default()
}

// ------------------------------------------------------------------ queries

impl Db {
    /// 分类大事记 / 近 13 个月 / unused-category grid (design 16 §5, §6, §2): every category (未分类 = 0 first) over all
    /// time up to `end`, plus the items (records merged by display name) with >= `min_item` seconds.
    pub fn category_timeline(&self, kind: Kind, end: NaiveDate, min_item: i64) -> Result<CategoryTimeline> {
        let c = self.conn();
        let (recs, known) = records(&c, kind)?;
        let mut cats: Vec<CatLine> = std::iter::once(0).chain(known.iter().copied()).map(|id| CatLine { id, ..Default::default() }).collect();
        let slot: HashMap<i64, usize> = cats.iter().enumerate().map(|(i, x)| (x.id, i)).collect();
        let rec_of: HashMap<i64, &Rec> = recs.iter().map(|r| (r.id, r)).collect();
        for r in &recs {
            cats[slot[&r.cat]].members += 1;
        }
        if kind == Kind::App {
            for (cat, n) in self.sites_per_app_category(&c)? {
                cats[slot[&cat]].sites = n;
            }
            for &(_, cat) in self.window_counts(&c)?.keys() {
                cats[slot[&cat]].windows += 1;
            }
        }
        let first = first_month(&c, kind)?;
        let last = last_day(&c, kind, end)?;
        let (Some(m0), Some(last)) = (first, last) else {
            return Ok(CategoryTimeline { cats, ..Default::default() });
        };
        let nm = months_between(m0, end);
        for x in &mut cats {
            x.months = vec![0; nm];
        }
        let rows_all = all_day_rows(self, &c, kind, &de(end))?;
        // Apps left out of statistics (HideIgnoredInStats) count in no category total.
        let rows_kept = self.without_stats_hidden(&c, kind, &rows_all)?;
        let rows: &[(NaiveDate, i64, i64)] = rows_kept.as_deref().unwrap_or(&rows_all);
        let first_d = rows.iter().map(|r| r.0).min();
        // (category, day) seconds and the biggest record of the day per category.
        let mut cday: HashMap<(i64, NaiveDate), (i64, i64, i64)> = HashMap::new(); // secs, top id, top secs
        let moves = if kind == Kind::App { self.day_moves(&c, m0, end)? } else { Vec::new() };
        for (d, cid, id, v) in category_days(rows, &moves, |id| rec_of.get(&id).map_or(0, |r| r.cat)) {
            let e = cday.entry((cid, d)).or_insert((0, 0, 0));
            e.0 += v;
            if v > e.2 || (v == e.2 && id < e.1) {
                e.1 = id;
                e.2 = v;
            }
        }
        for (&(cid, d), &(v, top, _)) in &cday {
            let x = &mut cats[slot[&cid]];
            x.total += v;
            let mi = month_index(m0, d);
            if mi >= 0 && (mi as usize) < nm {
                x.months[mi as usize] += v;
            }
            if x.last_any.is_empty() || x.last_any < ymd(d) {
                x.last_any = ymd(d);
            }
            if v >= USED_DAY_SECS {
                let s = ymd(d);
                if x.first.is_empty() || s < x.first {
                    x.first = s.clone();
                    x.top_first = top;
                }
                if x.last.is_empty() || s > x.last {
                    x.last = s;
                    x.top_last = top;
                }
            }
        }
        // Items.
        let mut per_rec: HashMap<i64, (NaiveDate, NaiveDate, i64, Vec<i64>)> = HashMap::new();
        for &(d, id, v) in rows {
            let e = per_rec.entry(id).or_insert_with(|| (d, d, 0, vec![0; nm]));
            e.0 = e.0.min(d);
            e.1 = e.1.max(d);
            e.2 += v;
            let mi = month_index(m0, d);
            if mi >= 0 && (mi as usize) < nm {
                e.3[mi as usize] += v;
            }
        }
        let mut groups: HashMap<&str, Vec<i64>> = HashMap::new();
        for r in &recs {
            if per_rec.contains_key(&r.id) {
                groups.entry(r.nkey.as_str()).or_default().push(r.id);
            }
        }
        let mut items = Vec::new();
        for ids in groups.into_values() {
            let total: i64 = ids.iter().map(|i| per_rec[i].2).sum();
            if total < min_item.max(1) {
                continue;
            }
            let mut ids = ids;
            ids.sort_by(|a, b| per_rec[b].2.cmp(&per_rec[a].2).then(a.cmp(b)));
            let big = rec_of[&ids[0]];
            let mut months = vec![0; nm];
            for i in &ids {
                for (k, v) in per_rec[i].3.iter().enumerate() {
                    months[k] += v;
                }
            }
            items.push(ItemLine {
                name: big.name.clone(),
                cat_id: big.cat,
                all_unc: ids.iter().all(|i| rec_of[i].cat == 0),
                first: ymd(ids.iter().map(|i| per_rec[i].0).min().expect("non-empty")),
                last: ymd(ids.iter().map(|i| per_rec[i].1).max().expect("non-empty")),
                total,
                months,
                ids,
            });
        }
        items.sort_by(|a, b| b.total.cmp(&a.total).then(a.ids[0].cmp(&b.ids[0])));
        Ok(CategoryTimeline { first: oday(first_d), last: ymd(last), month0: mstr(m0), cats, items })
    }

    /// 每天用得最多的是哪类 (§7): the top category of every day of `year` (data up to `end`).
    pub fn category_year(&self, kind: Kind, year: i32, end: NaiveDate) -> Result<CategoryYear> {
        let c = self.conn();
        let (recs, _) = records(&c, kind)?;
        let cat_of: HashMap<i64, i64> = recs.iter().map(|r| (r.id, r.cat)).collect();
        let years = {
            let sql = match kind {
                Kind::App => "SELECT DISTINCT substr(Date,1,4) FROM DailyLogModels WHERE AppModelID <> 0 AND Time > 0 AND Date <= ?1",
                Kind::Site => "SELECT DISTINCT substr(LogTime,1,4) FROM WebBrowseLogModels WHERE SiteId <> 0 AND Duration > 0 AND LogTime <= ?1",
            };
            let mut s = c.prepare(sql)?;
            let mut v = s
                .query_map([de(end)], |r| r.get::<_, Option<String>>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?
                .into_iter()
                .filter_map(|y| y.and_then(|y| y.parse::<i32>().ok()))
                .collect::<Vec<_>>();
            v.sort_unstable();
            v.dedup();
            v
        };
        let first = first_day(&c, kind)?;
        let last = last_day(&c, kind, end)?;
        let mut days = Vec::new();
        if let (Some(y0), Some(y1)) = (NaiveDate::from_ymd_opt(year, 1, 1), NaiveDate::from_ymd_opt(year, 12, 31)) {
            let hi = y1.min(end);
            if y0 <= hi {
                let mut per: BTreeMap<NaiveDate, BTreeMap<i64, i64>> = BTreeMap::new();
                // Sites: the memoised all-time pass (a year range costs about the same as all time).
                let rows = match kind {
                    Kind::App => day_item_rows(&c, kind, &ds(y0), &de(hi))?,
                    Kind::Site => all_day_rows(self, &c, kind, &de(hi))?.iter().filter(|r| r.0 >= y0).copied().collect(),
                };
                let rows = self.without_stats_hidden(&c, kind, &rows)?.unwrap_or(rows);
                let moves = if kind == Kind::App { self.day_moves(&c, y0, hi)? } else { Vec::new() };
                for (d, cat, _, v) in category_days(&rows, &moves, |id| cat_of.get(&id).copied().unwrap_or(0)) {
                    *per.entry(d).or_default().entry(cat).or_default() += v;
                }
                for (d, m) in per {
                    let best = |named: bool| {
                        // BTreeMap order = ascending id, so the strict `>` keeps the lower id on ties.
                        let mut b: Option<(i64, i64)> = None;
                        for (&k, &v) in &m {
                            if named && k == 0 {
                                continue;
                            }
                            if b.is_none_or(|(_, bv)| v > bv) {
                                b = Some((k, v));
                            }
                        }
                        b
                    };
                    let (top, top_secs) = best(false).unwrap_or((0, 0));
                    let (named, named_secs) = best(true).unwrap_or((0, m.get(&0).copied().unwrap_or(0)));
                    days.push(DayTop { day: ymd(d), total: m.values().sum(), top, top_secs, named, named_secs });
                }
            }
        }
        Ok(CategoryYear { year, years, first: oday(first), last: oday(last), days })
    }

    /// 未分类 · 先归大头 (§3) / 从未分类里加 (§8.5): every uncategorised record (category 0 or deleted) with its hints.
    /// Order: most seconds first, then id. `end` bounds the data (and the 30-day `recent` window).
    pub fn uncategorized_hints(&self, kind: Kind, end: NaiveDate) -> Result<Vec<UncHint>> {
        let c = self.conn();
        let (recs, _) = records(&c, kind)?;
        let rows_all = all_day_rows(self, &c, kind, &de(end))?;
        let rows: &[(NaiveDate, i64, i64)] = &rows_all;
        let span = spans(rows);
        let d30 = end - Duration::days(29);
        let mut recent: HashMap<i64, i64> = HashMap::new();
        for &(d, id, v) in rows {
            if d >= d30 {
                *recent.entry(id).or_default() += v;
            }
        }
        let total = |id: i64| span.get(&id).map_or(0, |s| s.2);
        // Merge groups among uncategorised, listable records.
        let mut groups: HashMap<&str, Vec<i64>> = HashMap::new();
        for r in recs.iter().filter(|r| r.cat == 0 && !r.installer && !r.local) {
            groups.entry(r.nkey.as_str()).or_default().push(r.id);
        }
        for g in groups.values_mut() {
            g.sort_by(|a, b| total(*b).cmp(&total(*a)).then(a.cmp(b)));
        }
        // 像 AI.
        let ai_cat: Option<i64> = {
            let sql = match kind {
                Kind::App => "SELECT ID, Name FROM CategoryModels ORDER BY ID",
                Kind::Site => "SELECT ID, Name FROM WebSiteCategoryModels ORDER BY ID",
            };
            let mut s = c.prepare(sql)?;
            let v = s
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?.unwrap_or_default())))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            v.into_iter().find(|(_, n)| n.trim().eq_ignore_ascii_case("ai")).map(|x| x.0)
        };
        let ai_example = ai_cat.and_then(|cid| {
            recs.iter().filter(|r| r.cat == cid && total(r.id) > 0).max_by(|a, b| total(a.id).cmp(&total(b.id)).then(b.id.cmp(&a.id))).map(|r| r.id)
        });
        let coding_stems: HashSet<String> = if kind == Kind::App {
            recs.iter().filter(|r| r.description.to_lowercase().contains("coding")).map(|r| stem(&r.key)).filter(|s| s.chars().count() >= 2).collect()
        } else {
            HashSet::new()
        };
        // 同目录 / 同域名.
        let (keys, idx) = if kind == Kind::App { key_index(&recs) } else { (vec![Vec::new(); recs.len()], HashMap::new()) };
        let mut by_reg: HashMap<String, Vec<usize>> = HashMap::new();
        if kind == Kind::Site {
            for (i, r) in recs.iter().enumerate() {
                if r.cat != 0 {
                    if let Some(d) = registrable_domain(&r.key) {
                        by_reg.entry(d).or_default().push(i);
                    }
                }
            }
        }
        let never: Vec<i64> = recs.iter().filter(|r| r.cat == 0 && !span.contains_key(&r.id)).map(|r| r.id).collect();
        let (mut apps_never, mut sites_never) = (HashMap::new(), HashMap::new());
        if !never.is_empty() {
            let list = crate::catalog::id_list(&never);
            match kind {
                Kind::App => {
                    let mut s = c.prepare(&format!(
                        "SELECT ID, Name, Alias, Description, File, CategoryID, IconFile, 0 FROM AppModels WHERE ID IN ({list})"
                    ))?;
                    for a in s.query_map([], row_app)? {
                        let a = a?;
                        apps_never.insert(a.id, a);
                    }
                }
                Kind::Site => {
                    let mut s = c.prepare(&format!("SELECT {SITE_COLS} FROM WebSiteModels s WHERE s.ID IN ({list})"))?;
                    for x in s.query_map([], row_site)? {
                        let x = x?;
                        sites_never.insert(x.id, x);
                    }
                }
            }
        }
        let mut out = Vec::new();
        for (i, r) in recs.iter().enumerate() {
            if r.cat != 0 {
                continue;
            }
            let like = match (kind, ai_cat, ai_example) {
                (Kind::App, Some(cat_id), Some(example_id)) if !r.installer => {
                    let hay = format!("{} {} {}", r.key, r.alias, r.description).to_lowercase();
                    let st = stem(&r.key);
                    let hit = AI_WORDS.iter().any(|w| hay.contains(w)) || (st.chars().count() >= 2 && coding_stems.contains(&st));
                    hit.then_some(LikeHint { cat_id, example_id })
                }
                _ => None,
            };
            let same = match kind {
                Kind::App if !r.installer => {
                    let mut seen: HashSet<usize> = HashSet::new();
                    for k in &keys[i] {
                        for &j in &idx[k] {
                            if j != i && recs[j].cat != 0 {
                                seen.insert(j);
                            }
                        }
                    }
                    majority(seen.iter().map(|&j| recs[j].cat)).map(|(cat_id, n)| SameHint { cat_id, n, domain: String::new() })
                }
                Kind::Site if !r.local => registrable_domain(&r.key).and_then(|d| {
                    let v = by_reg.get(&d)?;
                    majority(v.iter().filter(|&&j| j != i).map(|&j| recs[j].cat)).map(|(cat_id, n)| SameHint { cat_id, n, domain: d })
                }),
                _ => None,
            };
            let group = groups.get(r.nkey.as_str()).filter(|g| g.len() > 1 && g.contains(&r.id)).cloned().unwrap_or_default();
            let sp = span.get(&r.id);
            out.push(UncHint {
                id: r.id,
                name: r.name.clone(),
                total: sp.map_or(0, |s| s.2),
                recent: recent.get(&r.id).copied().unwrap_or(0),
                first: sp.map(|s| ymd(s.0)).unwrap_or_default(),
                last: sp.map(|s| ymd(s.1)).unwrap_or_default(),
                group,
                installer: r.installer,
                local: r.local,
                like,
                same,
                app: apps_never.remove(&r.id),
                site: sites_never.remove(&r.id),
            });
        }
        out.sort_by(|a, b| b.total.cmp(&a.total).then(a.id.cmp(&b.id)));
        Ok(out)
    }

    /// X几点用 (§8.2): average seconds per hour of day in `[start, end]` for category `cat_id` (0 = 未分类) and for
    /// everything of this kind. App hours are merged and capped per app like [`crate::store::merged_hours`].
    pub fn category_hours(&self, kind: Kind, cat_id: i64, start: NaiveDate, end: NaiveDate) -> Result<CategoryHours> {
        if end < start {
            return Ok(CategoryHours { days: 0, cat: vec![0.0; 24], all: vec![0.0; 24] });
        }
        let c = self.conn();
        let (recs, _) = records(&c, kind)?;
        let mine: HashSet<i64> = recs.iter().filter(|r| r.cat == cat_id).map(|r| r.id).collect();
        let rows: Vec<(i64, NaiveDateTime, i64)> = match kind {
            Kind::App => app_hours(&c, &ds(start), &de(end), None)?,
            Kind::Site => site_hours(&c, &ds(start), &de(end), None)?,
        };
        let hidden = if kind == Kind::App { self.stats_hidden(&c)? } else { Default::default() };
        // Per clock hour: (all, category).
        let mut per: HashMap<NaiveDateTime, (i64, i64)> = HashMap::new();
        for (id, t, v) in rows {
            if v <= 0 || hidden.contains(&id) {
                continue;
            }
            let h = t.date().and_hms_opt(t.hour(), 0, 0).expect("hour");
            let e = per.entry(h).or_default();
            e.0 += v;
            if mine.contains(&id) {
                e.1 += v;
            }
        }
        if kind == Kind::App {
            let (lo, hi) = (start.and_hms_opt(0, 0, 0).expect("midnight"), end.and_hms_opt(23, 0, 0).expect("last hour"));
            for m in self.hour_moves(&c, lo, hi)? {
                let e = per.entry(m.hour).or_default();
                if mine.contains(&m.app) {
                    e.1 -= m.secs;
                }
                if m.to == cat_id {
                    e.1 += m.secs;
                }
            }
        }
        let days: HashSet<NaiveDate> = per.keys().map(|t| t.date()).collect();
        let (mut cat, mut all) = ([0f64; 24], [0f64; 24]);
        for (t, (a, m)) in per {
            let f = if a > HOUR_CAP { HOUR_CAP as f64 / a as f64 } else { 1.0 };
            all[t.hour() as usize] += a as f64 * f;
            cat[t.hour() as usize] += m as f64 * f;
        }
        let div = days.len().max(1) as f64;
        Ok(CategoryHours {
            days: days.len() as i64,
            cat: cat.iter().map(|v| v / div).collect(),
            all: all.iter().map(|v| v / div).collect(),
        })
    }

    /// 和成员在同一个程序目录里 (§8.3): apps outside category `cat_id` whose `File` lies in a member's folder (not an
    /// installer, no "crash" in the name, no `\download` in the path, >= 1 min in total); sites on a member's
    /// registrable domain (not local). Same display name = one row. Biggest first.
    pub fn category_near(&self, kind: Kind, cat_id: i64) -> Result<Vec<NearItem>> {
        let c = self.conn();
        let (recs, _) = records(&c, kind)?;
        let rows_all = all_day_rows(self, &c, kind, ALL_TIME_HI)?;
        let rows: &[(NaiveDate, i64, i64)] = &rows_all;
        let span = spans(rows);
        let total = |id: i64| span.get(&id).map_or(0, |s| s.2);
        let members: Vec<&Rec> = recs.iter().filter(|r| r.cat == cat_id).collect();
        // (root, member) pairs; the biggest member wins a shared root.
        let mut roots: Vec<(String, i64)> = Vec::new();
        for m in &members {
            let root = match kind {
                Kind::App => {
                    let f = m.file.to_lowercase();
                    f.rfind('\\').map(|i| f[..=i].to_string())
                }
                Kind::Site => if m.local { None } else { registrable_domain(&m.key) },
            };
            if let Some(root) = root {
                match roots.iter_mut().find(|(r, _)| *r == root) {
                    Some(e) if total(m.id) > total(e.1) => e.1 = m.id,
                    Some(_) => {}
                    None => roots.push((root, m.id)),
                }
            }
        }
        // A folder is only a hint when its own name is distinctive (the `dir_keys` rules: not generic, not a drive
        // root, > 2 chars) and it is not shared by more than the key cap of records (`c:\windows\` would pull in
        // all of System32).
        if kind == Kind::App {
            let cap = KEY_CAP_MIN.max(recs.len() / KEY_CAP_DIV);
            let files: Vec<String> = recs.iter().map(|r| r.file.to_lowercase()).collect();
            roots.retain(|(root, _)| {
                let last = root.trim_end_matches('\\').rsplit('\\').next().unwrap_or("");
                let s2 = re_version().replace(last, "");
                let s2 = re_hash().replace(&s2, "").to_string();
                let distinct = !(s2.chars().count() <= 2 || s2.ends_with(':') || GENERIC_DIRS.contains(&s2.as_str()));
                distinct && files.iter().filter(|f| f.starts_with(root.as_str())).count() <= cap
            });
        }
        // Longest root first, so the most specific folder names the member.
        roots.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then(a.0.cmp(&b.0)));
        let mut rows_by_key: HashMap<&str, NearItem> = HashMap::new();
        for r in recs.iter().filter(|r| r.cat != cat_id && total(r.id) >= NEAR_MIN_SECS) {
            let hit = match kind {
                Kind::App => {
                    let f = r.file.to_lowercase();
                    if r.installer || r.key.to_lowercase().contains("crash") || f.contains("\\download") {
                        None
                    } else {
                        roots.iter().find(|(root, _)| f.starts_with(root.as_str())).map(|x| (x.1, String::new()))
                    }
                }
                Kind::Site => {
                    if r.local {
                        None
                    } else {
                        registrable_domain(&r.key).and_then(|d| roots.iter().find(|(root, _)| *root == d).map(|x| (x.1, d)))
                    }
                }
            };
            let Some((via, domain)) = hit else { continue };
            let e = rows_by_key.entry(r.nkey.as_str()).or_insert_with(|| NearItem { via_id: via, domain, ..Default::default() });
            e.ids.push(r.id);
            e.total += total(r.id);
            let last = span.get(&r.id).map(|s| ymd(s.1)).unwrap_or_default();
            if last > e.last_day {
                e.last_day = last;
            }
        }
        let rec_of: HashMap<i64, &Rec> = recs.iter().map(|r| (r.id, r)).collect();
        let mut out: Vec<NearItem> = rows_by_key
            .into_values()
            .map(|mut e| {
                e.ids.sort_by(|a, b| total(*b).cmp(&total(*a)).then(a.cmp(b)));
                let big = rec_of[&e.ids[0]];
                e.id = big.id;
                e.name = big.name.clone();
                e.cat_id = big.cat;
                e
            })
            .collect();
        out.sort_by(|a, b| b.total.cmp(&a.total).then(a.id.cmp(&b.id)));
        Ok(out)
    }

    /// 成员的变化 (§8.2), newest first, at most 6. Members are merged by display name first (one row = one item):
    /// - first: the item's first day is within the 24 months before `end` and > 30 days after the kind's first record;
    /// - last: its last day is more than 14 days before `end`;
    /// - swap: an older item (>= 1 h in total) whose last day is <= the newer one's first day + 3 days, sharing a folder
    ///   key (apps, §3.3) / registrable domain (sites) that no third item of the category has. Each old item is taken by the closest newer one; a swap replaces
    ///   the new item's "first" and the old item's "last".
    pub fn category_changes(&self, kind: Kind, cat_id: i64, end: NaiveDate) -> Result<Vec<MemberChange>> {
        let c = self.conn();
        let (recs, _) = records(&c, kind)?;
        let rows_all = all_day_rows(self, &c, kind, &de(end))?;
        let rows: &[(NaiveDate, i64, i64)] = &rows_all;
        let span = spans(rows);
        let Some(kind_first) = rows.iter().map(|r| r.0).min() else { return Ok(Vec::new()) };
        let (keys, _) = if kind == Kind::App { key_index(&recs) } else { (vec![Vec::new(); recs.len()], HashMap::new()) };
        // Items of the category: (biggest id, first, last, total, keys).
        struct It {
            id: i64,
            first: NaiveDate,
            last: NaiveDate,
            total: i64,
            keys: HashSet<String>,
        }
        let mut by_name: HashMap<&str, It> = HashMap::new();
        for (i, r) in recs.iter().enumerate() {
            if r.cat != cat_id {
                continue;
            }
            let Some(&(f, l, t)) = span.get(&r.id) else { continue };
            let ks: Vec<String> = match kind {
                Kind::App => keys[i].clone(),
                Kind::Site => registrable_domain(&r.key).into_iter().collect(),
            };
            let e = by_name.entry(r.nkey.as_str()).or_insert(It { id: r.id, first: f, last: l, total: 0, keys: HashSet::new() });
            if t > span.get(&e.id).map_or(0, |s| s.2) || (t == span.get(&e.id).map_or(0, |s| s.2) && r.id < e.id) {
                e.id = r.id;
            }
            e.first = e.first.min(f);
            e.last = e.last.max(l);
            e.total += t;
            e.keys.extend(ks);
        }
        let mut items: Vec<It> = by_name.into_values().collect();
        items.sort_by(|a, b| a.first.cmp(&b.first).then(a.id.cmp(&b.id)));
        // A swap needs a key only the two of them share inside the category: a library folder every game sits in
        // (`SteamLibrary`) says nothing about one product replacing another.
        let mut key_n: HashMap<String, usize> = HashMap::new();
        for it in &items {
            for k in &it.keys {
                *key_n.entry(k.clone()).or_default() += 1;
            }
        }
        for it in &mut items {
            it.keys.retain(|k| key_n[k] <= 2);
        }
        // Swaps: for each old item, the newer item with the earliest first day that qualifies.
        let mut swaps: Vec<(usize, usize)> = Vec::new();
        let mut taken_new: HashSet<usize> = HashSet::new();
        for (o, old) in items.iter().enumerate() {
            if old.total < HOUR_CAP || old.keys.is_empty() {
                continue;
            }
            let pick = items
                .iter()
                .enumerate()
                .filter(|(n, new)| {
                    *n != o
                        && !taken_new.contains(n)
                        && new.first > old.first
                        && old.last <= new.first + Duration::days(3)
                        && !old.keys.is_disjoint(&new.keys)
                })
                .min_by(|a, b| a.1.first.cmp(&b.1.first).then(a.1.id.cmp(&b.1.id)))
                .map(|x| x.0);
            if let Some(n) = pick {
                taken_new.insert(n);
                swaps.push((o, n));
            }
        }
        let old_set: HashSet<usize> = swaps.iter().map(|s| s.0).collect();
        let new_set: HashSet<usize> = swaps.iter().map(|s| s.1).collect();
        let since = end.checked_sub_months(chrono::Months::new(24)).unwrap_or(end);
        let mut out: Vec<MemberChange> = Vec::new();
        for (i, it) in items.iter().enumerate() {
            if !new_set.contains(&i) && it.first >= since && (it.first - kind_first).num_days() > 30 {
                out.push(MemberChange { kind: "first".into(), id: it.id, old_id: None, day: ymd(it.first) });
            }
            if !old_set.contains(&i) && (end - it.last).num_days() > 14 {
                out.push(MemberChange { kind: "last".into(), id: it.id, old_id: None, day: ymd(it.last) });
            }
        }
        for (o, n) in swaps {
            out.push(MemberChange { kind: "swap".into(), id: items[n].id, old_id: Some(items[o].id), day: ymd(items[n].first) });
        }
        out.sort_by(|a, b| b.day.cmp(&a.day).then(a.kind.cmp(&b.kind)).then(a.id.cmp(&b.id)));
        out.truncate(6);
        Ok(out)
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
    fn cat(db: &Db, name: &str) -> i64 {
        db.create_category(&crate::models::Category { name: name.into(), ..Default::default() }).unwrap()
    }
    fn wcat(db: &Db, name: &str) -> i64 {
        db.create_web_category(&crate::models::WebCategory { name: name.into(), ..Default::default() }).unwrap()
    }
    fn app(db: &Db, name: &str, desc: &str, file: &str) -> i64 {
        db.ensure_app(name, desc, file, "").unwrap().id
    }

    #[test]
    fn naming_rules() {
        assert_eq!(name_key(" T3 Code "), "t3code");
        assert_eq!(app_display("ChatGPT", "", "Codex"), "Codex");
        assert_eq!(app_display("ChatGPT", " ", " "), "ChatGPT");
        assert_eq!(app_display("x", "", &"long ".repeat(10)), "x");
        assert_eq!(site_display("0 127", "127.0.0.1:5173", ""), "127.0.0.1:5173");
        assert_eq!(site_display("localhost:3000", "localhost:3000", ""), "localhost:3000");
        assert_eq!(site_display("App", "dev.localhost", ""), "dev.localhost");
        assert_eq!(site_display("", "a.com", ""), "a.com");
        // real sites whose name starts with a digit keep their title
        assert_eq!(site_display("52pojie", "www.52pojie.cn", ""), "52pojie");
        assert_eq!(site_display("88code", "www.88code.ai", ""), "88code");
        assert_eq!(site_display("GitHub", "github.com", "Hub"), "Hub");
        assert_eq!(registrable_domain("www.bilibili.com").as_deref(), Some("bilibili.com"));
        assert_eq!(registrable_domain("news.sina.com.cn").as_deref(), Some("sina.com.cn"));
        assert_eq!(registrable_domain("a.b.co.uk").as_deref(), Some("co.uk"));
        assert_eq!(registrable_domain("api.github.com:443").as_deref(), Some("github.com"));
        assert_eq!(registrable_domain("127.0.0.1:8080"), None);
        assert_eq!(registrable_domain("localhost:5173"), None);
        assert_eq!(cat_word("AI"), "AI 类");
        assert_eq!(cat_word("游戏"), "游戏类");
        assert!(is_installer("ChromeSetup", "", ""));
        assert!(is_installer("x", "", r"C:\tmp\wuuud_setup.exe"));
        assert!(is_installer("WeixinUpdate", "", ""));
        assert!(!is_installer("Weixin", "Weixin", r"C:\Program Files\Tencent\Weixin\Weixin.exe"));
        assert!(!is_installer("magpie", "magpie", r"C:\magpie\magpie.exe"));
    }

    #[test]
    fn folder_keys() {
        let k = dir_keys(r"C:\Program Files\WindowsApps\OpenAI.Codex_26.623.19656.0_x64__2p2nqsd0c76g0\app\Codex.exe");
        assert_eq!(k, ["openai.codex", "pub:openai"]);
        let k = dir_keys(r"C:\Users\46\AppData\Roaming\QQ\packages\full\QQ-9.9.11-24402-win64.exe");
        assert_eq!(k, ["packages", "full"], "'qq' has 2 characters; the user name after Users is skipped");
        let k = dir_keys(r"C:\Program Files (x86)\Tencent\WeChat\WeChat.exe");
        assert_eq!(k, ["tencent", "wechat"]);
        let k = dir_keys(r"D:\abc\QQ\versions\9.9.38-55723\resources\app\qqkit\QQKit-portable\QQKit.exe");
        assert_eq!(k, ["abc", "versions", "qqkit", "qqkit-portable"], "'qq' is 2 chars, version folder vanishes");
        assert!(dir_keys("x.exe").is_empty());
    }

    /// Two categories (社交, AI) + a mix of apps, the timeline / year / hints on top.
    fn db_apps() -> (Db, i64, i64) {
        let db = Db::open_in_memory().unwrap();
        let social = cat(&db, "社交");
        let ai = cat(&db, "AI");
        let wechat = app(&db, "WeChat", "WeChat", r"C:\Program Files (x86)\Tencent\WeChat\WeChat.exe");
        let weixin = app(&db, "Weixin", "Weixin", r"C:\Program Files\Tencent\Weixin\Weixin.exe");
        let cursor = app(&db, "Cursor", "Cursor", r"C:\Users\u\AppData\Local\Programs\cursor\Cursor.exe");
        let _codex1 = app(&db, "Codex", "Codex", r"C:\Program Files\WindowsApps\OpenAI.Codex_1.0_x64__2p2nqsd0c76g0\app\Codex.exe");
        let _codex2 = app(&db, "ChatGPT", "Codex", r"C:\Program Files\WindowsApps\OpenAI.Codex_2.0_x64__2p2nqsd0c76g0\app\ChatGPT.exe");
        let _setup = app(&db, "CursorSetup", "Cursor Installer", r"C:\Users\u\Downloads\CursorSetup.exe");
        let _flutter = app(&db, "Flutter", "", r"C:\Program Files\Tencent\Weixin\plugins\Flutter.exe");
        let _never = app(&db, "never", "", r"C:\never\never.exe");
        let _t3 = app(&db, "T3 Code (Beta)", "T3 Code (Beta)", r"C:\Users\u\AppData\Local\Programs\t3code\T3 Code (Beta).exe");
        let _t3i = app(&db, "t3-installer", "T3 Code coding agent", r"C:\Users\u\Downloads\t3-installer.exe");
        db.set_app_category(&[wechat, weixin], social).unwrap();
        db.set_app_category(&[cursor], ai).unwrap();
        // WeChat 2025-01..2025-03-01 (3 h), Weixin from 2025-03-02 on.
        rec(&db, "WeChat", 3600, "2025-01-05 10:00:00");
        rec(&db, "WeChat", 3600, "2025-02-05 10:00:00");
        rec(&db, "WeChat", 3600, "2025-03-01 10:00:00");
        rec(&db, "Weixin", 7200, "2025-03-02 10:00:00");
        rec(&db, "Weixin", 1800, "2025-06-10 09:00:00");
        // Cursor (AI) 2025-02-10 .. 2025-04-01, then nothing.
        rec(&db, "Cursor", 5400, "2025-02-10 14:00:00");
        rec(&db, "Cursor", 30, "2025-04-01 14:00:00"); // < 60 s: not a "used" day
        rec(&db, "Cursor", 600, "2025-03-15 14:00:00");
        // Codex builds (uncategorised) — merge into one item.
        rec(&db, "Codex", 1200, "2025-05-01 20:00:00");
        rec(&db, "ChatGPT", 2400, "2025-06-10 20:00:00");
        rec(&db, "CursorSetup", 60, "2025-02-10 13:00:00");
        rec(&db, "Flutter", 300, "2025-06-10 11:00:00");
        rec(&db, "T3 Code (Beta)", 900, "2025-06-09 11:00:00");
        (db, social, ai)
    }

    #[test]
    fn timeline_categories_and_items() {
        let (db, social, ai) = db_apps();
        let t = db.category_timeline(Kind::App, d(2025, 6, 30), 1).unwrap();
        assert_eq!((t.first.as_str(), t.last.as_str(), t.month0.as_str()), ("2025-01-05", "2025-06-10", "2025-01"));
        assert_eq!(t.cats.iter().map(|c| c.id).collect::<Vec<_>>(), [0, social, ai]);
        let s = &t.cats[1];
        assert_eq!((s.first.as_str(), s.last.as_str(), s.members), ("2025-01-05", "2025-06-10", 2));
        assert_eq!(s.total, 3 * 3600 + 7200 + 1800);
        assert_eq!(s.months, vec![3600, 3600, 3600 + 7200, 0, 0, 1800]);
        assert_eq!(s.top_first, 1);
        assert_eq!(s.top_last, 2);
        let a = &t.cats[2];
        assert_eq!((a.first.as_str(), a.last.as_str(), a.last_any.as_str()), ("2025-02-10", "2025-03-15", "2025-04-01"));
        assert_eq!(a.top_last, 3);
        let u = &t.cats[0];
        assert_eq!(u.members, 7);
        assert_eq!(u.total, 1200 + 2400 + 60 + 300 + 900);
        // Items: Codex = 2 records, most seconds first.
        let codex = t.items.iter().find(|i| i.name == "Codex").unwrap();
        assert_eq!(codex.ids, vec![5, 4]);
        assert!(codex.all_unc);
        assert_eq!((codex.first.as_str(), codex.last.as_str(), codex.total), ("2025-05-01", "2025-06-10", 3600));
        assert_eq!(codex.months, vec![0, 0, 0, 0, 1200, 2400]);
        assert_eq!(t.items[0].name, "WeChat", "biggest first (3 h)");
        // min_item filter, and end cuts the data.
        let t = db.category_timeline(Kind::App, d(2025, 6, 30), 3600).unwrap();
        assert!(t.items.iter().all(|i| i.total >= 3600));
        let t = db.category_timeline(Kind::App, d(2025, 2, 28), 1).unwrap();
        assert_eq!(t.cats[1].months.len(), 2);
        assert_eq!(t.last, "2025-02-10");
        // Empty db.
        let e = Db::open_in_memory().unwrap();
        let t = e.category_timeline(Kind::App, d(2025, 1, 1), 1).unwrap();
        assert_eq!(t.cats.len(), 1);
        assert!(t.first.is_empty() && t.items.is_empty());
    }

    #[test]
    fn year_tops() {
        let (db, social, ai) = db_apps();
        let y = db.category_year(Kind::App, 2025, d(2025, 6, 30)).unwrap();
        assert_eq!(y.years, vec![2025]);
        assert_eq!((y.first.as_str(), y.last.as_str()), ("2025-01-05", "2025-06-10"));
        let day = |s: &str| y.days.iter().find(|x| x.day == s).unwrap().clone();
        let x = day("2025-02-10");
        assert_eq!((x.top, x.top_secs, x.named, x.total), (ai, 5400, ai, 5460));
        // 06-10: Weixin 1800 (social), Codex 2400 + Flutter 300 (unc) → unc wins with, social without.
        let x = day("2025-06-10");
        assert_eq!((x.top, x.top_secs, x.named, x.named_secs), (0, 2700, social, 1800));
        // A day with only 未分类 keeps 0 for named.
        let x = day("2025-05-01");
        assert_eq!((x.top, x.named, x.named_secs), (0, 0, 1200));
        // Days after `end` are cut; other years empty.
        assert!(db.category_year(Kind::App, 2025, d(2025, 3, 1)).unwrap().days.iter().all(|x| x.day.as_str() <= "2025-03-01"));
        assert!(db.category_year(Kind::App, 2024, d(2025, 6, 30)).unwrap().days.is_empty());
    }

    #[test]
    fn year_tie_prefers_lower_id() {
        let db = Db::open_in_memory().unwrap();
        let a = cat(&db, "A");
        let b = cat(&db, "B");
        let x = app(&db, "x", "", "");
        let y = app(&db, "y", "", "");
        let z = app(&db, "z", "", "");
        db.set_app_category(&[x], b).unwrap();
        db.set_app_category(&[y], a).unwrap();
        rec(&db, "x", 600, "2025-01-01 10:00:00");
        rec(&db, "y", 600, "2025-01-01 11:00:00");
        rec(&db, "z", 600, "2025-01-01 12:00:00");
        let t = &db.category_year(Kind::App, 2025, d(2025, 1, 1)).unwrap().days[0];
        assert_eq!((t.top, t.named), (0, a));
        let _ = z;
    }

    #[test]
    fn hints_for_uncategorised_apps() {
        let (db, social, ai) = db_apps();
        let h = db.uncategorized_hints(Kind::App, d(2025, 6, 30)).unwrap();
        let by = |n: &str| h.iter().find(|x| x.name == n).unwrap().clone();
        assert_eq!(h.len(), 7);
        assert_eq!(h[0].name, "Codex", "biggest first");
        let c = by("Codex");
        assert_eq!(c.group, vec![5, 4]);
        assert_eq!(c.like, Some(LikeHint { cat_id: ai, example_id: 3 }));
        assert_eq!(c.id, 5, "the bigger build comes first");
        assert_eq!(c.recent, 2400, "05-01 is outside the 30 days");
        let setup = by("Cursor Installer");
        assert!(setup.installer && setup.like.is_none() && setup.group.is_empty());
        // Flutter sits in Tencent\Weixin\plugins → shares 'tencent'/'weixin' with WeChat/Weixin (社交).
        assert_eq!(by("Flutter").same, Some(SameHint { cat_id: social, n: 2, domain: String::new() }));
        // T3 Code: no keyword, but the t3 installer's description says "coding".
        assert!(by("T3 Code (Beta)").like.is_some());
        let n = by("never");
        assert_eq!((n.total, n.first.as_str()), (0, ""));
        assert_eq!(n.app.as_ref().unwrap().name, "never");
        assert!(c.app.is_none());
        // Without an "AI" category there is no 像 AI hint.
        db.conn().execute("UPDATE CategoryModels SET Name='智能' WHERE ID=?1", [ai]).unwrap();
        assert!(db.uncategorized_hints(Kind::App, d(2025, 6, 30)).unwrap().iter().all(|x| x.like.is_none()));
    }

    #[test]
    fn deleted_category_counts_as_uncategorised() {
        let (db, social, _) = db_apps();
        db.conn().execute("DELETE FROM CategoryModels WHERE ID=?1", [social]).unwrap();
        let h = db.uncategorized_hints(Kind::App, d(2025, 6, 30)).unwrap();
        assert!(h.iter().any(|x| x.name == "Weixin"));
        let t = db.category_timeline(Kind::App, d(2025, 6, 30), 1).unwrap();
        assert_eq!(t.cats.len(), 2);
        assert_eq!(t.cats[0].members, 9);
    }

    #[test]
    fn hours_profile() {
        let (db, social, _) = db_apps();
        let h = db.category_hours(Kind::App, social, d(2025, 6, 9), d(2025, 6, 10)).unwrap();
        assert_eq!(h.days, 2);
        assert_eq!(h.cat[9], 900.0); // Weixin 1800 s at 09h / 2 days
        assert_eq!(h.all[11], 600.0); // T3 900 (06-09) + Flutter 300 (06-10)
        assert_eq!(h.all[20], 1200.0);
        assert_eq!(h.cat[20], 0.0);
        // An over-full clock hour is scaled to 3600 s.
        let db2 = Db::open_in_memory().unwrap();
        let s = cat(&db2, "S");
        let a = app(&db2, "a", "", "");
        let _b = app(&db2, "b", "", "");
        db2.set_app_category(&[a], s).unwrap();
        rec(&db2, "a", 3600, "2025-01-01 10:00:00");
        rec(&db2, "b", 3600, "2025-01-01 10:00:00");
        let h = db2.category_hours(Kind::App, s, d(2025, 1, 1), d(2025, 1, 1)).unwrap();
        assert_eq!((h.all[10], h.cat[10]), (3600.0, 1800.0));
        assert_eq!(db2.category_hours(Kind::App, s, d(2025, 1, 2), d(2025, 1, 1)).unwrap().cat, vec![0.0; 24]);
    }

    /// A member in a generic folder (`C:\Windows\`) is not a folder hint: System32 apps stay out of 可能也是.
    #[test]
    fn near_skips_generic_folders() {
        let db = Db::open_in_memory().unwrap();
        let tools = cat(&db, "工具");
        let ex = app(&db, "explorer", "Windows 资源管理器", r"C:\Windows\explorer.exe");
        let _n = app(&db, "notepad", "记事本", r"C:\Windows\System32\notepad.exe");
        let fl = app(&db, "flutter", "Flutter", r"D:\FlutterPlugins\flutter.exe");
        let _f2 = app(&db, "flutter2", "Flutter 2", r"D:\FlutterPlugins\flutter2.exe");
        db.set_app_category(&[ex, fl], tools).unwrap();
        for p in ["explorer", "notepad", "flutter", "flutter2"] {
            rec(&db, p, 900, "2025-01-01 10:00:00");
        }
        let n = db.category_near(Kind::App, tools).unwrap();
        assert_eq!(n.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["Flutter 2"]);
    }

    #[test]
    fn near_and_changes() {
        let (db, social, _) = db_apps();
        let n = db.category_near(Kind::App, social).unwrap();
        assert_eq!(n.len(), 1);
        assert_eq!((n[0].name.as_str(), n[0].via_id, n[0].cat_id, n[0].total), ("Flutter", 2, 0, 300));
        let ch = db.category_changes(Kind::App, social, d(2025, 6, 30)).unwrap();
        // WeChat → Weixin swap (shares 'tencent'); no "Weixin 开始用", no "WeChat 之后没再用"; Weixin last 06-10 is
        // 20 days before the end → "之后没再用".
        assert_eq!(
            ch,
            vec![
                MemberChange { kind: "last".into(), id: 2, old_id: None, day: "2025-06-10".into() },
                MemberChange { kind: "swap".into(), id: 2, old_id: Some(1), day: "2025-03-02".into() },
            ]
        );
        assert!(db.category_changes(Kind::App, 999, d(2025, 6, 30)).unwrap().is_empty());
        // Three games in one library folder: no swap between them.
        let g = cat(&db, "游戏");
        let ids: Vec<i64> = ["g1", "g2", "g3"].iter().map(|n| app(&db, n, "", &format!(r"D:\SteamLibrary\steamapps\common\{n}\{n}.exe"))).collect();
        db.set_app_category(&ids, g).unwrap();
        rec(&db, "g1", 7200, "2025-01-01 10:00:00");
        rec(&db, "g2", 7200, "2025-02-01 10:00:00");
        rec(&db, "g3", 7200, "2025-03-01 10:00:00");
        assert!(db.category_changes(Kind::App, g, d(2025, 6, 30)).unwrap().iter().all(|c| c.kind != "swap"));
    }

    #[test]
    fn site_rules() {
        let db = Db::open_in_memory().unwrap();
        let learn = wcat(&db, "学习");
        db.record_web_duration("https://docs.rs/x", "Docs", 1200, dt("2025-01-05 10:00:00")).unwrap();
        db.record_web_duration("https://crates.io/", "crates", 600, dt("2025-01-05 11:00:00")).unwrap();
        db.record_web_duration("https://blog.docs.rs/y", "Blog", 300, dt("2025-01-06 10:00:00")).unwrap();
        db.record_web_duration("http://localhost:5173/", "dev", 300, dt("2025-01-06 10:10:00")).unwrap();
        db.record_web_duration("http://127.0.0.1:1/", "", 60, dt("2025-01-06 10:20:00")).unwrap();
        let ids: HashMap<String, i64> = db.all_sites().unwrap().into_iter().map(|s| (s.domain, s.id)).collect();
        db.set_site_category(&[ids["docs.rs"]], learn).unwrap();
        let h = db.uncategorized_hints(Kind::Site, d(2025, 1, 31)).unwrap();
        assert_eq!(h.len(), 4);
        let blog = h.iter().find(|x| x.id == ids["blog.docs.rs"]).unwrap();
        assert_eq!(blog.same, Some(SameHint { cat_id: learn, n: 1, domain: "docs.rs".into() }));
        assert!(h.iter().find(|x| x.id == ids["localhost:5173"]).unwrap().local);
        assert_eq!(h.iter().find(|x| x.id == ids["127.0.0.1:1"]).unwrap().name, "127.0.0.1:1", "junk title → domain");
        let n = db.category_near(Kind::Site, learn).unwrap();
        assert_eq!(n.iter().map(|x| (x.id, x.domain.as_str())).collect::<Vec<_>>(), [(ids["blog.docs.rs"], "docs.rs")]);
        let t = db.category_timeline(Kind::Site, d(2025, 1, 31), 1).unwrap();
        assert_eq!(t.cats[1].total, 1200);
        assert_eq!(t.cats[0].members, 4);
        let y = db.category_year(Kind::Site, 2025, d(2025, 1, 31)).unwrap();
        assert_eq!(y.days.len(), 2);
        assert_eq!((y.days[0].top, y.days[0].named), (learn, learn));
        // The memoised site pass sees new writes.
        db.record_web_duration("https://docs.rs/z", "Docs", 600, dt("2025-01-07 10:00:00")).unwrap();
        assert_eq!(db.category_timeline(Kind::Site, d(2025, 1, 31), 1).unwrap().cats[1].total, 1800);
        assert_eq!(db.category_timeline(Kind::Site, d(2025, 1, 6), 1).unwrap().cats[1].total, 1200, "end cuts the memo");
        let hr = db.category_hours(Kind::Site, learn, d(2025, 1, 5), d(2025, 1, 6)).unwrap();
        assert_eq!((hr.days, hr.cat[10], hr.all[10]), (2, 600.0, (1200.0 + 300.0 + 300.0 + 60.0) / 2.0));
    }

    /// Site rows of one (site, clock hour) are summed and capped at 3600 s before the day sum (catalogue rule), in the
    /// timeline, the day tops and the hints alike; a site filed in a deleted web category counts as 未分类.
    #[test]
    fn site_hour_cap_and_deleted_web_category() {
        let db = Db::open_in_memory().unwrap();
        let a = wcat(&db, "A");
        let gone = wcat(&db, "Gone");
        db.record_web_duration("https://a.com/", "A", 600, dt("2025-03-01 10:00:00")).unwrap();
        db.record_web_duration("https://b.com/", "B", 600, dt("2025-03-01 11:00:00")).unwrap();
        let ids: HashMap<String, i64> = db.all_sites().unwrap().into_iter().map(|s| (s.domain, s.id)).collect();
        // Two more raw rows in a.com's 10:00 hour: 600 + 3000 + 3000 = 6600 s → capped to 3600.
        for _ in 0..2 {
            db.conn()
                .execute("INSERT INTO WebBrowseLogModels (UrlId, LogTime, Duration, SiteId) VALUES (0, '2025-03-01 10:00:00', 3000, ?1)", [ids["a.com"]])
                .unwrap();
        }
        db.set_site_category(&[ids["a.com"]], a).unwrap();
        db.set_site_category(&[ids["b.com"]], gone).unwrap();
        db.delete_web_category(gone).unwrap();
        let t = db.category_timeline(Kind::Site, d(2025, 3, 31), 1).unwrap();
        assert_eq!(t.cats.iter().find(|c| c.id == a).unwrap().total, 3600);
        assert_eq!(t.cats[0].total, 600, "b.com: deleted category → 未分类");
        let y = db.category_year(Kind::Site, 2025, d(2025, 3, 31)).unwrap();
        assert_eq!((y.days[0].total, y.days[0].top, y.days[0].top_secs), (4200, a, 3600));
        let h = db.uncategorized_hints(Kind::Site, d(2025, 3, 31)).unwrap();
        assert_eq!(h.iter().map(|x| (x.id, x.total)).collect::<Vec<_>>(), [(ids["b.com"], 600)]);
    }

    /// Write paths the page uses (batch move + undo by original category) on a file DB.
    #[test]
    fn batch_move_and_undo_on_file_db() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("data.db")).unwrap();
        let s = cat(&db, "S");
        let a = app(&db, "a", "", "");
        let b = app(&db, "b", "", "");
        db.set_app_category(&[b], s).unwrap();
        rec(&db, "a", 600, "2025-01-01 10:00:00");
        // Move [a, b] to S, then undo by original category groups.
        let before: Vec<(i64, i64)> = db.all_apps().unwrap().iter().map(|x| (x.id, x.category_id)).collect();
        db.set_app_category(&[a, b], s).unwrap();
        assert!(db.uncategorized_hints(Kind::App, d(2025, 1, 1)).unwrap().is_empty());
        for (id, c) in &before {
            db.set_app_category(&[*id], *c).unwrap();
        }
        let h = db.uncategorized_hints(Kind::App, d(2025, 1, 1)).unwrap();
        assert_eq!(h.iter().map(|x| x.id).collect::<Vec<_>>(), [a]);
    }
}
