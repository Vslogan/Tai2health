//! Category files (#207): the categories with their rules and folders, and what is sorted into them, as JSON to carry to
//! another computer. No recorded time. Importing only adds, see `cat_add.rs`.

use std::collections::{BTreeMap, HashMap};

use anyhow::Result;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::app_names::find_app;
use crate::cat_add::{folders_of, Adder, NewCategory, COLORS};
use crate::db::Db;
use crate::rules::{category_for, RuleKind};
use crate::{site_share, url, web};

const FORMAT: &str = "tai-categories";
const VERSION: u64 = 1;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct CategoryFile {
    format: String,
    version: u64,
    app_categories: Vec<AppEntry>,
    site_categories: Vec<SiteEntry>,
    /// Process name -> name of the category.
    apps: BTreeMap<String, String>,
    /// Domain -> name of the website category.
    sites: BTreeMap<String, String>,
    /// Domain -> name of the app category its time counts for.
    sites_in_app_categories: BTreeMap<String, String>,
    /// Windows sorted by their title.
    title_rules: Vec<TitleEntry>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct AppEntry {
    name: String,
    color: String,
    icon: String,
    directory_match: bool,
    directories: Vec<String>,
    rules: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct SiteEntry {
    name: String,
    color: String,
    icon: String,
    rules: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct TitleEntry {
    /// Process name.
    app: String,
    title: String,
    /// "" = they count with the app, whatever wider rules say.
    category: String,
}

/// What an import added, or would add.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryImport {
    pub categories: usize,
    /// Rules and folders.
    pub rules: usize,
    /// Rules and folders another category here has already.
    pub skipped_rules: usize,
    /// Apps and websites that are in a category now.
    pub apps: usize,
    pub sites: usize,
    /// Websites that count for an app category now.
    pub mapped_sites: usize,
    /// Apps and websites that were in a category before.
    pub kept: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum FileError {
    #[error("not a category file")]
    Bad,
    #[error("a category file of a newer version")]
    Newer,
}

impl CategoryFile {
    pub fn parse(bytes: &[u8]) -> Result<Self, FileError> {
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        let v: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| FileError::Bad)?;
        let version = v["Version"].as_u64().filter(|n| *n > 0 && v["Format"] == FORMAT).ok_or(FileError::Bad)?;
        // Before the rest is looked at: it may have another shape.
        if version > VERSION {
            return Err(FileError::Newer);
        }
        serde_json::from_value(v).map_err(|_| FileError::Bad)
    }

    pub fn to_text(&self) -> Result<String> {
        Ok(serde_json::to_string_pretty(self)? + "\n")
    }
}

/// The emoji of the category editor, as 1.x stores them.
const EMOJI: (&str, &str) = ("pack://application:,,,/Tai;component/Resources/Emoji/(", ").png");
const EMOJI_COUNT: u32 = 44;

/// `emoji:12` for an emoji; other icons are files of this computer and stay out.
fn icon_out(file: &str) -> String {
    let n = file.strip_prefix(EMOJI.0).and_then(|s| s.strip_suffix(EMOJI.1)).and_then(|n| n.parse::<u32>().ok());
    n.map(|n| format!("emoji:{n}")).unwrap_or_default()
}

fn icon_in(icon: &str) -> String {
    let n = icon.strip_prefix("emoji:").and_then(|n| n.parse().ok()).filter(|n| (1..=EMOJI_COUNT).contains(n)).unwrap_or(1);
    format!("{}{n}{}", EMOJI.0, EMOJI.1)
}

/// The colour goes into the style of the pages: anything else than `#rrggbb` and its kin becomes the `n`th fixed one.
fn color_in(color: &str, n: usize) -> String {
    let c = color.trim();
    let ok = c.strip_prefix('#').is_some_and(|h| matches!(h.len(), 3 | 4 | 6 | 8) && h.bytes().all(|b| b.is_ascii_hexdigit()));
    if ok { c.to_string() } else { COLORS[n % COLORS.len()].to_string() }
}

/// The categories of a file by name. One that is only mentioned gets a colour and the first emoji.
struct Named(HashMap<String, NewCategory>);

impl Named {
    fn new<'a>(all: impl Iterator<Item = (&'a String, &'a String, &'a String)>) -> Self {
        let mut out = HashMap::new();
        for (i, (name, color, icon)) in all.enumerate() {
            let name = name.trim();
            out.entry(name.to_string()).or_insert_with(|| NewCategory { name: name.into(), color: color_in(color, i), icon_file: icon_in(icon) });
        }
        Named(out)
    }

    /// None = no name.
    fn get(&mut self, name: &str) -> Option<NewCategory> {
        let name = name.trim();
        let n = self.0.len();
        let new = || NewCategory { name: name.into(), color: color_in("", n), icon_file: icon_in("") };
        (!name.is_empty()).then(|| self.0.entry(name.to_string()).or_insert_with(new).clone())
    }
}

fn pairs(c: &Connection, sql: &str) -> Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    let mut s = c.prepare(sql)?;
    let mut rows = s.query([])?;
    while let Some(r) = rows.next()? {
        // Two rows of one name: the first is the one in use.
        out.entry(r.get(0)?).or_insert(r.get(1)?);
    }
    Ok(out)
}

pub fn export_categories(db: &Db) -> Result<CategoryFile> {
    let c = db.conn();
    let rules = |kind: RuleKind, id: i64| -> Result<Vec<String>> {
        let mut s = c.prepare_cached("SELECT Pattern FROM CategoryRuleModels WHERE Kind=?1 AND CategoryID=?2 ORDER BY ID")?;
        let v = s.query_map(params![kind.name(), id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(v)
    };
    let mut out = CategoryFile { format: FORMAT.into(), version: VERSION, ..Default::default() };
    let mut s = c.prepare(
        "SELECT ID, TRIM(Name), COALESCE(Color,''), COALESCE(IconFile,''), COALESCE(IsDirectoryMath,0)<>0, Directories
         FROM CategoryModels WHERE TRIM(COALESCE(Name,''))<>'' ORDER BY ID",
    )?;
    let mut rows = s.query([])?;
    while let Some(r) = rows.next()? {
        out.app_categories.push(AppEntry {
            name: r.get(1)?,
            color: r.get(2)?,
            icon: icon_out(&r.get::<_, String>(3)?),
            directory_match: r.get(4)?,
            directories: folders_of(r.get(5)?),
            rules: rules(RuleKind::App, r.get(0)?)?,
        });
    }
    let mut s = c.prepare(
        "SELECT ID, TRIM(Name), COALESCE(Color,''), COALESCE(IconFile,'') FROM WebSiteCategoryModels WHERE TRIM(COALESCE(Name,''))<>'' ORDER BY ID",
    )?;
    let mut rows = s.query([])?;
    while let Some(r) = rows.next()? {
        out.site_categories.push(SiteEntry {
            name: r.get(1)?,
            color: r.get(2)?,
            icon: icon_out(&r.get::<_, String>(3)?),
            rules: rules(RuleKind::Site, r.get(0)?)?,
        });
    }
    out.apps = pairs(
        &c,
        "SELECT i.Name, TRIM(c.Name) FROM AppModels i JOIN CategoryModels c ON c.ID=i.CategoryID
         WHERE COALESCE(i.Name,'')<>'' AND TRIM(COALESCE(c.Name,''))<>'' ORDER BY i.ID",
    )?;
    out.sites = pairs(
        &c,
        "SELECT i.Domain, TRIM(c.Name) FROM WebSiteModels i JOIN WebSiteCategoryModels c ON c.ID=i.CategoryID
         WHERE COALESCE(i.Domain,'')<>'' AND TRIM(COALESCE(c.Name,''))<>'' ORDER BY i.ID",
    )?;
    out.sites_in_app_categories = pairs(
        &c,
        "SELECT i.Domain, TRIM(c.Name) FROM SiteAppCategoryModels m JOIN WebSiteModels i ON i.ID=m.SiteID JOIN CategoryModels c ON c.ID=m.CategoryID
         WHERE COALESCE(i.Domain,'')<>'' AND TRIM(COALESCE(c.Name,''))<>'' ORDER BY i.ID",
    )?;
    let mut s = c.prepare(
        "SELECT r.Process, r.Pattern, TRIM(COALESCE(c.Name,'')) FROM CategoryRuleModels r LEFT JOIN CategoryModels c ON c.ID=r.CategoryID
         WHERE r.Kind='title' AND r.Process<>'' AND (r.CategoryID=0 OR TRIM(COALESCE(c.Name,''))<>'') ORDER BY r.ID",
    )?;
    let mut rows = s.query([])?;
    while let Some(r) = rows.next()? {
        out.title_rules.push(TitleEntry { app: r.get(0)?, title: r.get(1)?, category: r.get(2)? });
    }
    Ok(out)
}

/// Add what is in the file, all or nothing. An app or website that was never used gets a row without time, so it is
/// sorted when it is. `dry_run`: change nothing, only count.
pub fn import_categories(db: &Db, f: &CategoryFile, dry_run: bool) -> Result<CategoryImport> {
    let mut out = CategoryImport::default();
    let mut c = db.conn();
    let tx = c.transaction()?;
    let mut to = Adder::new(&tx)?;
    let mut app_cats = Named::new(f.app_categories.iter().map(|x| (&x.name, &x.color, &x.icon)));
    let mut site_cats = Named::new(f.site_categories.iter().map(|x| (&x.name, &x.color, &x.icon)));

    for x in &f.app_categories {
        let Some(cat) = app_cats.get(&x.name) else { continue };
        to.category(RuleKind::App, &cat)?;
        for p in &x.rules {
            to.rule(RuleKind::App, &cat, p)?;
        }
        for d in &x.directories {
            to.folder(&cat, d, x.directory_match)?;
        }
    }
    for x in &f.site_categories {
        let Some(cat) = site_cats.get(&x.name) else { continue };
        to.category(RuleKind::Site, &cat)?;
        for p in &x.rules {
            to.rule(RuleKind::Site, &cat, p)?;
        }
    }

    for (name, cat) in &f.apps {
        let Some(cat) = app_cats.get(cat).filter(|_| !name.trim().is_empty()) else { continue };
        let id = match find_app(&tx, name)? {
            Some(id) => id,
            None => {
                tx.execute("INSERT INTO AppModels (Name, Alias, Description, File, CategoryID, IconFile, TotalTime) VALUES (?1,'','','',0,'',0)", [name])?;
                tx.last_insert_rowid()
            }
        };
        let done = to.sort(RuleKind::App, id, &cat)?;
        *(if done { &mut out.apps } else { &mut out.kept }) += 1;
    }

    // What the file says about a new website goes before what its main domain or the rules here would give it.
    let site = |domain: &str| -> Result<i64> {
        if let Some(id) = web::find_site(&tx, domain)? {
            return Ok(id);
        }
        let category = if f.sites.contains_key(domain) { 0 } else { category_for(&tx, RuleKind::Site, domain, "") };
        let id = web::insert_site(&tx, domain, category)?;
        if !f.sites_in_app_categories.contains_key(domain) {
            site_share::inherit(&tx, id, domain)?;
        }
        Ok(id)
    };
    for (domain, cat) in &f.sites {
        let Some(cat) = site_cats.get(cat).filter(|_| is_domain(domain)) else { continue };
        let done = to.sort(RuleKind::Site, site(domain)?, &cat)?;
        *(if done { &mut out.sites } else { &mut out.kept }) += 1;
    }
    for (domain, cat) in &f.sites_in_app_categories {
        let Some(cat) = app_cats.get(cat).filter(|_| is_domain(domain)) else { continue };
        out.mapped_sites += to.count_site_in(site(domain)?, &cat)? as usize;
    }

    for x in &f.title_rules {
        to.window_rule(&x.app, &x.title, app_cats.get(&x.category).as_ref())?;
    }

    (out.categories, out.rules, out.skipped_rules) = (to.created, to.added, to.skipped);
    if dry_run {
        return Ok(out); // dropping the transaction takes everything back
    }
    drop(to);
    tx.commit()?;
    drop(c);
    db.apps_changed();
    db.web_changed();
    db.titles_changed();
    log::info!("categories imported: {out:?}");
    Ok(out)
}

/// As websites are stored: no scheme, no path.
fn is_domain(s: &str) -> bool {
    !s.trim().is_empty() && url::domain(s) == s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{Category, WebCategory};

    fn emoji(n: u32) -> String {
        icon_in(&format!("emoji:{n}"))
    }

    fn app_cat(db: &Db, name: &str, rules: &[&str], dirs: &[&str]) -> i64 {
        let rules: Vec<String> = rules.iter().map(|s| s.to_string()).collect();
        let cat = Category {
            name: name.into(),
            color: "#3b82f6".into(),
            icon_file: emoji(12),
            is_directory_match: !dirs.is_empty(),
            directories: dirs.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        };
        db.save_category(&cat, Some(&rules), &[]).unwrap().id
    }

    fn site_cat(db: &Db, name: &str, color: &str, rules: &[&str]) -> i64 {
        let rules: Vec<String> = rules.iter().map(|s| s.to_string()).collect();
        let cat = WebCategory { name: name.into(), color: color.into(), icon_file: emoji(3), ..Default::default() };
        db.save_web_category(&cat, Some(&rules), &[]).unwrap().id
    }

    fn app(db: &Db, name: &str, cat: i64) -> i64 {
        let id = db.ensure_app(name, "", "", "").unwrap().id;
        db.set_app_category(&[id], cat).unwrap();
        id
    }

    /// A file from before two apps were merged, or with names in another case.
    #[test]
    fn names_find_their_app() {
        let (db, to) = (Db::open_in_memory().unwrap(), Db::open_in_memory().unwrap());
        let chat = app_cat(&db, "Chat", &[], &[]);
        for name in ["tg", "TELEGRAM", "new"] {
            app(&db, name, chat);
        }
        for (p, text) in [("tg", "*news*"), ("telegram", "*NEWS*"), ("new", "*x*")] {
            crate::window_rules::add_rule(&db.conn(), p, text, chat).unwrap();
        }
        for name in ["tg", "Telegram"] {
            to.ensure_app(name, "", "", "").unwrap();
        }
        to.merge_apps(1, 2).unwrap();
        let file = export_categories(&db).unwrap();
        for apps in [2, 0] {
            assert_eq!(import_categories(&to, &file, false).unwrap().apps, apps);
        }
        let list = |sql: &str| to.conn().query_row(sql, [], |r| r.get::<_, String>(0)).unwrap();
        assert_eq!(list("SELECT group_concat(Name||' '||CategoryID) FROM (SELECT * FROM AppModels ORDER BY ID)"), "Telegram 1,new 1");
        assert_eq!(list("SELECT group_concat(Process||' '||Pattern) FROM (SELECT * FROM CategoryRuleModels ORDER BY ID)"), "Telegram *news*,new *x*");
    }

    fn site(db: &Db, domain: &str, cat: i64) -> i64 {
        let at = crate::db::parse_dt("2026-01-05 10:00:00").unwrap();
        db.record_web_duration(&format!("https://{domain}/x"), "", 60, at).unwrap();
        let id = web::find_site(&db.conn(), domain).unwrap().unwrap();
        db.set_site_category(&[id], cat).unwrap();
        id
    }

    /// Work with Code and a folder, Games; Video with a rule; github.com counts for Work, some windows of Code for Games.
    fn full() -> Db {
        let db = Db::open_in_memory().unwrap();
        let work = app_cat(&db, "Work", &["devenv*", "*\\JetBrains\\*"], &["D:\\Dev", "E:\\Src"]);
        let games = app_cat(&db, "Games", &[], &[]);
        let video = site_cat(&db, "Video", "#ef4444", &["*.bilibili.com"]);
        let code = app(&db, "Code", work);
        db.save_window_rule(None, code, "*fun*", games).unwrap();
        db.save_window_rule(None, code, "fun.rs", 0).unwrap();
        app(&db, "alone", 0);
        site(&db, "www.bilibili.com", video);
        let github = site(&db, "github.com", 0);
        db.set_app_category_members(&[], &[github], work).unwrap();
        db
    }

    fn dump(db: &Db) -> String {
        let c = db.conn();
        let mut out = String::new();
        for t in ["AppModels", "WebSiteModels", "CategoryModels", "WebSiteCategoryModels", "CategoryRuleModels", "SiteAppCategoryModels"] {
            let mut s = c.prepare(&format!("SELECT * FROM {t} ORDER BY 1")).unwrap();
            let n = s.column_count();
            let mut rows = s.query([]).unwrap();
            while let Some(r) = rows.next().unwrap() {
                out += &format!("{t} {:?}\n", (0..n).map(|i| r.get::<_, rusqlite::types::Value>(i).unwrap()).collect::<Vec<_>>());
            }
        }
        out
    }

    fn parse(text: &str) -> CategoryFile {
        CategoryFile::parse(text.as_bytes()).unwrap()
    }

    #[test]
    fn round_trip() {
        let file = export_categories(&full()).unwrap();
        let text = file.to_text().unwrap();
        for part in [r#""Format": "tai-categories""#, r#""Version": 1"#, r#""Icon": "emoji:12""#, r#""DirectoryMatch": true"#, r#""SitesInAppCategories": {"#] {
            assert!(text.contains(part), "{part} in {text}");
        }
        assert!(!text.contains("alone"));
        assert_eq!(file.title_rules.iter().map(|x| (x.title.as_str(), x.category.as_str())).collect::<Vec<_>>(), [("*fun*", "Games"), ("fun.rs", "")]);
        let new = Db::open_in_memory().unwrap();
        assert_eq!(
            import_categories(&new, &parse(&text), false).unwrap(),
            CategoryImport { categories: 3, rules: 7, apps: 1, sites: 1, mapped_sites: 1, ..Default::default() }
        );
        assert_eq!(export_categories(&new).unwrap(), file);
        // again: nothing more
        let before = dump(&new);
        assert_eq!(import_categories(&new, &file, false).unwrap(), CategoryImport { kept: 2, ..Default::default() });
        assert_eq!(dump(&new), before);
    }

    #[test]
    fn a_trial_changes_nothing() {
        let db = Db::open_in_memory().unwrap();
        app_cat(&db, "Work", &[], &[]);
        app(&db, "Code", 0);
        let before = dump(&db);
        let file = export_categories(&full()).unwrap();
        let trial = import_categories(&db, &file, true).unwrap();
        assert_eq!((trial.categories, trial.apps, trial.sites, trial.mapped_sites), (2, 1, 1, 1));
        assert_eq!(dump(&db), before);
        assert_eq!(import_categories(&db, &file, false).unwrap(), trial);
    }

    #[test]
    fn what_is_here_stays() {
        let db = Db::open_in_memory().unwrap();
        let mine = app_cat(&db, "Mine", &[], &[]);
        let tools = app_cat(&db, "Tools", &["steam*"], &[]);
        let code = app(&db, "Code", mine);
        let f = parse(
            r##"{"Format":"tai-categories","Version":1,"Apps":{"Code":"Work"," ":"Work","new":" "},
                "AppCategories":[{"Name":"Tools","Color":"#000000","Icon":"emoji:1"},{"Name":"Games","Color":"red;x","Icon":"C:\\a.png","Rules":["STEAM*","epic*"]}]}"##,
        );
        let r = import_categories(&db, &f, false).unwrap();
        assert_eq!(r, CategoryImport { categories: 1, rules: 1, skipped_rules: 1, kept: 1, ..Default::default() });
        assert_eq!(db.app_by_id(code).unwrap().unwrap().category_id, mine);
        let cats = db.categories().unwrap();
        // "Work" has only an app that is in another category: not created
        assert_eq!(cats.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Mine", "Tools", "Games"]);
        assert_eq!((cats[1].id, cats[1].color.as_str(), &cats[1].icon_file), (tools, "#3b82f6", &emoji(12)));
        // no colour and icon that can be used
        assert_eq!((cats[2].color.as_str(), &cats[2].icon_file), (COLORS[1], &emoji(1)));
        // the skipped rule is no obstacle later
        let games = Category { color: "#111111".into(), ..cats[2].clone() };
        let rules = db.category_rules(RuleKind::App, games.id).unwrap();
        assert_eq!(rules, ["epic*"]);
        db.save_category(&games, Some(&rules), &[]).unwrap();
        // a category that is only mentioned
        let f = parse(r#"{"Format":"tai-categories","Version":1,"Apps":{"new":"Other"}}"#);
        assert_eq!(import_categories(&db, &f, false).unwrap(), CategoryImport { categories: 1, apps: 1, ..Default::default() });
    }

    #[test]
    fn window_rules_of_a_file() {
        let db = Db::open_in_memory().unwrap();
        let mine = app_cat(&db, "Mine", &[], &[]);
        let word = app(&db, "WINWORD", mine);
        db.save_window_rule(None, word, "*Plan*", mine).unwrap();
        let f = parse(
            r#"{"Format":"tai-categories","Version":1,"TitleRules":[
                {"App":"winword.exe","Title":"*plan*","Category":"Other"},{"App":"WINWORD","Title":"*fun*","Category":"Fun"},
                {"App":"WINWORD","Title":"a.docx","Category":""},{"App":"WINWORD","Title":"*","Category":"Fun"},{"App":" ","Title":"x","Category":"Fun"}]}"#,
        );
        let gen = db.title_gen.load(std::sync::atomic::Ordering::Relaxed);
        // "Other" has only a rule that is here already: not created
        assert_eq!(import_categories(&db, &f, false).unwrap(), CategoryImport { categories: 1, rules: 2, skipped_rules: 1, ..Default::default() });
        assert!(db.title_gen.load(std::sync::atomic::Ordering::Relaxed) > gen);
        let name = |id: i64| db.categories().unwrap().into_iter().find(|c| c.id == id).map(|c| c.name).unwrap_or_default();
        let rules: Vec<_> = db.window_rules().unwrap().into_iter().map(|r| (r.pattern, name(r.category_id))).collect();
        let want = [("*Plan*", "Mine"), ("*fun*", "Fun"), ("a.docx", "")];
        assert_eq!(rules, want.map(|(a, b)| (a.to_string(), b.to_string())));
        assert_eq!(import_categories(&db, &f, false).unwrap(), CategoryImport { skipped_rules: 1, ..Default::default() });
    }

    #[test]
    fn websites_never_seen() {
        let db = Db::open_in_memory().unwrap();
        let fun = app_cat(&db, "Fun", &[], &[]);
        site_cat(&db, "News", "#111111", &["*.example.com"]);
        let main = site(&db, "bilibili.com", 0);
        db.set_app_category_members(&[], &[main], fun).unwrap();
        let f = parse(
            r#"{"Format":"tai-categories","Version":1,
                "Sites":{"www.bilibili.com":"Video","t.example.com":"Video","https://a.com/":"Video"},
                "SitesInAppCategories":{"live.bilibili.com":"Work","m.example.com":"Work"}}"#,
        );
        let r = import_categories(&db, &f, false).unwrap();
        assert_eq!((r.categories, r.sites, r.mapped_sites, r.kept), (2, 2, 2, 0));
        let find = |domain: &str| {
            let id = web::find_site(&db.conn(), domain).unwrap().unwrap();
            db.site_by_id(id).unwrap().unwrap()
        };
        let name = |id: i64| db.web_categories().unwrap().into_iter().find(|c| c.id == id).map(|c| c.name).unwrap_or_default();
        let bili = find("www.bilibili.com");
        assert_eq!((bili.title, bili.duration), (url::site_name("www.bilibili.com"), 0));
        // used now: still sorted
        db.record_web_duration("https://www.bilibili.com/v", "", 60, crate::db::parse_dt("2026-01-05 11:00:00").unwrap()).unwrap();
        assert_eq!((name(find("www.bilibili.com").category_id).as_str(), find("www.bilibili.com").duration), ("Video", 60));
        // the file goes before the rules here, which sort what it says nothing about
        assert_eq!((name(find("t.example.com").category_id), name(find("m.example.com").category_id)), ("Video".into(), "News".into()));
        // what the file does not map follows its main domain, like a website seen for the first time
        let work = db.categories().unwrap().into_iter().find(|c| c.name == "Work").unwrap().id;
        let counted: HashMap<i64, i64> = db.site_app_categories().unwrap().into_iter().collect();
        assert_eq!((counted[&find("www.bilibili.com").id], counted[&find("live.bilibili.com").id]), (fun, work));
        assert!(!counted.contains_key(&find("t.example.com").id));
        assert!(web::find_site(&db.conn(), "https://a.com/").unwrap().is_none());
    }

    #[test]
    fn other_files() {
        let p = |s: &str| CategoryFile::parse(s.as_bytes()).unwrap_err();
        for bad in ["", "[]", "{}", r#"{"Version":1}"#, r#"{"Format":"tai-categories"}"#, r#"{"Format":"x","Version":2}"#, r#"["a.com"]"#] {
            assert_eq!(p(bad), FileError::Bad, "{bad}");
        }
        assert_eq!(p(r#"{"Format":"tai-categories","Version":1,"Apps":[1]}"#), FileError::Bad);
        assert_eq!(p(r#"{"Format":"tai-categories","Version":2,"Apps":[1]}"#), FileError::Newer);
        assert_eq!(CategoryFile::parse(b"\xff\xfe{").unwrap_err(), FileError::Bad);
        assert!(CategoryFile::parse("\u{feff}{\"Format\":\"tai-categories\",\"Version\":1,\"More\":true}".as_bytes()).is_ok());
    }
}
