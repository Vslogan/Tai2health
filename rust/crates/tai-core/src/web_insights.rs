//! Website insights from browser-extension data (owned by the backend-web agent).
//!
//! Frontend contract: `app/src/lib/insights.ts` (web section). Ranges are inclusive local
//! dates; browse-log rows are keyed by the clock hour they fall in (`LogTime`), so every
//! aggregation below works on those hour buckets. A "visit" is one browse-log row.

use std::collections::HashMap;

use anyhow::Result;
use chrono::{Datelike, Duration, NaiveDate, Timelike};
use rusqlite::{params, Row};
use serde::{Deserialize, Serialize};

use crate::db::{fmt_dt, parse_dt, Db};
use crate::models::*;

fn ds(d: NaiveDate) -> String {
    fmt_dt(d.and_hms_opt(0, 0, 0).expect("midnight"))
}
fn de(d: NaiveDate) -> String {
    fmt_dt(d.and_hms_opt(23, 59, 59).expect("eod"))
}

/// Process names (lowercase, without `.exe`) treated as web browsers for [`Db::web_coverage`].
pub const BROWSER_PROCESSES: &[&str] = &[
    "msedge",
    "chrome",
    "firefox",
    "brave",
    "opera",
    "vivaldi",
    "iexplore",
    "360se",
    "360chrome",
    "qqbrowser",
    "sogouexplorer",
    "2345explorer",
    "liebao",
    "maxthon",
    "arc",
    "zen",
    "floorp",
    "waterfox",
    "librewolf",
    "thorium",
    "chromium",
    "360chromex",
    "quark",
    "slbrowser",
    "twinkstar",
    "whale",
    "ucbrowser",
    "duckduckgo",
];

/// Whether a process name (any case, with or without `.exe`) is a known browser.
pub fn is_browser_process(name: &str) -> bool {
    let n = name.trim().to_ascii_lowercase();
    let n = n.strip_suffix(".exe").unwrap_or(&n);
    BROWSER_PROCESSES.contains(&n)
}

/// Visit-duration buckets `(label, min inclusive, max exclusive)`, in contract order.
pub const DURATION_BUCKETS: [(&str, i64, Option<i64>); 7] = [
    ("<10s", 0, Some(10)),
    ("10-30s", 10, Some(30)),
    ("30s-1m", 30, Some(60)),
    ("1-3m", 60, Some(180)),
    ("3-10m", 180, Some(600)),
    ("10-30m", 600, Some(1800)),
    (">=30m", 1800, None),
];

/// 7*24 punchcard cell. `weekday` 0 = Monday … 6 = Sunday.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WebPunchCell {
    pub weekday: u32,
    pub hour: u32,
    pub seconds: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WebHour {
    pub hour: u32,
    pub visits: i64,
    pub seconds: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DurationBucket {
    pub label: String,
    pub min_sec: i64,
    pub max_sec: Option<i64>,
    pub count: i64,
    pub seconds: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TopPage {
    pub url: String,
    pub title: String,
    pub site_id: i64,
    pub domain: String,
    pub site_icon: String,
    pub seconds: i64,
    pub visits: i64,
    /// `yyyy-MM-dd HH:mm:ss` (start of the hour bucket of the latest visit).
    pub last_visit: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BrowserUsage {
    pub name: String,
    pub app: Option<App>,
    pub seconds: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WebCoverage {
    pub browser_seconds: i64,
    pub web_seconds: i64,
    pub browsers: Vec<BrowserUsage>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SiteTrend {
    pub site: WebSite,
    pub total: i64,
    /// One value per day of the range (zero-filled).
    pub series: Vec<i64>,
}

/// One merged visit (page, clock hour) for the history feed, newest first.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HistoryRow {
    /// `yyyy-MM-dd HH:mm:ss`, start of the clock hour the visit falls in.
    pub log_time: String,
    pub seconds: i64,
    pub url: String,
    pub title: String,
    pub site_id: i64,
    pub domain: String,
    pub site_title: String,
    pub site_alias: String,
    /// Site favicon, falling back to the page's own icon.
    pub icon_file: String,
    /// Website category of the site (0 = 未分类).
    pub category_id: i64,
}

/// One page of [`Db::web_history`]; `total` = number of visits in the whole range.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WebHistory {
    pub total: i64,
    pub rows: Vec<HistoryRow>,
}

/// Seconds per hour of day (24 entries, zero-filled) of one site across a range.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SiteHours {
    pub site: WebSite,
    pub total: i64,
    pub hours: Vec<i64>,
}

/// One stream of [`SiteStream`]. `site == None` is the "其他" remainder.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SiteStreamSeries {
    pub site: Option<WebSite>,
    /// Display name: alias, else title, else domain; "其他" for the remainder.
    pub name: String,
    pub total: i64,
    /// One value per label (zero-filled).
    pub values: Vec<i64>,
}

/// Per-site browse seconds per bucket for a stream graph: hour buckets when the range spans
/// at most 2 days, else day buckets. Labels are bucket starts `yyyy-MM-dd HH:mm:ss`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SiteStream {
    pub hourly: bool,
    pub labels: Vec<String>,
    /// Top sites by seconds (desc), then "其他" when the remainder is > 0.
    pub series: Vec<SiteStreamSeries>,
    /// Total seconds per label (all sites).
    pub totals: Vec<i64>,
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

/// One "visit" = one (page, clock hour) pair with > 0 seconds. Legacy C# databases can hold
/// several rows for the same (UrlId, LogTime) (its find-or-insert ran unsynchronised on the
/// thread pool) and 0-second rows; merging/dropping them here keeps visit counts honest while
/// seconds still match `web_totals`/`site_usage`. Binds `?1`/`?2` = range bounds.
const VISITS: &str = "SELECT UrlId, LogTime, MAX(SiteId) SiteId, SUM(COALESCE(Duration,0)) secs
     FROM WebBrowseLogModels WHERE LogTime>=?1 AND LogTime<=?2
     GROUP BY UrlId, LogTime HAVING SUM(COALESCE(Duration,0)) > 0";

fn day_count(start: NaiveDate, end: NaiveDate) -> usize {
    if end < start {
        0
    } else {
        (end - start).num_days() as usize + 1
    }
}

impl Db {
    /// `(LogTime, seconds, visits)` per hour bucket in range (see [`VISITS`]).
    fn web_hour_buckets(&self, start: NaiveDate, end: NaiveDate) -> Result<Vec<(chrono::NaiveDateTime, i64, i64)>> {
        let c = self.conn();
        // Same result as `SELECT LogTime, SUM(secs), COUNT(*) FROM ({VISITS}) GROUP BY LogTime` but in one
        // pass over the covering time index (2-3x faster on years of data): durations are never negative
        // (the writer drops `seconds <= 0` and C# never wrote negatives), so a (page, hour) group has
        // > 0 seconds exactly when one of its rows does.
        let mut s = c.prepare(
            // seconds capped per clock hour across all sites, like `web_totals` (#252)
            "SELECT LogTime, MIN(SUM(COALESCE(Duration,0)), 3600), COUNT(DISTINCT CASE WHEN Duration > 0 THEN UrlId END)
             FROM WebBrowseLogModels WHERE LogTime>=?1 AND LogTime<=?2
             GROUP BY LogTime HAVING SUM(COALESCE(Duration,0)) > 0",
        )?;
        let mut rows = s.query(params![ds(start), de(end)])?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            let t: Option<String> = r.get(0)?;
            if let Some(dt) = t.as_deref().and_then(parse_dt) {
                out.push((dt, r.get(1)?, r.get(2)?));
            }
        }
        Ok(out)
    }

    /// 24 entries (hour of day), zero-filled: visit rows and seconds starting in each hour.
    pub fn web_hours(&self, start: NaiveDate, end: NaiveDate) -> Result<Vec<WebHour>> {
        let mut out: Vec<WebHour> = (0..24).map(|hour| WebHour { hour, visits: 0, seconds: 0 }).collect();
        for (dt, secs, n) in self.web_hour_buckets(start, end)? {
            let h = &mut out[dt.hour() as usize];
            h.seconds += secs;
            h.visits += n;
        }
        Ok(out)
    }

    /// Visit rows grouped into the 7 fixed [`DURATION_BUCKETS`].
    pub fn web_duration_histogram(&self, start: NaiveDate, end: NaiveDate) -> Result<Vec<DurationBucket>> {
        let mut out: Vec<DurationBucket> = DURATION_BUCKETS
            .iter()
            .map(|(label, min_sec, max_sec)| DurationBucket {
                label: (*label).to_string(),
                min_sec: *min_sec,
                max_sec: *max_sec,
                count: 0,
                seconds: 0,
            })
            .collect();
        let c = self.conn();
        let mut s = c.prepare(&format!("SELECT secs, COUNT(*) FROM ({VISITS}) GROUP BY secs"))?;
        let mut rows = s.query(params![ds(start), de(end)])?;
        while let Some(r) = rows.next()? {
            let dur: i64 = r.get::<_, i64>(0)?.max(0);
            let n: i64 = r.get(1)?;
            let idx = DURATION_BUCKETS.iter().position(|(_, _, max)| max.is_none_or(|m| dur < m)).unwrap_or(6);
            out[idx].count += n;
            out[idx].seconds += dur * n;
        }
        Ok(out)
    }

    /// Pages (URLs) with the most seconds in range.
    pub fn top_pages(&self, start: NaiveDate, end: NaiveDate, limit: usize) -> Result<Vec<TopPage>> {
        let c = self.conn();
        // Two phases instead of aggregating every (page, hour) visit of the range (see [`VISITS`]):
        // 1. seconds per page from the covering time index; keep pages whose seconds reach the
        //    `limit`-th largest (ties kept so the `last` tie-break below still sees them);
        // 2. site / visits / last visit only for those candidates via `idx_weblog_url_time`.
        // Equivalent to the VISITS-based query because durations are never negative and a URL
        // always maps to one site (same domain).
        let mut s = c.prepare(
            "WITH sums AS (
               SELECT UrlId, SUM(COALESCE(Duration,0)) secs FROM WebBrowseLogModels
               WHERE LogTime>=?1 AND LogTime<=?2 GROUP BY UrlId HAVING SUM(COALESCE(Duration,0)) > 0),
             t AS (
               SELECT l.UrlId, MAX(l.SiteId) site, s.secs, COUNT(DISTINCT l.LogTime) visits, MAX(l.LogTime) last
               FROM sums s JOIN WebBrowseLogModels l
                 ON l.UrlId=s.UrlId AND l.LogTime>=?1 AND l.LogTime<=?2 AND l.Duration > 0
               WHERE s.secs >= COALESCE((SELECT secs FROM sums ORDER BY secs DESC LIMIT 1 OFFSET ?3 - 1), 0)
               GROUP BY l.UrlId)
             SELECT u.Url, u.Title, t.site, s.Domain, s.IconFile, u.IconFile, t.secs, t.visits, t.last FROM t
             JOIN WebUrlModels u ON u.ID=t.UrlId
             LEFT JOIN WebSiteModels s ON s.ID=t.site
             ORDER BY t.secs DESC, t.last DESC, t.UrlId LIMIT ?3",
        )?;
        let v = s
            .query_map(params![ds(start), de(end), limit as i64], |r| {
                let site_icon = r.get::<_, Option<String>>(4)?.unwrap_or_default();
                let url_icon = r.get::<_, Option<String>>(5)?.unwrap_or_default();
                Ok(TopPage {
                    url: r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                    title: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    site_id: r.get::<_, Option<i64>>(2)?.unwrap_or_default(),
                    domain: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                    site_icon: if site_icon.is_empty() { url_icon } else { site_icon },
                    seconds: r.get::<_, Option<i64>>(6)?.unwrap_or_default(),
                    visits: r.get(7)?,
                    last_visit: r.get::<_, Option<String>>(8)?.unwrap_or_default(),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    /// Foreground time of known browser processes vs time recorded by the extension.
    pub fn web_coverage(&self, start: NaiveDate, end: NaiveDate) -> Result<WebCoverage> {
        let c = self.conn();
        // Only the seconds are needed; `web_totals` also counts distinct sites/pages (2 temp b-trees).
        // Capped per clock hour like `web_totals` (#252).
        let web_seconds: i64 = c.query_row(
            &format!("SELECT COALESCE(SUM(secs),0) FROM ({})", crate::web::WEB_HOURS_CAPPED),
            params![ds(start), de(end)],
            |r| r.get(0),
        )?;
        // Hour rows (merged per app-hour like every other hour-level query) so a browser's
        // foreground time is measured on the same clock-hour grid as the extension's rows.
        let mut s = c.prepare(&format!(
            "SELECT {cols}, t.secs FROM (
               SELECT AppModelID, SUM(Time) secs FROM ({hours}) GROUP BY AppModelID) t
             JOIN AppModels a ON a.ID=t.AppModelID
             WHERE t.secs > 0 ORDER BY t.secs DESC, a.ID",
            cols = crate::store::app_cols("a"),
            hours = crate::store::merged_hours("AND AppModelID <> 0")
        ))?;
        let apps = s
            .query_map(params![ds(start), de(end)], |r| Ok((row_app(r, 0)?, r.get::<_, i64>(8)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let browsers: Vec<BrowserUsage> = apps
            .into_iter()
            .filter(|(a, _)| is_browser_process(&a.name))
            .map(|(a, seconds)| BrowserUsage { name: a.name.clone(), app: Some(a), seconds })
            .collect();
        Ok(WebCoverage { browser_seconds: browsers.iter().map(|b| b.seconds).sum(), web_seconds, browsers })
    }

    /// Top `top` sites in range with a zero-filled daily series aligned to the range days.
    pub fn site_trends(&self, start: NaiveDate, end: NaiveDate, top: usize) -> Result<Vec<SiteTrend>> {
        let days = day_count(start, end);
        if days == 0 || top == 0 {
            return Ok(Vec::new());
        }
        let sites = self.site_usage(start, end, Some(top), 0)?;
        if sites.is_empty() {
            return Ok(Vec::new());
        }
        let ids = sites.iter().map(|s| s.site.id.to_string()).collect::<Vec<_>>().join(",");
        let mut series: HashMap<i64, Vec<i64>> = sites.iter().map(|s| (s.site.id, vec![0; days])).collect();
        {
            let c = self.conn();
            let mut s = c.prepare(&format!(
                "SELECT SiteId, LogTime, MIN(SUM(COALESCE(Duration,0)), 3600) FROM WebBrowseLogModels
                 WHERE LogTime>=?1 AND LogTime<=?2 AND SiteId IN ({ids}) GROUP BY SiteId, LogTime"
            ))?;
            let mut rows = s.query(params![ds(start), de(end)])?;
            // Rows come ordered by (SiteId, LogTime): up to 24 consecutive rows share a day, so
            // reuse the day index while the stored date prefix repeats (a year of top-26 sites is
            // ~13k rows; parsing each one dominated this query).
            let mut cached: Option<(String, Option<usize>)> = None;
            while let Some(r) = rows.next()? {
                let site: i64 = r.get(0)?;
                let t: String = r.get::<_, Option<String>>(1)?.unwrap_or_default();
                let secs: i64 = r.get::<_, Option<i64>>(2)?.unwrap_or_default();
                let prefix = t.get(..10).unwrap_or(&t);
                if cached.as_ref().is_none_or(|(p, _)| p != prefix) {
                    let i = parse_dt(&t).map(|dt| (dt.date() - start).num_days());
                    let i = i.and_then(|i| usize::try_from(i).ok()).filter(|&i| i < days);
                    cached = Some((prefix.to_string(), i));
                }
                if let (Some(v), Some((_, Some(i)))) = (series.get_mut(&site), &cached) {
                    v[*i] += secs;
                }
            }
        }
        Ok(sites
            .into_iter()
            .map(|s| SiteTrend { series: series.remove(&s.site.id).unwrap_or_default(), total: s.seconds, site: s.site })
            .collect())
    }

    /// Visit history newest first (see [`VISITS`]): one row per (page, clock hour) with > 0
    /// seconds, ordered by hour desc then page id desc (newer pages first), paged by
    /// `limit`/`offset`. Walks the covering time index in order, so a page costs
    /// O(offset + limit) rows; `total` is one extra index-only count.
    pub fn web_history(&self, start: NaiveDate, end: NaiveDate, limit: usize, offset: usize) -> Result<WebHistory> {
        let (a, b) = (ds(start), de(end));
        let c = self.conn();
        let total: i64 = c.query_row(
            "SELECT COUNT(*) FROM (SELECT 1 FROM WebBrowseLogModels WHERE LogTime>=?1 AND LogTime<=?2
               GROUP BY LogTime, UrlId HAVING SUM(COALESCE(Duration,0)) > 0)",
            params![a, b],
            |r| r.get(0),
        )?;
        if limit == 0 || offset as i64 >= total {
            return Ok(WebHistory { total, rows: Vec::new() });
        }
        let mut s = c.prepare(
            "SELECT v.LogTime, v.secs, u.Url, u.Title, v.site, s.Domain, s.Title, s.Alias, s.IconFile, u.IconFile,
                    s.CategoryID
             FROM (SELECT LogTime, UrlId, MAX(SiteId) site, SUM(COALESCE(Duration,0)) secs FROM WebBrowseLogModels
                   WHERE LogTime>=?1 AND LogTime<=?2
                   GROUP BY LogTime, UrlId HAVING SUM(COALESCE(Duration,0)) > 0
                   ORDER BY LogTime DESC, UrlId DESC LIMIT ?3 OFFSET ?4) v
             LEFT JOIN WebUrlModels u ON u.ID=v.UrlId
             LEFT JOIN WebSiteModels s ON s.ID=v.site
             ORDER BY v.LogTime DESC, v.UrlId DESC",
        )?;
        let txt = |r: &Row, i: usize| -> rusqlite::Result<String> { Ok(r.get::<_, Option<String>>(i)?.unwrap_or_default()) };
        let rows = s
            .query_map(params![a, b, limit as i64, offset as i64], |r| {
                let site_icon = txt(r, 8)?;
                Ok(HistoryRow {
                    log_time: txt(r, 0)?,
                    seconds: r.get::<_, Option<i64>>(1)?.unwrap_or_default(),
                    url: txt(r, 2)?,
                    title: txt(r, 3)?,
                    site_id: r.get::<_, Option<i64>>(4)?.unwrap_or_default(),
                    domain: txt(r, 5)?,
                    site_title: txt(r, 6)?,
                    site_alias: txt(r, 7)?,
                    icon_file: if site_icon.is_empty() { txt(r, 9)? } else { site_icon },
                    category_id: r.get::<_, Option<i64>>(10)?.unwrap_or_default(),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(WebHistory { total, rows })
    }

    /// `(SiteId, LogTime, seconds)` per site-hour for the given sites (site/time covering index).
    fn site_hour_rows(&self, start: NaiveDate, end: NaiveDate, ids: &[i64]) -> Result<Vec<(i64, String, i64)>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let ids = ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
        let c = self.conn();
        let mut s = c.prepare(&format!(
            "SELECT SiteId, LogTime, MIN(SUM(COALESCE(Duration,0)), 3600) FROM WebBrowseLogModels
             WHERE LogTime>=?1 AND LogTime<=?2 AND SiteId IN ({ids}) GROUP BY SiteId, LogTime"
        ))?;
        let v = s
            .query_map(params![ds(start), de(end)], |r| {
                Ok((r.get(0)?, r.get::<_, Option<String>>(1)?.unwrap_or_default(), r.get::<_, Option<i64>>(2)?.unwrap_or_default()))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    /// Top `top` sites by seconds in range, each with seconds per hour of day (24, zero-filled).
    pub fn site_hour_matrix(&self, start: NaiveDate, end: NaiveDate, top: usize) -> Result<Vec<SiteHours>> {
        if top == 0 || end < start {
            return Ok(Vec::new());
        }
        let sites = self.site_usage(start, end, Some(top), 0)?;
        let ids: Vec<i64> = sites.iter().map(|s| s.site.id).collect();
        let mut hours: HashMap<i64, Vec<i64>> = ids.iter().map(|&id| (id, vec![0; 24])).collect();
        for (site, t, secs) in self.site_hour_rows(start, end, &ids)? {
            if let (Some(v), Some(h)) = (hours.get_mut(&site), hour_of(&t)) {
                v[h] += secs;
            }
        }
        Ok(sites
            .into_iter()
            .map(|s| SiteHours { hours: hours.remove(&s.site.id).unwrap_or_default(), total: s.seconds, site: s.site })
            .collect())
    }

    /// Stream-graph data: top `top` sites plus "其他" per hour (range <= 2 days) or day bucket.
    pub fn web_daily_by_site(&self, start: NaiveDate, end: NaiveDate, top: usize) -> Result<SiteStream> {
        let days = day_count(start, end);
        let hourly = (1..=2).contains(&days);
        if days == 0 {
            return Ok(SiteStream { hourly, labels: Vec::new(), series: Vec::new(), totals: Vec::new() });
        }
        let labels: Vec<String> = if hourly {
            (0..days as i64 * 24).map(|h| fmt_dt(start.and_hms_opt(0, 0, 0).expect("midnight") + Duration::hours(h))).collect()
        } else {
            range_days(start, end).into_iter().map(ds).collect()
        };
        let n = labels.len();
        // Bucket index of a stored LogTime; the date prefix repeats for up to 24 consecutive rows,
        // so the parsed day offset is cached (parsing dominated the similar `site_trends`).
        let mut cached: Option<(String, Option<i64>)> = None;
        let mut index = |t: &str| -> Option<usize> {
            let prefix = t.get(..10).unwrap_or(t);
            if cached.as_ref().is_none_or(|(p, _)| p != prefix) {
                cached = Some((prefix.to_string(), parse_dt(t).map(|dt| (dt.date() - start).num_days())));
            }
            let day = cached.as_ref().and_then(|(_, d)| *d)?;
            let i = if hourly { day * 24 + hour_of(t)? as i64 } else { day };
            usize::try_from(i).ok().filter(|&i| i < n)
        };
        let mut totals = vec![0i64; n];
        {
            let c = self.conn();
            let mut s = c.prepare(crate::web::WEB_HOURS_CAPPED)?;
            let mut rows = s.query(params![ds(start), de(end)])?;
            while let Some(r) = rows.next()? {
                let t = r.get::<_, Option<String>>(0)?.unwrap_or_default();
                if let Some(i) = index(&t) {
                    totals[i] += r.get::<_, Option<i64>>(1)?.unwrap_or_default();
                }
            }
        }
        let sites = if top == 0 { Vec::new() } else { self.site_usage(start, end, Some(top), 0)? };
        let ids: Vec<i64> = sites.iter().map(|s| s.site.id).collect();
        let mut values: HashMap<i64, Vec<i64>> = ids.iter().map(|&id| (id, vec![0; n])).collect();
        for (site, t, secs) in self.site_hour_rows(start, end, &ids)? {
            if let (Some(i), Some(v)) = (index(&t), values.get_mut(&site)) {
                v[i] += secs;
            }
        }
        let mut series: Vec<SiteStreamSeries> = sites
            .into_iter()
            .map(|s| {
                let v = values.remove(&s.site.id).unwrap_or_default();
                let name = [&s.site.alias, &s.site.title, &s.site.domain]
                    .into_iter()
                    .find(|x| !x.trim().is_empty())
                    .cloned()
                    .unwrap_or_default();
                SiteStreamSeries { total: v.iter().sum(), values: v, name, site: Some(s.site) }
            })
            .collect();
        let other: Vec<i64> = (0..n).map(|i| (totals[i] - series.iter().map(|s| s.values[i]).sum::<i64>()).max(0)).collect();
        let other_total: i64 = other.iter().sum();
        if other_total > 0 {
            series.push(SiteStreamSeries { site: None, name: crate::i18n::tr("rs.other").into(), total: other_total, values: other });
        }
        Ok(SiteStream { hourly, labels, series, totals })
    }

    /// 168 cells (weekday × hour, Monday first), zero-filled browse seconds.
    pub fn web_punchcard(&self, start: NaiveDate, end: NaiveDate) -> Result<Vec<WebPunchCell>> {
        let mut out: Vec<WebPunchCell> = (0..7)
            .flat_map(|weekday| (0..24).map(move |hour| WebPunchCell { weekday, hour, seconds: 0 }))
            .collect();
        for (dt, secs, _) in self.web_hour_buckets(start, end)? {
            let i = dt.weekday().num_days_from_monday() as usize * 24 + dt.hour() as usize;
            out[i].seconds += secs;
        }
        Ok(out)
    }
}

/// Hour of day of a stored `yyyy-MM-dd HH:mm:ss` (or tolerated variant) date-time.
fn hour_of(t: &str) -> Option<usize> {
    t.get(11..13).and_then(|h| h.parse::<usize>().ok()).filter(|&h| h < 24).or_else(|| parse_dt(t).map(|dt| dt.hour() as usize))
}

/// Days of an inclusive range (helper for callers aligning [`SiteTrend::series`]).
pub fn range_days(start: NaiveDate, end: NaiveDate) -> Vec<NaiveDate> {
    (0..day_count(start, end) as i64).map(|i| start + Duration::days(i)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDateTime;

    fn dt(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").unwrap()
    }
    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    /// 2026-01-05 is a Monday.
    fn sample() -> Db {
        let db = Db::open_in_memory().unwrap();
        db.record_web_duration("https://github.com/a", "Repo A", 5400, dt("2026-01-05 10:30:00")).unwrap();
        db.record_web_duration("https://github.com/b", "Repo B", 60, dt("2026-01-05 10:40:00")).unwrap();
        db.record_web_duration("https://docs.rs/x", "X docs", 5, dt("2026-01-05 12:00:00")).unwrap();
        db.record_web_duration("https://docs.rs/x", "X docs", 20, dt("2026-01-07 23:10:00")).unwrap();
        db.record_web_duration("https://news.example.com/1", "News", 700, dt("2026-01-11 08:00:00")).unwrap();
        // Outside the default ranges used below.
        db.record_web_duration("https://github.com/a", "Repo A", 999, dt("2026-01-12 09:00:00")).unwrap();
        db
    }

    #[test]
    fn hours_are_zero_filled_and_aggregated() {
        let db = sample();
        let h = db.web_hours(d(2026, 1, 5), d(2026, 1, 11)).unwrap();
        assert_eq!(h.len(), 24);
        assert!(h.iter().enumerate().all(|(i, x)| x.hour as usize == i));
        assert_eq!(h[10], WebHour { hour: 10, visits: 2, seconds: 1860 });
        assert_eq!(h[11], WebHour { hour: 11, visits: 1, seconds: 3600 });
        assert_eq!(h[12].seconds, 5);
        assert_eq!(h[23].seconds, 20);
        assert_eq!(h[8], WebHour { hour: 8, visits: 1, seconds: 700 });
        assert_eq!(h[9].seconds, 0, "01-12 is out of range");
        let total: i64 = h.iter().map(|x| x.seconds).sum();
        assert_eq!(total, db.web_totals(d(2026, 1, 5), d(2026, 1, 11)).unwrap().0);
    }

    #[test]
    fn histogram_has_seven_fixed_buckets() {
        let db = sample();
        let b = db.web_duration_histogram(d(2026, 1, 5), d(2026, 1, 11)).unwrap();
        let labels: Vec<&str> = b.iter().map(|x| x.label.as_str()).collect();
        assert_eq!(labels, ["<10s", "10-30s", "30s-1m", "1-3m", "3-10m", "10-30m", ">=30m"]);
        assert_eq!(b[0].min_sec, 0);
        assert_eq!(b[6].max_sec, None);
        for w in b.windows(2) {
            assert_eq!(w[0].max_sec, Some(w[1].min_sec));
        }
        // Rows: 1800 (10:00), 3600 (11:00), 60, 5, 20, 700.
        let counts: Vec<i64> = b.iter().map(|x| x.count).collect();
        assert_eq!(counts, [1, 1, 0, 1, 0, 1, 2]);
        assert_eq!(b[6].seconds, 5400);
        assert_eq!(b[3].seconds, 60, "60s is in 1-3m (min inclusive)");
        assert_eq!(b[5].seconds, 700);
    }

    #[test]
    fn histogram_empty_range_is_zero_filled() {
        let db = Db::open_in_memory().unwrap();
        let b = db.web_duration_histogram(d(2026, 1, 5), d(2026, 1, 5)).unwrap();
        assert_eq!(b.len(), 7);
        assert!(b.iter().all(|x| x.count == 0 && x.seconds == 0));
    }

    #[test]
    fn top_pages_ranked_by_seconds() {
        let db = sample();
        db.set_web_icon("https://github.com/", "WebFavicons/gh.png").unwrap();
        let p = db.top_pages(d(2026, 1, 5), d(2026, 1, 11), 10).unwrap();
        assert_eq!(p.len(), 4);
        assert_eq!(p[0].url, "https://github.com/a");
        assert_eq!(p[0].title, "Repo A");
        assert_eq!(p[0].seconds, 5400);
        assert_eq!(p[0].visits, 2);
        assert_eq!(p[0].domain, "github.com");
        assert_eq!(p[0].site_icon, "WebFavicons/gh.png");
        assert_eq!(p[0].last_visit, "2026-01-05 11:00:00");
        assert_eq!(p[1].url, "https://news.example.com/1");
        let docs = p.iter().find(|x| x.url == "https://docs.rs/x").unwrap();
        assert_eq!((docs.seconds, docs.visits), (25, 2));
        assert_eq!(docs.last_visit, "2026-01-07 23:00:00");
        assert_eq!(docs.site_id, db.site_usage(d(2026, 1, 7), d(2026, 1, 7), None, 0).unwrap()[0].site.id);
        assert_eq!(db.top_pages(d(2026, 1, 5), d(2026, 1, 11), 2).unwrap().len(), 2);
        assert!(db.top_pages(d(2026, 2, 1), d(2026, 2, 2), 10).unwrap().is_empty());
    }

    #[test]
    fn coverage_counts_only_browsers() {
        let db = sample();
        for name in ["chrome", "MSEdge", "Code", "firefox"] {
            db.ensure_app(name, "", "", "").unwrap();
        }
        db.record_app_duration("chrome", 4000, dt("2026-01-05 10:00:00")).unwrap();
        db.record_app_duration("MSEdge", 600, dt("2026-01-06 09:00:00")).unwrap();
        db.record_app_duration("Code", 9000, dt("2026-01-05 13:00:00")).unwrap();
        db.record_app_duration("firefox", 300, dt("2026-01-20 09:00:00")).unwrap(); // out of range
        let cov = db.web_coverage(d(2026, 1, 5), d(2026, 1, 11)).unwrap();
        assert_eq!(cov.browser_seconds, 4600);
        assert_eq!(cov.web_seconds, 1800 + 3600 + 60 + 5 + 20 + 700);
        let names: Vec<&str> = cov.browsers.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["chrome", "MSEdge"]);
        assert_eq!(cov.browsers[0].seconds, 4000);
        assert_eq!(cov.browsers[0].app.as_ref().unwrap().name, "chrome");

        let empty = Db::open_in_memory().unwrap().web_coverage(d(2026, 1, 5), d(2026, 1, 5)).unwrap();
        assert_eq!(empty, WebCoverage { browser_seconds: 0, web_seconds: 0, browsers: vec![] });
    }

    /// Browser foreground time is read from hour rows; duplicate legacy rows of one
    /// browser-hour are merged and capped like everywhere else.
    #[test]
    fn coverage_caps_duplicate_browser_hour_rows() {
        let db = Db::open_in_memory().unwrap();
        db.ensure_app("chrome", "", "", "").unwrap();
        {
            let c = db.conn();
            for t in [3600, 325] {
                c.execute("INSERT INTO HoursLogModels (DataTime, Time, AppModelID) VALUES ('2026-01-05 20:00:00', ?1, 1)", [t]).unwrap();
            }
        }
        let cov = db.web_coverage(d(2026, 1, 5), d(2026, 1, 5)).unwrap();
        assert_eq!(cov.browser_seconds, 3600);
        assert_eq!(cov.browsers[0].seconds, 3600);
    }

    #[test]
    fn browser_name_matching() {
        assert!(is_browser_process("chrome"));
        assert!(is_browser_process("Chrome.EXE"));
        assert!(is_browser_process("360se"));
        assert!(is_browser_process(" Zen "));
        assert!(!is_browser_process("chromedriver"));
        assert!(!is_browser_process("explorer"));
        assert_eq!(BROWSER_PROCESSES.len(), 28);
    }

    #[test]
    fn site_trends_daily_series() {
        let db = sample();
        let t = db.site_trends(d(2026, 1, 5), d(2026, 1, 11), 2).unwrap();
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].site.domain, "github.com");
        assert_eq!(t[0].total, 5460);
        assert_eq!(t[0].series, vec![5460, 0, 0, 0, 0, 0, 0]);
        assert_eq!(t[1].site.domain, "news.example.com");
        assert_eq!(t[1].series, vec![0, 0, 0, 0, 0, 0, 700]);
        for x in &t {
            assert_eq!(x.series.len(), 7);
            assert_eq!(x.series.iter().sum::<i64>(), x.total);
        }
        let all = db.site_trends(d(2026, 1, 5), d(2026, 1, 11), 10).unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all[2].series, vec![5, 0, 20, 0, 0, 0, 0]);
        assert!(db.site_trends(d(2026, 1, 5), d(2026, 1, 11), 0).unwrap().is_empty());
        assert!(db.site_trends(d(2026, 1, 11), d(2026, 1, 5), 5).unwrap().is_empty());
        assert_eq!(range_days(d(2026, 1, 30), d(2026, 2, 2)).len(), 4);
    }

    #[test]
    fn punchcard_168_cells_monday_first() {
        let db = sample();
        let p = db.web_punchcard(d(2026, 1, 5), d(2026, 1, 11)).unwrap();
        assert_eq!(p.len(), 168);
        assert_eq!((p[0].weekday, p[0].hour), (0, 0));
        assert_eq!((p[167].weekday, p[167].hour), (6, 23));
        let at = |w: usize, h: usize| p[w * 24 + h].seconds;
        assert_eq!(at(0, 10), 1860); // Monday
        assert_eq!(at(0, 11), 3600);
        assert_eq!(at(2, 23), 20); // Wednesday
        assert_eq!(at(6, 8), 700); // Sunday
        assert_eq!(p.iter().map(|c| c.seconds).sum::<i64>(), 1860 + 3600 + 5 + 20 + 700);
    }

    /// Insert a raw browse-log row (legacy C# data may contain duplicate (UrlId, LogTime)
    /// rows from its racy find-or-insert, and 0-second rows).
    fn raw_row(db: &Db, url: &str, log_time: &str, dur: Option<i64>) {
        let c = db.conn();
        let (url_id, site_id): (i64, i64) = c
            .query_row(
                "SELECT u.ID, l.SiteId FROM WebUrlModels u JOIN WebBrowseLogModels l ON l.UrlId=u.ID
                 WHERE u.Url=?1 LIMIT 1",
                [url],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        c.execute(
            "INSERT INTO WebBrowseLogModels (UrlId, LogTime, Duration, SiteId) VALUES (?1,?2,?3,?4)",
            params![url_id, log_time, dur, site_id],
        )
        .unwrap();
    }

    #[test]
    fn duplicate_hour_rows_count_as_one_visit() {
        let db = Db::open_in_memory().unwrap();
        db.record_web_duration("https://a.com/x", "X", 20, dt("2026-01-05 10:05:00")).unwrap();
        raw_row(&db, "https://a.com/x", "2026-01-05 10:00:00", Some(25));
        let (s, e) = (d(2026, 1, 5), d(2026, 1, 5));
        let h = db.web_hours(s, e).unwrap();
        assert_eq!(h[10], WebHour { hour: 10, visits: 1, seconds: 45 });
        let p = db.top_pages(s, e, 10).unwrap();
        assert_eq!((p[0].visits, p[0].seconds), (1, 45));
        let b = db.web_duration_histogram(s, e).unwrap();
        let counts: Vec<i64> = b.iter().map(|x| x.count).collect();
        assert_eq!(counts, [0, 0, 1, 0, 0, 0, 0], "20s+25s in one url-hour is one 45s visit");
        assert_eq!(b[2].seconds, 45);
    }

    #[test]
    fn zero_and_null_duration_rows_are_not_visits() {
        let db = Db::open_in_memory().unwrap();
        db.record_web_duration("https://a.com/x", "X", 30, dt("2026-01-05 10:05:00")).unwrap();
        raw_row(&db, "https://a.com/x", "2026-01-05 11:00:00", Some(0));
        raw_row(&db, "https://a.com/x", "2026-01-05 12:00:00", None);
        let (s, e) = (d(2026, 1, 5), d(2026, 1, 5));
        let h = db.web_hours(s, e).unwrap();
        assert_eq!(h.iter().map(|x| x.visits).sum::<i64>(), 1);
        assert_eq!(h[11].visits, 0);
        assert_eq!(h[12].visits, 0);
        let b = db.web_duration_histogram(s, e).unwrap();
        assert_eq!(b.iter().map(|x| x.count).sum::<i64>(), 1);
        assert_eq!(b[0].count, 0, "0s/NULL rows must not inflate <10s");
        let p = db.top_pages(s, e, 10).unwrap();
        assert_eq!((p[0].visits, p[0].seconds), (1, 30));
        assert_eq!(p[0].last_visit, "2026-01-05 10:00:00", "0s rows are not a visit");
        // Seconds still agree with the KPI totals.
        assert_eq!(h.iter().map(|x| x.seconds).sum::<i64>(), db.web_totals(s, e).unwrap().0);
        assert!(db.site_trends(s, e, 5).unwrap()[0].series == vec![30]);
    }

    #[test]
    fn common_cn_browsers_recognised() {
        for n in ["360ChromeX.exe", "Quark", "SLBrowser", "Twinkstar", "whale", "UCBrowser"] {
            assert!(is_browser_process(n), "{n}");
        }
        assert!(!is_browser_process("msedgewebview2"));
    }

    #[test]
    fn serializes_camel_case() {
        let b = DurationBucket { label: "<10s".into(), min_sec: 0, max_sec: None, count: 1, seconds: 2 };
        let j = serde_json::to_value(&b).unwrap();
        assert_eq!(j["minSec"], 0);
        assert!(j["maxSec"].is_null());
        let p = TopPage {
            url: String::new(),
            title: String::new(),
            site_id: 1,
            domain: String::new(),
            site_icon: String::new(),
            seconds: 0,
            visits: 0,
            last_visit: String::new(),
        };
        let j = serde_json::to_value(&p).unwrap();
        for k in ["siteId", "siteIcon", "lastVisit"] {
            assert!(j.get(k).is_some(), "{k}");
        }
        let c = WebCoverage { browser_seconds: 1, web_seconds: 2, browsers: vec![] };
        let j = serde_json::to_value(&c).unwrap();
        assert!(j.get("browserSeconds").is_some() && j.get("webSeconds").is_some());
    }

    #[test]
    fn web_history_newest_first_merged_and_paged() {
        let db = sample();
        // Duplicate legacy row (merged into the 10:00 github/a visit) and a 0-second row (dropped).
        raw_row(&db, "https://github.com/a", "2026-01-05 10:00:00", Some(15));
        raw_row(&db, "https://docs.rs/x", "2026-01-06 09:00:00", Some(0));
        db.set_web_icon("https://github.com/", "WebFavicons/gh.png").unwrap();
        let (s, e) = (d(2026, 1, 5), d(2026, 1, 11));
        let h = db.web_history(s, e, 100, 0).unwrap();
        // Visits: news 01-11 08, docs 01-07 23, docs 01-05 12, github/a 11:00, github/a 10:00, github/b 10:00.
        assert_eq!(h.total, 6);
        let got: Vec<(&str, &str, i64)> = h.rows.iter().map(|r| (r.log_time.as_str(), r.url.as_str(), r.seconds)).collect();
        assert_eq!(
            got,
            [
                ("2026-01-11 08:00:00", "https://news.example.com/1", 700),
                ("2026-01-07 23:00:00", "https://docs.rs/x", 20),
                ("2026-01-05 12:00:00", "https://docs.rs/x", 5),
                ("2026-01-05 11:00:00", "https://github.com/a", 3600),
                ("2026-01-05 10:00:00", "https://github.com/b", 60),
                ("2026-01-05 10:00:00", "https://github.com/a", 1815),
            ]
        );
        let gh = &h.rows[3];
        assert_eq!((gh.title.as_str(), gh.domain.as_str()), ("Repo A", "github.com"));
        assert_eq!(gh.site_title, "Github");
        assert_eq!(gh.icon_file, "WebFavicons/gh.png");
        assert_eq!(gh.category_id, 0);
        assert_eq!(gh.site_id, h.rows[4].site_id);
        db.set_site_alias(gh.site_id, "GH").unwrap();
        db.set_site_category(&[gh.site_id], 3).unwrap();
        let p = db.web_history(s, e, 2, 3).unwrap();
        assert_eq!(p.total, 6);
        assert_eq!(p.rows.len(), 2);
        assert_eq!(p.rows[0], HistoryRow { site_alias: "GH".into(), category_id: 3, ..h.rows[3].clone() });
        assert_eq!(p.rows[1].url, "https://github.com/b");
        assert_eq!(db.web_history(s, e, 10, 6).unwrap(), WebHistory { total: 6, rows: vec![] });
        assert!(db.web_history(s, e, 0, 0).unwrap().rows.is_empty());
        let one = db.web_history(d(2026, 1, 12), d(2026, 1, 12), 10, 0).unwrap();
        assert_eq!((one.total, one.rows[0].seconds), (1, 999));
        assert_eq!(Db::open_in_memory().unwrap().web_history(s, e, 10, 0).unwrap().total, 0);
        // Seconds agree with the KPI totals.
        assert_eq!(h.rows.iter().map(|r| r.seconds).sum::<i64>(), db.web_totals(s, e).unwrap().0);
    }

    #[test]
    fn site_hour_matrix_top_sites() {
        let db = sample();
        let m = db.site_hour_matrix(d(2026, 1, 5), d(2026, 1, 11), 2).unwrap();
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].site.domain, "github.com");
        assert_eq!(m[0].hours.len(), 24);
        assert_eq!((m[0].hours[10], m[0].hours[11]), (1860, 3600));
        assert_eq!(m[0].hours.iter().sum::<i64>(), m[0].total);
        assert_eq!(m[1].site.domain, "news.example.com");
        assert_eq!(m[1].hours[8], 700);
        let all = db.site_hour_matrix(d(2026, 1, 5), d(2026, 1, 11), 10).unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!((all[2].hours[12], all[2].hours[23]), (5, 20));
        assert!(db.site_hour_matrix(d(2026, 1, 5), d(2026, 1, 11), 0).unwrap().is_empty());
        assert!(db.site_hour_matrix(d(2026, 1, 11), d(2026, 1, 5), 3).unwrap().is_empty());
        assert!(db.site_hour_matrix(d(2026, 2, 1), d(2026, 2, 2), 3).unwrap().is_empty());
    }

    #[test]
    fn daily_by_site_days_with_other() {
        let db = sample();
        let st = db.web_daily_by_site(d(2026, 1, 5), d(2026, 1, 11), 1).unwrap();
        assert!(!st.hourly);
        assert_eq!(st.labels.len(), 7);
        assert_eq!(st.labels[0], "2026-01-05 00:00:00");
        assert_eq!(st.labels[6], "2026-01-11 00:00:00");
        assert_eq!(st.totals, vec![5465, 0, 20, 0, 0, 0, 700]);
        assert_eq!(st.series.len(), 2);
        assert_eq!(st.series[0].name, "Github");
        assert_eq!(st.series[0].site.as_ref().unwrap().domain, "github.com");
        assert_eq!(st.series[0].values, vec![5460, 0, 0, 0, 0, 0, 0]);
        assert_eq!(st.series[0].total, 5460);
        assert_eq!(st.series[1].name, "其他");
        assert!(st.series[1].site.is_none());
        assert_eq!(st.series[1].values, vec![5, 0, 20, 0, 0, 0, 700]);
        for i in 0..7 {
            assert_eq!(st.series.iter().map(|s| s.values[i]).sum::<i64>(), st.totals[i]);
        }
        // All sites fit: no "其他".
        let all = db.web_daily_by_site(d(2026, 1, 5), d(2026, 1, 11), 10).unwrap();
        assert_eq!(all.series.len(), 3);
        assert!(all.series.iter().all(|s| s.site.is_some()));
        // top = 0: everything is "其他".
        let none = db.web_daily_by_site(d(2026, 1, 5), d(2026, 1, 11), 0).unwrap();
        assert_eq!(none.series.len(), 1);
        assert_eq!(none.series[0].values, none.totals);
        let empty = db.web_daily_by_site(d(2026, 1, 11), d(2026, 1, 5), 3).unwrap();
        assert!(empty.labels.is_empty() && empty.series.is_empty());
    }

    #[test]
    fn daily_by_site_hourly_for_short_ranges() {
        let db = sample();
        db.set_site_alias(db.site_usage(d(2026, 1, 5), d(2026, 1, 5), Some(1), 0).unwrap()[0].site.id, "GH").unwrap();
        let st = db.web_daily_by_site(d(2026, 1, 5), d(2026, 1, 5), 5).unwrap();
        assert!(st.hourly);
        assert_eq!(st.labels.len(), 24);
        assert_eq!(st.labels[10], "2026-01-05 10:00:00");
        assert_eq!(st.series[0].name, "GH");
        assert_eq!((st.series[0].values[10], st.series[0].values[11]), (1860, 3600));
        let two = db.web_daily_by_site(d(2026, 1, 6), d(2026, 1, 7), 5).unwrap();
        assert!(two.hourly);
        assert_eq!(two.labels.len(), 48);
        assert_eq!(two.labels[47], "2026-01-07 23:00:00");
        assert_eq!(two.totals[47], 20);
        assert_eq!(two.series.len(), 1);
        assert_eq!(two.series[0].values[47], 20);
        assert!(!db.web_daily_by_site(d(2026, 1, 5), d(2026, 1, 7), 5).unwrap().hourly);
    }

    #[test]
    fn new_types_serialize_camel_case() {
        let r = HistoryRow {
            log_time: String::new(),
            seconds: 1,
            url: String::new(),
            title: String::new(),
            site_id: 1,
            domain: String::new(),
            site_title: String::new(),
            site_alias: String::new(),
            icon_file: String::new(),
            category_id: 0,
        };
        let j = serde_json::to_value(&r).unwrap();
        for k in ["logTime", "siteId", "siteTitle", "siteAlias", "iconFile", "categoryId"] {
            assert!(j.get(k).is_some(), "{k}");
        }
        let st = SiteStream { hourly: true, labels: vec![], series: vec![], totals: vec![] };
        let j = serde_json::to_value(&st).unwrap();
        assert!(j.get("hourly").is_some() && j.get("totals").is_some());
    }

    /// Timing on a COPY of a real database: `TAI_REAL_DB=<copy> cargo test -p tai-core real_db_timing -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_db_timing() {
        let Ok(path) = std::env::var("TAI_REAL_DB") else { return };
        let db = Db::open(std::path::Path::new(&path)).unwrap();
        let time = |name: &str, f: &dyn Fn() -> usize| {
            let mut ms = Vec::new();
            let mut n = 0;
            for _ in 0..3 {
                let t = std::time::Instant::now();
                n = f();
                ms.push(t.elapsed().as_secs_f64() * 1000.0);
            }
            ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
            println!("{name:<36} {:>8.1} ms {n:>7}", ms[1]);
        };
        let (y0, y1, today) = (d(2026, 1, 1), d(2026, 12, 31), d(2026, 12, 14));
        let all = d(2020, 1, 1);
        time("history day p0", &|| db.web_history(today, today, 50, 0).unwrap().rows.len());
        time("history year p0", &|| db.web_history(y0, y1, 50, 0).unwrap().rows.len());
        time("history year p1000", &|| db.web_history(y0, y1, 50, 50_000).unwrap().rows.len());
        time("history all-time p0", &|| db.web_history(all, today, 50, 0).unwrap().rows.len());
        time("site_hour_matrix day top10", &|| db.site_hour_matrix(today, today, 10).unwrap().len());
        time("site_hour_matrix month top10", &|| db.site_hour_matrix(d(2026, 12, 1), y1, 10).unwrap().len());
        time("site_hour_matrix year top10", &|| db.site_hour_matrix(y0, y1, 10).unwrap().len());
        time("web_daily_by_site day top8", &|| db.web_daily_by_site(today, today, 8).unwrap().labels.len());
        time("web_daily_by_site month top8", &|| db.web_daily_by_site(d(2026, 12, 1), y1, 8).unwrap().labels.len());
        time("web_daily_by_site year top8", &|| db.web_daily_by_site(y0, y1, 8).unwrap().labels.len());
    }
}
