//! Tests of `app_merge.rs`. All dates are in January 2026. What imports do with merged apps is in `merge_tests.rs`.

use super::*;
use crate::config::{Link, Reminder, ReminderKind};
use crate::db::parse_dt;
use crate::session::TitleSpan;

fn at(s: &str) -> NaiveDateTime {
    parse_dt(&format!("2026-01-{s}")).unwrap()
}

/// The apps get the ids 1, 2, …
fn with(apps: &[&str]) -> Db {
    let db = Db::open_in_memory().unwrap();
    for (i, a) in apps.iter().enumerate() {
        db.conn().execute("INSERT INTO AppModels (ID, Name) VALUES (?1, ?2)", params![i as i64 + 1, a]).unwrap();
    }
    db
}

fn rec(db: &Db, app: &str, start: &str, secs: i64) {
    assert!(db.record_app_duration(app, secs, at(start)).unwrap());
}

/// Time with a window title; "" = other windows.
fn titled(db: &Db, app: &str, title: &str, start: &str, seconds: i64) {
    rec(db, app, start, seconds);
    let title = Some(title).filter(|t| !t.is_empty()).map(Into::into);
    db.record_title_spans(&[TitleSpan { process: app.into(), start: at(start), seconds, title }]).unwrap();
}

fn run(db: &Db, sql: &str) {
    db.conn().execute_batch(sql).unwrap();
}

fn q(db: &Db, sql: &str) -> i64 {
    db.conn().query_row(sql, [], |r| r.get::<_, Option<i64>>(0)).unwrap().unwrap_or(0)
}

/// The rows of a query with one column.
fn list(db: &Db, sql: &str) -> Vec<String> {
    let c = db.conn();
    let mut s = c.prepare(sql).unwrap();
    s.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
}

fn hours(db: &Db) -> Vec<String> {
    list(db, "SELECT COALESCE(substr(DataTime,9,5),'-')||' '||AppModelID||' '||COALESCE(Time,'-') FROM HoursLogModels ORDER BY DataTime, AppModelID, ID")
}

fn days(db: &Db) -> Vec<String> {
    list(db, "SELECT substr(Date,9,2)||' '||AppModelID||' '||Time FROM DailyLogModels ORDER BY Date, AppModelID, ID")
}

fn names(db: &Db) -> Vec<String> {
    list(db, "SELECT Name FROM AppModels ORDER BY ID")
}

fn aliases(db: &Db) -> Vec<String> {
    list(db, "SELECT Name||' '||AppID FROM AppAliasModels ORDER BY Name")
}

fn titles(db: &Db) -> Vec<String> {
    list(
        db,
        "SELECT (l.Hour%10000)||' '||l.AppModelID||' '||COALESCE(t.Title,'?')||' '||l.Time FROM TitleHourLogModels l
         LEFT JOIN WindowTitleModels t ON t.ID=l.TitleID ORDER BY l.Hour, l.TitleID=0, t.Title, l.AppModelID",
    )
}

/// Merge, with what must be true after every one.
fn merge(db: &Db, s: i64, t: i64) -> AppMerge {
    let changes = db.conn().total_changes();
    let want = db.app_merge_preview(s, t).unwrap();
    assert_eq!(db.conn().total_changes(), changes, "a preview only reads");
    let out = db.merge_apps(s, t).unwrap();
    assert_eq!(out, want);
    assert!(out.total <= out.source + out.target, "{out:?}");
    for k in SLOT_KINDS.iter().filter(|k| k.of == SlotItem::App) {
        assert_eq!(q(db, &format!("SELECT COUNT(*) FROM {} WHERE {}={s}", k.table, k.item)), 0, "{}", k.table);
        assert_eq!(q(db, &format!("SELECT COUNT(*) FROM {} WHERE {}>{}", k.table, k.secs, k.cap)), 0, "{}", k.table);
    }
    for t in ["WindowTitleModels", "TitleHourLogModels"] {
        assert_eq!(q(db, &format!("SELECT COUNT(*) FROM {t} WHERE AppModelID={s}")), 0, "{t}");
    }
    assert_eq!(q(db, &format!("SELECT COUNT(*) FROM ImportSlotModels WHERE Kind<4 AND ItemID={s}")), 0);
    assert_eq!(q(db, &format!("SELECT TotalTime FROM AppModels WHERE ID={t}")), out.total);
    assert_eq!(q(db, &format!("SELECT SUM(Time) FROM DailyLogModels WHERE AppModelID={t} AND Date>'2'")), out.total);
    assert!(db.app_by_id(s).unwrap().is_none());
    assert_eq!(db.repair_titles().unwrap(), 0);
    out
}

#[test]
fn time_is_added_up_and_never_too_long() {
    let db = with(&["tg", "Telegram", "code"]);
    rec(&db, "tg", "05 10:00:00", 3000);
    rec(&db, "tg", "05 11:00:00", 500);
    rec(&db, "Telegram", "05 10:00:00", 1200);
    rec(&db, "Telegram", "06 09:00:00", 700);
    rec(&db, "code", "05 10:00:00", 60);
    for app in ["tg", "Telegram"] {
        db.record_link_duration(app, 2000, at("05 10:00:00")).unwrap();
    }
    let m = merge(&db, 1, 2);
    assert_eq!((m.source, m.target, m.total, m.titles), (3500, 1900, 4800, 0));
    assert_eq!(hours(&db), ["05 10 2 3600", "05 10 3 60", "05 11 2 500", "06 09 2 700"]);
    assert_eq!(days(&db), ["05 2 4100", "05 3 60", "06 2 700"]);
    assert_eq!(q(&db, "SELECT Time FROM LinkLogModels"), 3600);
    assert_eq!((names(&db), aliases(&db)), (vec!["Telegram".to_string(), "code".into()], vec!["tg 2".to_string()]));

    // what comes later goes there too, and the row keeps what it says about its own program
    let t = db.ensure_app("tg", "old", r"C:\old\tg.exe", "tg.png").unwrap();
    assert_eq!((t.id, t.name.as_str(), t.file.as_str()), (2, "Telegram", ""));
    rec(&db, "TG", "07 09:00:00", 40);
    db.record_link_duration("tg", 30, at("07 09:00:00")).unwrap();
    assert_eq!((q(&db, "SELECT SUM(Time) FROM DailyLogModels WHERE AppModelID=2"), q(&db, "SELECT COUNT(*) FROM AppModels")), (4840, 2));
}

/// What 1.x leaves behind: several rows of one hour, rows of 0 s, and dates nobody can read.
#[test]
fn odd_rows() {
    let db = with(&["tg", "Telegram"]);
    run(
        &db,
        "INSERT INTO HoursLogModels (DataTime, Time, AppModelID) VALUES ('2026-01-05 10:00:00',2000,1),('2026-01-05 10:00:00',2000,1),('2026-01-05 11:00:00',0,1),
           ('',5,1),(NULL,6,1),('2026-01-05 12:00:00',300,2),('2026-01-05 12:00:00',400,2),('2026-01-05 13:00:00',NULL,2);
         INSERT INTO DailyLogModels (Date, Time, AppModelID) VALUES ('2026-01-05 00:00:00',4000,1),('2026-01-05 00:00:00',700,2),('',0,1);",
    );
    let m = merge(&db, 1, 2);
    assert_eq!((m.source, m.target, m.total), (4000, 700, 4700), "400 s of the day are in no hour");
    assert_eq!(q(&db, "SELECT COUNT(*) FROM HoursLogModels WHERE AppModelID=2 AND COALESCE(DataTime,'')=''"), 2);
    assert_eq!(hours(&db).iter().filter(|h| h.starts_with("05")).collect::<Vec<_>>(), ["05 10 2 3600", "05 12 2 300", "05 12 2 400", "05 13 2 -"]);
}

/// `(day of the source, of the target, what it is afterwards)`; both have the same 3000 s in one hour.
#[test]
fn days_that_do_not_fit_their_hours() {
    for (s, t, want) in [(0, 3000, 3000), (10, 10, 20), (1000, 0, 1000), (3000, 3000, 3600), (3500, 3000, 4100), (0, 0, 0)] {
        let db = with(&["tg", "Telegram"]);
        run(
            &db,
            "INSERT INTO HoursLogModels (DataTime, Time, AppModelID) VALUES ('2026-01-05 10:00:00',3000,1),('2026-01-05 10:00:00',3000,2)",
        );
        for (id, secs) in [(1, s), (2, t)].iter().filter(|x| x.1 > 0) {
            run(&db, &format!("INSERT INTO DailyLogModels (Date, Time, AppModelID) VALUES ('2026-01-05 00:00:00',{secs},{id})"));
        }
        assert_eq!(merge(&db, 1, 2).total, want, "{s} + {t}");
    }
    let db = with(&["tg", "Telegram"]);
    run(&db, "INSERT INTO DailyLogModels (Date, Time, AppModelID) VALUES ('2026-01-05 00:00:00',72000,1),('2026-01-05 00:00:00',36000,2)");
    assert_eq!(merge(&db, 1, 2).total, 86_400);
}

#[test]
fn the_row_is_filled_up() {
    let texts = |db: &Db| {
        let a = db.app_by_id(2).unwrap().unwrap();
        (a.alias, a.description, a.file, a.icon_file, a.category_id)
    };
    let s = |v: &str| v.to_string();
    let db = with(&["tg", "Telegram"]);
    run(
        &db,
        "INSERT INTO CategoryModels (ID, Name) VALUES (1,'Chat'),(2,'Work');
         UPDATE AppModels SET Alias='A', Description='D', File='F', IconFile='I', CategoryID=1 WHERE ID=1;
         UPDATE AppModels SET Description='mine', CategoryID=99 WHERE ID=2",
    );
    let m = merge(&db, 1, 2);
    assert_eq!((m.category_id, m.icon_file.as_str()), (1, "I"), "its own category is gone");
    assert_eq!(texts(&db), (s("A"), s("mine"), s("F"), s("I"), 1));

    let db = with(&["tg", "Telegram"]);
    run(
        &db,
        "INSERT INTO CategoryModels (ID, Name) VALUES (1,'Chat'),(2,'Work');
         UPDATE AppModels SET Alias='A'||ID, Description='D'||ID, File='F'||ID, IconFile='I'||ID, CategoryID=ID",
    );
    let m = merge(&db, 1, 2);
    assert_eq!((m.category_id, m.icon_file.as_str()), (2, "I2"));
    assert_eq!(texts(&db), (s("A2"), s("D2"), s("F2"), s("I2"), 2));
}

#[test]
fn window_titles_move() {
    let db = with(&["tg", "Telegram", "code"]);
    titled(&db, "tg", "a", "05 10:00:00", 1800);
    titled(&db, "tg", "b", "05 10:30:00", 1800);
    titled(&db, "Telegram", "a", "05 10:00:00", 1800);
    // of an hour that is full, one second is less than nothing
    titled(&db, "tg", "x", "05 11:00:00", 3600);
    titled(&db, "Telegram", "y", "05 11:00:00", 1);
    titled(&db, "tg", "b", "05 12:00:00", 60);
    titled(&db, "tg", "", "05 12:01:00", 30);
    titled(&db, "code", "b", "05 12:00:00", 7);
    titled(&db, "Telegram", "z", "05 13:00:00", 9);
    let m = merge(&db, 1, 2);
    assert_eq!(m.titles, 3);
    assert_eq!(titles(&db), ["510 2 a 2400", "510 2 b 1200", "511 2 x 3599", "512 2 b 60", "512 3 b 7", "512 2 ? 30", "513 2 z 9"]);
    assert_eq!(list(&db, "SELECT AppModelID||Title FROM WindowTitleModels ORDER BY 1"), ["2a", "2b", "2x", "2z", "3b"], "y is used nowhere");
    // recorded under the old name
    titled(&db, "tg", "b", "05 14:00:00", 5);
    assert_eq!(titles(&db).last().unwrap(), "514 2 b 5");
}

#[test]
fn window_rules_move() {
    let rules = |db: &Db| list(db, "SELECT Kind||' '||Process||' '||Pattern||' '||CategoryID FROM CategoryRuleModels ORDER BY ID");
    let insert = "INSERT INTO CategoryModels (ID, Name) VALUES (1,'Chat'),(2,'Work'); INSERT INTO CategoryRuleModels (Kind, Process, Pattern, CategoryID) VALUES ";
    let db = with(&["tg", "Telegram"]);
    run(&db, &format!("{insert} ('title','tg','*work*',2),('title','TG.exe','same*',2),('title','Telegram','SAME*',1),('title','tg','plan',0),('title','code','x',1),('app','','tg*',1)"));
    merge(&db, 1, 2);
    assert_eq!(rules(&db), ["title Telegram *work* 2", "title Telegram SAME* 1", "title Telegram plan 0", "title code x 1", "app  tg* 1"]);
    // rules know no case: these are the target's already
    let db = with(&["telegram", "Telegram"]);
    run(&db, &format!("{insert} ('title','telegram','*work*',2)"));
    merge(&db, 1, 2);
    assert_eq!(rules(&db), ["title telegram *work* 2"]);
}

#[test]
fn cleared_time_stays_away() {
    let db = with(&["tg", "Telegram"]);
    rec(&db, "tg", "05 10:00:00", 600);
    db.clear_app_at(1, None, at("05 10:10:00")).unwrap();
    titled(&db, "tg", "a", "05 10:10:00", 100);
    db.clear_titles_at(Some(1), at("05 10:12:00")).unwrap();
    merge(&db, 1, 2);
    // the session that was open the whole time
    titled(&db, "tg", "a", "05 10:05:00", 600);
    assert_eq!(hours(&db), ["05 10 2 400"], "100 s, and 300 s after the clear");
    assert_eq!(titles(&db), ["510 2 a 180"]);
}

#[test]
fn what_is_refused() {
    let db = with(&["chrome", "msedge", "code", ""]);
    rec(&db, "chrome", "05 10:00:00", 60);
    let before = db.conn().total_changes();
    assert!(matches!(db.merge_apps(1, 3), Err(AppMergeError::Browser)));
    assert!(matches!(db.app_merge_preview(1, 3), Err(AppMergeError::Browser)));
    for (s, t) in [(1, 1), (1, 99), (99, 1), (3, 4)] {
        assert!(matches!(db.merge_apps(s, t), Err(AppMergeError::Failed(_))), "{s} into {t}");
    }
    assert_eq!(db.conn().total_changes(), before);
    assert_eq!(names(&db).len(), 4);
    merge(&db, 1, 2);
    merge(&db, 3, 2);
}

#[test]
fn one_after_the_other() {
    let db = with(&["tdesktop", "tg", "telegram", "Telegram"]);
    for (i, app) in ["tdesktop", "tg", "telegram", "Telegram"].iter().enumerate() {
        rec(&db, app, &format!("05 1{i}:00:00"), 100);
    }
    merge(&db, 1, 2);
    merge(&db, 2, 4);
    merge(&db, 3, 4);
    assert_eq!((aliases(&db), days(&db)), (vec!["tdesktop 4".into(), "telegram 4".into(), "tg 4".into()], vec!["05 4 400".to_string()]));
    for app in ["tdesktop", "TDesktop", "tg", "telegram", "Telegram"] {
        assert_eq!(db.app_by_name(app).unwrap().unwrap().id, 4, "{app}");
    }
    // Windows says which name the program has: the row follows, and both ways to write it still lead there
    assert_eq!(db.ensure_app("telegram", "", "", "").unwrap().name, "telegram");
    assert_eq!((names(&db), db.app_by_name("Telegram").unwrap().unwrap().id), (vec!["telegram".to_string()], 4));

    // 1.x made a row again; what is new goes on to the app it was merged into
    run(&db, "INSERT INTO AppModels (ID, Name) VALUES (9,'tg'); INSERT INTO DailyLogModels (Date, Time, AppModelID) VALUES ('2026-01-06 00:00:00',50,9)");
    rec(&db, "tg", "06 10:00:00", 5);
    assert_eq!(days(&db), ["05 4 400", "06 4 5", "06 9 50"]);
    let other = with(&["telegram"]);
    run(&other, "INSERT INTO AppAliasModels (Name, AppID) VALUES ('tg', 1); INSERT INTO AppModels (ID, Name) VALUES (9,'tg')");
    merge(&db, 9, 4);
    // `telegram` is the name of the row now
    assert_eq!((aliases(&db), days(&db)), (vec!["tdesktop 4".into(), "tg 4".to_string()], vec!["05 4 400".into(), "06 4 55".to_string()]));
    // the other way round: that row is an app of its own then
    merge(&other, 1, 9);
    assert_eq!((aliases(&other), names(&other)), (vec!["telegram 9".to_string()], vec!["tg".to_string()]));
    assert_eq!(other.app_by_name("tg").unwrap().unwrap().id, 9);
}

/// SQLite gives the id of the deleted row out again.
#[test]
fn a_reused_id_starts_empty() {
    let db = with(&["Telegram", "tg"]);
    titled(&db, "tg", "a", "05 10:00:00", 60);
    db.clear_app_at(2, None, at("05 10:01:00")).unwrap();
    merge(&db, 2, 1);
    assert_eq!(db.ensure_app("new", "", "", "").unwrap().id, 2);
    titled(&db, "new", "b", "05 10:00:00", 50);
    assert_eq!((days(&db), titles(&db)), (vec!["05 2 50".to_string()], vec!["510 2 b 50".to_string()]));
    assert_eq!(db.leads_to("new"), None);
}

#[test]
fn settings_follow() {
    let link = |name: &str, list: &[&str]| Link { name: name.into(), process_list: list.iter().map(|s| s.to_string()).collect() };
    let rule = |id: i64, target_id: i64, enabled: bool| Reminder { id, target_id, enabled, ..Default::default() };
    let m = AppMerge { source_name: "tg".into(), target_name: "Telegram".into(), ..Default::default() };
    let mut c = Config { links: vec![link("a", &["TG", "code"]), link("b", &["code", "telegram", "tg", "tg"]), link("c", &["Telegram", "telegram"])], ..Default::default() };
    c.behavior.ignore_process_list = vec!["tg".into()];
    c.behavior.process_white_list = vec!["tg".into()];
    c.reminders = vec![rule(1, 5, true), rule(2, 1, true)];
    c.reminders.push(Reminder { kind: ReminderKind::Category, ..rule(3, 1, true) });
    follow(&mut c, &m, 1, 2);
    assert_eq!(c.links, [link("a", &["Telegram", "code"]), link("b", &["code", "telegram"]), link("c", &["Telegram", "telegram"])]);
    assert_eq!((c.behavior.ignore_process_list, c.behavior.process_white_list), (vec!["tg".to_string()], vec!["tg".to_string()]));
    assert_eq!(c.reminders.iter().map(|r| (r.id, r.target_id)).collect::<Vec<_>>(), [(1, 5), (2, 2), (3, 1)]);
}

#[test]
fn which_backups_go() {
    let all = |list: &[&str]| -> Vec<((NaiveDateTime, u32), PathBuf)> {
        list.iter().enumerate().map(|(i, s)| ((at(&format!("{s}:00")), 1), PathBuf::from(i.to_string()))).collect()
    };
    let gone = |list: &[&str], new: &str| -> Vec<String> {
        let all = all(list);
        to_drop(&all, Path::new(new)).iter().map(|p| p.to_string_lossy().into_owned()).collect()
    };
    assert_eq!(gone(&[], ""), Vec::<String>::new());
    assert_eq!(gone(&["05 10:00", "05 11:00"], "1"), Vec::<String>::new());
    assert_eq!(gone(&["05 10:00", "05 11:00", "05 12:00"], "2"), Vec::<String>::new());
    assert_eq!(gone(&["05 10:00", "05 11:00", "05 12:00", "05 13:00"], "3"), ["1"]);
    assert_eq!(gone(&["03 10:00", "04 11:00", "05 12:00"], "2"), ["0"]);
    assert_eq!(gone(&["03 10:00", "04 11:00", "05 12:00", "05 13:00", "05 14:00"], "0"), ["1"], "the one just made, whatever the clock says");
}

#[test]
fn a_backup_is_made_first() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let db = Db::open(&root.join("Data").join("data.db")).unwrap();
    let backups = || crate::legacy::own_backups(root, BEFORE_MERGE);
    for i in 0..6 {
        db.ensure_app(&format!("app{i}"), "", "", "").unwrap();
        rec(&db, &format!("app{i}"), &format!("05 1{i}:00:00"), 100);
    }
    db.ensure_app("chrome", "", "", "").unwrap();
    let folder = root.join("Data").join("backup");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("data-before-merge-mine.db"), "x").unwrap();
    // not more: all of them are made in one second
    for i in 0..4 {
        assert_eq!(merge_with_backup(&db, root, i + 1, 6).unwrap().total, 100 * (i + 2));
    }
    let left = backups();
    assert_eq!(left.len(), 3);
    let sum = |p: &Path| Connection::open(p).unwrap().query_row("SELECT COUNT(*) FROM AppModels", [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(left.iter().map(|b| sum(&b.1)).collect::<Vec<_>>(), [7, 5, 4], "before the first one, and the last two");
    // nothing is left behind when it does not work
    assert!(matches!(merge_with_backup(&db, root, 7, 6), Err(AppMergeError::Browser)));
    assert!(matches!(merge_with_backup(&db, root, 1, 6), Err(AppMergeError::Failed(_))));
    assert_eq!((backups(), std::fs::read_dir(&folder).unwrap().count()), (left, 4));
}
