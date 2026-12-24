//! Rules that put an app or website into a category when it is first seen. What is there already only moves when the
//! user applies the rules by hand ([`Db::rule_preview`], then `apply` of [`Db::save_category`]). The folders of an app
//! category (目录匹配, from 1.x) count as rules too.

use std::cmp::Reverse;

use anyhow::{anyhow, Result};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::db::Db;
use crate::models::{App, Category, WebCategory};
use crate::url;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuleKind {
    App,
    Site,
}

impl RuleKind {
    /// `CategoryRuleModels.Kind`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            RuleKind::App => "app",
            RuleKind::Site => "site",
        }
    }

    pub(crate) fn items(self) -> &'static str {
        match self {
            RuleKind::App => "AppModels",
            RuleKind::Site => "WebSiteModels",
        }
    }

    pub(crate) fn categories(self) -> &'static str {
        match self {
            RuleKind::App => "CategoryModels",
            RuleKind::Site => "WebSiteCategoryModels",
        }
    }

    /// Condition for an item without a category (or with one that is gone).
    pub(crate) fn unsorted(self) -> String {
        format!("COALESCE(CategoryID,0) NOT IN (SELECT ID FROM {})", self.categories())
    }
}

// ------------------------------------------------------------------ matching

/// `*` = any text, `?` = one character.
pub fn wild(p: &[char], s: &[char]) -> bool {
    let (mut i, mut j) = (0, 0);
    // The last `*`, and where the text after it was tried last.
    let mut star: Option<(usize, usize)> = None;
    while j < s.len() {
        match p.get(i) {
            Some('*') => {
                star = Some((i, j));
                i += 1;
            }
            Some(&c) if c == '?' || c == s[j] => {
                i += 1;
                j += 1;
            }
            _ => match star {
                Some((a, b)) => {
                    star = Some((a, b + 1));
                    i = a + 1;
                    j = b + 1;
                }
                None => return false,
            },
        }
    }
    p[i..].iter().all(|&c| c == '*')
}

fn lower(s: &str) -> Vec<char> {
    s.to_lowercase().chars().collect()
}

pub(crate) fn has_word(s: &str) -> bool {
    s.chars().any(char::is_alphanumeric)
}

fn without_exe(s: &str) -> &str {
    match s.len().checked_sub(4).and_then(|n| s.split_at_checked(n)) {
        Some((name, ext)) if ext.eq_ignore_ascii_case(".exe") => name.trim_end(),
        _ => s,
    }
}

/// A rule as it is stored. None = it would match everything (no letter or digit in it).
pub fn clean_rule(kind: RuleKind, raw: &str) -> Option<String> {
    // Quotes: Windows' "copy as path" adds them.
    let raw = raw.trim().trim_matches('"').trim();
    let p = match kind {
        RuleKind::Site => url::domain(&raw.to_lowercase()),
        RuleKind::App if raw.contains(['\\', '/', ':']) => raw.replace('/', "\\"),
        RuleKind::App => without_exe(raw).to_string(),
    };
    has_word(&p).then_some(p)
}

/// A folder of an app category as it is compared; None = it would match everything.
pub(crate) fn clean_folder(dir: &str) -> Option<String> {
    let p = dir.trim().replace('/', "\\");
    has_word(&p).then_some(p)
}

/// What a rule is compared with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Target {
    Name,
    Path,
    Domain,
}

/// Two cleaned rules with the same key do the same.
pub fn rule_key(kind: RuleKind, pattern: &str) -> (Target, String) {
    match kind {
        RuleKind::Site => (Target::Domain, pattern.to_lowercase()),
        RuleKind::App if pattern.contains(['\\', ':']) => (Target::Path, path_key(pattern)),
        RuleKind::App => (Target::Name, pattern.to_lowercase()),
    }
}

/// `D:\Games`, `D:\Games\` and `D:\Games\*` all mean the folder.
pub(crate) fn path_key(p: &str) -> String {
    let p = p.to_lowercase();
    p.strip_suffix("\\*").or(p.strip_suffix('\\')).unwrap_or(&p).to_string()
}

/// Where the port of a host starts (the colon). `[::1]` has none.
fn port_at(host: &str) -> Option<usize> {
    let from = host.rfind(']').map_or(0, |i| i + 1);
    host[from..].find(':').map(|i| from + i)
}

pub(crate) struct Compiled {
    /// 0 = a plain name or domain, 1 = one with wildcards, 2 = a path or folder.
    tier: u8,
    /// Characters that are no wildcards.
    weight: usize,
    pub category_id: i64,
    /// i64::MAX for a folder.
    pub rule_id: i64,
    target: Target,
    with_port: bool,
    /// One of these must match.
    pats: Vec<Vec<char>>,
    /// As the user wrote it.
    source: String,
}

impl Compiled {
    fn new((target, key): (Target, String), source: String, category_id: i64, rule_id: i64) -> Self {
        let wildcards = key.contains(['*', '?']);
        let mut pats: Vec<Vec<char>> = vec![key.chars().collect()];
        match target {
            Target::Path => pats.push(format!("{key}\\*").chars().collect()),
            // `*.github.com` is meant to cover github.com too.
            Target::Domain => pats.extend(key.strip_prefix("*.").map(|root| root.chars().collect())),
            Target::Name => {}
        }
        Compiled {
            tier: if target == Target::Path { 2 } else { wildcards as u8 },
            weight: key.chars().filter(|c| !matches!(c, '*' | '?')).count(),
            category_id,
            rule_id,
            target,
            with_port: target == Target::Domain && port_at(&key).is_some(),
            pats,
            source,
        }
    }

    fn rule(kind: RuleKind, raw: &str, category_id: i64, rule_id: i64) -> Option<Self> {
        let p = clean_rule(kind, raw)?;
        Some(Self::new(rule_key(kind, &p), p, category_id, rule_id))
    }

    fn folder(dir: &str, category_id: i64) -> Option<Self> {
        let p = clean_folder(dir)?;
        Some(Self::new((Target::Path, path_key(&p)), p, category_id, i64::MAX))
    }

    fn matches(&self, s: &[char]) -> bool {
        !s.is_empty() && self.pats.iter().any(|p| wild(p, s))
    }
}

/// The rules and folders of a category as they are in the editor. `category_id` 0 = not created yet.
pub struct Draft<'a> {
    pub category_id: i64,
    pub rules: &'a [String],
    pub directories: &'a [String],
}

impl Draft<'_> {
    /// A new category gets the highest id.
    fn id(&self) -> i64 {
        if self.category_id == 0 { i64::MAX } else { self.category_id }
    }
}

/// All rules of one kind, the one that wins first.
pub struct RuleSet(Vec<Compiled>);

impl RuleSet {
    /// `draft` stands in for what is stored for its category.
    pub fn load(c: &Connection, kind: RuleKind, draft: Option<&Draft>) -> Result<Self> {
        let own = draft.map(|d| d.category_id);
        let mut out: Vec<Compiled> = Vec::new();
        let mut s = c.prepare(&format!(
            "SELECT r.ID, r.CategoryID, r.Pattern FROM CategoryRuleModels r JOIN {} c ON c.ID=r.CategoryID WHERE r.Kind=?1",
            kind.categories()
        ))?;
        let mut rows = s.query([kind.name()])?;
        while let Some(r) = rows.next()? {
            let cat: i64 = r.get(1)?;
            if own != Some(cat) {
                out.extend(Compiled::rule(kind, &r.get::<_, String>(2)?, cat, r.get(0)?));
            }
        }
        if kind == RuleKind::App {
            let mut s = c.prepare("SELECT ID, Directories FROM CategoryModels WHERE COALESCE(IsDirectoryMath,0)<>0")?;
            let mut rows = s.query([])?;
            while let Some(r) = rows.next()? {
                let cat: i64 = r.get(0)?;
                if own != Some(cat) {
                    let dirs = r.get::<_, Option<String>>(1)?.unwrap_or_default();
                    let dirs: Vec<String> = serde_json::from_str(&dirs).unwrap_or_default();
                    out.extend(dirs.iter().filter_map(|d| Compiled::folder(d, cat)));
                }
            }
        }
        if let Some(d) = draft {
            out.extend(d.rules.iter().enumerate().filter_map(|(i, p)| Compiled::rule(kind, p, d.id(), i as i64)));
            out.extend(d.directories.iter().filter_map(|p| Compiled::folder(p, d.id())));
        }
        out.sort_by_key(|r| (r.tier, Reverse(r.weight), r.category_id, r.rule_id));
        Ok(RuleSet(out))
    }

    pub(crate) fn best_app(&self, process: &str, file: &str) -> Option<&Compiled> {
        let (name, file) = (lower(process), lower(file));
        self.0.iter().find(|r| r.matches(if r.target == Target::Path { &file } else { &name }))
    }

    pub(crate) fn best_site(&self, domain: &str) -> Option<&Compiled> {
        let full = domain.to_lowercase();
        let host: Vec<char> = full[..port_at(&full).unwrap_or(full.len())].chars().collect();
        let full: Vec<char> = full.chars().collect();
        self.0.iter().find(|r| r.matches(if r.with_port { &full } else { &host }))
    }

    fn best(&self, kind: RuleKind, key: &str, file: &str) -> Option<&Compiled> {
        match kind {
            RuleKind::App => self.best_app(key, file),
            RuleKind::Site => self.best_site(key),
        }
    }
}

/// The category for an app or website that is being added, 0 = none. A problem with the rules must not cost the record.
pub(crate) fn category_for(c: &Connection, kind: RuleKind, key: &str, file: &str) -> i64 {
    let set = match RuleSet::load(c, kind, None) {
        Ok(s) => s,
        Err(e) => {
            log::warn!("{} category rules: {e:#}", kind.name());
            return 0;
        }
    };
    let Some(r) = set.best(kind, key, file) else { return 0 };
    match r.rule_id {
        i64::MAX => log::info!("new {} goes to category {} (folder)", kind.name(), r.category_id),
        id => log::info!("new {} goes to category {} (rule {id})", kind.name(), r.category_id),
    }
    r.category_id
}

// ------------------------------------------------------------------ editing

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleHit {
    pub id: i64,
    pub name: String,
    pub icon_file: String,
    /// The rule or folder that matched.
    pub rule: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RulePreview {
    /// Items these rules win, sorted into a category or not.
    pub matched: usize,
    /// Those without a category, most time first.
    pub hits: Vec<RuleHit>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedCategory {
    pub id: i64,
    /// What `apply` really moved.
    pub moved: Vec<i64>,
}

#[derive(Debug)]
pub enum SaveError {
    /// The rule would match everything.
    TooWide(String),
    /// Another category has the same rule.
    Taken { pattern: String, category: String },
    Other(anyhow::Error),
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SaveError::TooWide(_) => f.write_str("a rule without a letter or digit"),
            SaveError::Taken { .. } => f.write_str("a rule of another category"),
            SaveError::Other(e) => write!(f, "{e:#}"),
        }
    }
}

impl std::error::Error for SaveError {}

impl From<anyhow::Error> for SaveError {
    fn from(e: anyhow::Error) -> Self {
        SaveError::Other(e)
    }
}

impl From<rusqlite::Error> for SaveError {
    fn from(e: rusqlite::Error) -> Self {
        SaveError::Other(e.into())
    }
}

impl From<serde_json::Error> for SaveError {
    fn from(e: serde_json::Error) -> Self {
        SaveError::Other(e.into())
    }
}

/// Make `rules` the rules of a category. Rules that stay keep their id.
fn write_rules(tx: &Connection, kind: RuleKind, id: i64, rules: &[String]) -> Result<(), SaveError> {
    let mut want: Vec<((Target, String), String)> = Vec::new();
    for raw in rules.iter().map(|r| r.trim()).filter(|r| !r.is_empty()) {
        let p = clean_rule(kind, raw).ok_or_else(|| SaveError::TooWide(raw.to_string()))?;
        let key = rule_key(kind, &p);
        if want.iter().all(|w| w.0 != key) {
            want.push((key, p));
        }
    }
    let stored: Vec<(i64, i64, String, String)> = {
        let mut s = tx.prepare(&format!(
            "SELECT r.ID, r.CategoryID, r.Pattern, COALESCE(c.Name,'') FROM CategoryRuleModels r JOIN {} c ON c.ID=r.CategoryID
             WHERE r.Kind=?1 ORDER BY r.ID",
            kind.categories()
        ))?;
        let v = s.query_map([kind.name()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<rusqlite::Result<_>>()?;
        v
    };
    for (rule, owner, pattern, category) in stored {
        let key = rule_key(kind, &pattern);
        let at = want.iter().position(|w| w.0 == key);
        match (owner == id, at) {
            (false, Some(i)) => return Err(SaveError::Taken { pattern: want.swap_remove(i).1, category }),
            (false, None) => {}
            (true, Some(i)) => {
                let new = want.remove(i).1;
                if new != pattern {
                    tx.execute("UPDATE CategoryRuleModels SET Pattern=?2 WHERE ID=?1", params![rule, new])?;
                }
            }
            (true, None) => {
                tx.execute("DELETE FROM CategoryRuleModels WHERE ID=?1", [rule])?;
            }
        }
    }
    for (_, pattern) in want {
        tx.execute("INSERT INTO CategoryRuleModels (Kind, CategoryID, Pattern) VALUES (?1,?2,?3)", params![kind.name(), id, pattern])?;
    }
    Ok(())
}

/// Move `items` into the category, except what was sorted since the preview.
fn move_unsorted(tx: &Connection, kind: RuleKind, id: i64, items: &[i64]) -> Result<Vec<i64>> {
    let mut s = tx.prepare(&format!("UPDATE {} SET CategoryID=?2 WHERE ID=?1 AND {}", kind.items(), kind.unsorted()))?;
    let mut moved = Vec::new();
    for item in items {
        if s.execute([*item, id])? > 0 {
            moved.push(*item);
        }
    }
    Ok(moved)
}

impl Db {
    pub fn category_rules(&self, kind: RuleKind, category_id: i64) -> Result<Vec<String>> {
        let c = self.conn();
        let mut s = c.prepare("SELECT Pattern FROM CategoryRuleModels WHERE Kind=?1 AND CategoryID=?2 ORDER BY ID")?;
        let v = s.query_map(params![kind.name(), category_id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(v)
    }

    /// What the rules of a category would catch if they were saved like this, next to those of all other categories.
    pub fn rule_preview(&self, kind: RuleKind, d: &Draft) -> Result<RulePreview> {
        let c = self.conn();
        let set = RuleSet::load(&c, kind, Some(d))?;
        let mut out = RulePreview::default();
        // The stored totals can lag behind (see `store::app_cols`), good enough for an order.
        let (cols, total) = match kind {
            RuleKind::App => ("Name, Alias, Description, File", "TotalTime"),
            RuleKind::Site => ("Domain, Alias, NULL, NULL", "Duration"),
        };
        let mut s = c.prepare(&format!(
            "SELECT ID, IconFile, {}, {cols} FROM {} ORDER BY COALESCE({total},0) DESC, ID",
            kind.unsorted(),
            kind.items()
        ))?;
        let mut rows = s.query([])?;
        while let Some(r) = rows.next()? {
            let text = |i: usize| r.get::<_, Option<String>>(i).map(Option::unwrap_or_default);
            let app = App { id: r.get(0)?, name: text(3)?, alias: text(4)?, description: text(5)?, file: text(6)?, ..Default::default() };
            let Some(rule) = set.best(kind, &app.name, &app.file).filter(|r| r.category_id == d.id()) else { continue };
            out.matched += 1;
            if r.get(2)? {
                out.hits.push(RuleHit { id: app.id, name: app.display_name().to_string(), icon_file: text(1)?, rule: rule.source.clone() });
            }
        }
        Ok(out)
    }

    /// Create (`id` 0) or change an app category. `rules` None leaves its rules alone; `apply` = apps to move into it,
    /// as far as they still have no category.
    pub fn save_category(&self, cat: &Category, rules: Option<&[String]>, apply: &[i64]) -> Result<SavedCategory, SaveError> {
        let dirs = serde_json::to_string(&cat.directories)?;
        let mut c = self.conn();
        let tx = c.transaction()?;
        let mut id = cat.id;
        if id == 0 {
            tx.execute(
                "INSERT INTO CategoryModels (Name, IconFile, Color, IsDirectoryMath, Directories) VALUES (?1,?2,?3,?4,?5)",
                params![cat.name, cat.icon_file, cat.color, cat.is_directory_match, dirs],
            )?;
            id = tx.last_insert_rowid();
            // SQLite gives the id of a deleted category out again: nothing may still point at it.
            crate::store::forget_category(&tx, id)?;
        } else if tx.execute(
            "UPDATE CategoryModels SET Name=?2, IconFile=?3, Color=?4, IsDirectoryMath=?5, Directories=?6 WHERE ID=?1",
            params![id, cat.name, cat.icon_file, cat.color, cat.is_directory_match, dirs],
        )? == 0
        {
            return Err(anyhow!("app category {id} is gone").into());
        }
        if let Some(rules) = rules {
            write_rules(&tx, RuleKind::App, id, rules)?;
        }
        let moved = move_unsorted(&tx, RuleKind::App, id, apply)?;
        tx.commit()?;
        log_saved(RuleKind::App, id, rules, &moved);
        Ok(SavedCategory { id, moved })
    }

    /// [`Db::save_category`] for a website category.
    pub fn save_web_category(&self, cat: &WebCategory, rules: Option<&[String]>, apply: &[i64]) -> Result<SavedCategory, SaveError> {
        let mut c = self.conn();
        let tx = c.transaction()?;
        let mut id = cat.id;
        if id == 0 {
            tx.execute(
                "INSERT INTO WebSiteCategoryModels (Name, IconFile, Color) VALUES (?1,?2,?3)",
                params![cat.name, cat.icon_file, cat.color],
            )?;
            id = tx.last_insert_rowid();
            crate::web::forget_web_category(&tx, id)?;
        } else if tx.execute(
            "UPDATE WebSiteCategoryModels SET Name=?2, IconFile=?3, Color=?4 WHERE ID=?1",
            params![id, cat.name, cat.icon_file, cat.color],
        )? == 0
        {
            return Err(anyhow!("site category {id} is gone").into());
        }
        if let Some(rules) = rules {
            write_rules(&tx, RuleKind::Site, id, rules)?;
        }
        let moved = move_unsorted(&tx, RuleKind::Site, id, apply)?;
        tx.commit()?;
        drop(c);
        self.web_changed();
        log_saved(RuleKind::Site, id, rules, &moved);
        Ok(SavedCategory { id, moved })
    }
}

fn log_saved(kind: RuleKind, id: i64, rules: Option<&[String]>, moved: &[i64]) {
    let rules = rules.map_or("rules unchanged".to_string(), |r| format!("{} rule(s)", r.len()));
    log::info!("save {} category {id}: {rules}, {} item(s) moved", kind.name(), moved.len());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::parse_dt;

    fn w(p: &str, s: &str) -> bool {
        wild(&p.chars().collect::<Vec<_>>(), &s.chars().collect::<Vec<_>>())
    }

    fn v(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn cat(name: &str) -> Category {
        Category { name: name.into(), ..Default::default() }
    }

    fn folders(name: &str, dirs: &[&str]) -> Category {
        Category { name: name.into(), is_directory_match: true, directories: v(dirs), ..Default::default() }
    }

    fn save(db: &Db, c: &Category, rules: &[&str]) -> i64 {
        db.save_category(c, Some(&v(rules)), &[]).unwrap().id
    }

    fn save_web(db: &Db, name: &str, rules: &[&str]) -> i64 {
        db.save_web_category(&WebCategory { name: name.into(), ..Default::default() }, Some(&v(rules)), &[]).unwrap().id
    }

    fn category_of(db: &Db, process: &str) -> i64 {
        db.app_by_name(process).unwrap().unwrap().category_id
    }

    /// Does this one rule match?
    fn hit(kind: RuleKind, rule: &str, key: &str, file: &str) -> bool {
        let r = RuleSet(Compiled::rule(kind, rule, 1, 1).into_iter().collect());
        r.best(kind, key, file).is_some()
    }

    #[test]
    fn wildcards() {
        assert!(w("steam*", "steam") && w("steam*", "steamwebhelper") && !w("steam*", "mysteam"));
        assert!(w("c?de", "code") && !w("c?de", "cde"));
        assert!(w("a*b*c", "aXbYc") && !w("a*b*c", "aXc") && w("a*b*c", "abbcbc"));
        assert!(w("*", "") && w("", "") && !w("", "a") && !w("?", ""));
        assert!(w("*微信*", "我的微信8") && !w("*微信", "微信8"));
        // a pattern that makes a naive matcher try every split
        assert!(!w("*a*a*a*a*a*a*a*a*a*b", &"a".repeat(400)));
    }

    #[test]
    fn rules_are_cleaned() {
        let app = |s: &str| clean_rule(RuleKind::App, s);
        assert_eq!(app(" Steam.exe ").as_deref(), Some("Steam"));
        assert_eq!(app("STEAM.EXE").as_deref(), Some("STEAM"));
        assert_eq!(app("D:/Games/").as_deref(), Some("D:\\Games\\"));
        assert_eq!(app("\"C:\\Program Files\\a.exe\"").as_deref(), Some("C:\\Program Files\\a.exe"));
        assert_eq!(app("微信").as_deref(), Some("微信"));
        for wide in ["*", "*.exe", ".exe", "?", "", "\\*", "*\\*", "::"] {
            assert_eq!(app(wide), None, "{wide}");
        }
        let site = |s: &str| clean_rule(RuleKind::Site, s);
        assert_eq!(site("https://GitHub.com/foo").as_deref(), Some("github.com"));
        assert_eq!(site(" *.GitHub.com ").as_deref(), Some("*.github.com"));
        assert_eq!(site("*"), None);
        assert_eq!(site("*.*"), None);
    }

    #[test]
    fn domains() {
        let m = |rule: &str, d: &str| hit(RuleKind::Site, rule, d, "");
        for d in ["github.com", "gist.github.com", "api.github.com:443", "GitHub.com"] {
            assert!(m("*.github.com", d), "{d}");
        }
        for d in ["notgithub.com", "github.com.cn", ""] {
            assert!(!m("*.github.com", d), "{d}");
        }
        assert!(m("github.com", "github.com:8080") && !m("github.com", "gist.github.com"));
        assert!(m("localhost:5173", "localhost:5173") && !m("localhost:5173", "localhost:3000"));
        assert!(m("localhost", "localhost:3000") && m("localhost:*", "localhost:3000") && !m("localhost:*", "localhost"));
        assert!(m("[::1]", "[::1]:3000") && m("[::1]:3000", "[::1]:3000") && !m("[::1]:3000", "[::1]:80"));
    }

    #[test]
    fn folders_and_paths() {
        let m = |rule: &str, file: &str| hit(RuleKind::App, rule, "x", file);
        for rule in ["D:\\Games", "D:\\Games\\", "D:\\Games\\*", "d:/games"] {
            assert!(m(rule, "d:\\games\\a\\x.exe"), "{rule}");
            assert!(!m(rule, "D:\\Games2\\x.exe"), "{rule}");
            assert!(!m(rule, ""), "{rule}");
        }
        assert!(m("*\\Games\\*", "E:\\x\\Games\\y.exe") && !m("*\\Games\\*", "E:\\x\\MyGames\\y.exe"));
        assert!(m("D:\\Games\\a.exe", "D:\\Games\\a.exe"));
        // a folder without a separator in it is still a folder
        assert!(Compiled::folder("D:", 1).unwrap().matches(&lower("D:\\a.exe")));
        assert!(Compiled::folder(" ", 1).is_none() && Compiled::folder("\\", 1).is_none());
    }

    #[test]
    fn the_most_exact_rule_wins() {
        let db = Db::open_in_memory().unwrap();
        let wide = save(&db, &cat("wide"), &["*\\Games\\*"]);
        let games = save(&db, &folders("games", &["D:\\Games"]), &[]);
        let office = save(&db, &folders("office", &["D:\\Games\\Office"]), &[]);
        let steam = save(&db, &cat("steam"), &["steam*"]);
        let best = |name: &str, file: &str| RuleSet::load(&db.conn(), RuleKind::App, None).unwrap().best_app(name, file).map(|r| r.category_id);
        let file = "D:\\Games\\Office\\steam.exe";
        assert_eq!(best("steam", file), Some(steam));
        assert_eq!(best("other", file), Some(office));
        assert_eq!(best("other", "D:\\Games\\x\\other.exe"), Some(games));
        assert_eq!(best("other", "E:\\Games\\other.exe"), Some(wide));
        assert_eq!(best("other", "E:\\other.exe"), None);
        // the exact name comes before any wildcard, however long
        let exact = save(&db, &cat("exact"), &["steam"]);
        assert_eq!(best("Steam", file), Some(exact));
        assert_eq!(best("steamwebhelper", ""), Some(steam));
        // same tier, same weight: the lower category
        let (a, _) = (save(&db, &cat("a"), &["ab*"]), save(&db, &cat("b"), &["*ab"]));
        assert_eq!(best("ab", ""), Some(a));

        let all = save_web(&db, "all", &["*.github.com"]);
        let gist = save_web(&db, "gist", &["gist.github.com"]);
        let site = |d: &str| RuleSet::load(&db.conn(), RuleKind::Site, None).unwrap().best_site(d).map(|r| r.category_id);
        assert_eq!((site("gist.github.com"), site("api.github.com"), site("a.com")), (Some(gist), Some(all), None));
    }

    #[test]
    fn a_new_app_is_sorted_once() {
        let db = Db::open_in_memory().unwrap();
        let steam = save(&db, &cat("steam"), &["steam*"]);
        let games = save(&db, &folders("games", &["D:\\Games"]), &[]);
        assert_eq!(db.ensure_app("steam", "", "", "").unwrap().category_id, steam);
        db.set_app_category(&[db.app_by_name("steam").unwrap().unwrap().id], 0).unwrap();
        assert_eq!(db.ensure_app("steam", "", "", "").unwrap().category_id, 0);
        assert_eq!(db.ensure_app("g1", "", "D:\\Games\\g1.exe", "").unwrap().category_id, games);
        assert_eq!(db.ensure_app("none", "", "E:\\none.exe", "").unwrap().category_id, 0);
        // 目录匹配 switched off
        db.save_category(&Category { id: games, is_directory_match: false, ..folders("games", &["D:\\Games"]) }, None, &[]).unwrap();
        assert_eq!(db.ensure_app("g2", "", "D:\\Games\\g2.exe", "").unwrap().category_id, 0);
    }

    #[test]
    fn a_new_website_is_sorted_once() {
        let db = Db::open_in_memory().unwrap();
        let dev = save_web(&db, "dev", &["*.github.com"]);
        let at = parse_dt("2026-12-01 10:00:00").unwrap();
        let site = || db.all_sites().unwrap().remove(0);
        db.record_web_duration("https://gist.github.com/x", "", 60, at).unwrap();
        assert_eq!((site().category_id, site().duration), (dev, 60));
        db.set_site_category(&[site().id], 0).unwrap();
        db.record_web_duration("https://gist.github.com/y", "", 30, at).unwrap();
        assert_eq!((site().category_id, site().duration), (0, 90));
    }

    #[test]
    fn broken_rules_do_not_cost_the_record() {
        let db = Db::open_in_memory().unwrap();
        db.conn().execute_batch("DROP TABLE CategoryRuleModels").unwrap();
        db.record_web_duration("https://a.com/x", "", 60, parse_dt("2026-12-01 10:00:00").unwrap()).unwrap();
        let s = db.all_sites().unwrap().remove(0);
        assert_eq!((s.category_id, s.duration), (0, 60));
        assert_eq!(db.ensure_app("a", "", "", "").unwrap().category_id, 0);
    }

    #[test]
    fn refreshing_an_app_keeps_what_the_user_set() {
        let db = Db::open_in_memory().unwrap();
        let games = save(&db, &folders("games", &["D:\\Games"]), &[]);
        let other = save(&db, &cat("other"), &[]);
        let id = db.ensure_app("a", "old", "", "").unwrap().id;
        db.set_app_alias(id, "mine").unwrap();
        db.set_app_category(&[id], other).unwrap();
        db.set_app_meta(id, "new", "", "i.png").unwrap();
        let a = db.app_by_name("a").unwrap().unwrap();
        assert_eq!((a.alias.as_str(), a.category_id, a.description.as_str(), a.icon_file.as_str()), ("mine", other, "new", "i.png"));
        // an empty value keeps the stored one
        db.set_app_meta(id, "", "", "").unwrap();
        assert_eq!(db.app_by_name("a").unwrap().unwrap(), a);

        // the path of `b` could not be read at first
        let b = db.ensure_app("b", "", "", "").unwrap();
        assert_eq!(b.category_id, 0);
        db.set_app_meta(b.id, "", "D:\\Games\\a.exe", "").unwrap();
        assert_eq!(category_of(&db, "b"), games);
        db.set_app_category(&[b.id], 0).unwrap();
        db.set_app_meta(b.id, "", "D:\\Games\\b.exe", "").unwrap();
        assert_eq!(category_of(&db, "b"), 0);
        // `a` has a category: its first path changes nothing
        db.set_app_meta(id, "", "D:\\Games\\a.exe", "").unwrap();
        assert_eq!(category_of(&db, "a"), other);
    }

    #[test]
    fn preview_counts_what_the_rules_win() {
        let db = Db::open_in_memory().unwrap();
        for (name, file) in [
            ("steam", "C:\\steam.exe"),
            ("steamwebhelper", "C:\\h.exe"),
            ("game1", "D:\\Games\\a\\game1.exe"),
            ("game2", "D:\\Games2\\game2.exe"),
            ("code", "C:\\code.exe"),
        ] {
            db.ensure_app(name, "", file, "").unwrap();
        }
        let tools = save(&db, &cat("tools"), &[]);
        db.set_app_category(&[db.app_by_name("steam").unwrap().unwrap().id], tools).unwrap();
        db.record_app_duration("game1", 60, parse_dt("2026-12-01 10:00:00").unwrap()).unwrap();
        let (rules, dirs) = (v(&["steam*"]), v(&["D:\\Games"]));
        let look = |id: i64| db.rule_preview(RuleKind::App, &Draft { category_id: id, rules: &rules, directories: &dirs }).unwrap();
        let hits = |p: &RulePreview| p.hits.iter().map(|h| format!("{} {}", h.name, h.rule)).collect::<Vec<_>>();
        let p = look(0);
        assert_eq!((p.matched, hits(&p)), (3, v(&["game1 D:\\Games", "steamwebhelper steam*"])));
        // a more exact rule elsewhere wins
        db.save_category(&Category { id: tools, ..cat("tools") }, Some(&v(&["steamwebhelper"])), &[]).unwrap();
        let p = look(0);
        assert_eq!((p.matched, hits(&p)), (2, v(&["game1 D:\\Games"])));
        // for `tools` itself the draft stands in for its stored rules
        let p = look(tools);
        assert_eq!((p.matched, p.hits.len()), (3, 2));
        // rules that are too wide match nothing instead of everything
        let wide = v(&["*"]);
        assert_eq!(db.rule_preview(RuleKind::App, &Draft { category_id: 0, rules: &wide, directories: &[] }).unwrap(), RulePreview::default());

        let at = parse_dt("2026-12-01 10:00:00").unwrap();
        db.record_web_duration("https://gist.github.com/x", "", 60, at).unwrap();
        db.record_web_duration("https://a.com/x", "", 60, at).unwrap();
        let rules = v(&["*.github.com"]);
        let p = db.rule_preview(RuleKind::Site, &Draft { category_id: 0, rules: &rules, directories: &[] }).unwrap();
        assert_eq!((p.matched, hits(&p)), (1, v(&["gist.github.com *.github.com"])));
    }

    #[test]
    fn applying_moves_only_what_has_no_category() {
        let db = Db::open_in_memory().unwrap();
        let ids: Vec<i64> = ["a1", "a2", "a3"].iter().map(|n| db.ensure_app(n, "", "", "").unwrap().id).collect();
        let tools = save(&db, &cat("tools"), &[]);
        db.set_app_category(&ids[..1], tools).unwrap();
        // points at a category that is gone: like none
        db.set_app_category(&ids[1..2], 99).unwrap();
        let s = db.save_category(&cat("new"), Some(&v(&["a*", "b*"])), &ids).unwrap();
        assert_eq!(s.moved, ids[1..]);
        assert_eq!((category_of(&db, "a1"), category_of(&db, "a3")), (tools, s.id));
        assert_eq!(db.category_rules(RuleKind::App, s.id).unwrap(), v(&["a*", "b*"]));

        db.record_web_duration("https://a.com/x", "", 60, parse_dt("2026-12-01 10:00:00").unwrap()).unwrap();
        let site = db.all_sites().unwrap().remove(0).id;
        let gen = db.web_gen.load(std::sync::atomic::Ordering::Relaxed);
        let s = db.save_web_category(&WebCategory { name: "w".into(), ..Default::default() }, None, &[site, site]).unwrap();
        assert_eq!(s.moved, [site]);
        assert!(db.web_gen.load(std::sync::atomic::Ordering::Relaxed) > gen);
    }

    #[test]
    fn a_rule_belongs_to_one_category() {
        let db = Db::open_in_memory().unwrap();
        let tools = save(&db, &cat("tools"), &["steam*", "D:\\Games"]);
        let other = save(&db, &cat("other"), &["x"]);
        let app = db.ensure_app("free", "", "", "").unwrap().id;
        for (rule, shown) in [("STEAM*.exe", "STEAM*"), ("d:/games/*", "d:\\games\\*")] {
            match db.save_category(&Category { id: other, ..cat("renamed") }, Some(&v(&["y", rule])), &[app]) {
                Err(SaveError::Taken { pattern, category }) => assert_eq!((pattern.as_str(), category.as_str()), (shown, "tools")),
                r => panic!("{r:?}"),
            }
        }
        assert!(matches!(db.save_category(&cat("n"), Some(&v(&["*"])), &[]), Err(SaveError::TooWide(p)) if p == "*"));
        // nothing of the refused saves is left
        assert_eq!(db.categories().unwrap().iter().map(|c| c.name.clone()).collect::<Vec<_>>(), ["tools", "other"]);
        assert_eq!(db.category_rules(RuleKind::App, other).unwrap(), v(&["x"]));
        assert_eq!(category_of(&db, "free"), 0);

        // None keeps the rules, a list replaces them; what stays keeps its id
        let edit = |rules: Option<&[String]>| db.save_category(&Category { id: tools, ..cat("tools") }, rules, &[]).unwrap();
        let ids = || -> String {
            db.conn().query_row("SELECT group_concat(ID || ':' || Pattern) FROM CategoryRuleModels WHERE CategoryID=?1", [tools], |r| r.get(0)).unwrap()
        };
        edit(None);
        assert_eq!(ids(), "1:steam*,2:D:\\Games");
        edit(Some(&v(&["new", "D:\\GAMES\\", "", " Steam* ", "steam*.exe"])));
        assert_eq!(ids(), "1:Steam*,2:D:\\GAMES\\,4:new");
        edit(Some(&[]));
        assert!(db.category_rules(RuleKind::App, tools).unwrap().is_empty());

        // a website category may have the same text, and a category that is gone cannot be changed
        save_web(&db, "w", &["x"]);
        assert!(db.save_category(&Category { id: 77, ..cat("gone") }, None, &[]).is_err());
        assert!(db.save_web_category(&WebCategory { id: 77, ..Default::default() }, None, &[]).is_err());
    }

    /// Rules of a kind a later version adds.
    #[test]
    fn unknown_kinds_are_left_alone() {
        let db = Db::open_in_memory().unwrap();
        let id = save(&db, &cat("a"), &["x"]);
        db.conn().execute("INSERT INTO CategoryRuleModels (Kind, CategoryID, Pattern) VALUES ('title',?1,'y')", [id]).unwrap();
        assert_eq!(RuleSet::load(&db.conn(), RuleKind::App, None).unwrap().0.len(), 1);
        db.save_category(&Category { id, ..cat("a") }, Some(&[]), &[]).unwrap();
        let left: String = db.conn().query_row("SELECT group_concat(Kind) FROM CategoryRuleModels", [], |r| r.get(0)).unwrap();
        assert_eq!(left, "title");
    }
}
