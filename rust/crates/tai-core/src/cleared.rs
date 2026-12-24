//! Time the user cleared must not come back.
//!
//! A record can reach the database after the clear although it is older: the tracker still holds the session of the app
//! in front, and a browser extension sends what it could not deliver once it is connected again. Every clear therefore
//! leaves a mark, and the recording functions write only what lies outside of the marks. The marks are kept in memory:
//! after a restart nothing old is waiting any more, except in an extension that was offline all the time.

use std::collections::HashSet;

use chrono::{Duration, NaiveDate, NaiveDateTime};

use crate::models::DateRange;

/// What a clear was about.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Cleared {
    All,
    Apps(HashSet<i64>),
    /// The window titles of one app, or all of them (None). The time of the app stays.
    Titles(Option<i64>),
    Sites(HashSet<i64>),
    Urls(HashSet<i64>),
}

/// Whose time is written. A website or page that is new has no id yet.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Writes {
    App(i64),
    /// Window titles of an app.
    Titles(i64),
    Page { site: Option<i64>, url: Option<i64> },
}

#[derive(Debug, Clone)]
struct Mark {
    what: Cleared,
    /// First cleared second and the one after the last; the last is never later than the clear itself.
    lo: NaiveDateTime,
    hi: NaiveDateTime,
}

impl Mark {
    fn covers(&self, w: Writes) -> bool {
        match (&self.what, w) {
            (Cleared::All, _) => true,
            (Cleared::Apps(ids), Writes::App(id) | Writes::Titles(id)) => ids.contains(&id),
            (Cleared::Titles(app), Writes::Titles(id)) => app.is_none_or(|a| a == id),
            (Cleared::Sites(ids), Writes::Page { site: Some(id), .. }) => ids.contains(&id),
            (Cleared::Urls(ids), Writes::Page { url: Some(id), .. }) => ids.contains(&id),
            _ => false,
        }
    }
}

/// The oldest marks go first: what they are for arrives soon or never.
const MAX_MARKS: usize = 200;

#[derive(Debug, Default)]
pub(crate) struct Marks(Vec<Mark>);

impl Marks {
    /// `what` was cleared in `r` at `now`.
    pub fn add(&mut self, what: Cleared, r: DateRange, now: NaiveDateTime) {
        let midnight = |d: NaiveDate| d.and_hms_opt(0, 0, 0).expect("midnight");
        let (lo, hi) = match r {
            None => (NaiveDateTime::MIN, now),
            Some((a, b)) => (midnight(a), b.succ_opt().map_or(now, |d| midnight(d).min(now))),
        };
        if lo >= hi {
            return;
        }
        if self.0.len() >= MAX_MARKS {
            self.0.remove(0);
        }
        self.0.push(Mark { what, lo, hi });
    }

    /// The content was replaced: the ids mean something else now.
    pub fn forget(&mut self) {
        self.0.clear();
    }

    /// The app `from` was merged into `to`: what was cleared of it must not come back there.
    pub fn moved(&mut self, from: i64, to: i64) {
        for m in &mut self.0 {
            match &mut m.what {
                Cleared::Apps(ids) if ids.contains(&from) => {
                    ids.remove(&from);
                    ids.insert(to);
                }
                Cleared::Titles(Some(id)) if *id == from => *id = to,
                _ => {}
            }
        }
    }

    /// The parts of `[start, start + seconds)` nobody cleared, in order.
    pub fn keep(&self, w: Writes, start: NaiveDateTime, seconds: i64) -> Vec<(NaiveDateTime, i64)> {
        let mut parts = vec![(start, start + Duration::seconds(seconds.max(0)))];
        for m in self.0.iter().filter(|m| m.covers(w)) {
            parts = parts.into_iter().flat_map(|(a, b)| [(a, b.min(m.lo)), (a.max(m.hi), b)]).filter(|(a, b)| a < b).collect();
        }
        parts.into_iter().map(|(a, b)| (a, (b - a).num_seconds())).filter(|p| p.1 > 0).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::db::{parse_dt, Db};
    use crate::filter::Filter;
    use crate::models::{AppClear, ClearScope};

    fn at(s: &str) -> NaiveDateTime {
        parse_dt(&format!("2026-01-{s}")).unwrap()
    }

    fn day(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 1, d).unwrap()
    }

    fn one(d: u32) -> DateRange {
        Some((day(d), day(d)))
    }

    fn q(db: &Db, sql: &str) -> i64 {
        db.conn().query_row(sql, [], |r| r.get::<_, Option<i64>>(0)).unwrap().unwrap_or(0)
    }

    fn with_app() -> Db {
        let db = Db::open_in_memory().unwrap();
        db.ensure_app("code", "", "", "").unwrap();
        db
    }

    fn day_secs(db: &Db, d: u32) -> i64 {
        db.app_day_seconds(1, day(d)).unwrap()
    }

    #[test]
    fn parts_around_the_marks() {
        let mut m = Marks::default();
        let app = Writes::App(1);
        assert_eq!(m.keep(app, at("05 10:00:00"), 60), [(at("05 10:00:00"), 60)]);
        m.add(Cleared::Apps([1].into()), one(5), at("20 09:00:00"));
        assert_eq!(m.keep(app, at("04 23:00:00"), 26 * 3600), [(at("04 23:00:00"), 3600), (at("06 00:00:00"), 3600)], "a gap in the middle");
        assert!(m.keep(app, at("05 10:00:00"), 60).is_empty());
        assert_eq!(m.keep(Writes::App(2), at("05 10:00:00"), 60).len(), 1, "another app");
        assert_eq!(m.keep(Writes::Page { site: Some(1), url: Some(1) }, at("05 10:00:00"), 60).len(), 1, "a website with the same id");
        // titles go with their app, the app does not go with its titles
        assert!(m.keep(Writes::Titles(1), at("05 10:00:00"), 60).is_empty());
        m.add(Cleared::Titles(Some(2)), None, at("20 09:00:00"));
        assert!(m.keep(Writes::Titles(2), at("06 10:00:00"), 60).is_empty() && m.keep(Writes::App(2), at("06 10:00:00"), 60).len() == 1);
        assert_eq!(m.keep(Writes::Titles(3), at("06 10:00:00"), 60).len(), 1);
        m.add(Cleared::Titles(None), None, at("20 09:00:00"));
        assert!(m.keep(Writes::Titles(3), at("06 10:00:00"), 60).is_empty());
        // a range after now marks nothing
        let mut m = Marks::default();
        m.add(Cleared::All, one(6), at("05 10:00:00"));
        assert_eq!(m.keep(app, at("06 10:00:00"), 60).len(), 1);
        for i in 0..MAX_MARKS as i64 + 5 {
            m.add(Cleared::Apps([i].into()), None, at("05 10:00:00"));
        }
        assert_eq!(m.0.len(), MAX_MARKS);
        assert_eq!(m.keep(Writes::App(0), at("05 09:00:00"), 60).len(), 1, "the oldest is gone");
    }

    #[test]
    fn clears_one_app_in_one_day() {
        let db = with_app();
        db.record_app_duration("code", 3600, at("04 23:30:00")).unwrap();
        db.record_app_duration("code", 600, at("05 10:00:00")).unwrap();
        db.record_app_duration("code", 300, at("06 10:00:00")).unwrap();
        db.record_link_duration("code", 120, at("05 11:00:00")).unwrap();
        let want = AppClear { seconds: 2400, link_seconds: 120, days: 1 };
        assert_eq!(db.app_clear_preview(1, one(5)).unwrap(), want);
        assert_eq!(db.clear_app(1, one(5)).unwrap(), want);
        assert_eq!((day_secs(&db, 4), day_secs(&db, 5), day_secs(&db, 6)), (1800, 0, 300));
        assert_eq!(q(&db, "SELECT TotalTime FROM AppModels"), 2100);
        assert_eq!(db.clear_app(1, one(5)).unwrap(), AppClear::default());
        assert_eq!(db.app_clear_preview(1, None).unwrap(), AppClear { seconds: 2100, link_seconds: 0, days: 2 });
    }

    /// 1.x left duplicate day rows: the dialog says what the page says, and all of them go.
    #[test]
    fn duplicate_days_count_like_on_the_page() {
        let db = with_app();
        db.conn()
            .execute_batch("INSERT INTO DailyLogModels (Date, Time, AppModelID) VALUES ('2026-01-05 00:00:00',86400,1),('2026-01-05 00:00:00',3600,1)")
            .unwrap();
        assert_eq!(db.app_clear_preview(1, one(5)).unwrap().seconds, 86_400);
        assert_eq!(db.clear_app(1, one(5)).unwrap().seconds, 86_400);
        assert_eq!(q(&db, "SELECT COUNT(*) FROM DailyLogModels"), 0);
    }

    /// The app is still in front when its day is cleared: only the time after the clear counts.
    #[test]
    fn the_running_session_is_cut_at_the_clear() {
        let db = with_app();
        db.clear_app_at(1, one(5), at("05 10:05:00")).unwrap();
        assert!(db.record_app_duration("code", 60, at("05 10:04:20")).unwrap());
        db.record_link_duration("code", 60, at("05 10:04:20")).unwrap();
        assert_eq!(day_secs(&db, 5), 20);
        assert_eq!(q(&db, "SELECT SUM(Time) FROM HoursLogModels"), 20);
        assert_eq!(q(&db, "SELECT SUM(Time) FROM LinkLogModels"), 20);
        assert_eq!(q(&db, "SELECT TotalTime FROM AppModels"), 20);
    }

    #[test]
    fn a_session_over_midnight_keeps_the_day_before() {
        let db = with_app();
        db.clear_range_at(day(5), day(5), at("05 09:00:00")).unwrap();
        db.record_app_duration("code", 1200, at("04 23:50:00")).unwrap();
        assert_eq!((day_secs(&db, 4), day_secs(&db, 5)), (600, 0));
    }

    /// An extension was offline and sends old records after the clear.
    #[test]
    fn late_website_records_stay_away() {
        let db = Db::open_in_memory().unwrap();
        db.record_web_duration("https://a.com/x", "", 300, at("05 08:00:00")).unwrap();
        db.clear_site_at(&[1], None, at("05 09:00:00")).unwrap();
        db.record_web_duration("https://a.com/new", "", 60, at("05 08:30:00")).unwrap();
        assert_eq!(q(&db, "SELECT COUNT(*) FROM WebBrowseLogModels"), 0);
        assert_eq!(q(&db, "SELECT COUNT(*) FROM WebUrlModels"), 1, "no page is created for nothing");
        assert_eq!(q(&db, "SELECT Duration FROM WebSiteModels"), 0);
        db.record_web_duration("https://a.com/x", "", 60, at("05 08:59:30")).unwrap();
        assert_eq!(q(&db, "SELECT Duration FROM WebSiteModels"), 30);
        // everything was cleared: a website that was not known then is not created either
        db.clear_range_at(day(1), day(5), at("05 12:00:00")).unwrap();
        db.record_web_duration("https://b.com/", "", 60, at("05 11:00:00")).unwrap();
        assert_eq!(q(&db, "SELECT COUNT(*) FROM WebSiteModels"), 1);
        db.record_web_duration("https://b.com/", "", 60, at("05 12:00:00")).unwrap();
        assert_eq!(q(&db, "SELECT COUNT(*) FROM WebSiteModels"), 2);
    }

    #[test]
    fn late_records_of_ignored_ones_stay_away() {
        let db = with_app();
        db.record_app_duration("code", 60, at("05 08:00:00")).unwrap();
        db.record_web_duration("https://a.com/x", "", 60, at("05 08:00:00")).unwrap();
        let mut c = Config::default();
        c.behavior.ignore_process_list = vec!["code".into()];
        c.behavior.ignore_url_list = vec!["a.com".into()];
        db.clear_ignored_at(&Filter::new(&c.behavior), at("05 09:00:00")).unwrap();
        db.record_app_duration("code", 60, at("05 08:10:00")).unwrap();
        db.record_web_duration("https://a.com/x", "", 60, at("05 08:10:00")).unwrap();
        assert_eq!(q(&db, "SELECT COUNT(*) FROM HoursLogModels") + q(&db, "SELECT COUNT(*) FROM WebBrowseLogModels"), 0);
        // replaced content: the ids belong to others
        db.replace_with_empty().unwrap();
        db.ensure_app("other", "", "", "").unwrap();
        db.record_app_duration("other", 60, at("05 08:10:00")).unwrap();
        assert_eq!(q(&db, "SELECT COUNT(*) FROM HoursLogModels"), 1);
    }

    /// The page of a main domain counts its sub-domains, each clock hour at most once.
    #[test]
    fn a_website_with_its_subdomains() {
        let db = Db::open_in_memory().unwrap();
        for (url, secs, t) in [
            ("https://b.com/", 3000, "05 10:00:00"),
            ("https://t.b.com/", 1200, "05 10:00:00"),
            ("https://b.com/", 600, "05 12:00:00"),
            ("https://t.b.com/", 50, "06 12:00:00"),
            ("https://old.b.com/", 70, "04 12:00:00"),
            ("https://c.com/", 80, "05 10:00:00"),
        ] {
            db.record_web_duration(url, "", secs, at(t)).unwrap();
        }
        let p = db.site_clear_preview(1, true, one(5)).unwrap();
        assert_eq!((p.seconds, p.subdomains, p.site_ids[0], p.site_ids.len()), (4200, 1, 1, 3));
        let alone = db.site_clear_preview(1, false, one(5)).unwrap();
        assert_eq!((alone.seconds, alone.site_ids.as_slice(), alone.subdomains), (3600, &[1][..], 0));
        assert_eq!(db.site_clear_preview(2, true, one(5)).unwrap().site_ids, [2], "the page of a sub-domain shows only itself");
        assert_eq!(db.clear_site(&p.site_ids, one(5)).unwrap(), p);
        assert_eq!(db.clear_site(&p.site_ids, one(5)).unwrap().seconds, 0);
        assert_eq!(q(&db, "SELECT COUNT(*) FROM WebBrowseLogModels"), 3);
        assert_eq!(q(&db, "SELECT COUNT(*) FROM WebSiteModels s WHERE Duration<>(SELECT COALESCE(SUM(Duration),0) FROM WebBrowseLogModels WHERE SiteId=s.ID)"), 0);
    }

    /// The page list of a website is cached by its number of pages: one less and one more must not look the same.
    #[test]
    fn a_page_visited_after_a_clear_is_shown() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("data.db")).unwrap();
        let args = || crate::detail::DetailArgs {
            start: day(5),
            end: day(6),
            prev_start: day(3),
            prev_end: day(4),
            prev_cut_hour: None,
            now: at("06 20:00:00"),
        };
        let pages = |db: &Db| serde_json::to_string(&db.site_detail(1, args()).unwrap()).unwrap();
        db.record_web_duration("https://a.com/first", "", 300, at("05 08:00:00")).unwrap();
        db.record_web_duration("https://a.com/stays", "", 300, at("06 08:00:00")).unwrap();
        assert!(pages(&db).contains("a.com/first"));
        db.clear_site_at(&[1], one(5), at("06 09:00:00")).unwrap();
        db.record_web_duration("https://a.com/later", "", 300, at("06 10:00:00")).unwrap();
        let now = pages(&db);
        assert!(now.contains("a.com/later") && !now.contains("a.com/first"), "{now}");
    }

    #[test]
    fn a_forgotten_range_never_means_everything() {
        let parse = |s: &str| serde_json::from_str::<ClearScope>(s).ok().and_then(|c| c.range().ok());
        assert_eq!(parse(r#"{"kind":"all"}"#), Some(None));
        assert_eq!(parse(r#"{"kind":"range","start":"2026-01-05","end":"2026-01-06"}"#), Some(Some((day(5), day(6)))));
        for bad in [
            "{}",
            "null",
            r#"{"start":"2026-01-05","end":"2026-01-06"}"#,
            r#"{"kind":"range","start":"2026-01-05"}"#,
            r#"{"kind":"range","start":"2026-01-05","end":"x"}"#,
            r#"{"kind":"range","start":"2026-01-06","end":"2026-01-05"}"#,
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }
}
