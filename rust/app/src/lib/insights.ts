// Insight API contract (frontend side). The Rust side lives in crates/tai-core/src/insights.rs
// and app/src-tauri/src/commands.rs (commands named `insight_*`). Field names are serde camelCase.
// Dates are 'yyyy-MM-dd' (inclusive ranges), local time. Durations are seconds.
import { invoke } from "@tauri-apps/api/core";
import type { App, Bucket, WebSite } from "./api";

/** weekday: 0 = Monday … 6 = Sunday; hour 0..23. Always 7*24 = 168 cells, zero-filled. */
export interface PunchCell { weekday: number; hour: number; seconds: number }

/** One entry per day in range (zero-filled). firstHour/lastHour null when no activity that day.
 *  activeHours = number of hours with any usage; lateNightSeconds = usage between 00:00 and 05:00. */
export interface DayRhythm {
  date: string;
  firstHour: number | null;
  lastHour: number | null;
  activeHours: number;
  seconds: number;
  lateNightSeconds: number;
}

/** Top apps in range with a zero-filled daily series aligned to the range days. */
export interface AppTrend { app: App; total: number; series: number[] }

/** Per-app seconds in current vs previous range; union of apps present in either range,
 *  sorted by |current - previous| desc, truncated to `top`. */
export interface AppCompare { app: App; current: number; previous: number }

/** Day-level activity stats for one app (a day is active if it has > 0 seconds). */
export interface AppStreak {
  app: App;
  activeDays: number;
  /** Consecutive active days ending today (or yesterday if today has no usage yet). */
  currentStreak: number;
  longestStreak: number;
  firstSeen: string | null;
  lastSeen: string | null;
}

/** Apps whose first-ever recorded day falls inside the range. */
export interface NewApp { app: App; firstSeen: string; seconds: number }

/** A run of consecutive hours each having >= 20 min of usage (hourly granularity). */
export interface FocusBlock {
  date: string;
  startHour: number;
  /** Exclusive end hour (e.g. 9..12 means 09:00-12:00). */
  endHour: number;
  seconds: number;
  topApp: App | null;
}

/** Category → app flow for sankey / sunburst. categoryId 0 = 未分类. */
export interface CategoryAppLink { categoryId: number; app: App; seconds: number }

/** 24 entries, zero-filled. visits = number of browse-log rows starting in that hour. */

/** Fixed buckets in this order: <10s, 10-30s, 30s-1m, 1-3m, 3-10m, 10-30m, >=30m. */
export interface DurationBucket { label: string; minSec: number; maxSec: number | null; count: number; seconds: number }

export interface TopPage {
  url: string;
  title: string;
  siteId: number;
  domain: string;
  siteIcon: string;
  seconds: number;
  visits: number;
  lastVisit: string;
}

/** Browser app time (known browser processes from HoursLogModels) vs time recorded by the extension. */
export interface WebCoverage {
  browserSeconds: number;
  webSeconds: number;
  browsers: { name: string; app: App | null; seconds: number }[];
}

export interface SiteTrend { site: WebSite; total: number; series: number[] }

export const insights = {
  punchcard: (start: string, end: string) => invoke<PunchCell[]>("insight_punchcard", { start, end }),
  dailyRhythm: (start: string, end: string) => invoke<DayRhythm[]>("insight_daily_rhythm", { start, end }),
  appTrends: (start: string, end: string, top: number) => invoke<AppTrend[]>("insight_app_trends", { start, end, top }),
  periodCompare: (start: string, end: string, prevStart: string, prevEnd: string, top: number) =>
    invoke<AppCompare[]>("insight_period_compare", { start, end, prevStart, prevEnd, top }),
  appStreak: (appId: number) => invoke<AppStreak>("insight_app_streak", { appId }),
  /** Apps with the longest current streaks (currentStreak >= 2), desc. */
  topStreaks: (top: number) => invoke<AppStreak[]>("insight_top_streaks", { top }),
  newApps: (start: string, end: string) => invoke<NewApp[]>("insight_new_apps", { start, end }),
  /** Zero-filled day totals for the whole year (365/366 buckets), optionally for one app. */
  yearCalendar: (year: number, appId?: number) => invoke<Bucket[]>("insight_year_calendar", { year, appId }),
  /** 24 values: average seconds per hour-of-day across days in range (divided by number of days in range). */
  hourProfile: (start: string, end: string, appId?: number) => invoke<number[]>("insight_hour_profile", { start, end, appId }),
  focusBlocks: (start: string, end: string) => invoke<FocusBlock[]>("insight_focus_blocks", { start, end }),
  categoryApps: (start: string, end: string, perCategory: number) =>
    invoke<CategoryAppLink[]>("insight_category_apps", { start, end, perCategory }),

  webDurationHistogram: (start: string, end: string) => invoke<DurationBucket[]>("insight_web_duration_hist", { start, end }),
  topPages: (start: string, end: string, limit: number) => invoke<TopPage[]>("insight_top_pages", { start, end, limit }),
  webCoverage: (start: string, end: string) => invoke<WebCoverage>("insight_web_coverage", { start, end }),
  siteTrends: (start: string, end: string, top: number) => invoke<SiteTrend[]>("insight_site_trends", { start, end, top }),
  webPunchcard: (start: string, end: string) => invoke<PunchCell[]>("insight_web_punchcard", { start, end }),
  /** Paged visit history, newest first (types below). */
  webHistory: (start: string, end: string, limit: number, offset: number) =>
    invoke<WebHistoryPage>("insight_web_history", { start, end, limit, offset }),
  siteHourMatrix: (start: string, end: string, top: number) =>
    invoke<SiteHourRow[]>("insight_site_hour_matrix", { start, end, top }),
  webDailyBySite: (start: string, end: string, top: number) =>
    invoke<SiteStream>("insight_web_daily_by_site", { start, end, top }),
};

// ---- Web history feed / site swimlane / stream graph (backend-web, round 2) ----

/** One merged visit = (page, clock hour) with > 0 seconds. logTime = start of that hour
 *  ('yyyy-MM-dd HH:mm:ss'). iconFile = site favicon, falling back to the page icon.
 *  categoryId = website category of the site (0 = 未分类). */
export interface WebHistoryRow {
  logTime: string;
  seconds: number;
  url: string;
  title: string;
  siteId: number;
  domain: string;
  siteTitle: string;
  siteAlias: string;
  iconFile: string;
  categoryId: number;
}

/** One page of history, newest first (hour desc, then newer page first). total = visits in the whole range. */
export interface WebHistoryPage { total: number; rows: WebHistoryRow[] }

/** Seconds per hour of day (24, zero-filled) for one top site; total = range seconds of the site. */
export interface SiteHourRow { site: WebSite; total: number; hours: number[] }

/** One stream; site null = the "其他" remainder. name = alias || title || domain (or "其他"). */
export interface SiteStreamSeries { site: WebSite | null; name: string; total: number; values: number[] }

/** Stream graph data. hourly = range spans ≤ 2 days (labels are hour starts), else one label per day
 *  ('yyyy-MM-dd 00:00:00'). series = top sites desc, then "其他" if > 0; values align with labels.
 *  totals = all-site seconds per label (= sum of series values). */
export interface SiteStream { hourly: boolean; labels: string[]; series: SiteStreamSeries[]; totals: number[] }
