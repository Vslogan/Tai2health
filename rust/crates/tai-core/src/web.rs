//! Website statistics, ported from the C# `WebData` service.

use std::collections::HashMap;

use anyhow::Result;
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, Timelike};
use rusqlite::{params, Connection, OptionalExtension, Row, Transaction};

use crate::cleared::{Cleared, Writes};
use crate::db::{fmt_dt, parse_dt, Db};
use crate::ledger::{clear_ledger, id_csv, range_sql, Items};
use crate::models::*;
use crate::rules::{category_for, RuleKind};
use crate::store::{range_text, HOUR_CAP};
use crate::timeutil::{day_floor, hour_floor, split_hours};
use crate::url;

fn ds(d: NaiveDate) -> String {
    fmt_dt(d.and_hms_opt(0, 0, 0).expect("midnight"))
}
fn de(d: NaiveDate) -> String {
    fmt_dt(d.and_hms_opt(23, 59, 59).expect("eod"))
}

/// Browse seconds per clock hour in `?1..=?2`, all sites together capped at one hour (`secs`). The extension counts
/// one tab at a time, so more than an hour of browsing within one clock hour only comes from bad 1.x rows (#252:
/// "50 h of web in one day"); every total over the browse table goes through this.
pub(crate) const WEB_HOURS_CAPPED: &str = "SELECT LogTime, MIN(SUM(COALESCE(Duration,0)), 3600) AS secs FROM WebBrowseLogModels
     WHERE LogTime>=?1 AND LogTime<=?2 GROUP BY LogTime";

pub(crate) const SITE_COLS: &str = "s.ID, s.Title, s.Domain, s.Alias, s.CategoryID, s.IconFile, s.Duration";

pub(crate) fn row_site(r: &Row) -> rusqlite::Result<WebSite> {
    Ok(WebSite {
        id: r.get(0)?,
        title: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
        domain: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
        alias: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
        category_id: r.get::<_, Option<i64>>(4)?.unwrap_or_default(),
        icon_file: r.get::<_, Option<String>>(5)?.unwrap_or_default(),
        duration: r.get::<_, Option<i64>>(6)?.unwrap_or_default(),
    })
}

fn row_wcat(r: &Row) -> rusqlite::Result<WebCategory> {
    Ok(WebCategory {
        id: r.get(0)?,
        name: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
        icon_file: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
        color: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
    })
}

impl Db {
    /// Record `seconds` spent on `page_url` starting at `start`, split per clock hour. Leaves out what was cleared since
    /// ([`crate::cleared`]): an extension sends what it could not deliver once it is connected again.
    pub fn record_web_duration(&self, page_url: &str, title: &str, seconds: i64, start: NaiveDateTime) -> Result<()> {
        if page_url.is_empty() || seconds <= 0 {
            return Ok(());
        }
        let mut c = self.conn();
        let whose = Writes::Page { site: find_site(&c, &url::domain(page_url))?, url: find_url(&c, page_url)?.map(|u| u.0) };
        let parts = self.cleared.lock().keep(whose, start, seconds);
        if parts.is_empty() {
            return Ok(());
        }
        let tx = c.transaction()?;
        let site_id = get_or_create_site(&tx, page_url)?;
        let url_id = get_or_create_url(&tx, page_url, title)?;
        let mut added = 0;
        for (hour, secs) in parts.into_iter().flat_map(|(start, seconds)| split_hours(start, seconds)) {
            let key = fmt_dt(hour);
            let existing: Option<(i64, i64)> = tx
                .query_row(
                    "SELECT ID, Duration FROM WebBrowseLogModels WHERE UrlId=?1 AND LogTime=?2 ORDER BY ID LIMIT 1",
                    params![url_id, key],
                    |r| Ok((r.get(0)?, r.get::<_, Option<i64>>(1)?.unwrap_or(0))),
                )
                .optional()?;
            match existing {
                Some((id, dur)) => {
                    let new = (dur + secs).min(HOUR_CAP);
                    added += new - dur;
                    tx.execute("UPDATE WebBrowseLogModels SET Duration=?2 WHERE ID=?1", params![id, new])?;
                }
                None => {
                    let v = secs.min(HOUR_CAP);
                    added += v;
                    tx.execute(
                        "INSERT INTO WebBrowseLogModels (UrlId, LogTime, Duration, SiteId) VALUES (?1,?2,?3,?4)",
                        params![url_id, key, v, site_id],
                    )?;
                }
            }
        }
        tx.execute("UPDATE WebSiteModels SET Duration=COALESCE(Duration,0)+?2 WHERE ID=?1", params![site_id, added])?;
        tx.commit()?;
        drop(c);
        self.web_changed();
        Ok(())
    }

    /// Set the icon for a page, and for its site when the page is the site root or the site has none.
    pub fn set_web_icon(&self, page_url: &str, icon_file: &str) -> Result<()> {
        if icon_file.is_empty() {
            return Ok(());
        }
        let c = self.conn();
        // The only writer an import cannot stop: icons are downloaded on threads of their own.
        if self.is_importing() {
            return Ok(());
        }
        c.execute("UPDATE WebUrlModels SET IconFile=?2 WHERE Url=?1", params![page_url, icon_file])?;
        let domain = url::domain(page_url);
        if url::is_index_url(page_url) {
            c.execute("UPDATE WebSiteModels SET IconFile=?2 WHERE Domain=?1", params![domain, icon_file])?;
        } else {
            c.execute(
                "UPDATE WebSiteModels SET IconFile=?2 WHERE Domain=?1 AND (IconFile IS NULL OR IconFile='')",
                params![domain, icon_file],
            )?;
        }
        Ok(())
    }

    pub fn site_id_by_domain(&self, domain: &str) -> Result<Option<i64>> {
        find_site(&self.conn(), domain)
    }

    pub fn site_by_id(&self, id: i64) -> Result<Option<WebSite>> {
        let c = self.conn();
        Ok(c.query_row(&format!("SELECT {SITE_COLS} FROM WebSiteModels s WHERE s.ID=?1"), [id], row_site).optional()?)
    }

    pub fn all_sites(&self) -> Result<Vec<WebSite>> {
        let c = self.conn();
        let mut s = c.prepare(&format!("SELECT {SITE_COLS} FROM WebSiteModels s ORDER BY s.Duration DESC"))?;
        let v = s.query_map([], row_site)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    pub fn sites_by_category(&self, category_id: i64) -> Result<Vec<WebSite>> {
        let c = self.conn();
        let mut s = c.prepare(&format!("SELECT {SITE_COLS} FROM WebSiteModels s WHERE s.CategoryID=?1 ORDER BY s.ID"))?;
        let v = s.query_map([category_id], row_site)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    pub fn set_site_category(&self, site_ids: &[i64], category_id: i64) -> Result<()> {
        let mut c = self.conn();
        let tx = c.transaction()?;
        for id in site_ids {
            tx.execute("UPDATE WebSiteModels SET CategoryID=?2 WHERE ID=?1", params![id, category_id])?;
        }
        tx.commit()?;
        drop(c);
        self.web_changed();
        Ok(())
    }

    pub fn set_site_alias(&self, site_id: i64, alias: &str) -> Result<()> {
        self.conn().execute("UPDATE WebSiteModels SET Alias=?2 WHERE ID=?1", params![site_id, alias])?;
        Ok(())
    }

    pub fn web_categories(&self) -> Result<Vec<WebCategory>> {
        let c = self.conn();
        let mut s = c.prepare("SELECT ID, Name, IconFile, Color FROM WebSiteCategoryModels ORDER BY ID")?;
        let v = s.query_map([], row_wcat)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    /// [`Db::save_web_category`] for a new category without rules.
    pub fn create_web_category(&self, cat: &WebCategory) -> Result<i64> {
        Ok(self.save_web_category(&WebCategory { id: 0, ..cat.clone() }, None, &[])?.id)
    }

    pub fn delete_web_category(&self, id: i64) -> Result<()> {
        let mut c = self.conn();
        let tx = c.transaction()?;
        let moved = forget_web_category(&tx, id)?;
        let n = tx.execute("DELETE FROM WebSiteCategoryModels WHERE ID=?1", [id])?;
        tx.commit()?;
        log::info!("delete site category {id}: {n} deleted, {moved} site(s) moved to uncategorized");
        Ok(())
    }

    /// Sites with total seconds in a range, most visited first.
    pub fn site_usage(&self, start: NaiveDate, end: NaiveDate, take: Option<usize>, skip: usize) -> Result<Vec<SiteUsage>> {
        let c = self.conn();
        let mut s = c.prepare(&format!(
            // per (site, clock hour) capped at one hour first, like the catalogue (#252)
            "SELECT {SITE_COLS}, t.secs FROM (
               SELECT SiteId, SUM(h) secs FROM (
                 SELECT SiteId, MIN(SUM(COALESCE(Duration,0)), {HOUR_CAP}) h FROM WebBrowseLogModels
                 WHERE LogTime>=?1 AND LogTime<=?2 GROUP BY SiteId, LogTime)
               GROUP BY SiteId) t
             JOIN WebSiteModels s ON s.ID=t.SiteId ORDER BY t.secs DESC, s.ID LIMIT ?3 OFFSET ?4"
        ))?;
        let v = s
            .query_map(params![ds(start), de(end), take.map(|t| t as i64).unwrap_or(-1), skip as i64], |r| {
                Ok(SiteUsage::new(row_site(r)?, r.get(7)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    /// Sites visited during one clock hour.
    pub fn site_usage_in_hour(&self, hour: NaiveDateTime) -> Result<Vec<SiteUsage>> {
        let c = self.conn();
        let mut s = c.prepare(&format!(
            "SELECT {SITE_COLS}, t.secs FROM (
               SELECT SiteId, MIN(SUM(COALESCE(Duration,0)), {HOUR_CAP}) secs FROM WebBrowseLogModels WHERE LogTime=?1 GROUP BY SiteId) t
             JOIN WebSiteModels s ON s.ID=t.SiteId ORDER BY t.secs DESC, s.ID"
        ))?;
        let v = s
            .query_map([fmt_dt(hour_floor(hour))], |r| Ok(SiteUsage::new(row_site(r)?, r.get(7)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    /// `(total seconds, site count, page count)` in a range. Seconds are capped per clock hour across all sites
    /// ([`WEB_HOURS_CAPPED`]).
    pub fn web_totals(&self, start: NaiveDate, end: NaiveDate) -> Result<(i64, i64, i64)> {
        let v = self.conn().query_row(
            &format!(
                "SELECT (SELECT COALESCE(SUM(secs),0) FROM ({WEB_HOURS_CAPPED})), COUNT(DISTINCT SiteId), COUNT(DISTINCT UrlId)
                 FROM WebBrowseLogModels WHERE LogTime>=?1 AND LogTime<=?2"
            ),
            params![ds(start), de(end)],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        Ok(v)
    }

    /// Time series of browse seconds: hourly when `start == end`, else daily. Optional site filter. Each clock hour
    /// is capped at one hour: across all sites, or for the one site when filtered.
    pub fn web_series(&self, start: NaiveDate, end: NaiveDate, site_id: Option<i64>) -> Result<Vec<Bucket>> {
        let hourly = start == end;
        let c = self.conn();
        let mut map: HashMap<String, i64> = HashMap::new();
        let mut s = c.prepare(&format!(
            "SELECT LogTime, MIN(SUM(COALESCE(Duration,0)), {HOUR_CAP}) FROM WebBrowseLogModels
             WHERE LogTime>=?1 AND LogTime<=?2 AND (?3 = 0 OR SiteId = ?3) GROUP BY LogTime"
        ))?;
        let mut rows = s.query(params![ds(start), de(end), site_id.unwrap_or(0)])?;
        while let Some(r) = rows.next()? {
            let t: String = r.get(0)?;
            if let Some(dt) = parse_dt(&t) {
                let key = if hourly { fmt_dt(hour_floor(dt)) } else { fmt_dt(day_floor(dt)) };
                *map.entry(key).or_insert(0) += r.get::<_, i64>(1)?;
            }
        }
        Ok(fill_series(start, end, hourly, |k| *map.get(k).unwrap_or(&0)))
    }

    /// 12 monthly buckets of browse seconds for `year`. Optional site filter.
    pub fn web_monthly(&self, year: i32, site_id: Option<i64>) -> Result<Vec<Bucket>> {
        let (s, e) = crate::timeutil::year_range(year);
        let days = self.web_series(s, e, site_id)?;
        let mut m = [0i64; 12];
        for b in days {
            if let Some(dt) = parse_dt(&b.time) {
                m[dt.month0() as usize] += b.seconds;
            }
        }
        Ok((1..=12)
            .map(|i| Bucket { time: ds(NaiveDate::from_ymd_opt(year, i, 1).expect("m")), seconds: m[(i - 1) as usize] })
            .collect())
    }

    /// Stacked per-category browse seconds: hourly when `start == end`, else daily.
    pub fn web_category_series(&self, start: NaiveDate, end: NaiveDate) -> Result<Vec<CategoryBucket>> {
        let hourly = start == end;
        let c = self.conn();
        let keys = fill_series(start, end, hourly, |_| 0);
        // Bucket by position (hour of day / day offset) instead of a formatted-string map:
        // a year of real data yields ~14k (hour, category) rows.
        let mut slots: Vec<HashMap<i64, i64>> = vec![HashMap::new(); keys.len()];
        let mut s = c.prepare(
            // per (site, clock hour) capped at one hour first, like the catalogue and the category timeline
            "SELECT h.LogTime, COALESCE(s.CategoryID,0), SUM(h.secs) FROM
               (SELECT SiteId, LogTime, MIN(SUM(COALESCE(Duration,0)), 3600) AS secs FROM WebBrowseLogModels
                WHERE LogTime>=?1 AND LogTime<=?2 GROUP BY SiteId, LogTime) h
             JOIN WebSiteModels s ON s.ID=h.SiteId
             GROUP BY h.LogTime, s.CategoryID ORDER BY h.LogTime",
        )?;
        let mut rows = s.query(params![ds(start), de(end)])?;
        // Rows arrive grouped by LogTime (one per category), so parse each distinct time once.
        let mut last: Option<(String, Option<usize>)> = None;
        while let Some(r) = rows.next()? {
            let t: String = r.get(0)?;
            if last.as_ref().is_none_or(|(lt, _)| *lt != t) {
                let slot = parse_dt(&t).and_then(|dt| {
                    let i = if hourly { dt.hour() as i64 } else { (dt.date() - start).num_days() };
                    usize::try_from(i).ok().filter(|&i| i < slots.len())
                });
                last = Some((t, slot));
            }
            if let Some((_, Some(i))) = last {
                *slots[i].entry(r.get(1)?).or_insert(0) += r.get::<_, i64>(2)?;
            }
        }
        Ok(keys
            .into_iter()
            .zip(slots)
            .map(|(b, m)| CategoryBucket { values: m.into_iter().collect(), time: b.time })
            .collect())
    }

    pub fn web_category_totals(&self, start: NaiveDate, end: NaiveDate) -> Result<Vec<CategoryTotal>> {
        let c = self.conn();
        let mut s = c.prepare(
            // per (site, clock hour) capped at one hour first, like `web_category_series`
            "SELECT COALESCE(s.CategoryID,0), SUM(h.secs) FROM
               (SELECT SiteId, MIN(SUM(COALESCE(Duration,0)), 3600) AS secs FROM WebBrowseLogModels
                WHERE LogTime>=?1 AND LogTime<=?2 GROUP BY SiteId, LogTime) h
             JOIN WebSiteModels s ON s.ID=h.SiteId
             GROUP BY s.CategoryID ORDER BY 2 DESC, 1",
        )?;
        let v = s
            .query_map(params![ds(start), de(end)], |r| Ok(CategoryTotal { category_id: r.get(0)?, seconds: r.get(1)? }))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    /// Page visits of one site in a range, newest first.
    pub fn page_visits(&self, start: NaiveDate, end: NaiveDate, site_id: i64) -> Result<Vec<PageVisit>> {
        let c = self.conn();
        let mut s = c.prepare(
            "SELECT u.Url, u.Title, l.LogTime, l.Duration FROM WebBrowseLogModels l
             JOIN WebUrlModels u ON u.ID=l.UrlId
             WHERE l.SiteId=?1 AND l.LogTime>=?2 AND l.LogTime<=?3 ORDER BY l.LogTime DESC, l.Duration DESC",
        )?;
        let v = s
            .query_map(params![site_id, ds(start), de(end)], |r| {
                Ok(PageVisit {
                    url: r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                    title: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    log_time: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                    seconds: r.get::<_, Option<i64>>(3)?.unwrap_or_default(),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    /// What clearing a website in `r` would remove; with `group` as its page counts it, sub-domains included. Pass
    /// `site_ids` on to [`Db::clear_site`].
    pub fn site_clear_preview(&self, site_id: i64, group: bool, r: DateRange) -> Result<SiteClear> {
        let c = self.conn();
        let ids = if group { crate::detail::page_sites(self, &c, site_id)? } else { vec![site_id] };
        site_clear_counts(&c, &ids, r)
    }

    /// Delete the time of these websites in `r` and fix their totals. Returns what was removed.
    pub fn clear_site(&self, site_ids: &[i64], r: DateRange) -> Result<SiteClear> {
        self.clear_site_at(site_ids, r, chrono::Local::now().naive_local())
    }

    pub(crate) fn clear_site_at(&self, site_ids: &[i64], r: DateRange, now: NaiveDateTime) -> Result<SiteClear> {
        if site_ids.is_empty() {
            return Ok(SiteClear::default());
        }
        let mut c = self.conn();
        let tx = c.transaction()?;
        let ids = id_csv(site_ids);
        let cond = format!("SiteId IN ({ids}){}", range_sql("LogTime", r));
        let out = site_clear_counts(&tx, site_ids, r)?;
        let urls: Vec<i64> = {
            let mut s = tx.prepare(&format!("SELECT DISTINCT UrlId FROM WebBrowseLogModels WHERE {cond} AND UrlId IS NOT NULL"))?;
            let v = s.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
            v
        };
        let n = tx.execute(&format!("DELETE FROM WebBrowseLogModels WHERE {cond}"), [])?;
        clear_ledger(&tx, Items::Urls(&urls), r)?;
        tx.execute(
            &format!(
                "UPDATE WebSiteModels SET Duration=(SELECT COALESCE(SUM(Duration),0) FROM WebBrowseLogModels WHERE SiteId=WebSiteModels.ID) WHERE ID IN ({ids})"
            ),
            [],
        )?;
        tx.commit()?;
        self.cleared.lock().add(Cleared::Sites(site_ids.iter().copied().collect()), r, now);
        drop(c);
        log::info!("clear site(s) {ids}, {}: {n} browse row(s) deleted", range_text(r));
        self.web_deleted();
        Ok(out)
    }

    /// Rows for web export: `(log time, title, url, seconds)`.
    pub fn web_export_rows(&self, start: NaiveDate, end: NaiveDate) -> Result<Vec<(String, String, String, i64)>> {
        let c = self.conn();
        let mut s = c.prepare(
            "SELECT l.LogTime, u.Title, u.Url, MIN(l.Duration, 3600) FROM WebBrowseLogModels l JOIN WebUrlModels u ON u.ID=l.UrlId
             WHERE l.LogTime>=?1 AND l.LogTime<=?2 ORDER BY l.LogTime",
        )?;
        let v = s
            .query_map(params![ds(start), de(end)], |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                    r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                    r.get::<_, Option<i64>>(3)?.unwrap_or_default(),
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    /// `(yyyy-MM-dd, site id, seconds)` per site and day, each clock hour capped like [`Db::site_usage`].
    pub(crate) fn site_day_rows(&self, start: NaiveDate, end: NaiveDate) -> Result<Vec<(String, i64, i64)>> {
        let c = self.conn();
        let mut s = c.prepare(&format!(
            "SELECT substr(LogTime,1,10) d, SiteId, SUM(h) secs FROM (
               SELECT SiteId, LogTime, MIN(SUM(COALESCE(Duration,0)), {HOUR_CAP}) h FROM WebBrowseLogModels
               WHERE LogTime>=?1 AND LogTime<=?2 GROUP BY SiteId, LogTime)
             GROUP BY d, SiteId HAVING secs > 0 ORDER BY d, secs DESC, SiteId"
        ))?;
        let v = s
            .query_map(params![ds(start), de(end)], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }
}

/// Nothing belongs to the website category `id` any more. Returns the number of websites it had.
pub(crate) fn forget_web_category(tx: &Connection, id: i64) -> Result<usize> {
    let sites = tx.execute("UPDATE WebSiteModels SET CategoryID=0 WHERE CategoryID=?1", [id])?;
    tx.execute("DELETE FROM CategoryRuleModels WHERE Kind='site' AND CategoryID=?1", [id])?;
    Ok(sites)
}

fn fill_series(start: NaiveDate, end: NaiveDate, hourly: bool, get: impl Fn(&str) -> i64) -> Vec<Bucket> {
    let mut out = Vec::new();
    if hourly {
        for h in 0..24 {
            let k = fmt_dt(start.and_hms_opt(h, 0, 0).expect("h"));
            out.push(Bucket { seconds: get(&k), time: k });
        }
    } else {
        let mut d = start;
        while d <= end {
            let k = ds(d);
            out.push(Bucket { seconds: get(&k), time: k });
            d += Duration::days(1);
        }
    }
    out
}

pub(crate) fn find_site(c: &Connection, domain: &str) -> Result<Option<i64>> {
    Ok(c.query_row("SELECT ID FROM WebSiteModels WHERE Domain=?1 ORDER BY ID LIMIT 1", [domain], |r| r.get(0)).optional()?)
}

/// `(id, title)` of a page.
fn find_url(c: &Connection, page_url: &str) -> Result<Option<(i64, String)>> {
    Ok(c.query_row("SELECT ID, Title FROM WebUrlModels WHERE Url=?1 ORDER BY ID LIMIT 1", [page_url], |r| {
        Ok((r.get(0)?, r.get::<_, Option<String>>(1)?.unwrap_or_default()))
    })
    .optional()?)
}

/// The time of these websites in `r` as the page of the first one counts it: together at most an hour per clock hour.
fn site_clear_counts(c: &Connection, site_ids: &[i64], r: DateRange) -> Result<SiteClear> {
    let Some(first) = site_ids.first() else { return Ok(SiteClear::default()) };
    let cond = format!("SiteId IN ({}){}", id_csv(site_ids), range_sql("LogTime", r));
    let seconds = c.query_row(
        &format!(
            "SELECT COALESCE(SUM(x),0) FROM (SELECT MIN(SUM(COALESCE(Duration,0)), {HOUR_CAP}) x FROM WebBrowseLogModels WHERE {cond} GROUP BY LogTime)"
        ),
        [],
        |r| r.get(0),
    )?;
    let subdomains = c.query_row(
        &format!("SELECT COUNT(DISTINCT SiteId) FROM WebBrowseLogModels WHERE {cond} AND Duration>0 AND SiteId<>{first}"),
        [],
        |r| r.get(0),
    )?;
    Ok(SiteClear { seconds, site_ids: site_ids.to_vec(), subdomains })
}

fn get_or_create_site(tx: &Transaction, page_url: &str) -> Result<i64> {
    let domain = url::domain(page_url);
    if let Some(id) = find_site(tx, &domain)? {
        return Ok(id);
    }
    let id = insert_site(tx, &domain, category_for(tx, RuleKind::Site, &domain, ""))?;
    crate::site_share::inherit(tx, id, &domain)?;
    Ok(id)
}

pub(crate) fn insert_site(c: &Connection, domain: &str, category: i64) -> Result<i64> {
    c.execute(
        "INSERT INTO WebSiteModels (Title, Domain, Alias, CategoryID, IconFile, Duration) VALUES (?1,?2,'',?3,'',0)",
        params![url::site_name(domain), domain, category],
    )?;
    Ok(c.last_insert_rowid())
}

fn get_or_create_url(tx: &Transaction, page_url: &str, title: &str) -> Result<i64> {
    if let Some((id, old_title)) = find_url(tx, page_url)? {
        if !title.is_empty() && title != old_title {
            tx.execute("UPDATE WebUrlModels SET Title=?2 WHERE ID=?1", params![id, title])?;
        }
        return Ok(id);
    }
    tx.execute("INSERT INTO WebUrlModels (Title, Url, IconFile) VALUES (?1,?2,'')", params![title, page_url])?;
    Ok(tx.last_insert_rowid())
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

    #[test]
    fn records_and_aggregates_web_time() {
        let db = Db::open_in_memory().unwrap();
        db.record_web_duration("https://github.com/a", "A", 5400, dt("2026-01-05 10:30:00")).unwrap();
        db.record_web_duration("https://github.com/b", "B", 60, dt("2026-01-05 10:40:00")).unwrap();
        db.record_web_duration("https://docs.rs/x", "X", 30, dt("2026-01-05 12:00:00")).unwrap();
        let (total, sites, pages) = db.web_totals(d(2026, 1, 5), d(2026, 1, 5)).unwrap();
        assert_eq!((total, sites, pages), (5490, 2, 3));
        let top = db.site_usage(d(2026, 1, 5), d(2026, 1, 5), Some(1), 0).unwrap();
        assert_eq!(top[0].site.domain, "github.com");
        assert_eq!(top[0].site.title, "Github");
        assert_eq!(top[0].seconds, 5460);
        let series = db.web_series(d(2026, 1, 5), d(2026, 1, 5), None).unwrap();
        assert_eq!(series[10].seconds, 1860);
        assert_eq!(series[11].seconds, 3600);
        let visits = db.page_visits(d(2026, 1, 5), d(2026, 1, 5), top[0].site.id).unwrap();
        assert_eq!(visits.len(), 3);
    }

    /// #252: 1.x rows can add up to more than an hour in one clock hour (duplicate rows, several tabs counted at
    /// once); totals, series and coverage cap every clock hour at 3600 s across all sites.
    #[test]
    fn web_reads_cap_each_hour() {
        let db = Db::open_in_memory().unwrap();
        db.record_web_duration("https://a.com/", "A", 60, dt("2026-01-05 10:00:00")).unwrap();
        db.record_web_duration("https://b.com/", "B", 60, dt("2026-01-05 10:00:00")).unwrap();
        db.record_web_duration("https://b.com/", "B", 600, dt("2026-01-05 12:00:00")).unwrap();
        // anomalous 1.x rows: 25 hours each with 2 sites x 3600 s = 50 h of "browsing" (10:00 gets 2 more rows)
        {
            let c = db.conn();
            for h in 0..24 {
                for site in [1, 2] {
                    c.execute(
                        "INSERT INTO WebBrowseLogModels (UrlId, LogTime, Duration, SiteId) VALUES (?1, ?2, 3600, ?1)",
                        params![site, format!("2026-01-06 {h:02}:00:00")],
                    )
                    .unwrap();
                }
            }
            for site in [1, 2] {
                c.execute("INSERT INTO WebBrowseLogModels (UrlId, LogTime, Duration, SiteId) VALUES (?1, '2026-01-05 10:00:00', 3600, ?1)", [site])
                    .unwrap();
            }
        }
        let (d5, d6) = (d(2026, 1, 5), d(2026, 1, 6));
        assert_eq!(db.web_totals(d6, d6).unwrap(), (24 * 3600, 2, 2), "48 h of rows read as 24 h");
        assert_eq!(db.web_totals(d5, d5).unwrap().0, 3600 + 600);
        assert_eq!(db.web_totals(d5, d6).unwrap().0, 25 * 3600 + 600);
        let hours = db.web_series(d5, d5, None).unwrap();
        assert_eq!((hours[10].seconds, hours[12].seconds), (3600, 600));
        let days = db.web_series(d5, d6, None).unwrap();
        assert_eq!(days.iter().map(|b| b.seconds).collect::<Vec<_>>(), [4200, 24 * 3600]);
        // per site: each (site, hour) capped
        let b = db.web_series(d5, d6, Some(2)).unwrap();
        assert_eq!(b.iter().map(|b| b.seconds).collect::<Vec<_>>(), [3600 + 600, 24 * 3600]);
        assert_eq!(db.web_coverage(d6, d6).unwrap().web_seconds, 24 * 3600);
        let h = db.web_hours(d6, d6).unwrap();
        assert!(h.iter().all(|x| x.seconds == 3600), "{h:?}");
        assert_eq!(db.web_daily_by_site(d6, d6, 1).unwrap().totals.iter().sum::<i64>(), 24 * 3600);
        assert_eq!(db.web_category_totals(d6, d6).unwrap().iter().map(|t| t.seconds).sum::<i64>(), 48 * 3600, "per site-hour cap only");
        let top = db.site_usage(d5, d5, None, 0).unwrap();
        assert_eq!(top.iter().map(|s| s.seconds).collect::<Vec<_>>(), [3600 + 600, 3600], "per site-hour cap");
        assert_eq!(db.site_usage_in_hour(dt("2026-01-05 10:00:00")).unwrap()[0].seconds, 3600);
        // the overview heat card: the same per site-hour cap as the hour popover
        let tops = db.hour_tops("site", d5, d5, "day").unwrap();
        let cell = tops.rows[0].hours[10].as_ref().unwrap();
        assert_eq!((cell.seconds, cell.total), (3600, 7200), "{cell:?}");
    }

    /// Sites tied on seconds keep a stable order (by id) so top-N lists, trends and
    /// take/skip pages agree with each other (seen on real data: two sites with 3347 s).
    #[test]
    fn site_ranking_ties_break_by_id() {
        let db = Db::open_in_memory().unwrap();
        for u in ["https://c.com/", "https://a.com/", "https://b.com/"] {
            db.record_web_duration(u, "", 100, dt("2026-01-05 10:00:00")).unwrap();
        }
        let ids: Vec<i64> = db.site_usage(d(2026, 1, 5), d(2026, 1, 5), None, 0).unwrap().iter().map(|s| s.site.id).collect();
        assert_eq!(ids, [1, 2, 3]);
        assert_eq!(db.site_usage(d(2026, 1, 5), d(2026, 1, 5), Some(1), 2).unwrap()[0].site.id, 3);
        let hour: Vec<i64> = db.site_usage_in_hour(dt("2026-01-05 10:00:00")).unwrap().iter().map(|s| s.site.id).collect();
        assert_eq!(hour, [1, 2, 3]);
    }

    #[test]
    fn web_category_delete_resets_sites() {
        let db = Db::open_in_memory().unwrap();
        db.record_web_duration("https://github.com/a", "A", 10, dt("2026-01-05 10:30:00")).unwrap();
        let cat = db.create_web_category(&WebCategory { name: "Dev".into(), ..Default::default() }).unwrap();
        db.set_site_category(&[1], cat).unwrap();
        assert_eq!(db.sites_by_category(cat).unwrap().len(), 1);
        db.delete_web_category(cat).unwrap();
        assert_eq!(db.site_by_id(1).unwrap().unwrap().category_id, 0);
    }
}
