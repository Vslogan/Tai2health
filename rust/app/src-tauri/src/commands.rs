//! IPC commands for the frontend. Dates cross the boundary as `yyyy-MM-dd`,
//! hours as `yyyy-MM-dd HH:mm:ss`.

use std::sync::Arc;

use chrono::{NaiveDate, NaiveDateTime};
use serde::Serialize;
use serde_json::json;
use tai_core::app_merge::{self, AppMerge, AppMergeError};
use tai_core::app_names::same_name;
use tai_core::cat_io::{self, CategoryFile, CategoryImport, FileError};
use tai_core::config::{Config, Live, LivePatch, Reminder, ReminderKind};
use tai_core::filter::{can_record_title, process_key, url_entry};
use tai_core::models::*;
use tai_core::reminders::ReminderInfo;
use tai_core::rules::{Draft, RuleKind, RulePreview, SaveError, SavedCategory};
use tai_core::title_store::AppWindows;
use tai_core::tracker::{Shared, Status};
use tai_core::window_rules::{RuleError, TitleRule, WindowUsage};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::err::coded;
use crate::AppState;

type R<T> = Result<T, String>;

/// Error mapper: the message for the frontend, logged at warn with the command name (L7).
fn e<E: std::fmt::Display>(cmd: &'static str) -> impl FnOnce(E) -> String {
    crate::diagnostics::ipc_err(cmd)
}

fn d(s: &str) -> R<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|_| crate::diagnostics::ipc_fail("(argument)", format!("bad date: {s}")))
}

fn dt(s: &str) -> R<NaiveDateTime> {
    tai_core::db::parse_dt(s).ok_or_else(|| crate::diagnostics::ipc_fail("(argument)", format!("bad datetime: {s}")))
}

fn shared(st: &State<AppState>) -> Arc<Shared> {
    st.shared.clone()
}

// ------------------------------------------------------------------ status & config

#[tauri::command]
pub fn get_status(st: State<AppState>) -> Status {
    st.shared.status.lock().clone()
}

#[tauri::command]
pub fn get_config(st: State<AppState>) -> Config {
    st.shared.config.read().clone()
}

#[tauri::command]
pub fn save_config(app: AppHandle, st: State<AppState>, mut config: Config) -> R<()> {
    let old = {
        let _w = st.config_write.lock();
        let old = st.shared.config.read().clone();
        // The page saves the copy it holds, which may be older than the notice and the switches with their own commands.
        config.keep_switches(&old);
        config.save(&st.config_path).map_err(e("save_config"))?;
        st.shared.set_config(config.clone());
        old
    };
    let diff = config.switch_diff(&old);
    if !diff.is_empty() {
        log::info!("settings saved: {}", diff.join(", "));
    }
    crate::diagnostics::apply_level(&config);
    if old.general.language != config.general.language {
        crate::apply_language(&app, &config);
    }
    if old.general.theme != config.general.theme {
        crate::live::restyle();
    }
    if old.general.is_startatboot != config.general.is_startatboot {
        crate::set_autostart(&app, config.general.is_startatboot);
    }
    if old.general.is_web_enabled != config.general.is_web_enabled {
        crate::apply_web_server(&app, config.general.is_web_enabled);
    }
    if old.general.show_tray_icon != config.general.show_tray_icon {
        crate::tray::set_visible(&app, config.general.show_tray_icon);
    }
    if old.general.zoom_percent() != config.general.zoom_percent() {
        crate::zoom::apply(&app);
    }
    if old.backup != config.backup {
        st.backup.poke();
    }
    if old.presence.is_enabled != config.presence.is_enabled {
        crate::presence::apply(&app, config.presence.is_enabled);
    }
    // 键盘钩子只跟着「连续打字」规则走：不需要时不挂在系统里，需要时立刻装上。
    if old.health.wants_keys() != config.health.wants_keys() {
        crate::health::apply_keys(&app, config.health.wants_keys());
    }
    // 闹钟：cron 改了 / 条目增删了要作废缓存的下一次时刻（不拿旧时刻补响），并收掉屏幕上那张卡片。
    if old.alarm != config.alarm {
        crate::health::alarms_changed(&app);
    }
    if old.health.is_enabled && !config.health.is_enabled {
        // 总开关关掉：屏幕上正挂着的那条也一起收走（重新开启后由状态机从头计）。
        if let Some(h) = st.health.lock().clone() {
            h.hide();
        }
    }
    Ok(())
}

/// One switch of the live displays (设置 › 实时显示). [`save_config`] leaves them alone.
#[tauri::command(async)]
pub fn set_live(app: AppHandle, patch: LivePatch) -> R<Live> {
    crate::update_live(&app, &patch).map_err(e("set_live"))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReminderState {
    rules: Vec<ReminderInfo>,
    /// Windows shows no notifications (switched off in its settings).
    blocked: bool,
}

/// Target name, icon and today's time of each rule in 设置 › 提醒 (`rules` may be newer than the saved ones).
#[tauri::command(async)]
pub fn reminder_state(app: AppHandle, st: State<AppState>, rules: Vec<Reminder>) -> R<ReminderState> {
    let infos = st.shared.reminder_infos(&rules).map_err(e("reminder_state"))?;
    Ok(ReminderState { blocked: !rules.is_empty() && crate::notify::blocked(&app), rules: infos })
}

/// A deleted category takes its reminders with it: SQLite gives its id to the next new category.
fn drop_category_reminders(app: AppHandle, st: State<AppState>, kind: ReminderKind, id: i64) -> R<()> {
    let mut cfg = st.shared.config.read().clone();
    let n = cfg.reminders.len();
    cfg.reminders.retain(|r| r.kind != kind || r.target_id != id);
    if cfg.reminders.len() == n {
        return Ok(());
    }
    save_config(app, st, cfg)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    version: String,
    data_dir: String,
    web_server_running: bool,
    /// Why the server did not start: "inUse" (another program holds 127.0.0.1:8908), "reserved" (Windows reserves the
    /// port / access denied), "other"; None = running or switched off.
    web_error: Option<&'static str>,
    /// Test instance (`TAI_ROOT`): never starts the extension server.
    sandbox: bool,
}

/// `retry`: when web stats are on and the server is not running, try to start it again first (设置 › 服务状态 ›
/// 刷新, after the user freed the port).
#[tauri::command]
pub fn app_info(app: AppHandle, st: State<AppState>, retry: Option<bool>) -> AppInfo {
    if retry.unwrap_or(false) && !crate::is_sandbox() && st.web.lock().is_none() && st.shared.config.read().general.is_web_enabled {
        log::info!("web server: retry start (manual refresh)");
        crate::apply_web_server(&app, true);
    }
    AppInfo {
        version: app.package_info().version.to_string(),
        data_dir: st.shared.data_dir.display().to_string(),
        web_server_running: st.web.lock().is_some(),
        web_error: st.web_error.lock().map(crate::WebError::code),
        sandbox: crate::is_sandbox(),
    }
}

// ------------------------------------------------------------------ apps

#[tauri::command]
/// `include_ignored`: also apps left out of statistics (明细 charts).
pub fn app_usage(st: State<AppState>, start: String, end: String, take: Option<usize>, skip: Option<usize>, include_ignored: Option<bool>) -> R<Vec<AppUsage>> {
    shared(&st)
        .db
        .app_usage_with(d(&start)?, d(&end)?, take, skip.unwrap_or(0), include_ignored.unwrap_or(false))
        .map_err(e("app_usage"))
}

#[tauri::command]
pub fn app_usage_in_hour(st: State<AppState>, hour: String) -> R<Vec<AppUsage>> {
    shared(&st).db.app_usage_in_hour(dt(&hour)?).map_err(e("app_usage_in_hour"))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    total_seconds: i64,
    app_count: i64,
    prev_total_seconds: i64,
    prev_app_count: i64,
    top: Option<AppUsage>,
}

/// KPIs for a range, compared with the previous range of the same length.
#[tauri::command]
pub fn app_summary(st: State<AppState>, start: String, end: String, prev_start: String, prev_end: String) -> R<Summary> {
    let db = &shared(&st).db;
    let (s, en, ps, pe) = (d(&start)?, d(&end)?, d(&prev_start)?, d(&prev_end)?);
    Ok(Summary {
        total_seconds: db.total_seconds(s, en).map_err(e("app_summary"))?,
        app_count: db.app_count(s, en).map_err(e("app_summary"))?,
        prev_total_seconds: db.total_seconds(ps, pe).map_err(e("app_summary"))?,
        prev_app_count: db.app_count(ps, pe).map_err(e("app_summary"))?,
        top: db.app_usage(s, en, Some(1), 0).map_err(e("app_summary"))?.into_iter().next(),
    })
}

/// Time series: `kind` = "hour" (start only), "day" (start..end) or "month" (year of start).
#[tauri::command]
pub fn app_series(st: State<AppState>, kind: String, start: String, end: String, app_id: Option<i64>) -> R<Vec<Bucket>> {
    let db = &shared(&st).db;
    let s = d(&start)?;
    match kind.as_str() {
        "hour" => db.hourly(s, app_id),
        "day" => db.daily(s, d(&end)?, app_id),
        "month" => db.monthly(chrono::Datelike::year(&s), app_id),
        _ => return Err(crate::diagnostics::ipc_fail("(argument)", format!("bad kind {kind}"))),
    }
    .map_err(e("app_series"))
}

#[tauri::command]
pub fn category_series(st: State<AppState>, kind: String, start: String, end: String) -> R<Vec<CategoryBucket>> {
    let db = &shared(&st).db;
    let s = d(&start)?;
    match kind.as_str() {
        "hour" => db.category_hourly(s),
        "day" => db.category_daily(s, d(&end)?),
        "month" => db.category_monthly(chrono::Datelike::year(&s)),
        _ => return Err(crate::diagnostics::ipc_fail("(argument)", format!("bad kind {kind}"))),
    }
    .map_err(e("category_series"))
}

#[tauri::command]
pub fn category_totals(st: State<AppState>, start: String, end: String) -> R<Vec<CategoryTotal>> {
    shared(&st).db.category_totals(d(&start)?, d(&end)?).map_err(e("category_totals"))
}

#[tauri::command]
pub fn all_apps(st: State<AppState>) -> R<Vec<App>> {
    shared(&st).db.all_apps().map_err(e("all_apps"))
}

#[tauri::command]
pub fn get_app(st: State<AppState>, id: i64) -> R<Option<App>> {
    shared(&st).db.app_by_id(id).map_err(e("get_app"))
}

#[tauri::command]
pub fn apps_by_category(st: State<AppState>, category_id: i64) -> R<Vec<App>> {
    shared(&st).db.apps_by_category(category_id).map_err(e("apps_by_category"))
}

#[tauri::command]
pub fn set_app_category(st: State<AppState>, app_ids: Vec<i64>, category_id: i64) -> R<()> {
    shared(&st).db.set_app_category(&app_ids, category_id).map_err(e("set_app_category"))
}

/// `(website, app category)` of the websites counted in an app category (#400).
#[tauri::command]
pub fn site_app_categories(st: State<AppState>) -> R<Vec<(i64, i64)>> {
    shared(&st).db.site_app_categories().map_err(e("site_app_categories"))
}

/// Apps and websites into an app category in one step; 0 = out of it.
#[tauri::command]
pub fn set_app_category_members(st: State<AppState>, app_ids: Vec<i64>, site_ids: Vec<i64>, category_id: i64) -> R<()> {
    shared(&st).db.set_app_category_members(&app_ids, &site_ids, category_id).map_err(e("set_app_category_members"))
}

#[tauri::command]
pub fn set_app_alias(st: State<AppState>, app_id: i64, alias: String) -> R<()> {
    let alias: String = alias.trim().chars().take(15).collect();
    shared(&st).db.set_app_alias(app_id, &alias).map_err(e("set_app_alias"))
}

/// What [`clear_app`] would remove.
#[tauri::command(async)]
pub fn clear_app_preview(st: State<AppState>, app_id: i64, scope: ClearScope) -> R<AppClear> {
    let r = scope.range().map_err(e("clear_app_preview"))?;
    shared(&st).db.app_clear_preview(app_id, r).map_err(e("clear_app_preview"))
}

#[tauri::command(async)]
pub fn clear_app(app: AppHandle, st: State<AppState>, app_id: i64, scope: ClearScope) -> R<AppClear> {
    let r = scope.range().map_err(e("clear_app"))?;
    let done = shared(&st).db.clear_app(app_id, r).map_err(e("clear_app"))?;
    crate::tray::refresh_tooltip(&app);
    Ok(done)
}

fn merge_err(cmd: &'static str) -> impl FnOnce(AppMergeError) -> String {
    move |x| match x {
        AppMergeError::Browser => coded(cmd, "mergeBrowser", json!({})),
        AppMergeError::NoSpace { need } => coded(cmd, "diskFull", json!({ "size": crate::backup::size_text(need) })),
        AppMergeError::Failed(x) => {
            log::error!("{cmd}: {x:#}");
            coded(cmd, "mergeFailed", json!({}))
        }
    }
}

/// What [`merge_app`] would give.
#[tauri::command(async)]
pub fn app_merge_preview(st: State<AppState>, source: i64, target: i64) -> R<AppMerge> {
    shared(&st).db.app_merge_preview(source, target).map_err(merge_err("app_merge_preview"))
}

/// Merge the app `source` into `target`, after a backup. Recording goes on meanwhile.
#[tauri::command(async)]
pub fn merge_app(app: AppHandle, st: State<AppState>, source: i64, target: i64) -> R<AppMerge> {
    let Some(_one) = crate::legacy::Importing::begin() else { return Err(coded("merge_app", "busy", json!({}))) };
    // A backup in between would keep half of it.
    let _no_backup = st.backup.hold();
    let shared = shared(&st);
    let done = app_merge::merge_with_backup(&shared.db, &shared.data_dir, source, target).map_err(merge_err("merge_app"))?;
    {
        let _w = st.config_write.lock();
        let old = shared.config.read().clone();
        let mut config = old.clone();
        app_merge::follow(&mut config, &done, source, target);
        if config != old {
            // The records are merged: the settings must follow, for now at least.
            if let Err(e) = config.save(&st.config_path) {
                log::error!("merge_app: save config: {e:#}");
            }
            shared.set_config(config);
        }
    }
    crate::tray::refresh_tooltip(&app);
    let _ = app.emit(crate::CHANGED_EVENT, ());
    let _ = app.emit("tai://updated", ());
    Ok(done)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IgnoreState {
    ignored: bool,
    by_regex: bool,
    white_listed: bool,
    /// Window titles of this app: `on`, `off` = on the user's list, `never` = not recorded for any or never for this one.
    titles: &'static str,
}

#[tauri::command]
pub fn app_ignore_state(st: State<AppState>, process: String, exe_path: String) -> IgnoreState {
    let cfg = st.shared.config.read();
    // Process names match case-insensitively (#387), so an exact entry differing only in case is not a regex hit.
    let same = |p: &String| p.trim().to_lowercase() == process.to_lowercase();
    let exact = cfg.behavior.ignore_process_list.iter().any(same);
    let any = st.shared.filter.read().is_app_ignored(&process, &exe_path);
    let key = process_key(&process);
    let titles = if !cfg.behavior.is_window_title_enabled || !can_record_title(&process) {
        "never"
    } else if cfg.behavior.title_ignore_process_list.iter().any(|p| process_key(p) == key) {
        "off"
    } else {
        "on"
    };
    IgnoreState {
        ignored: any,
        by_regex: any && !exact,
        white_listed: cfg.behavior.process_white_list.iter().any(same),
        titles,
    }
}

/// Batch ignore check for lists: `(process, exe_path)` pairs -> ignored flags.
#[tauri::command]
pub fn apps_ignored(st: State<AppState>, apps: Vec<(String, String)>) -> Vec<bool> {
    let f = st.shared.filter.read();
    apps.iter().map(|(p, path)| f.is_app_ignored(p, path)).collect()
}

/// Toggle an exact entry in a config list and save immediately
/// (the C# context menu forgot to save, so these changes were lost).
fn toggle_list(app: &AppHandle, st: &State<AppState>, which: &str, value: String, on: bool) -> R<()> {
    let mut cfg = st.shared.config.read().clone();
    let list = match which {
        "ignoreProcess" => &mut cfg.behavior.ignore_process_list,
        "ignoreUrl" => &mut cfg.behavior.ignore_url_list,
        "whiteList" => &mut cfg.behavior.process_white_list,
        "urlWhiteList" => &mut cfg.behavior.url_white_list,
        "titleIgnore" => &mut cfg.behavior.title_ignore_process_list,
        _ => return Err(crate::diagnostics::ipc_fail("(argument)", format!("bad list {which}"))),
    };
    // Other ways to write the same entry go too: process lists match case-insensitively, so removing "EXCEL" also drops
    // a hand-typed "Excel".
    list.retain(|v| match which {
        "ignoreUrl" => v != &value,
        "urlWhiteList" => url_entry(v) != url_entry(&value),
        "titleIgnore" => process_key(v) != process_key(&value),
        _ => v.trim().to_lowercase() != value.to_lowercase(),
    });
    if on {
        list.push(value);
    }
    save_config(app.clone(), st.clone(), cfg)
}

#[tauri::command]
pub fn set_list_entry(app: AppHandle, st: State<AppState>, list: String, value: String, on: bool) -> R<()> {
    toggle_list(&app, &st, &list, value, on)
}

/// Add a process to a link group by name (removing it from other groups).
#[tauri::command]
pub fn add_to_link(app: AppHandle, st: State<AppState>, link_name: String, process: String) -> R<()> {
    let mut cfg = st.shared.config.read().clone();
    for l in &mut cfg.links {
        l.process_list.retain(|p| !same_name(p, &process));
        if l.name == link_name {
            l.process_list.push(process.clone());
        }
    }
    save_config(app, st, cfg)
}

// ------------------------------------------------------------------ categories

#[tauri::command]
pub fn categories(st: State<AppState>) -> R<Vec<Category>> {
    shared(&st).db.categories().map_err(e("categories"))
}

#[tauri::command(async)]
pub fn category_rules(st: State<AppState>, kind: RuleKind, category_id: i64) -> R<Vec<String>> {
    shared(&st).db.category_rules(kind, category_id).map_err(e("category_rules"))
}

/// What the rules in the editor would catch.
#[tauri::command(async)]
pub fn rule_preview(st: State<AppState>, kind: RuleKind, category_id: i64, rules: Vec<String>, directories: Vec<String>) -> R<RulePreview> {
    let draft = Draft { category_id, rules: &rules, directories: &directories };
    shared(&st).db.rule_preview(kind, &draft).map_err(e("rule_preview"))
}

fn save_err(cmd: &'static str) -> impl FnOnce(SaveError) -> String {
    move |x| match x {
        SaveError::TooWide(rule) => coded(cmd, "ruleTooWide", json!({ "rule": rule })),
        SaveError::Taken { pattern, category } => coded(cmd, "ruleTaken", json!({ "rule": pattern, "category": category })),
        SaveError::Other(x) => e(cmd)(format!("{x:#}")),
    }
}

/// `rules` None: leave them as they are. `apply`: apps to move into the category.
#[tauri::command(async)]
pub fn save_category(st: State<AppState>, category: Category, rules: Option<Vec<String>>, apply: Option<Vec<i64>>) -> R<SavedCategory> {
    let db = &shared(&st).db;
    let name = category.name.trim();
    if name.is_empty() {
        return Err(coded("save_category", "nameEmpty", json!({})));
    }
    if db.categories().map_err(e("save_category"))?.iter().any(|c| c.name == name && c.id != category.id) {
        return Err(coded("save_category", "nameTaken", json!({})));
    }
    let c = Category { name: name.to_string(), ..category };
    db.save_category(&c, rules.as_deref(), &apply.unwrap_or_default()).map_err(save_err("save_category"))
}

#[tauri::command]
pub fn delete_category(app: AppHandle, st: State<AppState>, id: i64) -> R<()> {
    shared(&st).db.delete_category(id).map_err(e("delete_category"))?;
    drop_category_reminders(app, st, ReminderKind::Category, id)
}

// ------------------------------------------------------------------ web

#[tauri::command]
pub fn site_usage(st: State<AppState>, start: String, end: String, take: Option<usize>, skip: Option<usize>) -> R<Vec<SiteUsage>> {
    shared(&st).db.site_usage(d(&start)?, d(&end)?, take, skip.unwrap_or(0)).map_err(e("site_usage"))
}

#[tauri::command]
pub fn site_usage_in_hour(st: State<AppState>, hour: String) -> R<Vec<SiteUsage>> {
    shared(&st).db.site_usage_in_hour(dt(&hour)?).map_err(e("site_usage_in_hour"))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebSummary {
    total_seconds: i64,
    sites: i64,
    pages: i64,
    prev_total_seconds: i64,
    prev_sites: i64,
    prev_pages: i64,
}

#[tauri::command]
pub fn web_summary(st: State<AppState>, start: String, end: String, prev_start: String, prev_end: String) -> R<WebSummary> {
    let db = &shared(&st).db;
    let (t, s, p) = db.web_totals(d(&start)?, d(&end)?).map_err(e("web_summary"))?;
    let (pt, ps, pp) = db.web_totals(d(&prev_start)?, d(&prev_end)?).map_err(e("web_summary"))?;
    Ok(WebSummary { total_seconds: t, sites: s, pages: p, prev_total_seconds: pt, prev_sites: ps, prev_pages: pp })
}

#[tauri::command]
pub fn web_series(st: State<AppState>, kind: String, start: String, end: String, site_id: Option<i64>) -> R<Vec<Bucket>> {
    let db = &shared(&st).db;
    let s = d(&start)?;
    match kind.as_str() {
        "hour" => db.web_series(s, s, site_id),
        "day" => db.web_series(s, d(&end)?, site_id),
        "month" => db.web_monthly(chrono::Datelike::year(&s), site_id),
        _ => return Err(crate::diagnostics::ipc_fail("(argument)", format!("bad kind {kind}"))),
    }
    .map_err(e("web_series"))
}

#[tauri::command]
pub fn web_category_series(st: State<AppState>, start: String, end: String) -> R<Vec<CategoryBucket>> {
    shared(&st).db.web_category_series(d(&start)?, d(&end)?).map_err(e("web_category_series"))
}

#[tauri::command]
pub fn web_category_totals(st: State<AppState>, start: String, end: String) -> R<Vec<CategoryTotal>> {
    shared(&st).db.web_category_totals(d(&start)?, d(&end)?).map_err(e("web_category_totals"))
}

#[tauri::command]
pub fn get_site(st: State<AppState>, id: i64) -> R<Option<WebSite>> {
    shared(&st).db.site_by_id(id).map_err(e("get_site"))
}

#[tauri::command]
pub fn page_visits(st: State<AppState>, start: String, end: String, site_id: i64) -> R<Vec<PageVisit>> {
    shared(&st).db.page_visits(d(&start)?, d(&end)?, site_id).map_err(e("page_visits"))
}

#[tauri::command]
pub fn all_sites(st: State<AppState>) -> R<Vec<WebSite>> {
    shared(&st).db.all_sites().map_err(e("all_sites"))
}

#[tauri::command]
pub fn sites_by_category(st: State<AppState>, category_id: i64) -> R<Vec<WebSite>> {
    shared(&st).db.sites_by_category(category_id).map_err(e("sites_by_category"))
}

#[tauri::command]
pub fn set_site_category(st: State<AppState>, site_ids: Vec<i64>, category_id: i64) -> R<()> {
    shared(&st).db.set_site_category(&site_ids, category_id).map_err(e("set_site_category"))
}

#[tauri::command]
pub fn set_site_alias(st: State<AppState>, site_id: i64, alias: String) -> R<()> {
    let alias: String = alias.trim().chars().take(15).collect();
    shared(&st).db.set_site_alias(site_id, &alias).map_err(e("set_site_alias"))
}

/// What clearing a website would remove; `group` = with its sub-domains, like on its page.
#[tauri::command(async)]
pub fn clear_site_preview(st: State<AppState>, site_id: i64, group: bool, scope: ClearScope) -> R<SiteClear> {
    let r = scope.range().map_err(e("clear_site_preview"))?;
    shared(&st).db.site_clear_preview(site_id, group, r).map_err(e("clear_site_preview"))
}

/// `site_ids`: what [`clear_site_preview`] counted.
#[tauri::command(async)]
pub fn clear_site(st: State<AppState>, site_ids: Vec<i64>, scope: ClearScope) -> R<SiteClear> {
    let r = scope.range().map_err(e("clear_site"))?;
    shared(&st).db.clear_site(&site_ids, r).map_err(e("clear_site"))
}

#[tauri::command]
pub fn url_ignore_state(st: State<AppState>, domain: String) -> IgnoreState {
    let f = st.shared.filter.read();
    let cfg = st.shared.config.read();
    let exact = cfg.behavior.ignore_url_list.iter().any(|u| u == &domain);
    IgnoreState {
        ignored: exact || f.is_url_ignored(&domain),
        by_regex: !exact && f.is_url_regex_ignored(&domain),
        white_listed: cfg.behavior.url_white_list.iter().any(|u| url_entry(u) == url_entry(&domain)),
        titles: "never",
    }
}

#[tauri::command]
pub fn web_categories(st: State<AppState>) -> R<Vec<WebCategory>> {
    shared(&st).db.web_categories().map_err(e("web_categories"))
}

#[tauri::command(async)]
pub fn save_web_category(st: State<AppState>, category: WebCategory, rules: Option<Vec<String>>, apply: Option<Vec<i64>>) -> R<SavedCategory> {
    let db = &shared(&st).db;
    let name = category.name.trim();
    if name.is_empty() {
        return Err(coded("save_web_category", "nameEmpty", json!({})));
    }
    let all = db.web_categories().map_err(e("save_web_category"))?;
    if all.iter().any(|c| c.name == name && c.id != category.id) {
        return Err(coded("save_web_category", "nameTaken", json!({})));
    }
    if !category.color.is_empty() && all.iter().any(|c| c.color.eq_ignore_ascii_case(&category.color) && c.id != category.id) {
        return Err(coded("save_web_category", "colorTaken", json!({})));
    }
    let c = WebCategory { name: name.to_string(), ..category };
    db.save_web_category(&c, rules.as_deref(), &apply.unwrap_or_default()).map_err(save_err("save_web_category"))
}

#[tauri::command]
pub fn delete_web_category(app: AppHandle, st: State<AppState>, id: i64) -> R<()> {
    shared(&st).db.delete_web_category(id).map_err(e("delete_web_category"))?;
    drop_category_reminders(app, st, ReminderKind::SiteCategory, id)
}

// ------------------------------------------------------------------ data management

#[tauri::command(async)]
pub fn clear_range(app: AppHandle, st: State<AppState>, start: String, end: String) -> R<()> {
    shared(&st).db.clear_range(d(&start)?, d(&end)?).map_err(e("clear_range"))?;
    crate::tray::refresh_tooltip(&app);
    Ok(())
}

/// The notice about window titles is on the screen: record them from now on. Returns the settings with that in them.
#[tauri::command]
pub fn title_notice_shown(st: State<AppState>) -> R<Config> {
    let _w = st.config_write.lock();
    let mut config = st.shared.config.read().clone();
    if !config.behavior.is_title_notice_shown {
        config.behavior.is_title_notice_shown = true;
        config.save(&st.config_path).map_err(e("title_notice_shown"))?;
        log::info!("window titles: the user was told");
        st.shared.set_config(config.clone());
        crate::update::ask_next_time();
    }
    Ok(config)
}

/// The windows of an app, those of the period first.
#[tauri::command(async)]
pub fn app_windows(st: State<AppState>, app_id: i64, start: String, end: String) -> R<AppWindows> {
    shared(&st).db.app_windows(app_id, d(&start)?, d(&end)?).map_err(e("app_windows"))
}

/// Delete one window of an app: its title and what belongs to it. The time of the app stays.
#[tauri::command(async)]
pub fn delete_window(st: State<AppState>, app_id: i64, name: String) -> R<()> {
    shared(&st).db.delete_window(app_id, &name).map(drop).map_err(e("delete_window"))
}

/// The rules that count windows in another category than their app.
#[tauri::command]
pub fn window_rules(st: State<AppState>) -> R<Vec<TitleRule>> {
    shared(&st).db.window_rules().map_err(e("window_rules"))
}

/// `(windows, seconds)` a rule with this text matches in an app, over all records.
#[tauri::command(async)]
pub fn window_rule_preview(st: State<AppState>, app_id: i64, pattern: String) -> R<(i64, i64)> {
    shared(&st).db.window_rule_preview(app_id, &pattern).map_err(e("window_rule_preview"))
}

/// Count one window in a category; None = with its app.
#[tauri::command(async)]
pub fn set_window_category(st: State<AppState>, app_id: i64, name: String, category: Option<i64>) -> R<()> {
    shared(&st).db.set_window_category(app_id, &name, category).map_err(e("set_window_category"))
}

/// Returns the id of the rule. The errors do not repeat its text: it can be a title.
#[tauri::command(async)]
pub fn save_window_rule(st: State<AppState>, id: Option<i64>, app_id: i64, pattern: String, category_id: i64) -> R<i64> {
    shared(&st).db.save_window_rule(id, app_id, &pattern, category_id).map_err(|x| match x {
        RuleError::TooWide => coded("save_window_rule", "titleRuleWide", json!({})),
        RuleError::TooLong => coded("save_window_rule", "titleRuleLong", json!({})),
        RuleError::Other(x) => e("save_window_rule")(format!("{x:#}")),
    })
}

#[tauri::command(async)]
pub fn delete_window_rule(st: State<AppState>, id: i64) -> R<()> {
    shared(&st).db.delete_window_rule(id).map_err(e("delete_window_rule"))
}

/// Windows that count in another category than their app, over a period, and what the apps gave.
#[tauri::command(async)]
pub fn window_usage(st: State<AppState>, start: String, end: String) -> R<WindowUsage> {
    shared(&st).db.window_usage(d(&start)?, d(&end)?).map_err(e("window_usage"))
}

/// How many different window titles are recorded.
#[tauri::command(async)]
pub fn title_count(st: State<AppState>) -> R<i64> {
    shared(&st).db.title_count().map_err(e("title_count"))
}

/// Delete the window titles of one app, or of all. The time of the apps stays.
#[tauri::command(async)]
pub fn clear_titles(st: State<AppState>, app_id: Option<i64>) -> R<()> {
    shared(&st).db.clear_titles(app_id).map(drop).map_err(e("clear_titles"))
}

/// What 清空已忽略应用的记录 would remove under the current ignore lists (#383).
#[tauri::command]
pub fn ignored_data(st: State<AppState>) -> R<IgnoredData> {
    let rule = tai_core::filter::Filter::new(&st.shared.config.read().behavior);
    shared(&st).db.ignored_data(&rule).map_err(e("ignored_data"))
}

/// Delete the records of the apps / sites currently matched by the ignore lists (#383); returns what was removed.
#[tauri::command(async)]
pub fn clear_ignored(app: AppHandle, st: State<AppState>) -> R<IgnoredData> {
    let rule = tai_core::filter::Filter::new(&st.shared.config.read().behavior);
    let done = shared(&st).db.clear_ignored(&rule).map_err(e("clear_ignored"))?;
    crate::tray::refresh_tooltip(&app);
    Ok(done)
}

#[tauri::command]
pub fn export_data(st: State<AppState>, dir: String, start: String, end: String) -> R<Vec<String>> {
    tai_core::export::export(&shared(&st).db, std::path::Path::new(&dir), d(&start)?, d(&end)?)
        .map(|v| v.into_iter().map(|p| p.display().to_string()).collect())
        .map_err(e("export_data"))
}

/// Tab-separated text for 复制为表格 (#183): one row per app and site, or per day with `daily`.
#[tauri::command(async)]
pub fn usage_table(st: State<AppState>, start: String, end: String, daily: bool) -> R<String> {
    tai_core::export::table_text(&shared(&st).db, d(&start)?, d(&end)?, daily).map_err(e("usage_table"))
}

/// Write the categories and what is in them to a file (#207).
#[tauri::command(async)]
pub fn export_categories(st: State<AppState>, path: String) -> R<()> {
    let text = cat_io::export_categories(&shared(&st).db).and_then(|f| f.to_text()).map_err(e("export_categories"))?;
    std::fs::write(path, text).map_err(e("export_categories"))
}

/// Add the categories of a file. `dry_run`: only count what it would add.
#[tauri::command(async)]
pub fn import_categories(st: State<AppState>, path: String, dry_run: bool) -> R<CategoryImport> {
    if std::fs::metadata(&path).map_err(e("import_categories"))?.len() > 16 * 1024 * 1024 {
        return Err(coded("import_categories", "catFileBad", json!({})));
    }
    let bytes = std::fs::read(&path).map_err(e("import_categories"))?;
    let file = CategoryFile::parse(&bytes).map_err(|e| match e {
        FileError::Bad => coded("import_categories", "catFileBad", json!({})),
        FileError::Newer => coded("import_categories", "catFileNewer", json!({})),
    })?;
    cat_io::import_categories(&shared(&st).db, &file, dry_run).map_err(e("import_categories"))
}

/// Read a user-picked text file (list import). Size-limited.
#[tauri::command]
pub fn read_text_file(path: String) -> R<String> {
    let meta = std::fs::metadata(&path).map_err(e("read_text_file"))?;
    if meta.len() > 4 * 1024 * 1024 {
        return Err(coded("read_text_file", "fileTooBig", json!({})));
    }
    std::fs::read_to_string(&path).map_err(e("read_text_file"))
}

/// Write a user-picked text file (list export).
#[tauri::command]
pub fn write_text_file(path: String, content: String) -> R<()> {
    std::fs::write(&path, content).map_err(e("write_text_file"))
}

// ------------------------------------------------------------------ shell actions

#[tauri::command]
pub fn open_path(path: String) -> R<()> {
    std::process::Command::new("explorer").arg(&path).spawn().map(|_| ()).map_err(e("open_path"))
}

#[tauri::command]
pub fn reveal_in_folder(path: String) -> R<()> {
    std::process::Command::new("explorer").arg(format!("/select,{path}")).spawn().map(|_| ()).map_err(e("reveal_in_folder"))
}

/// Open an http(s) URL in the default browser.
#[tauri::command]
pub fn open_url(url: String) -> R<()> {
    let url = if url.starts_with("http://") || url.starts_with("https://") { url } else { format!("http://{url}") };
    std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", &url]).spawn().map(|_| ()).map_err(e("open_url"))
}

#[tauri::command]
pub fn show_main(app: AppHandle) {
    crate::show_main_window(&app);
}

#[tauri::command]
pub fn quit(app: AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        // Read the geometry while the window is still visible (#392); ExitRequested saves it.
        crate::track_geometry(&w.as_ref().window());
        let _ = w.hide();
    }
    app.exit(0);
}
