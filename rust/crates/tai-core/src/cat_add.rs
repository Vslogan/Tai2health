//! Adding categories, their rules and folders that come from elsewhere: another database (`merge.rs`) or a category
//! file. What is here wins: a category with the same name keeps its colour and icon, and a rule or folder that another
//! category has is skipped. A category that would get nothing is not created.

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use rusqlite::{params, Connection};

use crate::app_names::find_app;
use crate::filter::process_key;
use crate::rules::{clean_folder, clean_rule, has_word, path_key, rule_key, RuleKind, Target};
use crate::titles::TITLE_MAX_CHARS;

/// The colours of the category editor (`CategoryEditor.vue`: twelve OKLCH hues), for a website category whose colour is
/// taken: the website pages tell the categories apart by it.
pub(crate) const COLORS: [&str; 12] = [
    "#e15955", "#d36d00", "#b08400", "#8a9500", "#37a643", "#00a388", "#009fac", "#0097d2", "#5886f2", "#9572e7", "#be62c4", "#d85891",
];

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct NewCategory {
    pub name: String,
    pub color: String,
    pub icon_file: String,
}

pub(crate) struct Adder<'a> {
    c: &'a Connection,
    names: HashMap<(RuleKind, String), i64>,
    /// Of the website categories, in lower case.
    colors: HashSet<String>,
    /// The category that has a rule.
    rules: HashMap<(RuleKind, (Target, String)), i64>,
    /// The category that has a folder.
    folders: HashMap<String, i64>,
    /// The category (0 = with the app) of a rule for windows: process and text.
    windows: HashMap<(String, String), i64>,
    /// Categories that had folders before.
    with_folders: HashSet<i64>,
    pub created: usize,
    /// Rules and folders.
    pub added: usize,
    /// Rules and folders of another category.
    pub skipped: usize,
}

impl<'a> Adder<'a> {
    /// `c`: inside the transaction everything is written in.
    pub fn new(c: &'a Connection) -> Result<Self> {
        let mut out = Adder {
            c,
            names: HashMap::new(),
            colors: HashSet::new(),
            rules: HashMap::new(),
            folders: HashMap::new(),
            windows: HashMap::new(),
            with_folders: HashSet::new(),
            created: 0,
            added: 0,
            skipped: 0,
        };
        for kind in [RuleKind::App, RuleKind::Site] {
            let mut s = c.prepare(&format!("SELECT ID, COALESCE(Name,''), COALESCE(Color,'') FROM {} ORDER BY ID", kind.categories()))?;
            let mut rows = s.query([])?;
            while let Some(r) = rows.next()? {
                let id: i64 = r.get(0)?;
                out.names.entry((kind, r.get::<_, String>(1)?.trim().to_string())).or_insert(id);
                if kind == RuleKind::Site {
                    out.colors.insert(r.get::<_, String>(2)?.to_lowercase());
                }
            }
            let mut s = c.prepare("SELECT CategoryID, Pattern FROM CategoryRuleModels WHERE Kind=?1 ORDER BY ID")?;
            let mut rows = s.query([kind.name()])?;
            while let Some(r) = rows.next()? {
                if let Some(p) = clean_rule(kind, &r.get::<_, String>(1)?) {
                    out.rules.entry((kind, rule_key(kind, &p))).or_insert(r.get(0)?);
                }
            }
        }
        let mut s = c.prepare("SELECT ID, Directories FROM CategoryModels ORDER BY ID")?;
        let mut rows = s.query([])?;
        while let Some(r) = rows.next()? {
            let id: i64 = r.get(0)?;
            for p in folders_of(r.get(1)?).iter().filter_map(|d| clean_folder(d)) {
                out.folders.entry(path_key(&p)).or_insert(id);
                out.with_folders.insert(id);
            }
        }
        let mut s = c.prepare("SELECT Process, Pattern, CategoryID FROM CategoryRuleModels WHERE Kind='title' ORDER BY ID")?;
        let mut rows = s.query([])?;
        while let Some(r) = rows.next()? {
            let key = (process_key(&r.get::<_, String>(0)?), r.get::<_, String>(1)?.to_lowercase());
            out.windows.entry(key).or_insert(r.get(2)?);
        }
        Ok(out)
    }

    /// The category of that name, created when it is not there. None = it has no name.
    pub fn category(&mut self, kind: RuleKind, new: &NewCategory) -> Result<Option<i64>> {
        let name = new.name.trim();
        if name.is_empty() {
            return Ok(None);
        }
        if let Some(id) = self.names.get(&(kind, name.to_string())) {
            return Ok(Some(*id));
        }
        let mut color = new.color.trim().to_string();
        if kind == RuleKind::Site && !color.is_empty() && self.colors.contains(&color.to_lowercase()) {
            color = COLORS.iter().find(|c| !self.colors.contains(**c)).map(|c| c.to_string()).unwrap_or_default();
        }
        self.c.execute(
            &format!("INSERT INTO {} (Name, IconFile, Color) VALUES (?1,?2,?3)", kind.categories()),
            params![name, new.icon_file, color],
        )?;
        let id = self.c.last_insert_rowid();
        // SQLite gives the id of a deleted category out again: nothing may still point at it.
        match kind {
            RuleKind::App => crate::store::forget_category(self.c, id)?,
            RuleKind::Site => {
                self.colors.insert(color.to_lowercase());
                crate::web::forget_web_category(self.c, id)?
            }
        };
        self.names.insert((kind, name.to_string()), id);
        self.created += 1;
        Ok(Some(id))
    }

    /// Whether `cat` has the rule or folder that `owner` has already; counted as skipped when another one has it.
    fn taken(&mut self, kind: RuleKind, cat: &NewCategory, owner: Option<i64>) -> bool {
        let Some(owner) = owner else { return false };
        if self.names.get(&(kind, cat.name.trim().to_string())) != Some(&owner) {
            self.skipped += 1;
        }
        true
    }

    pub fn rule(&mut self, kind: RuleKind, cat: &NewCategory, pattern: &str) -> Result<()> {
        let Some(p) = clean_rule(kind, pattern) else { return Ok(()) };
        let key = (kind, rule_key(kind, &p));
        if self.taken(kind, cat, self.rules.get(&key).copied()) {
            return Ok(());
        }
        let Some(id) = self.category(kind, cat)? else { return Ok(()) };
        self.c.execute("INSERT INTO CategoryRuleModels (Kind, CategoryID, Pattern) VALUES (?1,?2,?3)", params![kind.name(), id, p])?;
        self.rules.insert(key, id);
        self.added += 1;
        Ok(())
    }

    /// Add a rule for windows of an app, under the name of the app here: it may have been merged into another one. `cat`
    /// None: they stay with the app.
    pub fn window_rule(&mut self, process: &str, text: &str, cat: Option<&NewCategory>) -> Result<()> {
        let (process, text) = (process.trim(), text.trim());
        if process.is_empty() || !has_word(text) || text.chars().count() > TITLE_MAX_CHARS {
            return Ok(());
        }
        let process = match find_app(self.c, process)? {
            Some(id) => self.c.query_row("SELECT Name FROM AppModels WHERE ID=?1", [id], |r| r.get(0))?,
            None => process.to_string(),
        };
        let key = (process_key(&process), text.to_lowercase());
        if let Some(owner) = self.windows.get(&key) {
            let same = cat.map_or(Some(&0), |c| self.names.get(&(RuleKind::App, c.name.trim().to_string()))) == Some(owner);
            self.skipped += !same as usize;
            return Ok(());
        }
        let id = match cat {
            None => 0,
            Some(cat) => match self.category(RuleKind::App, cat)? {
                Some(id) => id,
                None => return Ok(()),
            },
        };
        crate::window_rules::add_rule(self.c, &process, text, id)?;
        self.windows.insert(key, id);
        self.added += 1;
        Ok(())
    }

    /// Add a folder to an app category. `active`: it sorts apps where it comes from. It does so here too, unless the
    /// category already had folders: then its own switch decides.
    pub fn folder(&mut self, cat: &NewCategory, dir: &str, active: bool) -> Result<()> {
        let Some(key) = clean_folder(dir).map(|p| path_key(&p)) else { return Ok(()) };
        if self.taken(RuleKind::App, cat, self.folders.get(&key).copied()) {
            return Ok(());
        }
        let Some(id) = self.category(RuleKind::App, cat)? else { return Ok(()) };
        let mut list = folders_of(self.c.query_row("SELECT Directories FROM CategoryModels WHERE ID=?1", [id], |r| r.get(0))?);
        list.push(dir.trim().to_string());
        self.c.execute(
            "UPDATE CategoryModels SET Directories=?2, IsDirectoryMath=CASE WHEN ?3 THEN 1 ELSE IsDirectoryMath END WHERE ID=?1",
            params![id, serde_json::to_string(&list)?, active && !self.with_folders.contains(&id)],
        )?;
        self.folders.insert(key, id);
        self.added += 1;
        Ok(())
    }

    /// Put an app or website into a category unless it is in one. Returns whether it was.
    pub fn sort(&mut self, kind: RuleKind, item: i64, cat: &NewCategory) -> Result<bool> {
        let free: bool =
            self.c.prepare_cached(&format!("SELECT {} FROM {} WHERE ID=?1", kind.unsorted(), kind.items()))?.query_row([item], |r| r.get(0))?;
        if !free {
            return Ok(false);
        }
        let Some(id) = self.category(kind, cat)? else { return Ok(false) };
        self.c.prepare_cached(&format!("UPDATE {} SET CategoryID=?2 WHERE ID=?1", kind.items()))?.execute([item, id])?;
        Ok(true)
    }

    /// Let a website count for an app category unless it counts for one already. Returns whether it does now.
    pub fn count_site_in(&mut self, site: i64, cat: &NewCategory) -> Result<bool> {
        let there: bool = self.c.query_row("SELECT EXISTS(SELECT 1 FROM SiteAppCategoryModels WHERE SiteID=?1)", [site], |r| r.get(0))?;
        if there {
            return Ok(false);
        }
        let Some(id) = self.category(RuleKind::App, cat)? else { return Ok(false) };
        self.c.execute("INSERT INTO SiteAppCategoryModels (SiteID, CategoryID) VALUES (?1,?2)", [site, id])?;
        Ok(true)
    }
}

/// `CategoryModels.Directories`.
pub(crate) fn folders_of(stored: Option<String>) -> Vec<String> {
    serde_json::from_str(&stored.unwrap_or_default()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use crate::models::{Category, WebCategory};

    fn new(name: &str, color: &str) -> NewCategory {
        NewCategory { name: name.into(), color: color.into(), icon_file: "i".into() }
    }

    fn text(c: &Connection, sql: &str) -> String {
        c.query_row(sql, [], |r| r.get::<_, Option<String>>(0)).unwrap().unwrap_or_default()
    }

    #[test]
    fn what_is_here_wins() {
        let db = Db::open_in_memory().unwrap();
        let tools = Category { name: "Tools".into(), color: "#111111".into(), directories: vec!["D:\\Tools".into()], ..Default::default() };
        let tools = db.save_category(&tools, Some(&["steam*".to_string()]), &[]).unwrap().id;
        db.save_category(&Category { name: "Games".into(), ..Default::default() }, None, &[]).unwrap();
        let c = db.conn();
        let mut a = Adder::new(&c).unwrap();
        // the same name: the id, colour and icon of the one that is here
        assert_eq!(a.category(RuleKind::App, &new(" Tools ", "#222222")).unwrap(), Some(tools));
        assert_eq!(text(&c, "SELECT Color FROM CategoryModels WHERE Name='Tools'"), "#111111");
        // taken by another category; there already; new
        a.rule(RuleKind::App, &new("Games", ""), "STEAM*").unwrap();
        a.rule(RuleKind::App, &new("Tools", ""), "Steam*.exe").unwrap();
        assert_eq!((a.added, a.skipped), (0, 1));
        a.rule(RuleKind::App, &new("Games", ""), "epic*").unwrap();
        a.rule(RuleKind::App, &new("Games", ""), "***").unwrap();
        // folders: the switch of a category that had some stays off
        a.folder(&new("Tools", ""), "D:/More", true).unwrap();
        a.folder(&new("Games", ""), "D:\\Games", true).unwrap();
        a.folder(&new("Games", ""), "d:\\tools\\", true).unwrap();
        assert_eq!((a.added, a.skipped, a.created), (3, 2, 0));
        assert_eq!(text(&c, "SELECT group_concat(Name||IsDirectoryMath||Directories, ' ') FROM CategoryModels"), r#"Tools0["D:\\Tools","D:/More"] Games1["D:\\Games"]"#);
        // nothing for a category without a name, nothing created for one that gets nothing
        assert_eq!(a.category(RuleKind::App, &new("  ", "")).unwrap(), None);
        a.rule(RuleKind::App, &new("Other", ""), "steam*").unwrap();
        assert_eq!((a.created, a.skipped), (0, 3));
    }

    #[test]
    fn website_categories_get_a_colour_of_their_own() {
        let db = Db::open_in_memory().unwrap();
        for (name, color) in [("a", "#E15955"), ("b", "#0000ff")] {
            db.save_web_category(&WebCategory { name: name.into(), color: color.into(), ..Default::default() }, None, &[]).unwrap();
        }
        let c = db.conn();
        let mut a = Adder::new(&c).unwrap();
        for (name, color) in [("c", "#0000FF"), ("d", "#0000ff"), ("e", "#00ff00"), ("f", "")] {
            a.category(RuleKind::Site, &new(name, color)).unwrap();
        }
        assert_eq!(
            text(&c, "SELECT group_concat(Name||Color, ' ') FROM WebSiteCategoryModels"),
            "a#E15955 b#0000ff c#d36d00 d#b08400 e#00ff00 f"
        );
        // app categories may share one
        a.category(RuleKind::App, &new("x", "#0000ff")).unwrap();
        a.category(RuleKind::App, &new("y", "#0000ff")).unwrap();
        assert_eq!(text(&c, "SELECT group_concat(Color, ' ') FROM CategoryModels"), "#0000ff #0000ff");
    }

    /// An app that points at a deleted category must not end up in the new one that gets its number.
    #[test]
    fn only_what_has_no_category_is_sorted() {
        let db = Db::open_in_memory().unwrap();
        let old = db.save_category(&Category { name: "old".into(), ..Default::default() }, None, &[]).unwrap().id;
        for n in ["free", "lost", "in old"] {
            db.ensure_app(n, "", "", "").unwrap();
        }
        let c = db.conn();
        c.execute_batch(&format!("UPDATE AppModels SET CategoryID={old} WHERE Name='in old'; UPDATE AppModels SET CategoryID={} WHERE Name='lost'", old + 1)).unwrap();
        let mut a = Adder::new(&c).unwrap();
        let id = |n: &str| c.query_row("SELECT ID FROM AppModels WHERE Name=?1", [n], |r| r.get::<_, i64>(0)).unwrap();
        assert!(a.sort(RuleKind::App, id("free"), &new("n", "")).unwrap());
        assert_eq!(text(&c, "SELECT CAST(CategoryID AS TEXT) FROM AppModels WHERE Name='lost'"), "0");
        assert!(!a.sort(RuleKind::App, id("in old"), &new("n", "")).unwrap());
        assert!(a.sort(RuleKind::App, id("lost"), &new("old", "")).unwrap());
        c.execute("INSERT INTO WebSiteModels (ID, Domain) VALUES (1,'a.com')", []).unwrap();
        assert!(a.count_site_in(1, &new("n", "")).unwrap() && !a.count_site_in(1, &new("old", "")).unwrap());
        assert_eq!(text(&c, "SELECT CAST(CategoryID AS TEXT) FROM SiteAppCategoryModels"), (old + 1).to_string());
    }
}
