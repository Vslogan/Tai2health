//! CSV export (UTF-8 with BOM so Excel opens Chinese text correctly) and the table for 复制为表格.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::Result;
use chrono::NaiveDate;

use crate::categories::{app_display, site_display};
use crate::db::Db;
use crate::i18n::{tr, trf};

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn write_csv(path: &Path, header: &str, rows: impl Iterator<Item = Vec<String>>) -> Result<()> {
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    f.write_all(b"\xEF\xBB\xBF")?;
    writeln!(f, "{header}")?;
    for r in rows {
        writeln!(f, "{}", r.iter().map(|s| csv_field(s)).collect::<Vec<_>>().join(","))?;
    }
    f.flush()?;
    Ok(())
}

fn range_label(start: NaiveDate, end: NaiveDate) -> String {
    let month = |d: NaiveDate| trf("rs.export.month", &[("y", &d.format("%Y")), ("m", &d.format("%m"))]);
    let (a, b) = (month(start), month(end));
    if a == b { a } else { trf("rs.export.months", &[("a", &a), ("b", &b)]) }
}

/// A window title as a cell of the export. It can come from a file somebody else named, and a spreadsheet would run it
/// as a formula.
fn window_field(title: String) -> String {
    if title.starts_with(['=', '+', '-', '@']) { format!("'{title}") } else { title }
}

/// Export app and web data to CSV files in `dir`, and the window titles when the range has some. Returns the written
/// paths.
pub fn export(db: &Db, dir: &Path, start: NaiveDate, end: NaiveDate) -> Result<Vec<PathBuf>> {
    std::fs::create_dir_all(dir)?;
    let label = range_label(start, end);
    let cats: HashMap<i64, String> =
        db.categories()?.into_iter().map(|c| (c.id, c.name)).collect();
    let cat = |id: i64| cats.get(&id).cloned().unwrap_or_else(|| tr("rs.uncategorized").into());
    let (daily, hourly) = db.export_rows(start, end)?;
    let web = db.web_export_rows(start, end)?;
    let windows = db.title_export_rows(start, end)?;
    log::info!("export {start}..{end}: {} day, {} hour, {} web, {} window row(s)", daily.len(), hourly.len(), web.len(), windows.len());
    // Every app with titles has hours in the range too.
    let apps: HashMap<i64, (String, i64)> =
        if windows.is_empty() { HashMap::new() } else { hourly.iter().map(|(_, a, _)| (a.id, (a.name.clone(), a.category_id))).collect() };
    let file = |key: &'static str| dir.join(trf(key, &[("label", &label)]));
    let mut out = Vec::new();

    let p = file("rs.export.daily.file");
    write_csv(
        &p,
        tr("rs.export.daily.head"),
        daily.into_iter().map(|(t, a, s)| vec![t[..10.min(t.len())].to_string(), a.name.clone(), a.description.clone(), s.to_string(), cat(a.category_id)]),
    )?;
    out.push(p);

    let p = file("rs.export.hourly.file");
    write_csv(
        &p,
        tr("rs.export.hourly.head"),
        hourly.into_iter().map(|(t, a, s)| vec![t, a.name.clone(), a.description.clone(), s.to_string(), cat(a.category_id)]),
    )?;
    out.push(p);

    let p = file("rs.export.web.file");
    write_csv(
        &p,
        tr("rs.export.web.head"),
        web.into_iter().map(|(t, ti, u, s)| vec![t, ti, u, s.to_string()]),
    )?;
    out.push(p);

    if !windows.is_empty() {
        let p = file("rs.export.windows.file");
        write_csv(
            &p,
            tr("rs.export.windows.head"),
            windows.into_iter().filter_map(|(t, app, title, s)| {
                let (name, category) = apps.get(&app)?;
                let title = title.map_or_else(|| tr("rs.otherWindows").to_string(), window_field);
                Some(vec![t, name.clone(), title, s.to_string(), cat(*category)])
            }),
        )?;
        out.push(p);
    }
    Ok(out)
}

/// 复制为表格 (#183): apps, then sites, as tab-separated text with a header line. One row each for the whole range, most
/// used first, or one per day (`daily`, oldest day first). Covers what the CSV export covers, with the names and totals
/// of the pages. No trailing newline, so an empty range gives just the header line.
pub fn table_text(db: &Db, start: NaiveDate, end: NaiveDate, daily: bool) -> Result<String> {
    type Names = HashMap<i64, (String, i64)>;
    let apps: Names =
        db.all_apps()?.into_iter().map(|a| (a.id, (app_display(&a.name, &a.alias, a.shown_description()), a.category_id))).collect();
    let sites: Names =
        db.all_sites()?.into_iter().map(|s| (s.id, (site_display(&s.title, &s.domain, &s.alias), s.category_id))).collect();
    let app_cats: HashMap<i64, String> = db.categories()?.into_iter().map(|c| (c.id, c.name)).collect();
    let site_cats: HashMap<i64, String> = db.web_categories()?.into_iter().map(|c| (c.id, c.name)).collect();

    let mut out = String::from(tr(if daily { "rs.export.table.headDaily" } else { "rs.export.table.head" }));
    let parts = [
        (tr("rs.export.app"), db.app_day_rows(start, end)?, apps, app_cats),
        (tr("rs.export.site"), db.site_day_rows(start, end)?, sites, site_cats),
    ];
    for (kind, mut rows, names, cats) in parts {
        if !daily {
            let mut sum: HashMap<i64, i64> = HashMap::new();
            for (_, id, secs) in rows {
                *sum.entry(id).or_default() += secs;
            }
            rows = sum.into_iter().map(|(id, secs)| (String::new(), id, secs)).collect();
            rows.sort_by_key(|&(_, id, secs)| (-secs, id));
        }
        for (day, id, secs) in rows {
            let Some((name, cat)) = names.get(&id) else { continue };
            let cat = cats.get(cat).map_or(tr("rs.uncategorized"), String::as_str);
            out.push('\n');
            if daily {
                out.push_str(&day);
                out.push('\t');
            }
            out.push_str(&format!("{kind}\t{}\t{}\t{}:{:02}\t{secs}", cell(name), cell(cat), secs / 3600, secs % 3600 / 60));
        }
    }
    Ok(out)
}

/// A name that stays in its cell.
fn cell(s: &str) -> String {
    s.split(['\t', '\n', '\r']).map(str::trim).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exports_with_escaping() {
        let db = Db::open_in_memory().unwrap();
        db.ensure_app("a", "Desc, with comma", "", "").unwrap();
        let t = NaiveDate::from_ymd_opt(2026, 1, 5).unwrap().and_hms_opt(10, 0, 0).unwrap();
        db.record_app_duration("a", 30, t).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let d = t.date();
        let files = export(&db, dir.path(), d, d).unwrap();
        let text = std::fs::read_to_string(&files[0]).unwrap();
        assert!(text.starts_with('\u{feff}'));
        assert!(text.contains("\"Desc, with comma\""));
        assert!(text.contains("2026-01-05,a,"));
    }

    /// The names of the files and columns follow the language, the rows stay the same.
    #[test]
    fn exports_in_english() {
        let db = Db::open_in_memory().unwrap();
        db.ensure_app("a", "Desc", "", "").unwrap();
        let cat = db.create_category(&crate::models::Category { name: "写代码".into(), ..Default::default() }).unwrap();
        let a = db.ensure_app("b", "", "", "").unwrap();
        db.set_app_category(&[a.id], cat).unwrap();
        let t = NaiveDate::from_ymd_opt(2026, 1, 5).unwrap().and_hms_opt(10, 0, 0).unwrap();
        db.record_app_duration("a", 30, t).unwrap();
        db.record_app_duration("b", 40, t).unwrap();
        let files = |code: &str, end: NaiveDate| {
            let dir = tempfile::tempdir().unwrap();
            let paths = crate::i18n::with_lang(code, || export(&db, dir.path(), t.date(), end)).unwrap();
            paths.iter().map(|p| (p.file_name().unwrap().to_str().unwrap().to_string(), std::fs::read_to_string(p).unwrap())).collect::<Vec<_>>()
        };
        let (zh, en) = (files("zh-CN", t.date()), files("en", t.date()));
        let names = |f: &[(String, String)]| f.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>();
        assert_eq!(names(&zh), ["Tai数据(2026年01月)-每日.csv", "Tai数据(2026年01月)-时段.csv", "Tai网页统计数据(2026年01月).csv"]);
        assert_eq!(names(&en), ["Tai-apps-2026-01-daily.csv", "Tai-apps-2026-01-hourly.csv", "Tai-websites-2026-01.csv"]);
        let next = NaiveDate::from_ymd_opt(2026, 2, 3).unwrap();
        assert_eq!(files("zh-CN", next)[0].0, "Tai数据(2026年01月-2026年02月)-每日.csv");
        assert_eq!(files("en", next)[0].0, "Tai-apps-2026-01_2026-02-daily.csv");
        let heads: Vec<_> = en.iter().map(|(_, s)| s.lines().next().unwrap()).collect();
        assert_eq!(heads, ["\u{feff}Date,App,Description,Seconds,Category", "\u{feff}Hour,App,Description,Seconds,Category", "\u{feff}Time,Title,URL,Seconds"]);
        for ((_, a), (_, b)) in zh.iter().zip(&en) {
            let rows = |s: &str| s.lines().skip(1).map(str::to_string).collect::<Vec<_>>();
            assert_eq!(rows(&a.replace("未分类", "Uncategorized")), rows(b));
        }
    }

    #[test]
    fn exports_windows_when_there_are_some() {
        let db = Db::open_in_memory().unwrap();
        let d = |n| NaiveDate::from_ymd_opt(2026, 1, n).unwrap();
        let at = |n: u32, h: u32| d(n).and_hms_opt(h, 0, 0).unwrap();
        let cat = db.create_category(&crate::models::Category { name: "Work".into(), ..Default::default() }).unwrap();
        for (app, n, h, secs) in [("word", 5, 10, 600), ("chat", 5, 10, 900), ("word", 6, 9, 100), ("word", 8, 9, 100)] {
            db.ensure_app(app, "", "", "").unwrap();
            db.record_app_duration(app, secs, at(n, h)).unwrap();
        }
        db.set_app_category(&[1], cat).unwrap();
        let read = |from: u32, to: u32| {
            let dir = tempfile::tempdir().unwrap();
            let files = crate::i18n::with_lang("en", || export(&db, dir.path(), d(from), d(to))).unwrap();
            files.iter().map(|p| (p.file_name().unwrap().to_str().unwrap().to_string(), std::fs::read_to_string(p).unwrap())).collect::<Vec<_>>()
        };
        let before = read(5, 6);
        assert_eq!(before.len(), 3);

        let span = |app: &str, title: &str, n, h, seconds| crate::session::TitleSpan {
            process: app.into(),
            start: at(n, h),
            seconds,
            title: Some(title).filter(|t| !t.is_empty()).map(Into::into),
        };
        let spans = [
            span("word", "=1+1", 5, 10, 200),
            span("word", "a, \"b\"", 5, 10, 300),
            span("word", "", 5, 10, 50),
            span("chat", "x", 5, 10, 900),
            span("word", "late", 8, 9, 100),
            span("word", "half", 6, 9, 60),
            span("word", "rest", 6, 9, 40),
        ];
        db.record_title_spans(&spans).unwrap();
        // 1.x cleared a part of that hour
        db.conn().execute_batch("UPDATE HoursLogModels SET Time=50 WHERE DataTime='2026-01-06 09:00:00'").unwrap();
        let after = read(5, 6);
        assert_eq!(after.len(), 4);
        assert_eq!((&after[0], &after[2]), (&before[0], &before[2]));
        assert_eq!(after[1].1, before[1].1.replace("word,,100,Work", "word,,50,Work"));
        assert_eq!(after[3].0, "Tai-windows-2026-01.csv");
        assert_eq!(
            after[3].1,
            "\u{feff}Hour,App,Window,Seconds,Category\n\
             2026-01-05 10:00:00,chat,x,900,Uncategorized\n\
             2026-01-05 10:00:00,word,\"a, \"\"b\"\"\",300,Work\n\
             2026-01-05 10:00:00,word,'=1+1,200,Work\n\
             2026-01-05 10:00:00,word,Other windows,50,Work\n\
             2026-01-06 09:00:00,word,half,30,Work\n\
             2026-01-06 09:00:00,word,rest,20,Work\n"
        );
        assert_eq!(read(7, 7).len(), 3, "no titles in the range");
        assert_eq!(window_field("-5 °C".into()), "'-5 °C");
        assert_eq!(window_field("a=b".into()), "a=b");
    }

    /// #375: what 1.x left behind (too long, or twice) comes out as the pages show it.
    #[test]
    fn exports_no_more_than_there_is_time() {
        let db = Db::open_in_memory().unwrap();
        db.ensure_app("settings", "", "", "").unwrap();
        db.conn()
            .execute_batch(
                "INSERT INTO DailyLogModels (Date, Time, AppModelID) VALUES ('2026-01-05 00:00:00',900000,1), ('2026-01-06 00:00:00',50,1), ('2026-01-06 00:00:00',60,1);
                 INSERT INTO HoursLogModels (DataTime, Time, AppModelID) VALUES ('2026-01-05 10:00:00',3000,1), ('2026-01-05 10:00:00',3000,1);
                 INSERT INTO WebUrlModels (ID, Title, Url) VALUES (1,'a','https://a.com/');
                 INSERT INTO WebBrowseLogModels (UrlId, SiteId, LogTime, Duration) VALUES (1,1,'2026-01-05 10:00:00',90000);",
            )
            .unwrap();
        let d = |n| NaiveDate::from_ymd_opt(2026, 1, n).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let files = crate::i18n::with_lang("en", || export(&db, dir.path(), d(5), d(6))).unwrap();
        let rows = |i: usize| std::fs::read_to_string(&files[i]).unwrap().lines().skip(1).map(str::to_string).collect::<Vec<_>>();
        assert_eq!(rows(0), ["2026-01-05,settings,,86400,Uncategorized", "2026-01-06,settings,,110,Uncategorized"]);
        assert_eq!(rows(1), ["2026-01-05 10:00:00,settings,,3600,Uncategorized"]);
        assert_eq!(rows(2), ["2026-01-05 10:00:00,a,https://a.com/,3600"]);
    }

    /// #183: totals per app and site, or per day; names, categories and caps as on the pages.
    #[test]
    fn copies_a_table() {
        let db = Db::open_in_memory().unwrap();
        let d = |n| NaiveDate::from_ymd_opt(2026, 1, n).unwrap();
        let at = |n: u32, h: u32| d(n).and_hms_opt(h, 0, 0).unwrap();
        assert_eq!(table_text(&db, d(5), d(6), false).unwrap(), "类型\t名称\t分类\t时长\t秒", "nothing recorded");

        let a = db.ensure_app("code", "Visual\tStudio\nCode", "", "").unwrap();
        db.ensure_app("term", "", "", "").unwrap();
        let cat = db.create_category(&crate::models::Category { name: "写代码".into(), ..Default::default() }).unwrap();
        db.set_app_category(&[a.id], cat).unwrap();
        db.record_app_duration("code", 3600, at(5, 10)).unwrap();
        db.record_app_duration("code", 725, at(6, 10)).unwrap();
        db.record_app_duration("term", 59, at(6, 11)).unwrap();
        db.record_app_duration("term", 600, at(7, 11)).unwrap();
        // two rows for one clock hour, more than an hour together (1.x data)
        db.conn()
            .execute_batch(
                "INSERT INTO WebSiteModels (ID, Title, Domain, CategoryID) VALUES (1, 'github', 'github.com', 0);
                 INSERT INTO WebBrowseLogModels (UrlId, SiteId, LogTime, Duration) VALUES
                   (1, 1, '2026-01-06 09:00:00', 3000), (2, 1, '2026-01-06 09:00:00', 3000);",
            )
            .unwrap();

        assert_eq!(
            table_text(&db, d(5), d(6), false).unwrap(),
            "类型\t名称\t分类\t时长\t秒\n\
             应用\tVisual Studio Code\t写代码\t1:12\t4325\n\
             应用\tterm\t未分类\t0:00\t59\n\
             网站\tgithub\t未分类\t1:00\t3600"
        );
        assert_eq!(
            table_text(&db, d(5), d(6), true).unwrap(),
            "日期\t类型\t名称\t分类\t时长\t秒\n\
             2026-01-05\t应用\tVisual Studio Code\t写代码\t1:00\t3600\n\
             2026-01-06\t应用\tVisual Studio Code\t写代码\t0:12\t725\n\
             2026-01-06\t应用\tterm\t未分类\t0:00\t59\n\
             2026-01-06\t网站\tgithub\t未分类\t1:00\t3600"
        );
        assert_eq!(
            crate::i18n::with_lang("en", || table_text(&db, d(5), d(6), false)).unwrap(),
            "Type\tName\tCategory\tTime\tSeconds\n\
             App\tVisual Studio Code\t写代码\t1:12\t4325\n\
             App\tterm\tUncategorized\t0:00\t59\n\
             Website\tgithub\tUncategorized\t1:00\t3600"
        );
    }
}
