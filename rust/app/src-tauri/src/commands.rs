//! IPC commands for the frontend. Dates cross the boundary as `yyyy-MM-dd`,
//! hours as `yyyy-MM-dd HH:mm:ss`.

use std::sync::Arc;

use chrono::{NaiveDate, NaiveDateTime};
use serde::Serialize;
use tai_core::config::Config;
use tai_core::models::*;
use tai_core::tracker::{Shared, Status};
use tauri::{AppHandle, Manager, State};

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
pub fn save_config(app: AppHandle, st: State<AppState>, config: Config) -> R<()> {
    let old = st.shared.config.read().clone();
    config.save(&st.config_path).map_err(e("save_config"))?;
    let diff = config.switch_diff(&old);
    if !diff.is_empty() {
        log::info!("settings saved: {}", diff.join(", "));
    }
    st.shared.set_config(config.clone());
    crate::diagnostics::apply_level(&config);
    if old.general.is_startatboot != config.general.is_startatboot {
        crate::set_autostart(&app, config.general.is_startatboot);
    }
    if old.general.is_web_enabled != config.general.is_web_enabled {
        crate::apply_web_server(&app, config.general.is_web_enabled);
    }
    if old.presence.is_enabled != config.presence.is_enabled {
        crate::presence::apply(&app, config.presence.is_enabled);
    }
    // 键盘钩子只跟着「连续打字」规则走：不需要时不挂在系统里，需要时立刻装上。
    if old.reminders.wants_keys() != config.reminders.wants_keys() {
        crate::reminders::apply_keys(&app, config.reminders.wants_keys());
    }
    // 闹钟：cron 改了 / 条目增删了要作废缓存的下一次时刻；关掉时把卡片收掉。
    if old.alarm != config.alarm {
        crate::reminders::alarms_changed(&app, config.alarm.is_enabled);
    }
    if old.reminders.is_enabled && !config.reminders.is_enabled {
        // 总开关关掉：屏幕上正挂着的那条也一起收走（重新开启后由状态机从头计）。
        if let Some(h) = st.reminders.lock().clone() {
            h.hide();
        }
    }
    Ok(())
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

#[tauri::command]
pub fn set_app_alias(st: State<AppState>, app_id: i64, alias: String) -> R<()> {
    let alias: String = alias.trim().chars().take(15).collect();
    shared(&st).db.set_app_alias(app_id, &alias).map_err(e("set_app_alias"))
}

/// Clear an app's stats; `month` = "yyyy-MM" for one month, None for everything.
#[tauri::command]
pub fn clear_app(st: State<AppState>, app_id: i64, month: Option<String>) -> R<()> {
    let m = match month {
        Some(m) => {
            let dd = d(&format!("{m}-01"))?;
            Some((chrono::Datelike::year(&dd), chrono::Datelike::month(&dd)))
        }
        None => None,
    };
    shared(&st).db.clear_app(app_id, m).map_err(e("clear_app"))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IgnoreState {
    ignored: bool,
    by_regex: bool,
    white_listed: bool,
}

#[tauri::command]
pub fn app_ignore_state(st: State<AppState>, process: String, exe_path: String) -> IgnoreState {
    let cfg = st.shared.config.read();
    let exact = cfg.behavior.ignore_process_list.iter().any(|p| p == &process);
    let any = st.shared.filter.read().is_app_ignored(&process, &exe_path);
    IgnoreState {
        ignored: any,
        by_regex: any && !exact,
        white_listed: cfg.behavior.process_white_list.iter().any(|p| p == &process),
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
        _ => return Err(crate::diagnostics::ipc_fail("(argument)", format!("bad list {which}"))),
    };
    list.retain(|v| v != &value);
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
        l.process_list.retain(|p| p != &process);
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

#[tauri::command]
pub fn save_category(st: State<AppState>, category: Category) -> R<i64> {
    let db = &shared(&st).db;
    let name = category.name.trim();
    if name.is_empty() {
        return Err("分类名称不能为空".into());
    }
    if db.categories().map_err(e("save_category"))?.iter().any(|c| c.name == name && c.id != category.id) {
        return Err("分类名称已存在".into());
    }
    let c = Category { name: name.to_string(), ..category };
    if c.id == 0 {
        db.create_category(&c).map_err(e("save_category"))
    } else {
        db.update_category(&c).map_err(e("save_category"))?;
        Ok(c.id)
    }
}

#[tauri::command]
pub fn delete_category(st: State<AppState>, id: i64) -> R<()> {
    shared(&st).db.delete_category(id).map_err(e("delete_category"))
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

#[tauri::command]
pub fn clear_site(st: State<AppState>, site_id: i64) -> R<()> {
    shared(&st).db.clear_site(site_id).map_err(e("clear_site"))
}

#[tauri::command]
pub fn url_ignore_state(st: State<AppState>, domain: String) -> IgnoreState {
    let f = st.shared.filter.read();
    let exact = st.shared.config.read().behavior.ignore_url_list.iter().any(|u| u == &domain);
    IgnoreState { ignored: exact || f.is_url_ignored(&domain), by_regex: !exact && f.is_url_regex_ignored(&domain), white_listed: false }
}

#[tauri::command]
pub fn web_categories(st: State<AppState>) -> R<Vec<WebCategory>> {
    shared(&st).db.web_categories().map_err(e("web_categories"))
}

#[tauri::command]
pub fn save_web_category(st: State<AppState>, category: WebCategory) -> R<i64> {
    let db = &shared(&st).db;
    let name = category.name.trim();
    if name.is_empty() {
        return Err("分类名称不能为空".into());
    }
    let all = db.web_categories().map_err(e("save_web_category"))?;
    if all.iter().any(|c| c.name == name && c.id != category.id) {
        return Err("分类名称已存在".into());
    }
    if !category.color.is_empty() && all.iter().any(|c| c.color.eq_ignore_ascii_case(&category.color) && c.id != category.id) {
        return Err("分类颜色已被使用".into());
    }
    let c = WebCategory { name: name.to_string(), ..category };
    if c.id == 0 {
        db.create_web_category(&c).map_err(e("save_web_category"))
    } else {
        db.update_web_category(&c).map_err(e("save_web_category"))?;
        Ok(c.id)
    }
}

#[tauri::command]
pub fn delete_web_category(st: State<AppState>, id: i64) -> R<()> {
    shared(&st).db.delete_web_category(id).map_err(e("delete_web_category"))
}

// ------------------------------------------------------------------ data management

#[tauri::command]
pub fn clear_range(st: State<AppState>, start: String, end: String) -> R<()> {
    shared(&st).db.clear_range(d(&start)?, d(&end)?).map_err(e("clear_range"))
}

/// What 清空已忽略应用的记录 would remove under the current ignore lists (#383).
#[tauri::command]
pub fn ignored_data(st: State<AppState>) -> R<IgnoredData> {
    let rule = tai_core::filter::Filter::new(&st.shared.config.read().behavior);
    shared(&st).db.ignored_data(&rule).map_err(e("ignored_data"))
}

/// Delete the records of the apps / sites currently matched by the ignore lists (#383); returns what was removed.
#[tauri::command]
pub fn clear_ignored(st: State<AppState>) -> R<IgnoredData> {
    let rule = tai_core::filter::Filter::new(&st.shared.config.read().behavior);
    shared(&st).db.clear_ignored(&rule).map_err(e("clear_ignored"))
}

#[tauri::command]
pub fn export_data(st: State<AppState>, dir: String, start: String, end: String) -> R<Vec<String>> {
    tai_core::export::export(&shared(&st).db, std::path::Path::new(&dir), d(&start)?, d(&end)?)
        .map(|v| v.into_iter().map(|p| p.display().to_string()).collect())
        .map_err(e("export_data"))
}

/// Read a user-picked text file (list import). Size-limited.
#[tauri::command]
pub fn read_text_file(path: String) -> R<String> {
    let meta = std::fs::metadata(&path).map_err(e("read_text_file"))?;
    if meta.len() > 4 * 1024 * 1024 {
        return Err("文件过大".into());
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
