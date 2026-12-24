//! Tests of `merge.rs`. All dates are in January 2026. Unless a test says otherwise the database here is a new one of
//! this version and the other one is of 1.x: it knows no sources.

use super::*;
use crate::db::{copy_content, parse_dt, Db};
use crate::models::{App, Category};
use chrono::{NaiveDate, NaiveDateTime};

fn day(d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 1, d).unwrap()
}

fn at(d: u32, h: u32) -> NaiveDateTime {
    day(d).and_hms_opt(h, 0, 0).unwrap()
}

/// A new database of this version.
fn pc(host: &str) -> Db {
    let db = Db::open_in_memory().unwrap();
    db.set_host(host);
    db.ensure_segment(day(1), false).unwrap();
    db
}

fn old() -> Db {
    Db::open_in_memory().unwrap()
}

/// The same content in another file.
fn copy(db: &Db) -> Db {
    let out = old();
    copy_content(&db.conn(), &mut out.conn()).unwrap();
    out
}

/// What 替换 with `db` gives on the computer `host`, on the day `d`.
fn start_from(db: &Db, host: &str, d: u32) -> Db {
    let out = copy(db);
    out.set_host(host);
    out.ensure_segment(day(d), true).unwrap();
    out
}

fn add(db: &Db, app: &str, d: u32, h: u32, secs: i64) {
    db.ensure_app(app, "", "", "").unwrap();
    assert!(db.record_app_duration(app, secs, at(d, h)).unwrap());
}

fn web(db: &Db, url: &str, d: u32, h: u32, secs: i64) {
    db.record_web_duration(url, "", secs, at(d, h)).unwrap();
}

fn run(db: &Db, sql: &str) {
    db.conn().execute_batch(sql).unwrap();
}

fn q(db: &Db, sql: &str) -> i64 {
    db.conn().query_row(sql, [], |r| r.get::<_, Option<i64>>(0)).unwrap().unwrap_or(0)
}

fn text(db: &Db, sql: &str) -> String {
    db.conn().query_row(sql, [], |r| r.get::<_, Option<String>>(0)).unwrap().unwrap_or_default()
}

fn total(db: &Db) -> i64 {
    q(db, "SELECT SUM(Time) FROM DailyLogModels")
}

fn id(db: &Db, app: &str) -> i64 {
    db.app_by_name(app).unwrap().unwrap().id
}

/// `day.hour name seconds` of every slot, sorted.
fn slots(db: &Db, table: &str) -> String {
    let (time, secs, name) = match table {
        "DailyLogModels" => ("Date", "Time", "(SELECT Name FROM AppModels WHERE ID=AppModelID)"),
        "WebBrowseLogModels" => ("LogTime", "Duration", "(SELECT Domain FROM WebSiteModels WHERE ID=SiteId)"),
        _ => ("DataTime", "Time", "(SELECT Name FROM AppModels WHERE ID=AppModelID)"),
    };
    text(
        db,
        &format!(
            "SELECT group_concat(x, ', ') FROM (SELECT CAST(substr({time},9,2) AS INT)||'.'||CAST(substr({time},12,2) AS INT)||' '||{name}||' '||SUM({secs}) x
             FROM {table} WHERE {name} IS NOT NULL AND {time}<>'' GROUP BY {time}, {name} ORDER BY {time}, {name})"
        ),
    )
}

/// Merge, with what must be true after every one.
fn merge(here: &Db, src: &Db) -> MergeReport {
    let before = (total(here), q(here, "SELECT SUM(Duration) FROM WebBrowseLogModels"));
    let rep = merge_into(&mut here.conn(), &src.conn()).unwrap();
    assert_eq!(total(here) - before.0, rep.added_seconds);
    assert_eq!(q(here, "SELECT SUM(Duration) FROM WebBrowseLogModels") - before.1, rep.added_web_seconds);
    assert_eq!(q(here, "SELECT COUNT(*) FROM AppModels WHERE TotalTime<>(SELECT COALESCE(SUM(Time),0) FROM DailyLogModels WHERE AppModelID=AppModels.ID)"), 0);
    assert_eq!(q(here, "SELECT COUNT(*) FROM WebSiteModels WHERE Duration<>(SELECT COALESCE(SUM(Duration),0) FROM WebBrowseLogModels WHERE SiteId=WebSiteModels.ID)"), 0);
    assert_eq!(q(here, "SELECT COUNT(*) FROM ImportSlotModels WHERE Given>Seen OR Given<0"), 0);
    let titles = q(here, "SELECT SUM(Time) FROM TitleHourLogModels");
    assert_eq!(crate::title_store::repair(&here.conn()).unwrap(), (0, 0), "more titles than time, or texts without time");
    assert_eq!(q(here, "SELECT SUM(Time) FROM TitleHourLogModels"), titles);
    rep
}

/// Time with a window title; "" = other windows.
fn titled(db: &Db, app: &str, title: &str, d: u32, h: u32, secs: i64) {
    add(db, app, d, h, secs);
    let title = Some(title).filter(|t| !t.is_empty()).map(Into::into);
    db.record_title_spans(&[crate::session::TitleSpan { process: app.into(), start: at(d, h), seconds: secs, title }]).unwrap();
}

/// `day.hour app title seconds`, sorted.
fn titles(db: &Db) -> String {
    text(
        db,
        "SELECT group_concat(x, ', ') FROM (SELECT (l.Hour/100%100)||'.'||(l.Hour%100)||' '||a.Name||' '||COALESCE(t.Title,'?')||' '||l.Time x
         FROM TitleHourLogModels l JOIN AppModels a ON a.ID=l.AppModelID LEFT JOIN WindowTitleModels t ON t.ID=l.TitleID
         ORDER BY l.Hour, a.Name, l.TitleID=0, t.Title)",
    )
}

/// Seconds of apps a merge adds.
fn gain(here: &Db, src: &Db) -> i64 {
    merge(here, src).added_seconds
}

/// Merging the same again changes nothing at all.
fn settled(here: &Db, src: &Db) {
    let r = merge(here, src);
    assert_eq!((r.added_seconds, r.added_web_seconds, r.added_days, r.changed), (0, 0, 0, false), "{r:?}");
}

/// The databases of the first three tests.
fn first_pair() -> (Db, Db) {
    let (here, src) = (pc("a"), old());
    add(&here, "code", 5, 10, 1200);
    add(&here, "code", 5, 11, 3000);
    add(&here, "chrome", 5, 10, 600);
    here.record_link_duration("chrome", 500, at(5, 10)).unwrap();
    web(&here, "https://a.com/x", 5, 10, 300);

    add(&src, "game", 6, 9, 700);
    add(&src, "chrome", 5, 10, 100);
    let chrome = id(&src, "chrome");
    run(&src, &format!("INSERT INTO HoursLogModels (DataTime, Time, AppModelID) VALUES ('2026-01-05 10:00:00', 50, {chrome}); UPDATE DailyLogModels SET Time=150 WHERE AppModelID={chrome}"));
    src.record_link_duration("chrome", 3400, at(5, 10)).unwrap();
    add(&src, "code", 5, 10, 900);
    add(&src, "code", 5, 11, 1500);
    web(&src, "https://b.com/", 5, 12, 90);
    web(&src, "https://a.com/x", 5, 10, 200);
    run(
        &src,
        "INSERT INTO HoursLogModels (DataTime, Time, AppModelID) VALUES ('2026-01-05 10:00:00', 999, 0), ('2026-01-05 10:00:00', 999, 77), ('', 999, 1);
         INSERT INTO DailyLogModels (Date, Time, AppModelID) VALUES ('2026-01-05 00:00:00', 999, 77);
         INSERT INTO WebBrowseLogModels (LogTime, Duration, UrlId, SiteId) VALUES ('2026-01-05 10:00:00', 999, 77, 77);",
    );
    (here, src)
}

#[test]
fn time_is_added_up() {
    let (here, src) = first_pair();
    let r = merge(&here, &src);
    assert_eq!((r.added_seconds, r.added_web_seconds, r.added_days), (2350, 290, 2));
    assert_eq!((r.new_apps, r.new_sites, r.skipped_rows), (1, 1, 5));
    assert_eq!((r.seen_before, r.own_backup, r.same_until), (false, false, None));
    assert_eq!(slots(&here, "HoursLogModels"), "5.10 chrome 750, 5.10 code 2100, 5.11 code 3600, 6.9 game 700");
    assert_eq!(slots(&here, "DailyLogModels"), "5.0 chrome 750, 5.0 code 5700, 6.0 game 700");
    assert_eq!(slots(&here, "LinkLogModels"), "5.10 chrome 3600");
    assert_eq!(slots(&here, "WebBrowseLogModels"), "5.10 a.com 500, 5.12 b.com 90");
    // the same again
    let r = merge(&here, &src);
    assert_eq!((r.added_seconds, r.added_web_seconds, r.seen_before, r.changed), (0, 0, true, false));

    // it went on
    add(&src, "code", 5, 10, 100);
    add(&src, "code", 7, 9, 400);
    let r = merge(&here, &src);
    assert_eq!((r.added_seconds, r.added_days, r.seen_before), (500, 2, true));
    assert_eq!(slots(&here, "DailyLogModels"), "5.0 chrome 750, 5.0 code 5800, 6.0 game 700, 7.0 code 400");
    assert_eq!(slots(&here, "HoursLogModels"), "5.10 chrome 750, 5.10 code 2200, 5.11 code 3600, 6.9 game 700, 7.9 code 400");

    // cleared time stays away, also when 1.x cleared it, which does not know the ledger
    let other = copy(&here);
    here.clear_app(id(&here, "code"), Some((day(5), day(5)))).unwrap();
    run(&other, "DELETE FROM HoursLogModels WHERE AppModelID=1 AND DataTime<'2026-01-06'; DELETE FROM DailyLogModels WHERE AppModelID=1 AND Date<'2026-01-06'; UPDATE AppModels SET TotalTime=400 WHERE ID=1");
    for db in [&here, &other] {
        settled(db, &src);
    }
    add(&src, "code", 5, 10, 300);
    for db in [&here, &other] {
        assert_eq!(gain(db, &src), 300);
        assert_eq!(slots(db, "HoursLogModels"), "5.10 chrome 750, 5.10 code 300, 6.9 game 700, 7.9 code 400");
    }
}

#[test]
fn own_backup_brings_back_what_is_missing() {
    let db = pc("a");
    for h in 9..19 {
        add(&db, "code", 5, h, 1000 + h as i64);
        add(&db, "code", 6, h, 500 + h as i64);
    }
    let backup = copy(&db);
    add(&db, "code", 6, 18, 300);
    let r = merge(&db, &backup);
    assert_eq!((r.added_seconds, r.own_backup, r.changed, total(&db)), (0, true, false, 15570));
    db.clear_range(day(5), day(5)).unwrap();
    let r = merge(&db, &backup);
    assert_eq!((r.added_seconds, r.added_days, r.own_backup, total(&db)), (10135, 1, true, 15570));
    settled(&db, &backup);
}

/// Hours 9 to 14 of the days `1..=to`, the same in every database.
fn history(db: &Db, to: u32) {
    for d in 1..=to {
        for h in 9..15 {
            add(db, "code", d, h, (900 + 37 * h + d) as i64);
        }
    }
}

#[test]
fn shared_history_is_not_added_twice() {
    // (days after the shared ones, gain)
    for (days, want) in [(7..=9, 15399), (7..=7, 5133)] {
        let (here, src) = (pc("a"), old());
        history(&here, 6);
        history(&src, 6);
        for d in days {
            for h in 9..12 {
                add(&here, "code", d, h, 600 + h as i64);
                add(&src, "code", d, h + 1, 1701 + h as i64);
            }
        }
        let before = total(&here);
        let r = merge(&here, &src);
        assert_eq!((r.added_seconds, r.same_until.as_deref(), r.seen_before), (want, Some("2026-01-06"), false));
        if want == 15399 {
            assert_eq!((before, total(&here)), (53334, 68733));
        }
        settled(&here, &src);
    }
    // the same throughout, and more here
    let (here, src) = (pc("a"), old());
    history(&here, 6);
    history(&src, 5);
    let r = merge(&here, &src);
    assert_eq!((r.added_seconds, r.same_until.as_deref()), (0, Some("all")));
}

#[test]
fn the_day_after_a_shared_history() {
    let (here, src) = (pc("a"), old());
    history(&here, 10);
    history(&src, 10);
    add(&here, "code", 11, 9, 1800);
    for (h, secs) in [(9, 1000), (10, 1200), (11, 900)] {
        add(&src, "code", 11, h, secs);
    }
    assert_eq!(gain(&here, &src), 3100);
    settled(&here, &src);
    add(&src, "code", 12, 9, 1500);
    add(&src, "code", 12, 14, 700);
    add(&here, "code", 12, 9, 1300);
    assert_eq!(gain(&here, &src), 2200);
    settled(&here, &src);
}

#[test]
fn a_source_of_one_day_is_known_again() {
    let (here, src) = (pc("a"), old());
    add(&src, "code", 5, 10, 900);
    assert_eq!(gain(&here, &src), 900);
    add(&src, "code", 5, 10, 1800);
    assert_eq!(gain(&here, &src), 1800);
    assert_eq!(slots(&here, "HoursLogModels"), "5.10 code 2700");
}

/// A backup of 1.x that is older than what was merged from it.
#[test]
fn an_older_copy_of_a_source_adds_nothing() {
    let (here, src) = (pc("a"), old());
    for h in 9..14 {
        add(&src, "code", 1, h, 700 + h as i64);
    }
    let older = copy(&src);
    add(&src, "code", 1, 13, 50);
    for d in 2..20 {
        for h in 9..14 {
            add(&src, "code", d, h, (300 + 17 * d + h) as i64);
        }
    }
    merge(&here, &src);
    settled(&here, &older);
    // the same for the one this database began with
    let begun = start_from(&src, "b", 19);
    settled(&begun, &older);
    settled(&begun, &src);
}

#[test]
fn days_without_hours() {
    let days_only = |db: &Db| {
        db.ensure_app("code", "", "", "").unwrap();
        for d in 1..25 {
            run(db, &format!("INSERT INTO DailyLogModels (Date, Time, AppModelID) VALUES ('2026-01-{d:02} 00:00:00', {}, 1)", 3000 + d));
        }
        run(db, "UPDATE AppModels SET TotalTime=(SELECT SUM(Time) FROM DailyLogModels)");
    };
    let (here, src) = (pc("a"), old());
    days_only(&here);
    days_only(&src);
    let r = merge(&here, &src);
    assert_eq!((r.added_seconds, r.same_until.as_deref()), (0, Some("all")));

    let here = pc("a");
    add(&here, "code", 3, 9, 500);
    run(&here, "UPDATE DailyLogModels SET Time=800; UPDATE AppModels SET TotalTime=800");
    assert_eq!(gain(&here, &src), 72300);
    assert_eq!((total(&here), slots(&here, "HoursLogModels").as_str()), (73100, "3.9 code 500"));
    settled(&here, &src);
}

#[test]
fn hours_without_days_and_duplicate_rows() {
    // two rows of one name become one app, and a backup of the same database adds nothing
    let db = pc("a");
    add(&db, "chrome", 5, 9, 500);
    run(&db, "INSERT INTO AppModels (ID, Name, TotalTime) VALUES (9,'chrome',70); INSERT INTO DailyLogModels (Date, Time, AppModelID) VALUES ('2026-01-05 00:00:00',70,9)");
    let backup = copy(&db);
    let r = merge(&db, &backup);
    assert_eq!((r.added_seconds, r.joined, r.changed, total(&db), q(&db, "SELECT COUNT(*) FROM AppModels")), (0, 1, true, 570, 1));
    settled(&db, &backup);

    let (here, src) = (pc("a"), old());
    add(&here, "code", 5, 9, 100);
    add(&src, "code", 5, 9, 2000);
    add(&src, "code", 6, 9, 800);
    run(&src, "DELETE FROM DailyLogModels");
    assert_eq!(gain(&here, &src), 2800);
    assert_eq!(slots(&here, "DailyLogModels"), "5.0 code 2100, 6.0 code 800");

    let (here, src) = (pc("a"), old());
    add(&here, "code", 5, 9, 3600);
    add(&here, "code", 5, 10, 500);
    run(&here, "INSERT INTO HoursLogModels (DataTime, Time, AppModelID) VALUES ('2026-01-05 09:00:00',3600,1); UPDATE DailyLogModels SET Time=7700; UPDATE AppModels SET TotalTime=7700");
    add(&src, "code", 5, 9, 900);
    add(&src, "code", 5, 10, 2000);
    assert_eq!(gain(&here, &src), 2000);
    assert_eq!(slots(&here, "HoursLogModels"), "5.9 code 7200, 5.10 code 2500", "a full hour is left as it is");
    assert_eq!(total(&here), 9700);
    settled(&here, &src);
}

#[test]
fn a_source_that_is_updated_to_this_version() {
    let (one, two) = (pc("a"), old());
    add(&one, "code", 5, 9, 100);
    for (d, h, secs) in [(5, 9, 2000), (5, 10, 2000), (5, 11, 1545), (6, 9, 2000)] {
        add(&two, "code", d, h, secs);
    }
    assert_eq!(gain(&one, &two), 7545);
    add(&two, "code", 6, 10, 800);
    assert_eq!(gain(&one, &two), 800);
    two.set_host("b");
    two.ensure_segment(day(6), false).unwrap();
    add(&two, "code", 6, 10, 60);
    add(&two, "code", 6, 11, 900);
    let r = merge(&one, &two);
    assert_eq!((r.added_seconds, r.seen_before, total(&one)), (960, true, 9405));
    assert_eq!(gain(&two, &one), 100);
    settled(&one, &two);
    settled(&two, &one);
    assert_eq!(slots(&one, "HoursLogModels"), slots(&two, "HoursLogModels"));
}

#[test]
fn the_old_version_this_one_began_with() {
    for days in [1, 6] {
        let old = old();
        history(&old, days);
        let here = start_from(&old, "a", days);
        add(&here, "code", days, 14, 200);
        add(&here, "code", days + 1, 9, 1000);
        add(&old, "code", days, 14, 50);
        add(&old, "code", days, 16, 800);
        let r = merge(&here, &old);
        assert_eq!((r.added_seconds, r.seen_before), (850, true), "{days} days");
        settled(&here, &old);
    }
}

#[test]
fn a_computer_set_up_from_the_backup_of_another() {
    let one = pc("a");
    add(&one, "code", 3, 9, 3006);
    add(&one, "code", 4, 10, 1200);
    let two = start_from(&one, "b", 4);
    add(&one, "code", 4, 10, 900);
    add(&one, "code", 5, 9, 1000);
    add(&two, "code", 4, 10, 300);
    add(&two, "code", 5, 9, 100);
    let r = merge(&two, &one);
    assert_eq!((r.added_seconds, r.seen_before), (1900, false), "{r:?}");
    assert_eq!(gain(&one, &two), 400);
    assert_eq!((total(&one), total(&two)), (6506, 6506));
    settled(&one, &two);
    settled(&two, &one);
}

#[test]
fn cleared_and_lost_time() {
    let (one, two) = (pc("a"), pc("b"));
    add(&one, "code", 3, 9, 700);
    add(&one, "code", 4, 9, 900);
    add(&two, "code", 3, 9, 400);
    assert_eq!((gain(&one, &two), gain(&two, &one)), (400, 1600));
    let backup = copy(&one);
    one.clear_range(day(3), day(3)).unwrap();
    settled(&one, &two);
    assert_eq!(gain(&one, &backup), 1100);
    settled(&one, &two);

    // an old backup was put back; the other computer still has what was lost
    let (one, two) = (pc("a"), pc("b"));
    add(&one, "code", 5, 9, 1006);
    add(&one, "code", 5, 10, 2000);
    let backup = copy(&one);
    add(&one, "code", 6, 9, 1300);
    merge(&two, &one);
    let one = start_from(&backup, "a", 6);
    add(&one, "code", 7, 9, 500);
    assert_eq!((gain(&one, &two), gain(&two, &one)), (1300, 500));
    assert_eq!((total(&one), total(&two)), (4806, 4806));
}

/// The backup was made before anything was recorded: all of what came later is missing.
#[test]
fn an_empty_backup_was_put_back() {
    let (one, two) = (pc("a"), pc("b"));
    let backup = copy(&one);
    add(&one, "code", 2, 9, 500);
    merge(&two, &one);
    let one = start_from(&backup, "a", 4);
    add(&one, "code", 4, 9, 70);
    assert_eq!((gain(&one, &two), gain(&two, &one)), (500, 70));
}

#[test]
fn names_and_categories_here_win() {
    let (here, src) = (pc("a"), old());
    let save = |db: &Db, name: &str, rules: &[&str]| {
        let rules: Vec<String> = rules.iter().map(|r| r.to_string()).collect();
        db.save_category(&Category { name: name.into(), ..Default::default() }, Some(&rules), &[]).unwrap().id
    };
    let work = save(&here, "Work", &[]);
    let tools = save(&here, "Tools", &["steam*"]);
    save(&src, "unused", &[]);
    let games = save(&src, "Games", &["STEAM*", "epic*"]);
    let dev = save(&src, "Dev", &[]);
    for db in [&here, &src] {
        db.ensure_app("other", "", "", "").unwrap();
        db.ensure_app("code", "", "", "").unwrap();
    }
    let app = |db: &Db, name: &str| -> App { db.app_by_name(name).unwrap().unwrap() };
    run(&here, &format!("UPDATE AppModels SET Alias='mine', CategoryID={work} WHERE Name='code'"));
    run(
        &src,
        &format!(
            "UPDATE AppModels SET Alias='theirs', Description='d', File='f', IconFile='i', CategoryID={dev};
             INSERT INTO WebSiteModels (ID, Domain, Title) VALUES (5,'a.com','A'),(6,'b.com','B');
             INSERT INTO SiteAppCategoryModels VALUES (5,{dev}),(6,{dev});"
        ),
    );
    run(&here, &format!("INSERT INTO WebSiteModels (ID, Domain) VALUES (1,'b.com'); INSERT INTO SiteAppCategoryModels VALUES (1,{tools})"));
    let r = merge(&here, &src);
    assert_eq!((r.new_apps, r.new_sites, r.new_categories, r.skipped_rules, r.changed), (0, 1, 2, 1, true));
    let code = app(&here, "code");
    assert_eq!((code.alias.as_str(), code.description.as_str(), code.file.as_str(), code.category_id), ("mine", "d", "f", work));
    let other = app(&here, "other");
    assert_eq!((other.alias.as_str(), other.icon_file.as_str()), ("theirs", "i"));
    let name_of = |id: i64| here.categories().unwrap().into_iter().find(|c| c.id == id).unwrap().name;
    assert_eq!(name_of(other.category_id), "Dev");
    assert_eq!(text(&here, "SELECT group_concat(Name, ' ') FROM CategoryModels"), "Work Tools Dev Games", "one without anything in it is left out");
    assert_eq!(
        text(&here, "SELECT group_concat(Domain||COALESCE(Title,'')||' '||(SELECT Name FROM CategoryModels c JOIN SiteAppCategoryModels m ON m.CategoryID=c.ID WHERE m.SiteID=s.ID), ', ') FROM WebSiteModels s"),
        "b.comB Tools, a.comA Dev"
    );
    // the category can be saved as it is now
    let new_games = here.categories().unwrap().into_iter().find(|c| c.name == "Games").unwrap();
    let rules = here.category_rules(RuleKind::App, new_games.id).unwrap();
    assert_eq!(rules, ["epic*"]);
    here.save_category(&new_games, Some(&rules), &[]).unwrap();
    assert_ne!(games, 0);
    settled(&here, &src);
}

/// Two computers at the same time: a clock hour has 60 minutes in the charts, whatever was added.
#[test]
fn an_hour_stays_an_hour_in_the_category_charts() {
    let (here, src) = (pc("a"), old());
    for (db, app, cat) in [(&here, "code", "Work"), (&src, "game", "Fun")] {
        add(db, app, 5, 10, 3600);
        db.save_category(&Category { name: cat.into(), ..Default::default() }, None, &[id(db, app)]).unwrap();
    }
    merge(&here, &src);
    for c in here.categories().unwrap() {
        let h = here.category_hours(crate::catalog::Kind::App, c.id, day(5), day(5)).unwrap();
        assert_eq!((h.cat[10], h.all[10]), (1800.0, 3600.0), "{}", c.name);
    }
    assert_eq!(total(&here), 7200);
}

// ------------------------------------------------------------------ random use

/// `MERGE_TEST_MORE=20`: that many times the runs.
fn more() -> u64 {
    std::env::var("MERGE_TEST_MORE").ok().and_then(|v| v.parse().ok()).unwrap_or(1)
}

/// A small generator, so that the runs are the same every time.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) % n
    }

    fn one_in(&mut self, n: u64) -> bool {
        self.below(n) == 0
    }
}

/// What a database should hold: slot (`app|day.hour`) -> where it was recorded -> seconds.
type Truth = BTreeMap<String, BTreeMap<String, i64>>;

struct Pc {
    db: Db,
    /// Where it records now.
    origin: String,
    truth: Truth,
    backups: Vec<(Db, Truth)>,
    restarts: u32,
}

const APPS: [&str; 3] = ["code", "chrome", "game"];
const PAGES: [&str; 2] = ["https://a.com/x", "https://b.com/y"];

impl Pc {
    fn new(name: &str, db: Db, truth: Truth) -> Self {
        Pc { db, origin: name.into(), truth, backups: vec![], restarts: 0 }
    }

    /// Some use in one hour, at most `most` seconds of an item.
    fn use_it(&mut self, r: &mut Rng, d: u32, h: u32, most: i64) {
        for (i, item) in APPS.iter().chain(&PAGES).enumerate() {
            if !r.one_in(3) {
                continue;
            }
            let e = self.truth.entry(format!("{item}|{d}.{h}")).or_default().entry(self.origin.clone()).or_default();
            let secs = (r.below(most as u64) as i64 + 1).min(3600 - *e);
            if secs > 0 {
                *e += secs;
                if i < APPS.len() { add(&self.db, item, d, h, secs) } else { web(&self.db, item, d, h, secs) }
            }
        }
    }

    fn merge(&mut self, other: &Pc) {
        merge(&self.db, &other.db);
        for (slot, from) in &other.truth {
            let here = self.truth.entry(slot.clone()).or_default();
            for (origin, secs) in from {
                let e = here.entry(origin.clone()).or_default();
                *e = (*e).max(*secs);
            }
        }
        self.check();
        settled(&self.db, &other.db);
    }

    /// 替换 with an own backup.
    fn restore(&mut self, r: &mut Rng, name: &str, today: u32) {
        if self.backups.is_empty() {
            return;
        }
        let i = r.below(self.backups.len() as u64) as usize;
        self.restarts += 1;
        self.origin = format!("{name}{}", self.restarts);
        self.db = start_from(&self.backups[i].0, name, today);
        self.truth = self.backups[i].1.clone();
        self.check();
    }

    fn check(&self) {
        let mut want: Vec<String> = Vec::new();
        for (slot, from) in &self.truth {
            want.push(format!("{slot} {}", from.values().sum::<i64>().min(3600)));
        }
        want.retain(|w| !w.ends_with(" 0"));
        want.sort();
        assert_eq!(self.hours(), want);
        // Days: the same as the hours, or more where an hour was full.
        for (app_day, secs) in self.days() {
            let of_day = |s: &&String| s.starts_with(&format!("{app_day}."));
            let hours: i64 = want.iter().filter(of_day).map(|s| s.rsplit(' ').next().unwrap().parse::<i64>().unwrap()).sum();
            let recorded: i64 = self.truth.iter().filter(|(s, _)| of_day(&s)).map(|(_, f)| f.values().sum::<i64>()).sum();
            assert!(hours <= secs && secs <= recorded, "{app_day}: {hours} <= {secs} <= {recorded}");
        }
    }

    fn hours(&self) -> Vec<String> {
        let c = self.db.conn();
        let mut out: Vec<String> = Vec::new();
        for (sql, col) in [
            ("SELECT a.Name, h.DataTime, SUM(h.Time) FROM HoursLogModels h JOIN AppModels a ON a.ID=h.AppModelID GROUP BY 1,2", "h"),
            ("SELECT u.Url, w.LogTime, SUM(w.Duration) FROM WebBrowseLogModels w JOIN WebUrlModels u ON u.ID=w.UrlId GROUP BY 1,2", "w"),
        ] {
            let mut s = c.prepare(sql).unwrap();
            let rows = s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))).unwrap();
            for (item, time, secs) in rows.map(Result::unwrap) {
                let t = parse_dt(&time).unwrap();
                out.push(format!("{item}|{}.{} {secs}", t.format("%-d"), t.format("%-H")));
            }
            assert!(!col.is_empty());
        }
        out.sort();
        out
    }

    /// `app|day` and its seconds.
    fn days(&self) -> Vec<(String, i64)> {
        let c = self.db.conn();
        let mut s = c.prepare("SELECT a.Name||'|'||CAST(substr(d.Date,9,2) AS INT), SUM(d.Time) FROM DailyLogModels d JOIN AppModels a ON a.ID=d.AppModelID GROUP BY 1").unwrap();
        s.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect()
    }
}

/// How the computers begin.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Begin {
    New,
    /// With 1.x, which is still used at first.
    Old,
    /// With a backup of the first one.
    Backup,
}

/// Says which run failed.
struct Run(String);

impl Drop for Run {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("in {}", self.0);
        }
    }
}

/// Some days of use on several computers that merge each other. Every database is compared after every step.
fn play(seed: u64, n: usize, begin: Begin, full_hours: bool, clear: bool) {
    let _run = Run(format!("seed {seed}, {n} computers, {begin:?}, full hours: {full_hours}, clear: {clear}"));
    let mut r = Rng(seed * 7919 + 1);
    let mut old_pc = Pc::new("old", old(), Truth::new());
    let mut pcs: Vec<Pc> = Vec::new();
    let name = |i: usize| ["a", "b", "c", "d"][i];
    for d in 1..=6 {
        for h in [9, 10] {
            let most = if full_hours && r.one_in(3) { 3600 } else { 1200 / (n as i64 + 1) };
            if begin == Begin::Old && pcs.len() < n {
                old_pc.use_it(&mut r, d, h, 300);
            }
            // One computer after the other joins.
            if pcs.len() < n && (d > 1 || begin == Begin::New) {
                let host = name(pcs.len());
                let new = match (begin, pcs.first()) {
                    (Begin::New, _) | (Begin::Backup, None) => Pc::new(host, pc(host), Truth::new()),
                    (Begin::Old, _) => Pc::new(host, start_from(&old_pc.db, host, d), old_pc.truth.clone()),
                    (Begin::Backup, Some(first)) => Pc::new(host, start_from(&first.db, host, d), first.truth.clone()),
                };
                pcs.push(new);
            }
            for i in 0..pcs.len() {
                pcs[i].use_it(&mut r, d, h, most);
                if r.one_in(5) {
                    let copy = (copy(&pcs[i].db), pcs[i].truth.clone());
                    pcs[i].backups.push(copy);
                }
                if !clear && r.one_in(12) {
                    pcs[i].restore(&mut r, name(i), d);
                }
                if clear && r.one_in(4) {
                    let from = r.below(d as u64) as u32 + 1;
                    pcs[i].db.clear_range_at(day(from), day(d), at(d, h)).unwrap();
                }
                let j = r.below(n as u64) as usize;
                if j < pcs.len() && j != i && r.one_in(2) {
                    let [one, two] = pcs.get_disjoint_mut([i, j]).unwrap();
                    if clear {
                        merge(&one.db, &two.db);
                        settled(&one.db, &two.db);
                    } else {
                        one.merge(two);
                        one.use_it(&mut r, d, h, most / 4 + 1);
                    }
                }
            }
        }
    }
    if clear {
        // No hour has more than what was recorded in it.
        let mut all: BTreeMap<String, i64> = BTreeMap::new();
        for (slot, from) in pcs.iter().flat_map(|p| &p.truth) {
            let mine: BTreeMap<_, _> = from.iter().collect();
            *all.entry(slot.clone()).or_default() += mine.values().map(|v| **v).sum::<i64>();
        }
        for p in &pcs {
            for line in p.hours() {
                let (slot, secs) = line.rsplit_once(' ').unwrap();
                assert!(secs.parse::<i64>().unwrap() <= all[slot], "seed {seed}: {line} > {}", all[slot]);
            }
        }
        return;
    }
    // In the end everybody has everything.
    for _ in 0..2 {
        for i in 0..n {
            for j in 0..n {
                if i != j {
                    let [one, two] = pcs.get_disjoint_mut([i, j]).unwrap();
                    one.merge(two);
                }
            }
        }
    }
    for p in &pcs[1..] {
        assert_eq!(p.hours(), pcs[0].hours(), "seed {seed}");
        if !full_hours {
            assert_eq!(total(&p.db), total(&pcs[0].db), "seed {seed}");
        }
    }
}

#[test]
fn computers_that_merge_each_other_agree() {
    for begin in [Begin::New, Begin::Old, Begin::Backup] {
        for seed in 0..12 * more() {
            for n in 2..=4 {
                play(seed, n, begin, false, false);
            }
        }
    }
}

#[test]
fn full_hours_stay_full() {
    for begin in [Begin::New, Begin::Old, Begin::Backup] {
        for seed in 1000..1000 + 15 * more() {
            play(seed, 2 + seed as usize % 2, begin, true, false);
        }
    }
}

#[test]
fn clearing_never_makes_time() {
    for seed in 2000..2000 + 40 * more() {
        play(seed, 2 + seed as usize % 3, Begin::New, seed % 4 == 0, true);
    }
}

/// Both versions record on one computer, 10 % apart, each with gaps. It must not be counted twice.
#[test]
fn both_versions_side_by_side() {
    for from_old in [false, true] {
        for seed in 0..20 * more() {
            let mut r = Rng(seed + 77);
            let old = old();
            if from_old {
                history(&old, 3);
            }
            let here = if from_old { start_from(&old, "a", 3) } else { pc("a") };
            let mut real = total(&here);
            for d in 4..=14 {
                for h in 9..15 {
                    let secs = 300 + r.below(1500) as i64;
                    real += secs;
                    if !r.one_in(10) {
                        add(&here, "code", d, h, secs);
                    }
                    if !r.one_in(10) {
                        add(&old, "code", d, h, secs * (900 + r.below(200) as i64) / 1000);
                    }
                }
                if d % 5 == 4 && d > 4 || d == 14 {
                    merge(&here, &old);
                    settled(&here, &old);
                }
            }
            let t = total(&here);
            assert!(t < real * 105 / 100 && t > real * 90 / 100, "seed {seed}, from old: {from_old}: {t} of {real}");
        }
    }
}

#[test]
fn unrelated_computers_share_nothing() {
    let mut r = Rng(4711);
    for i in 0..400 * more() {
        let (here, src) = (pc("a"), old());
        for d in 1..=1 + r.below(8) as u32 {
            for h in 9..12 + r.below(6) as u32 {
                for db in [&here, &src] {
                    if !r.one_in(4) {
                        add(db, APPS[r.below(2) as usize], d, h, 30 + r.below(3000) as i64);
                    }
                }
            }
        }
        let rep = merge(&here, &src);
        assert_eq!((rep.same_until, q(&here, "SELECT MAX(SharedUntil) FROM ImportSourceModels")), (None, 0), "pair {i}");
    }
}

#[test]
fn titles_come_with_the_time() {
    // The hour here is nearly full: only a part of the other one fits.
    let (here, src) = (pc("a"), pc("b"));
    add(&here, "code", 5, 10, 3500);
    titled(&src, "code", "a", 5, 10, 80);
    titled(&src, "code", "b", 5, 10, 50);
    assert_eq!(gain(&here, &src), 100);
    assert_eq!(titles(&here), "5.10 code a 80, 5.10 code b 20");
    settled(&here, &src);
    assert_eq!(titles(&here), "5.10 code a 80, 5.10 code b 20");

    // The other computer goes on: what is new there is what gets the added time.
    let (here, src) = (pc("a"), pc("b"));
    titled(&src, "code", "a", 5, 10, 900);
    merge(&here, &src);
    titled(&src, "code", "b", 5, 10, 100);
    assert_eq!(gain(&here, &src), 100);
    assert_eq!(titles(&here), "5.10 code a 900, 5.10 code b 100");

    // The same window on two computers.
    let (here, src) = (pc("a"), pc("b"));
    titled(&here, "code", "a", 5, 10, 600);
    titled(&src, "code", "a", 5, 10, 600);
    assert_eq!(gain(&here, &src), 600);
    assert_eq!(titles(&here), "5.10 code a 1200");

    let (here, src) = (pc("a"), pc("b"));
    titled(&src, "code", "a", 5, 10, 300);
    merge(&here, &src);
    titled(&src, "code", "a", 5, 10, 600);
    titled(&src, "code", "", 5, 10, 100);
    assert_eq!(gain(&here, &src), 700);
    assert_eq!(titles(&here), "5.10 code a 900, 5.10 code ? 100");
}

/// Titles are matched by their app and text, whatever the ids are.
/// What is here wins, and an exception stays one.
#[test]
fn window_rules_are_added() {
    let (here, src) = (pc("a"), pc("b"));
    add(&here, "word", 5, 10, 600);
    add(&src, "word", 6, 10, 600);
    run(
        &here,
        "INSERT INTO CategoryModels (ID, Name) VALUES (1,'Fun');
         INSERT INTO CategoryRuleModels (Kind, Process, Pattern, CategoryID) VALUES ('title','WORD.exe','*WORK*',1),('title','word','same*',1);",
    );
    run(
        &src,
        "INSERT INTO CategoryModels (ID, Name) VALUES (3,'Work'),(4,'Fun');
         INSERT INTO CategoryRuleModels (Kind, Process, Pattern, CategoryID) VALUES
           ('title','word','*work*',3),('title','word','Same*',4),('title','word','*fun*',4),('title','word','plan.docx',0);",
    );
    let rep = merge(&here, &src);
    assert_eq!((rep.new_categories, rep.skipped_rules), (0, 1));
    let rules = "SELECT group_concat(x, ', ') FROM (SELECT r.Process||' '||r.Pattern||' '||COALESCE(c.Name,'-') x
                 FROM CategoryRuleModels r LEFT JOIN CategoryModels c ON c.ID=r.CategoryID WHERE r.Kind='title' ORDER BY r.ID)";
    assert_eq!(text(&here, rules), "WORD.exe *WORK* Fun, word same* Fun, word *fun* Fun, word plan.docx -");
    settled(&here, &src);
}

#[test]
fn titles_find_their_app() {
    let (here, src) = (pc("a"), pc("b"));
    titled(&here, "word", "notes", 5, 9, 60);
    titled(&here, "code", "main.rs", 5, 9, 60);
    titled(&src, "code", "notes", 5, 10, 70);
    titled(&src, "word", "notes", 6, 10, 80);
    add(&src, "code", 6, 11, 500);
    merge(&here, &src);
    assert_eq!(titles(&here), "5.9 code main.rs 60, 5.9 word notes 60, 5.10 code notes 70, 6.10 word notes 80");
    assert_eq!(q(&here, "SELECT COUNT(*) FROM WindowTitleModels"), 3);
}

#[test]
fn cleared_titles_stay_away() {
    let (here, src) = (pc("a"), pc("b"));
    titled(&src, "code", "a", 5, 10, 600);
    titled(&src, "code", "a", 6, 10, 600);
    merge(&here, &src);
    here.clear_titles(None).unwrap();
    settled(&here, &src);
    assert_eq!(titles(&here), "");
    // cleared time does not come back, and neither does what it was made of
    here.clear_range(day(5), day(5)).unwrap();
    settled(&here, &src);
    titled(&src, "code", "b", 7, 10, 50);
    merge(&here, &src);
    assert_eq!(titles(&here), "7.10 code b 50");
}

#[test]
fn titles_never_exceed_the_time() {
    for seed in 0..60 * more() {
        let mut r = Rng(seed + 9001);
        let dbs = [pc("a"), pc("b"), pc("c")];
        for _ in 0..3 {
            for db in &dbs {
                for _ in 0..12 {
                    let (app, d, h, secs) = (APPS[r.below(2) as usize], 5 + r.below(2) as u32, 9 + r.below(3) as u32, 1 + r.below(900) as i64);
                    match r.below(5) {
                        0 => add(db, app, d, h, secs),
                        n => titled(db, app, ["", "a", "b", "c"][n as usize - 1], d, h, secs),
                    }
                }
            }
            let (to, from) = (r.below(3) as usize, r.below(3) as usize);
            if to != from {
                merge(&dbs[to], &dbs[from]);
                let had = titles(&dbs[to]);
                settled(&dbs[to], &dbs[from]);
                assert_eq!(titles(&dbs[to]), had, "seed {seed}");
            }
        }
    }
}

// ------------------------------------------------------------------ merged apps (`app_merge.rs`)

fn names(db: &Db) -> String {
    text(db, "SELECT group_concat(Name, ' ') FROM (SELECT Name FROM AppModels ORDER BY ID)")
}

fn merge_apps(db: &Db, source: &str, target: &str) -> crate::app_merge::AppMerge {
    let exact = |n: &str| q(db, &format!("SELECT MIN(ID) FROM AppModels WHERE Name='{n}'"));
    db.merge_apps(exact(source), exact(target)).unwrap()
}

/// Apps with these names, whatever a lookup would find: from before names were compared without case.
fn rows(db: &Db, names: &[&str]) {
    for n in names {
        db.conn().execute("INSERT INTO AppModels (Name) VALUES (?1)", [n]).unwrap();
    }
}

#[test]
fn an_hour_both_apps_were_used_in() {
    let (here, src) = (pc("a"), old());
    add(&src, "tg", 5, 10, 3000);
    add(&src, "Telegram", 5, 10, 3000);
    assert_eq!(gain(&here, &src), 6000);
    let backup = copy(&here);
    assert_eq!(merge_apps(&here, "tg", "Telegram").total, 3600);
    settled(&here, &src);
    settled(&here, &backup);
    add(&src, "tg", 6, 10, 700);
    add(&src, "tg", 5, 11, 100);
    assert_eq!((gain(&here, &src), total(&here), names(&here).as_str()), (800, 4400, "Telegram"));
    settled(&here, &src);
    // cleared, before and after the merge
    here.clear_app(id(&here, "Telegram"), Some((day(5), day(5)))).unwrap();
    settled(&here, &src);
    assert_eq!(total(&here), 700);
    let (here, src) = (pc("a"), old());
    add(&src, "tg", 5, 10, 3000);
    add(&src, "Telegram", 6, 10, 50);
    merge(&here, &src);
    here.clear_app(id(&here, "tg"), None).unwrap();
    merge_apps(&here, "tg", "Telegram");
    settled(&here, &src);
    assert_eq!(total(&here), 50);
}

#[test]
fn only_the_other_computer_merged_them() {
    let (one, two) = (pc("a"), pc("b"));
    for d in 1..=10 {
        titled(&one, "tg", "x", d, 10, 1000);
        titled(&one, "Telegram", "x", d + 10, 10, 2000);
    }
    add(&two, "Telegram", 20, 15, 100);
    merge(&two, &one);
    assert_eq!(names(&two), "Telegram tg");
    merge_apps(&one, "tg", "Telegram");
    let r = merge(&two, &one);
    assert_eq!((r.added_seconds, r.joined, r.changed, r.new_apps), (0, 1, true, 0));
    assert_eq!((total(&two), names(&two).as_str(), q(&two, "SELECT SUM(Time) FROM TitleHourLogModels")), (30100, "Telegram", 30000));
    settled(&two, &one);
    // what the program is called on that computer goes there as well
    add(&two, "tg", 21, 9, 5);
    assert_eq!(names(&two), "Telegram");
    // a computer that had neither gets one app and both names
    let three = pc("c");
    let r = merge(&three, &one);
    assert_eq!((r.new_apps, names(&three).as_str(), id(&three, "TG")), (1, "Telegram", 1));
    settled(&three, &one);
}

#[test]
fn names_that_differ_only_by_case() {
    let (one, two) = (pc("a"), pc("b"));
    for db in [&one, &two] {
        rows(db, &["telegram", "Telegram"]);
    }
    for d in 1..=10 {
        add(&one, "telegram", d, 10, 1000);
    }
    add(&one, "Telegram", 11, 10, 2000);
    assert_eq!(names(&one), "telegram Telegram");
    let r = merge(&two, &one);
    assert_eq!((r.added_seconds, r.joined, names(&two).as_str()), (12000, 1, "telegram"));
    merge_apps(&one, "telegram", "Telegram");
    settled(&two, &one);
    assert_eq!((total(&two), names(&two).as_str()), (12000, "telegram"));
    // the program starts there: the row takes its name, and nothing is counted twice
    add(&two, "Telegram", 12, 9, 60);
    assert_eq!((names(&two).as_str(), gain(&one, &two)), ("Telegram", 60));
    settled(&two, &one);
}

/// `code` went into `Foo`; an app `Code` of its own stays what it is until an import says that all are one.
#[test]
fn a_merged_name_and_an_app_that_differ_only_by_case() {
    let db = pc("a");
    rows(&db, &["code", "Code", "Foo"]);
    for (h, app, secs) in [(9, "code", 1000), (10, "Code", 200), (11, "Foo", 30)] {
        add(&db, app, 1, h, secs);
    }
    let backup = copy(&db);
    merge_apps(&db, "code", "Foo");
    assert_eq!((names(&db).as_str(), id(&db, "Code"), id(&db, "code")), ("Code Foo", 2, 3));
    assert_eq!(gain(&db, &backup), 0);
    assert_eq!((total(&db), q(&db, "SELECT COUNT(*) FROM AppModels")), (1230, 1));
    settled(&db, &backup);
}

#[test]
fn opposite_merges_and_a_chain() {
    let (one, two) = (pc("a"), pc("b"));
    add(&one, "tg", 5, 10, 1000);
    add(&one, "Telegram", 6, 10, 2000);
    add(&two, "tg", 7, 10, 300);
    add(&two, "Telegram", 8, 10, 400);
    merge(&one, &two);
    merge(&two, &one);
    merge_apps(&one, "tg", "Telegram");
    merge_apps(&two, "Telegram", "tg");
    settled(&one, &two);
    settled(&two, &one);
    assert_eq!((total(&one), names(&one).as_str(), total(&two), names(&two).as_str()), (3700, "Telegram", 3700, "tg"));

    let (here, src) = (pc("a"), old());
    for (h, app, secs) in [(10, "tdesktop", 300), (11, "tg", 1000), (12, "Telegram", 2000)] {
        add(&src, app, 1, h, secs);
    }
    merge(&here, &src);
    let backup = copy(&here);
    merge_apps(&here, "tdesktop", "tg");
    merge_apps(&here, "tg", "Telegram");
    settled(&here, &src);
    settled(&here, &backup);
    assert_eq!((total(&here), names(&here).as_str()), (3300, "Telegram"));
}

/// Rules and titles of the merged app in an old file: they belong to the target now, and are there already.
#[test]
fn window_rules_and_titles_come_back_once() {
    let db = pc("a");
    titled(&db, "tg", "news", 5, 10, 600);
    titled(&db, "Telegram", "news", 5, 10, 300);
    run(&db, "INSERT INTO CategoryModels (ID, Name) VALUES (1,'Chat'); INSERT INTO CategoryRuleModels (Kind, Process, Pattern, CategoryID) VALUES ('title','tg','*news*',1)");
    let backup = copy(&db);
    merge_apps(&db, "tg", "Telegram");
    let rules = |db: &Db| text(db, "SELECT group_concat(Process||' '||Pattern) FROM CategoryRuleModels");
    settled(&db, &backup);
    assert_eq!((rules(&db).as_str(), titles(&db).as_str()), ("Telegram *news*", "5.10 Telegram news 900"));
    // lost here, and a file has it
    run(&db, "DELETE FROM CategoryRuleModels");
    db.clear_range(day(5), day(5)).unwrap();
    assert_eq!(gain(&db, &backup), 900);
    assert_eq!((rules(&db).as_str(), titles(&db).as_str(), names(&db).as_str()), ("Telegram *news*", "5.10 Telegram news 900", "Telegram"));
    settled(&db, &backup);
}

#[test]
fn linked_time_of_both() {
    let db = pc("a");
    for (app, own, linked) in [("tg", 1000, 1400), ("Telegram", 800, 1600)] {
        add(&db, app, 5, 10, own);
        db.record_link_duration(app, linked, at(5, 10)).unwrap();
    }
    let backup = copy(&db);
    merge_apps(&db, "tg", "Telegram");
    settled(&db, &backup);
    assert_eq!(slots(&db, "LinkLogModels"), "5.10 Telegram 3000");
}

// one program under three names, and another one
const SPLIT: [&str; 4] = ["tg", "Telegram", "telegram", "code"];

fn program(name: &str) -> &str {
    if name == "code" { name } else { "T" }
}

impl Pc {
    /// Time in exactly this row.
    fn put(&mut self, app: i64, name: &str, d: u32, h: u32, secs: i64) {
        for (table, col, t, cap) in [("HoursLogModels", "DataTime", at(d, h), 3600), ("DailyLogModels", "Date", at(d, 0), 86_400)] {
            let t = crate::db::fmt_dt(t);
            let c = self.db.conn();
            let n = c.execute(&format!("UPDATE {table} SET Time=MIN({cap}, Time+?3) WHERE AppModelID=?1 AND {col}=?2"), params![app, t, secs]).unwrap();
            if n == 0 {
                c.execute(&format!("INSERT INTO {table} ({col}, Time, AppModelID) VALUES (?1,?2,?3)"), params![t, secs, app]).unwrap();
            }
        }
        *self.truth.entry(format!("{}|{d}.{h}", program(name))).or_default().entry(self.origin.clone()).or_default() += secs;
    }

    fn insert(&self, name: &str) -> i64 {
        rows(&self.db, &[name]);
        q(&self.db, "SELECT MAX(ID) FROM AppModels")
    }

    /// Every hour holds what was recorded in it. With full hours: at least one hour of it.
    fn check_programs(&self, full: bool) {
        let mut got: BTreeMap<String, i64> = BTreeMap::new();
        for line in self.hours() {
            let (slot, secs) = line.rsplit_once(' ').unwrap();
            let (name, time) = slot.split_once('|').unwrap();
            *got.entry(format!("{}|{time}", program(name))).or_default() += secs.parse::<i64>().unwrap();
        }
        let mut recorded = 0;
        for slot in got.keys().chain(self.truth.keys()).collect::<BTreeSet<_>>() {
            let want: i64 = self.truth.get(slot).map_or(0, |f| f.values().sum());
            let has = got.get(slot).copied().unwrap_or(0);
            recorded += want;
            assert!(if full { want.min(3600) <= has && has <= want } else { has == want }, "{slot}: {has} of {want}");
        }
        let (hours, days) = (got.values().sum::<i64>(), total(&self.db));
        assert!(hours <= days && days <= recorded, "days: {hours} <= {days} <= {recorded}");
    }

    fn import(&mut self, src: &Db, truth: &Truth, full: bool) {
        let before = total(&self.db);
        let r = merge_into(&mut self.db.conn(), &src.conn()).unwrap();
        assert!(total(&self.db) <= before + r.added_seconds, "joined apps can only have less");
        assert_eq!(q(&self.db, "SELECT COUNT(*) FROM ImportSlotModels WHERE Given>Seen OR Given<0 OR Seen>CASE Kind WHEN 2 THEN 86400 ELSE 3600 END"), 0);
        assert_eq!(q(&self.db, "SELECT COUNT(*) FROM ImportSlotModels WHERE ItemID NOT IN (SELECT ID FROM AppModels)"), 0);
        for (slot, from) in truth {
            let here = self.truth.entry(slot.clone()).or_default();
            for (origin, secs) in from {
                let e = here.entry(origin.clone()).or_default();
                *e = (*e).max(*secs);
            }
        }
        self.check_programs(full);
        let again = merge_into(&mut self.db.conn(), &src.conn()).unwrap();
        assert_eq!((again.added_seconds, again.joined, again.changed), (0, 0, false), "the same again");
    }
}

/// Some days with 2 or 3 computers that record one program under three names: apps are merged, databases are merged and
/// put back, and 1.x makes a row again.
fn play_split(seed: u64, full: bool) {
    let _run = Run(format!("seed {seed}, one program with three names, full hours: {full}"));
    let mut r = Rng(seed * 6007 + 5);
    let host = |i: usize| ["a", "b", "c"][i];
    let n = 2 + r.below(2) as usize;
    let mut pcs: Vec<Pc> = (0..n).map(|i| Pc::new(host(i), pc(host(i)), Truth::new())).collect();
    for (d, h) in (1..=7).flat_map(|d| [(d, 9), (d, 10)]) {
        for i in 0..n {
            let p = &mut pcs[i];
            for name in SPLIT {
                if r.below(10) >= 4 {
                    continue;
                }
                let most = if full && r.below(10) < 4 { 3000 } else { 60 };
                let secs = 1 + r.below(most) as i64;
                // some rows come from before this version, which compared exactly
                let row = |p: &Pc| Some(q(&p.db, &format!("SELECT MIN(ID) FROM AppModels WHERE Name='{name}'"))).filter(|id| *id > 0);
                let id = match row(p) {
                    Some(id) if d < 3 => id,
                    None if d < 3 && q(&p.db, "SELECT COUNT(*) FROM AppAliasModels") == 0 => p.insert(name),
                    _ => p.db.ensure_app(name, "", "", "").unwrap().id,
                };
                p.put(id, name, d, h, secs);
            }
            if r.one_in(5) {
                let backup = (copy(&p.db), p.truth.clone());
                p.backups.push(backup);
            }
            if r.below(100) < 15 {
                let mut ids: Vec<i64> = p.db.all_apps().unwrap().iter().filter(|a| a.name != "code").map(|a| a.id).collect();
                if ids.len() > 1 {
                    let (mut s, mut t) = (ids.swap_remove(r.below(ids.len() as u64) as usize), ids[r.below(ids.len() as u64) as usize]);
                    // A row 1.x made again goes back to the app its name was merged into. In another one it would take the
                    // name along, and where both databases meet nobody knows any more that its old time is in the first.
                    let again = "FROM AppModels a JOIN AppAliasModels l ON l.Name=a.Name AND l.AppID<>a.ID ORDER BY a.ID LIMIT 1";
                    let (row, app) = (q(&p.db, &format!("SELECT (SELECT a.ID {again})")), q(&p.db, &format!("SELECT (SELECT l.AppID {again})")));
                    if row > 0 {
                        (s, t) = if s < t { (row, app) } else { (app, row) };
                    }
                    let m = p.db.merge_apps(s, t).unwrap();
                    assert!(full || m.total == m.source + m.target);
                    p.check_programs(full);
                }
            }
            if r.below(100) < 8 {
                let gone: Vec<String> = {
                    let c = p.db.conn();
                    let mut s = c.prepare("SELECT Name FROM AppAliasModels WHERE Name NOT IN (SELECT Name FROM AppModels) ORDER BY Name").unwrap();
                    s.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
                };
                if !gone.is_empty() {
                    let name = &gone[r.below(gone.len() as u64) as usize];
                    let id = p.insert(name);
                    p.put(id, name, d, h, 7);
                    p.check_programs(full);
                }
            }
            if !p.backups.is_empty() && r.one_in(10) {
                if r.one_in(2) {
                    let (db, truth) = p.backups.swap_remove(r.below(p.backups.len() as u64) as usize);
                    p.import(&db, &truth, full);
                } else {
                    let (db, truth) = &p.backups[r.below(p.backups.len() as u64) as usize];
                    let (db, truth) = (start_from(db, host(i), d), truth.clone());
                    p.restarts += 1;
                    p.origin = format!("{}{}", host(i), p.restarts);
                    (p.db, p.truth) = (db, truth);
                    p.check_programs(full);
                }
            }
            let j = r.below(n as u64) as usize;
            if j != i && r.one_in(2) {
                let [one, two] = pcs.get_disjoint_mut([i, j]).unwrap();
                one.import(&two.db, &two.truth, full);
            }
        }
    }
}

#[test]
fn one_program_with_three_names() {
    for seed in 0..40 * more() {
        play_split(seed, false);
        play_split(seed, true);
    }
}
