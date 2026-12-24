//! Opens a database written by the C# Tai (1.5.x) and checks we read and extend it
//! without changing its shape. Set `TAI_CSHARP_DB` to a real `data.db` to run.

use chrono::NaiveDate;
use tai_core::db::{Db, RUST_TABLES};

#[test]
fn reads_and_extends_csharp_database() {
    let Ok(src) = std::env::var("TAI_CSHARP_DB") else {
        eprintln!("TAI_CSHARP_DB not set, skipping");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("data.db");
    std::fs::copy(&src, &path).unwrap();

    let before: Vec<(String, String)> = {
        let c = rusqlite::Connection::open(&path).unwrap();
        let mut s = c.prepare("SELECT name, sql FROM sqlite_master WHERE type='table' ORDER BY name").unwrap();
        s.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect()
    };

    let db = Db::open(&path).unwrap();
    let apps = db.all_apps().unwrap();
    assert!(!apps.is_empty(), "C# database should contain apps");

    // Totals we read equal a raw SUM over the C# rows.
    // (Every app-day is capped at 24 h on read, #375; the cap is applied here too.)
    let raw: i64 = db
        .conn()
        .query_row(
            "SELECT COALESCE(SUM(t),0) FROM (SELECT MIN(SUM(Time), 86400) t FROM DailyLogModels WHERE AppModelID<>0 GROUP BY Date, AppModelID)",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let far = (NaiveDate::from_ymd_opt(2000, 1, 1).unwrap(), NaiveDate::from_ymd_opt(2100, 1, 1).unwrap());
    assert_eq!(db.total_seconds(far.0, far.1).unwrap(), raw);

    // Write new usage in the same format.
    let t = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap().and_hms_opt(9, 15, 0).unwrap();
    assert!(db.record_app_duration(&apps[0].name, 120, t).unwrap());
    let stored: String = db
        .conn()
        .query_row("SELECT DataTime FROM HoursLogModels WHERE DataTime LIKE '2026-06-01%'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(stored, "2026-06-01 09:00:00");
    drop(db);

    // Table definitions are untouched (only indexes and the Rust-only tables were added; 1.x never reads tables it
    // does not know), so C# can still open it.
    let after: Vec<(String, String)> = {
        let c = rusqlite::Connection::open(&path).unwrap();
        let mut s = c.prepare("SELECT name, sql FROM sqlite_master WHERE type='table' ORDER BY name").unwrap();
        s.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect()
    };
    let added: Vec<&str> = after.iter().filter(|t| !before.contains(t)).map(|t| t.0.as_str()).collect();
    assert!(added.iter().all(|n| RUST_TABLES.contains(n)), "unexpected new tables: {added:?}");
    let kept: Vec<(String, String)> = after.into_iter().filter(|t| !RUST_TABLES.contains(&t.0.as_str())).collect();
    assert_eq!(before, kept);
}
