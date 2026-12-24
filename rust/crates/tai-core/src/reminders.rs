//! Usage reminders (#416, #276): a rule (`Config::reminders`) names an app, a site or a category and a number of
//! minutes; once the target's total for today reaches it, the rule fires, at most once per local day.
//!
//! Checked by [`Shared::check_reminders`] right after time was written (tracker and extension records). The rules that
//! fired today are kept in `Data/reminders-state.json`, so a restart does not fire them again. The shell shows the
//! notification (`Shared::on_reminder`).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::Result;
use chrono::{Local, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::categories::{app_display, site_display};
use crate::config::{Reminder, ReminderKind};
use crate::db::Db;
use crate::i18n::{trf, trn};
use crate::models::CategoryTotal;
use crate::pending::hits_all;
use crate::timeutil::dur_text;
use crate::tracker::Shared;

pub const STATE_FILE: &str = "reminders-state.json";

/// The rules that already fired on `date`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct Fired {
    date: Option<NaiveDate>,
    ids: BTreeSet<i64>,
}

impl Fired {
    /// A missing or unreadable file means nothing fired yet.
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    fn save(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string(self)?)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn contains(&self, id: i64, today: NaiveDate) -> bool {
        self.date == Some(today) && self.ids.contains(&id)
    }
}

/// The rules that fire now, with the seconds used today; they are marked in `fired`, which starts over on a new day.
/// `seconds` is asked only for enabled rules that have not fired today (None = unknown, try again next time).
pub fn due<'a>(
    rules: &'a [Reminder],
    fired: &mut Fired,
    today: NaiveDate,
    mut seconds: impl FnMut(&Reminder) -> Option<i64>,
) -> Vec<(&'a Reminder, i64)> {
    if fired.date != Some(today) {
        *fired = Fired { date: Some(today), ids: BTreeSet::new() };
    }
    let mut out = Vec::new();
    for r in rules.iter().filter(|r| r.enabled) {
        if fired.ids.contains(&r.id) {
            continue;
        }
        if let Some(s) = seconds(r).filter(|&s| s >= r.limit_minutes() * 60) {
            fired.ids.insert(r.id);
            out.push((r, s));
        }
    }
    out
}

/// Today's seconds per target, the same numbers as on the pages: app days capped at 24 h and without ignored apps when
/// `HideIgnoredInStats` is on, site hours capped at one hour, a main domain with its sub-domains (as on the site's
/// detail page), a sub-domain alone. Category totals are read once for all rules.
struct Totals<'a> {
    db: &'a Db,
    day: NaiveDate,
    apps: Option<Vec<CategoryTotal>>,
    sites: Option<Vec<CategoryTotal>>,
}

impl<'a> Totals<'a> {
    fn new(db: &'a Db, day: NaiveDate) -> Self {
        Self { db, day, apps: None, sites: None }
    }

    fn of(&mut self, r: &Reminder) -> Result<i64> {
        let (db, day, id) = (self.db, self.day, r.target_id);
        // Not a target (category 0 is 未分类).
        if id <= 0 {
            return Ok(0);
        }
        let in_category = |v: &[CategoryTotal]| v.iter().find(|c| c.category_id == id).map_or(0, |c| c.seconds);
        Ok(match r.kind {
            ReminderKind::App => db.app_day_seconds(id, day)?,
            ReminderKind::Site => db.site_day_seconds(id, day)?,
            ReminderKind::Category => {
                if self.apps.is_none() {
                    self.apps = Some(db.category_totals(day, day)?);
                }
                in_category(self.apps.as_deref().unwrap_or_default())
            }
            ReminderKind::SiteCategory => {
                if self.sites.is_none() {
                    self.sites = Some(db.web_category_totals(day, day)?);
                }
                in_category(self.sites.as_deref().unwrap_or_default())
            }
        })
    }
}

/// How a rule's target looks now, for the settings list.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReminderInfo {
    /// The rule's id.
    pub id: i64,
    pub name: String,
    pub icon_file: String,
    /// Category colour; "" for apps and sites.
    pub color: String,
    /// Seconds used today.
    pub seconds: i64,
    /// Already fired today.
    pub fired: bool,
    /// The app / site / category is gone: the rule never fires.
    pub missing: bool,
    /// The app is on the ignore list, so nothing is recorded for it: the rule never fires.
    pub ignored: bool,
}

/// `(name, icon, colour)` of a rule's target, None when it no longer exists.
fn target(db: &Db, r: &Reminder) -> Result<Option<(String, String, String)>> {
    let id = r.target_id;
    Ok(match r.kind {
        ReminderKind::App => {
            db.app_by_id(id)?.map(|a| (app_display(&a.name, &a.alias, a.shown_description()), a.icon_file.clone(), String::new()))
        }
        ReminderKind::Site => db.site_by_id(id)?.map(|s| (site_display(&s.title, &s.domain, &s.alias), s.icon_file, String::new())),
        ReminderKind::Category => db.categories()?.into_iter().find(|c| c.id == id).map(|c| (c.name, c.icon_file, c.color)),
        ReminderKind::SiteCategory => db.web_categories()?.into_iter().find(|c| c.id == id).map(|c| (c.name, c.icon_file, c.color)),
    })
}

/// What a rule's target is called in the database. Ids change when the content is replaced, this does not.
#[derive(Debug, Clone, PartialEq)]
pub enum TargetKey {
    /// Process name.
    App(String),
    /// Domain.
    Site(String),
    /// Name without spaces around it.
    Category(String),
    SiteCategory(String),
}

/// The targets of `rules` before the content is replaced; None = the target no longer exists.
pub fn target_keys(db: &Db, rules: &[Reminder]) -> Result<Vec<Option<TargetKey>>> {
    let (cats, web) = (db.categories()?, db.web_categories()?);
    rules
        .iter()
        .map(|r| {
            let id = r.target_id;
            Ok(match r.kind {
                ReminderKind::App => db.app_by_id(id)?.map(|a| TargetKey::App(a.name)),
                ReminderKind::Site => db.site_by_id(id)?.map(|s| TargetKey::Site(s.domain)),
                ReminderKind::Category => cats.iter().find(|c| c.id == id).map(|c| TargetKey::Category(c.name.trim().into())),
                ReminderKind::SiteCategory => web.iter().find(|c| c.id == id).map(|c| TargetKey::SiteCategory(c.name.trim().into())),
            })
        })
        .collect()
}

/// Of several rules for one app the one that stays: the first that is switched on, else the first.
fn pick<'a>(rules: impl Iterator<Item = &'a Reminder> + Clone) -> Option<i64> {
    rules.clone().find(|r| r.enabled).or_else(|| rules.clone().next()).map(|r| r.id)
}

fn is_for(r: &Reminder, app: i64) -> bool {
    r.kind == ReminderKind::App && r.target_id == app
}

/// `rules` after the app `source` was merged into `target`, which keeps one of them, its own first.
pub fn app_merged(rules: Vec<Reminder>, source: i64, target: i64) -> Vec<Reminder> {
    let of = |app: i64| rules.iter().filter(move |r| is_for(r, app));
    if of(source).next().is_none() {
        return rules;
    }
    let stays = pick(of(target).chain(of(source)));
    let mut out: Vec<Reminder> = rules.iter().filter(|r| !(is_for(r, source) || is_for(r, target)) || Some(r.id) == stays).cloned().collect();
    out.iter_mut().filter(|r| is_for(r, source)).for_each(|r| r.target_id = target);
    out
}

/// Point `rules` at the same targets ([`target_keys`]) in the new content. Returns them without the ones whose target
/// is not there, and how many those were. Of two whose apps are one now, one stays.
pub fn remap(db: &Db, rules: Vec<Reminder>, keys: &[Option<TargetKey>]) -> Result<(Vec<Reminder>, usize)> {
    let (cats, web) = (db.categories()?, db.web_categories()?);
    let n = rules.len();
    let mut out = Vec::new();
    for (mut r, key) in rules.into_iter().zip(keys) {
        let id = match key {
            Some(TargetKey::App(name)) => db.app_by_name(name)?.map(|a| a.id),
            Some(TargetKey::Site(domain)) => db.site_id_by_domain(domain)?,
            Some(TargetKey::Category(name)) => cats.iter().find(|c| c.name.trim() == name).map(|c| c.id),
            Some(TargetKey::SiteCategory(name)) => web.iter().find(|c| c.name.trim() == name).map(|c| c.id),
            None => None,
        };
        if let Some(id) = id {
            r.target_id = id;
            out.push(r);
        }
    }
    let lost = n - out.len();
    let kept: BTreeSet<i64> =
        out.iter().filter_map(|r| if r.kind == ReminderKind::App { pick(out.iter().filter(|o| is_for(o, r.target_id))) } else { Some(r.id) }).collect();
    out.retain(|r| kept.contains(&r.id));
    Ok((out, lost))
}

/// A rule that fired, ready to show.
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub title: String,
    pub body: String,
}

fn notice(name: &str, r: &Reminder, seconds: i64) -> Notice {
    Notice {
        title: trf("rs.remind.title", &[("name", &name), ("dur", &dur_text(seconds / 60 * 60))]),
        body: trn("rs.remind.body", r.limit_minutes(), &[]),
    }
}

impl Shared {
    fn reminders_path(&self) -> PathBuf {
        self.data_dir.join("Data").join(STATE_FILE)
    }

    /// Fire the reminders whose target reached its limit today. Called after every write of usage time.
    pub fn check_reminders(&self) {
        self.check_reminders_on(Local::now().date_naive());
    }

    fn check_reminders_on(&self, today: NaiveDate) {
        let rules = self.config.read().reminders.clone();
        if !rules.iter().any(|r| r.enabled) {
            return;
        }
        let mut notices = Vec::new();
        {
            // Held for the whole check: the tracker and the extension threads both get here.
            let mut slot = self.reminders_fired.lock();
            let fired = slot.get_or_insert_with(|| Fired::load(&self.reminders_path()));
            let mut totals = Totals::new(&self.db, today);
            let mut stuck = false;
            let hits = due(&rules, fired, today, |r| {
                // Each question can wait ten seconds for a locked database.
                if stuck {
                    return None;
                }
                let read = totals.of(r).inspect_err(|e| {
                    stuck = hits_all(e);
                    log::warn!("reminder {}: today's total: {e:#}", r.id);
                });
                read.ok()
            });
            if hits.is_empty() {
                return;
            }
            for (r, seconds) in hits {
                log::info!("reminder fired: rule {} ({:?})", r.id, r.kind);
                let name = target(&self.db, r).ok().flatten().map_or_else(|| r.name.clone(), |t| t.0);
                notices.push(notice(&name, r, seconds));
            }
            if let Err(e) = fired.save(&self.reminders_path()) {
                log::warn!("reminders: saving today's state failed: {e:#}");
            }
        }
        if let Some(f) = self.on_reminder.lock().as_ref() {
            for n in notices {
                f(n);
            }
        }
    }

    /// Name, icon and today's state of each rule's target.
    pub fn reminder_infos(&self, rules: &[Reminder]) -> Result<Vec<ReminderInfo>> {
        let today = Local::now().date_naive();
        let fired = self.reminders_fired.lock().get_or_insert_with(|| Fired::load(&self.reminders_path())).clone();
        let mut totals = Totals::new(&self.db, today);
        rules
            .iter()
            .map(|r| {
                let found = target(&self.db, r)?;
                let missing = found.is_none();
                let (name, icon_file, color) = found.unwrap_or_else(|| (r.name.clone(), String::new(), String::new()));
                let ignored = r.kind == ReminderKind::App
                    && self.db.app_by_id(r.target_id)?.is_some_and(|a| self.filter.read().is_app_ignored(&a.name, &a.file));
                let fired = fired.contains(r.id, today);
                Ok(ReminderInfo { id: r.id, name, icon_file, color, seconds: totals.of(r)?, fired, missing, ignored })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use chrono::NaiveDateTime;
    use parking_lot::Mutex;

    use super::*;
    use crate::config::Config;
    use crate::models::{Category, WebCategory};

    fn day(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 1, d).unwrap()
    }

    fn at(d: u32, h: u32) -> NaiveDateTime {
        day(d).and_hms_opt(h, 0, 0).unwrap()
    }

    fn rule(id: i64, kind: ReminderKind, target_id: i64, minutes: u32) -> Reminder {
        Reminder { id, kind, target_id, name: format!("old name {id}"), minutes, enabled: true }
    }

    fn ids(v: Vec<(&Reminder, i64)>) -> Vec<i64> {
        v.into_iter().map(|(r, _)| r.id).collect()
    }

    #[test]
    fn fires_at_the_limit_once_a_day() {
        let rules = [rule(1, ReminderKind::App, 1, 60)];
        let mut fired = Fired::default();
        assert!(due(&rules, &mut fired, day(5), |_| Some(3599)).is_empty(), "one second short");
        assert!(due(&rules, &mut fired, day(5), |_| None).is_empty(), "unknown total");
        assert_eq!(due(&rules, &mut fired, day(5), |_| Some(3600)), [(&rules[0], 3600)]);
        let asked = due(&rules, &mut fired, day(5), |_| panic!("no query for a rule that already fired"));
        assert!(asked.is_empty());
        assert!(fired.contains(1, day(5)) && !fired.contains(1, day(6)));
        // the next day starts over
        assert!(due(&rules, &mut fired, day(6), |_| Some(10)).is_empty());
        assert_eq!(ids(due(&rules, &mut fired, day(6), |_| Some(4000))), [1]);
    }

    #[test]
    fn disabled_rules_wait_until_switched_on() {
        let mut rules = [rule(1, ReminderKind::App, 1, 1), rule(2, ReminderKind::App, 1, 1)];
        rules[0].enabled = false;
        let mut fired = Fired::default();
        assert_eq!(ids(due(&rules, &mut fired, day(5), |r| if r.enabled { Some(60) } else { panic!("disabled") })), [2]);
        rules[0].enabled = true;
        assert_eq!(ids(due(&rules, &mut fired, day(5), |_| Some(60))), [1]);
    }

    #[test]
    fn state_file_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("Data").join(STATE_FILE);
        assert_eq!(Fired::load(&p), Fired::default());
        let mut f = Fired::default();
        due(&[rule(7, ReminderKind::App, 1, 1)], &mut f, day(5), |_| Some(60));
        f.save(&p).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), r#"{"Date":"2026-01-05","Ids":[7]}"#);
        assert_eq!(Fired::load(&p), f);
        std::fs::write(&p, "{bad").unwrap();
        assert_eq!(Fired::load(&p), Fired::default());
    }

    #[test]
    fn texts() {
        let n = notice("Bilibili", &rule(1, ReminderKind::Site, 1, 60), 3659);
        assert_eq!(n.title, "Bilibili 今天已经用了 1小时");
        assert_eq!(n.body, "你设的提醒是每天 60 分钟");
        assert_eq!(notice("a", &rule(1, ReminderKind::App, 1, 5), 330).title, "a 今天已经用了 5分钟");
        let en = |minutes| crate::i18n::with_lang("en", || notice("Chrome", &rule(1, ReminderKind::App, 1, minutes), 3725));
        assert_eq!(en(60), Notice { title: "Chrome: 1h 2m today".into(), body: "Your reminder: 60 minutes a day".into() });
        assert_eq!(en(1).body, "Your reminder: 1 minute a day");
    }

    /// Replacing the content gives everything new ids: rules follow the name, those without a target are dropped.
    #[test]
    fn rules_follow_their_target_into_other_content() {
        let cat = |n: &str| Category { name: n.into(), ..Default::default() };
        let old = Db::open_in_memory().unwrap();
        for a in ["x", "y", "code"] {
            old.ensure_app(a, "", "", "").unwrap();
        }
        old.create_category(&cat("工作")).unwrap();
        old.create_category(&cat(" 学习 ")).unwrap();
        old.record_web_duration("https://a.com/x", "", 5, at(5, 10)).unwrap();
        let rules = vec![
            rule(1, ReminderKind::App, 3, 60),
            rule(2, ReminderKind::Category, 1, 60),
            rule(3, ReminderKind::Category, 2, 60),
            rule(4, ReminderKind::Site, 1, 60),
            rule(5, ReminderKind::App, 77, 60),
            rule(6, ReminderKind::SiteCategory, 1, 60),
        ];
        let keys = target_keys(&old, &rules).unwrap();
        assert_eq!(keys[0], Some(TargetKey::App("code".into())));
        assert_eq!((&keys[4], &keys[5]), (&None, &None));

        let new = Db::open_in_memory().unwrap();
        for a in ["a", "b", "c", "d", "e", "f", "code"] {
            new.ensure_app(a, "", "", "").unwrap();
        }
        new.create_category(&cat("学习")).unwrap();
        new.record_web_duration("https://b.com/", "", 5, at(5, 10)).unwrap();
        new.record_web_duration("https://a.com/y", "", 5, at(5, 10)).unwrap();
        let (kept, lost) = remap(&new, rules, &keys).unwrap();
        assert_eq!(kept.iter().map(|r| (r.id, r.target_id)).collect::<Vec<_>>(), [(1, 7), (3, 1), (4, 2)]);
        assert_eq!(lost, 3);
    }

    #[test]
    fn one_reminder_stays_for_a_merged_app() {
        let app = |id: i64, target: i64, enabled: bool| Reminder { enabled, ..rule(id, ReminderKind::App, target, 60) };
        let get = |v: Vec<Reminder>| app_merged(v, 1, 2).iter().map(|r| (r.id, r.target_id)).collect::<Vec<_>>();
        assert_eq!(get(vec![app(1, 1, true), app(2, 3, true)]), [(1, 2), (2, 3)]);
        assert_eq!(get(vec![app(1, 1, true), app(2, 2, true)]), [(2, 2)], "that of the target");
        assert_eq!(get(vec![app(1, 1, true), app(2, 2, false)]), [(1, 2)], "the one that is switched on");
        assert_eq!(get(vec![app(1, 1, false), app(2, 2, false)]), [(2, 2)]);
        // nothing for the source: two of the target are not touched, nor is a category with the same id
        assert_eq!(get(vec![app(1, 2, true), app(2, 2, true)]), [(1, 2), (2, 2)]);
        assert_eq!(get(vec![rule(1, ReminderKind::Category, 1, 60), app(2, 1, true)]), [(1, 1), (2, 2)]);

        // an import that made two apps one
        let old = Db::open_in_memory().unwrap();
        for a in ["tg", "Telegram", "code"] {
            old.ensure_app(a, "", "", "").unwrap();
        }
        let rules = vec![app(1, 1, false), app(2, 2, true), app(3, 3, true)];
        let keys = target_keys(&old, &rules).unwrap();
        old.merge_apps(1, 2).unwrap();
        let (kept, lost) = remap(&old, rules, &keys).unwrap();
        assert_eq!((kept.iter().map(|r| (r.id, r.target_id)).collect::<Vec<_>>(), lost), (vec![(2, 2), (3, 3)], 0));
    }

    struct Fixture {
        shared: Arc<Shared>,
        seen: Arc<Mutex<Vec<Notice>>>,
        dir: tempfile::TempDir,
    }

    /// Day 5: `game` 50 min and `chat` 20 min in one category; two pages of one site 40 + 40 min in one clock hour.
    fn fixture(rules: Vec<Reminder>) -> Fixture {
        let db = Db::open_in_memory().unwrap();
        for (name, desc, min) in [("game", "My Game", 50), ("chat", " ", 20)] {
            db.ensure_app(name, desc, "", "").unwrap();
            db.record_app_duration(name, min * 60, at(5, 10)).unwrap();
        }
        let cat = db.create_category(&Category { name: "娱乐".into(), ..Default::default() }).unwrap();
        db.set_app_category(&[1, 2], cat).unwrap();
        for p in ["a", "b"] {
            db.record_web_duration(&format!("https://video.example.com/{p}"), "secret title", 40 * 60, at(5, 10)).unwrap();
        }
        let wcat = db.create_web_category(&WebCategory { name: "视频".into(), ..Default::default() }).unwrap();
        db.set_site_category(&[1], wcat).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let shared = Shared::new(Arc::new(db), dir.path().to_path_buf(), Config { reminders: rules, ..Default::default() });
        let seen = Arc::new(Mutex::new(Vec::new()));
        let s2 = seen.clone();
        *shared.on_reminder.lock() = Some(Box::new(move |n| s2.lock().push(n)));
        Fixture { shared, seen, dir }
    }

    #[test]
    fn totals_match_the_pages() {
        let f = fixture(vec![]);
        let sec = |kind, id| Totals::new(&f.shared.db, day(5)).of(&rule(1, kind, id, 1)).unwrap();
        assert_eq!(sec(ReminderKind::App, 1), 3000);
        assert_eq!(sec(ReminderKind::Category, 1), 4200);
        assert_eq!(sec(ReminderKind::Site, 1), 3600, "a clock hour counts at most one hour");
        assert_eq!(sec(ReminderKind::SiteCategory, 1), 3600);
        // the main domain counts its sub-domains, a sub-domain only itself
        f.shared.db.record_web_duration("https://example.com/", "", 300, at(5, 12)).unwrap();
        assert_eq!((sec(ReminderKind::Site, 2), sec(ReminderKind::Site, 1)), (3900, 3600));
        // two sub-domains of a main domain that was never opened: each one alone
        f.shared.db.record_web_duration("https://jira.corp.com/", "", 1200, at(5, 13)).unwrap();
        f.shared.db.record_web_duration("https://wiki.corp.com/", "", 1100, at(5, 14)).unwrap();
        assert_eq!((sec(ReminderKind::Site, 3), sec(ReminderKind::Site, 4)), (1200, 1100));
        f.shared.db.record_web_duration("https://www.corp.com/", "", 60, at(5, 15)).unwrap();
        assert_eq!((sec(ReminderKind::Site, 5), sec(ReminderKind::Site, 3)), (2360, 1200));
        for kind in [ReminderKind::App, ReminderKind::Site, ReminderKind::Category, ReminderKind::SiteCategory] {
            assert_eq!((sec(kind, 0), sec(kind, 99)), (0, 0), "{kind:?}");
        }
        // an ignored app is left out while 统计里不算已忽略的应用 is on
        let mut c = Config::default();
        c.behavior.ignore_process_list = vec!["game".into()];
        f.shared.set_config(c.clone());
        assert_eq!((sec(ReminderKind::App, 1), sec(ReminderKind::Category, 1)), (0, 1200));
        c.general.hide_ignored_in_stats = false;
        f.shared.set_config(c);
        assert_eq!((sec(ReminderKind::App, 1), sec(ReminderKind::Category, 1)), (3000, 4200));
        // broken 1.x day rows: at most 24 h
        f.shared.db.conn().execute("UPDATE DailyLogModels SET Time = 999999 WHERE AppModelID = 1", []).unwrap();
        assert_eq!(sec(ReminderKind::App, 1), 86_400);
    }

    /// A website counted in an app category brings its time along; the browser's category has that much less.
    #[test]
    fn category_rules_count_websites() {
        let f = fixture(vec![]);
        let db = &f.shared.db;
        db.ensure_app("chrome", "", "", "").unwrap();
        db.record_app_duration("chrome", 3000, at(5, 12)).unwrap();
        db.record_web_duration("https://video.example.com/a", "", 1200, at(5, 12)).unwrap();
        let web = db.create_category(&Category { name: "上网".into(), ..Default::default() }).unwrap();
        db.set_app_category(&[3], web).unwrap();
        let sec = |id| Totals::new(db, day(5)).of(&rule(1, ReminderKind::Category, id, 1)).unwrap();
        assert_eq!((sec(1), sec(web)), (4200, 3000));
        db.set_app_category_members(&[], &[1], 1).unwrap();
        assert_eq!((sec(1), sec(web)), (5400, 1800));
    }

    #[test]
    fn check_fires_once_and_survives_a_restart() {
        let rules = vec![
            rule(1, ReminderKind::App, 1, 50),
            rule(2, ReminderKind::App, 2, 50),
            rule(3, ReminderKind::Category, 1, 70),
            rule(4, ReminderKind::Site, 1, 60),
        ];
        let f = fixture(rules.clone());
        let logs = crate::diag::testlog::capture(|| {
            f.shared.check_reminders_on(day(5));
            f.shared.check_reminders_on(day(5));
        });
        let titles: Vec<String> = f.seen.lock().iter().map(|n| n.title.clone()).collect();
        assert_eq!(titles.len(), 3, "{titles:?}");
        assert_eq!(titles[0], "My Game 今天已经用了 50分钟");
        assert_eq!(titles[1], "娱乐 今天已经用了 1小时 10分");
        assert!(titles[2].ends_with(" 今天已经用了 1小时"), "{titles:?}");
        // the log names rules, never targets
        assert_eq!(logs, ["INFO reminder fired: rule 1 (App)", "INFO reminder fired: rule 3 (Category)", "INFO reminder fired: rule 4 (Site)"]);

        // a restart on the same day: only what has not fired yet
        let again = Shared::new(f.shared.db.clone(), f.dir.path().to_path_buf(), Config { reminders: rules, ..Default::default() });
        let s2 = f.seen.clone();
        *again.on_reminder.lock() = Some(Box::new(move |n| s2.lock().push(n)));
        f.seen.lock().clear();
        again.check_reminders_on(day(5));
        assert!(f.seen.lock().is_empty());
        again.db.record_app_duration("chat", 30 * 60, at(5, 12)).unwrap();
        again.check_reminders_on(day(5));
        assert_eq!(f.seen.lock().iter().map(|n| n.title.as_str()).collect::<Vec<_>>(), ["chat 今天已经用了 50分钟"]);
        again.check_reminders_on(day(6));
        assert_eq!(f.seen.lock().len(), 1, "nothing used the next day");
    }

    /// Another program has the database: one question tells, the others would each wait ten seconds as well.
    #[test]
    fn a_locked_database_is_asked_for_one_rule_only() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.db");
        let rules = (1..6).map(|id| rule(id, ReminderKind::App, 1, 1)).collect();
        let shared = Shared::new(Arc::new(Db::open(&path).unwrap()), dir.path().to_path_buf(), Config { reminders: rules, ..Default::default() });
        shared.db.conn().busy_timeout(std::time::Duration::from_millis(50)).unwrap();
        let other = rusqlite::Connection::open(&path).unwrap();
        other.execute_batch("BEGIN EXCLUSIVE").unwrap();
        let logs = crate::diag::testlog::capture(|| shared.check_reminders_on(day(5)));
        assert_eq!(logs.len(), 1, "{logs:?}");
        assert!(logs[0].starts_with("WARN reminder 1: today's total: "), "{logs:?}");
    }

    #[test]
    fn infos_describe_the_targets() {
        let f = fixture(vec![]);
        let v = f.shared.reminder_infos(&[rule(1, ReminderKind::App, 2, 5), rule(2, ReminderKind::SiteCategory, 1, 5), rule(3, ReminderKind::Category, 9, 5)]).unwrap();
        assert_eq!(v.iter().map(|i| (i.id, i.name.as_str(), i.missing)).collect::<Vec<_>>(), [(1, "chat", false), (2, "视频", false), (3, "old name 3", true)]);
        assert!(v.iter().all(|i| !i.fired && i.seconds == 0 && !i.ignored), "nothing recorded today");
        // an ignored app is not recorded, so its rule cannot fire; a category rule still can
        let mut c = Config::default();
        c.behavior.ignore_process_list = vec!["CHAT".into()];
        f.shared.set_config(c);
        let v = f.shared.reminder_infos(&[rule(1, ReminderKind::App, 2, 5), rule(2, ReminderKind::App, 1, 5), rule(3, ReminderKind::Category, 1, 5)]).unwrap();
        assert_eq!(v.iter().map(|i| i.ignored).collect::<Vec<_>>(), [true, false, false]);
    }
}
