//! Tauri commands for app insights (owned by the backend-app agent).
//! Contract: `app/src/lib/insights.ts`. Dates are `yyyy-MM-dd`, inclusive.
//! `async`: run on the thread pool, not the main thread, so a slow query (years of
//! history, or waiting on the DB lock held by the tracker) never freezes the window.

use chrono::NaiveDate;
use tai_core::insights::*;
use tai_core::models::Bucket;
use tauri::State;

use crate::AppState;

type R<T> = Result<T, String>;

/// Error mapper: the message for the frontend, logged at warn with the command name (L7).
fn e<E: std::fmt::Display>(cmd: &'static str) -> impl FnOnce(E) -> String {
    crate::diagnostics::ipc_err(cmd)
}

fn d(s: &str) -> R<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|_| crate::diagnostics::ipc_fail("(argument)", format!("bad date: {s}")))
}

#[tauri::command(async)]
pub fn insight_punchcard(st: State<AppState>, start: String, end: String) -> R<Vec<PunchCell>> {
    st.shared.db.punchcard(d(&start)?, d(&end)?).map_err(e("insight_punchcard"))
}

#[tauri::command(async)]
pub fn insight_daily_rhythm(st: State<AppState>, start: String, end: String) -> R<Vec<DayRhythm>> {
    st.shared.db.daily_rhythm(d(&start)?, d(&end)?).map_err(e("insight_daily_rhythm"))
}

#[tauri::command(async)]
pub fn insight_app_trends(st: State<AppState>, start: String, end: String, top: usize) -> R<Vec<AppTrend>> {
    st.shared.db.app_trends(d(&start)?, d(&end)?, top).map_err(e("insight_app_trends"))
}

#[tauri::command(async)]
pub fn insight_period_compare(
    st: State<AppState>,
    start: String,
    end: String,
    prev_start: String,
    prev_end: String,
    top: usize,
) -> R<Vec<AppCompare>> {
    st.shared.db.period_compare(d(&start)?, d(&end)?, d(&prev_start)?, d(&prev_end)?, top).map_err(e("insight_period_compare"))
}

#[tauri::command(async)]
pub fn insight_app_streak(st: State<AppState>, app_id: i64) -> R<AppStreak> {
    st.shared.db.app_streak(app_id).map_err(e("insight_app_streak"))
}

#[tauri::command(async)]
pub fn insight_top_streaks(st: State<AppState>, top: usize) -> R<Vec<AppStreak>> {
    st.shared.db.top_streaks(top).map_err(e("insight_top_streaks"))
}

#[tauri::command(async)]
pub fn insight_new_apps(st: State<AppState>, start: String, end: String) -> R<Vec<NewApp>> {
    st.shared.db.new_apps(d(&start)?, d(&end)?).map_err(e("insight_new_apps"))
}

#[tauri::command(async)]
pub fn insight_year_calendar(st: State<AppState>, year: i32, app_id: Option<i64>) -> R<Vec<Bucket>> {
    st.shared.db.year_calendar(year, app_id).map_err(e("insight_year_calendar"))
}

#[tauri::command(async)]
pub fn insight_hour_profile(st: State<AppState>, start: String, end: String, app_id: Option<i64>) -> R<Vec<f64>> {
    st.shared.db.hour_profile(d(&start)?, d(&end)?, app_id).map_err(e("insight_hour_profile"))
}

#[tauri::command(async)]
pub fn insight_focus_blocks(st: State<AppState>, start: String, end: String) -> R<Vec<FocusBlock>> {
    st.shared.db.focus_blocks(d(&start)?, d(&end)?).map_err(e("insight_focus_blocks"))
}

#[tauri::command(async)]
pub fn insight_category_apps(st: State<AppState>, start: String, end: String, per_category: usize) -> R<Vec<CategoryAppLink>> {
    st.shared.db.category_apps(d(&start)?, d(&end)?, per_category).map_err(e("insight_category_apps"))
}

/// Heatmap icon mode: the top app (`kind` "app") or site ("site") of every hour, rows by
/// `bucket` "day" | "week" | "month". One call per range.
#[tauri::command(async)]
pub fn insight_hour_tops(st: State<AppState>, kind: String, start: String, end: String, bucket: String) -> R<HourTops> {
    st.shared.db.hour_tops(&kind, d(&start)?, d(&end)?, &bucket).map_err(e("insight_hour_tops"))
}

// ------------------------------------------------------------------ Apps page (design 14)
// Contract: `app/src/lib/catalog.ts`. `kind` = "app" | "site".

use tai_core::catalog::{AppHourCell, CatalogRow, CoUse, HourProfiles, Kind, Lifelines, SiteCatalogRow, Spark};
use tai_core::filter::Filter;
use tai_core::site_share::{ShareArgs, SharedCatalog, SiteAppUsage};

/// A private copy of the ignore rules, so no lock is held while the query waits for the database.
fn ignore_filter(st: &State<AppState>) -> Filter {
    Filter::new(&st.shared.config.read().behavior)
}

fn kind(s: &str) -> R<Kind> {
    Kind::parse(s).map_err(e("kind"))
}

/// The all-time app list with period / previous-period seconds. `prev_cut_hour` (live periods only):
/// the last previous day counts hours `< cut`.
#[tauri::command(async)]
pub fn app_catalog(
    st: State<AppState>,
    start: String,
    end: String,
    prev_start: String,
    prev_end: String,
    prev_cut_hour: Option<u32>,
) -> R<Vec<CatalogRow>> {
    let f = ignore_filter(&st);
    st.shared.db.app_catalog(d(&start)?, d(&end)?, d(&prev_start)?, d(&prev_end)?, prev_cut_hour, Some(&f)).map_err(e("app_catalog"))
}

/// The same list together with the websites counted in app categories (分类 and 分类成员).
#[tauri::command(async)]
pub fn app_catalog_shared(st: State<AppState>, args: ShareArgs) -> R<SharedCatalog> {
    let f = ignore_filter(&st);
    st.shared.db.app_catalog_shared(&args, Some(&f)).map_err(e("app_catalog_shared"))
}

/// Websites counted in app categories over a period, and what they took out of the browsers (概览).
#[tauri::command(async)]
pub fn site_app_usage(st: State<AppState>, start: String, end: String) -> R<SiteAppUsage> {
    st.shared.db.site_app_usage(d(&start)?, d(&end)?).map_err(e("site_app_usage"))
}

#[tauri::command(async)]
pub fn site_catalog(
    st: State<AppState>,
    start: String,
    end: String,
    prev_start: String,
    prev_end: String,
    prev_cut_hour: Option<u32>,
) -> R<Vec<SiteCatalogRow>> {
    let f = ignore_filter(&st);
    st.shared.db.site_catalog(d(&start)?, d(&end)?, d(&prev_start)?, d(&prev_end)?, prev_cut_hour, Some(&f)).map_err(e("site_catalog"))
}

#[tauri::command(async)]
pub fn catalog_sparks(st: State<AppState>, kind: String, ids: Vec<i64>, end: String) -> R<Vec<Spark>> {
    st.shared.db.catalog_sparks(self::kind(&kind)?, &ids, d(&end)?).map_err(e("catalog_sparks"))
}

#[tauri::command(async)]
pub fn insight_hour_profiles(st: State<AppState>, kind: String, ids: Vec<i64>, start: String, end: String) -> R<HourProfiles> {
    st.shared.db.hour_profiles(self::kind(&kind)?, &ids, d(&start)?, d(&end)?).map_err(e("insight_hour_profiles"))
}

#[allow(clippy::too_many_arguments)]
#[tauri::command(async)]
pub fn insight_co_use(
    st: State<AppState>,
    kind: String,
    start: String,
    end: String,
    sub_start: String,
    sub_end: String,
    min_secs: i64,
    top: usize,
    include_hidden: Option<bool>,
) -> R<CoUse> {
    st.shared
        .db
        .co_use(self::kind(&kind)?, d(&start)?, d(&end)?, d(&sub_start)?, d(&sub_end)?, min_secs, top, include_hidden.unwrap_or(false))
        .map_err(e("insight_co_use"))
}

#[tauri::command(async)]
pub fn insight_lifelines(st: State<AppState>, kind: String, ids: Vec<i64>, end: String) -> R<Lifelines> {
    st.shared.db.lifelines(self::kind(&kind)?, &ids, d(&end)?).map_err(e("insight_lifelines"))
}

#[tauri::command(async)]
pub fn insight_stopped(st: State<AppState>, kind: String, end: String, min_total: i64, take: usize) -> R<Lifelines> {
    st.shared.db.stopped_items(self::kind(&kind)?, d(&end)?, min_total, take).map_err(e("insight_stopped"))
}

/// 明细 feed (design 14 §13): `(clock hour, app, seconds)` in `[start, end]`, newest hour first,
/// most seconds first inside an hour. Pages for the 网站 tab come from `insight_web_history`.
#[tauri::command(async)]
pub fn app_hour_cells(st: State<AppState>, start: String, end: String) -> R<Vec<AppHourCell>> {
    st.shared.db.app_hour_cells(d(&start)?, d(&end)?).map_err(e("app_hour_cells"))
}

// ------------------------------------------------------------------ Categories page (design 16 §10)
// Contract: `app/src/lib/categories.ts`. `kind` = "app" | "site"; category id 0 = 未分类.

use tai_core::categories::{CategoryHours, CategoryTimeline, CategoryYear, MemberChange, NearItem, UncHint};

/// 分类大事记 / 近 13 个月 / unused grid: every category over all time up to `end` + items >= `minItem` s.
#[tauri::command(async)]
pub fn category_timeline(st: State<AppState>, kind: String, end: String, min_item: i64) -> R<CategoryTimeline> {
    st.shared.db.category_timeline(self::kind(&kind)?, d(&end)?, min_item).map_err(e("category_timeline"))
}

/// 每天用得最多的是哪类: the top category of every recorded day of `year` (up to `end`) + the years with data.
#[tauri::command(async)]
pub fn category_year(st: State<AppState>, kind: String, year: i32, end: String) -> R<CategoryYear> {
    st.shared.db.category_year(self::kind(&kind)?, year, d(&end)?).map_err(e("category_year"))
}

/// 未分类 · 先归大头 / 从未分类里加: every uncategorised record with its merge group and hints.
#[tauri::command(async)]
pub fn uncategorized_hints(st: State<AppState>, kind: String, end: String) -> R<Vec<UncHint>> {
    st.shared.db.uncategorized_hints(self::kind(&kind)?, d(&end)?).map_err(e("uncategorized_hints"))
}

/// X几点用: average seconds per hour of day of the category and of everything, over recorded days.
#[tauri::command(async)]
pub fn category_hours(st: State<AppState>, kind: String, cat_id: i64, start: String, end: String) -> R<CategoryHours> {
    st.shared.db.category_hours(self::kind(&kind)?, cat_id, d(&start)?, d(&end)?).map_err(e("category_hours"))
}

/// 和成员在同一个程序目录里 / 同一个域名下.
#[tauri::command(async)]
pub fn category_near(st: State<AppState>, kind: String, cat_id: i64) -> R<Vec<NearItem>> {
    st.shared.db.category_near(self::kind(&kind)?, cat_id).map_err(e("category_near"))
}

/// 成员的变化 (at most 6, newest first).
#[tauri::command(async)]
pub fn category_changes(st: State<AppState>, kind: String, cat_id: i64, end: String) -> R<Vec<MemberChange>> {
    st.shared.db.category_changes(self::kind(&kind)?, cat_id, d(&end)?).map_err(e("category_changes"))
}
