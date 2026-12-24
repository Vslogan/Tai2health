// Data bundle for the overview (design/13-header-insights.md §8). lib/api + lib/insights only; never calls
// insights.focusBlocks. Tai stores app time per clock hour, so every intraday number here is hour precision.
//
// Phase 1 (loadBento, blocks the first paint): summary, apps, categories, daily totals for ~24 months (A multi-day
// ranges, E, M 近 12 月, insight baselines), the day's hourly series + the per-hour leading apps (A strip), the 7×24
// heat, 90-day per-app trends (N bump, insight lifecycle templates), sites (F) with a 7-day fallback.
// Phase 2 (loadInsightExtra, after paint): baseline-day hours, baseline app totals, whole-history daily totals, per-app
// daily series for streak candidates, cumulative per-app totals from the logs, young apps, same-elapsed-period week app
// totals, rolling 7-day app totals (live morning), site trends, per-app hour profiles — everything the 洞察 templates need
// and no card shows. Results for ranges that end before today are cached.
import { shallowReactive } from "vue";
import { api, dataGen, type AppUsage, type Bucket, type CategoryTotal, type SiteAppUsage, type SiteUsage, type Summary, type WebSummary, type WindowUsage } from "../../lib/api";
import { insights, type AppTrend, type NewApp, type SiteHourRow, type SiteTrend } from "../../lib/insights";
import { state } from "../../lib/store";
import { lang } from "../../i18n";
import { parseYmd, ymd } from "../../lib/time";
import { dayDiff, daysBetween, hourly, lenOf, sd, soFar, sum, windowStarts, type CRange } from "./data";

/** One clock hour holds at most 60 minutes; the per-app rows are capped in Rust but their sum is not. */
export const HOUR_CAP = 3600;
const zero24 = () => new Array(24).fill(0) as number[];
const cap24 = (h: number[]) => Array.from({ length: 24 }, (_, i) => Math.min(HOUR_CAP, Math.max(0, h[i] || 0)));
const pad2 = (n: number) => String(n).padStart(2, "0");

async function settle<T>(p: Promise<T> | null, fallback: T): Promise<T> {
  if (!p) return fallback;
  try {
    return ((await p) ?? fallback) as T;
  } catch {
    return fallback;
  }
}

// ------------------------------------------------------------------ cache validity
/** Other modules' caches (catNorm), cleared together with these. */
const extraClears: (() => void)[] = [];
export function registerCacheClear(f: () => void) {
  extraClears.push(f);
}
let statsKey = "";
/**
 * Past-day caches hold numbers computed with the statistics rule (「统计里不算已忽略的应用」 + the ignore list), and a few
 * names in the language of the time. When either changes anywhere (Settings, 明细 …), or records were deleted or moved to
 * another category, drop them all before the next lookup. Call at the top of every cached lookup.
 */
export function checkStatsKey() {
  const c = state.config;
  const k = JSON.stringify([lang.value, dataGen.value, c?.General.HideIgnoredInStats, c?.Behavior.IgnoreProcessList]);
  if (k !== statsKey) {
    statsKey = k;
    clearCaches();
  }
}

// ------------------------------------------------------------------ per-day hourly totals (past days cached)
const hourCache = new Map<string, number[]>();
export async function dayHours(date: string, today: string): Promise<number[]> {
  if (date > today) return zero24();
  checkStatsKey();
  const hit = hourCache.get(date);
  if (hit) return hit;
  const h = await settle(api.appSeries("hour", date, date).then(hourly), null as number[] | null);
  if (!h) return zero24();
  const c = cap24(h);
  if (date < today) {
    if (hourCache.size > 600) hourCache.clear();
    hourCache.set(date, c);
  }
  return c;
}
async function hoursFor(days: string[], today: string): Promise<Map<string, number[]>> {
  const list = [...new Set(days)].filter((d) => d <= today);
  const arr = await Promise.all(list.map((d) => dayHours(d, today)));
  return new Map(list.map((d, i) => [d, arr[i]]));
}

// ------------------------------------------------------------------ lazy "top apps" for tooltips
/** Resolved lookups (reactive: a tooltip that read a missing key re-renders when it lands). */
const topDone = shallowReactive(new Map<string, AppUsage[]>());
/** In-flight keys (not reactive, so a getter can start a fetch from inside a render / effect). */
const topPending = new Set<string>();
/**
 * Top apps of one clock hour (`hour` 0..23), for tooltips. Returns the cached list, or
 * null while it loads (the fetch starts on the first call; reading `topDone` makes the caller reactive to the result).
 */
export function topAppsAt(date: string, hour: number, n = 3): AppUsage[] | null {
  checkStatsKey();
  const key = `${date} ${pad2(hour)}`;
  const hit = topDone.get(key);
  if (hit) return hit.slice(0, n);
  if (!topPending.has(key)) {
    topPending.add(key);
    settle(api.appUsageInHour(`${key}:00:00`), [] as AppUsage[]).then((r) => {
      topPending.delete(key);
      if (topDone.size > 400) topDone.clear();
      topDone.set(key, r.filter((x) => x.seconds > 0));
    });
  }
  return null;
}
function dropTopsOf(date: string) {
  for (const k of [...topDone.keys()]) if (k.startsWith(date)) topDone.delete(k);
}
/** All apps of one clock hour (cached for past days; also seeds the tooltip cache). */
const hourAppsCache = new Map<string, AppUsage[]>();
async function hourApps(date: string, hour: number, today: string): Promise<AppUsage[]> {
  checkStatsKey();
  const key = `${date} ${pad2(hour)}`;
  const hit = hourAppsCache.get(key);
  if (hit) return hit;
  const r = (await settle(api.appUsageInHour(`${key}:00:00`), [] as AppUsage[])).filter((x) => x.seconds > 0);
  if (date < today) {
    if (hourAppsCache.size > 2000) hourAppsCache.clear();
    hourAppsCache.set(key, r);
  }
  if (topDone.size > 400) topDone.clear();
  topDone.set(key, r);
  return r;
}

/** Drop cached days (after a data clear from a context menu, or a statistics-rule change). */
export function clearCaches() {
  hourCache.clear();
  pastCache.clear();
  hourAppsCache.clear();
  topDone.clear();
  for (const f of extraClears) f();
}

export interface SiteRow extends SiteUsage {
  /** page visits in the shown window */
  visits: number;
  /** distinct pages */
  pages: number;
  /** the most-read page titles in the shown window, most time first (≤ 4; a title equal to the host is skipped) */
  topPages: { title: string; seconds: number }[];
  /** seconds per clock hour in the shown window (from the visits' log times) */
  hours: number[];
}

export interface BData {
  summary: Summary;
  /** live day: yesterday's total up to the current time of day */
  prevSoFar: number | null;
  apps: AppUsage[];
  /** previous comparable period per app id (live day: yesterday scaled to the same time of day) */
  prevApps: Map<number, number>;
  catTotals: CategoryTotal[];
  /** websites counted in app categories and what they took out of the browsers; null = there are none */
  siteShare: SiteAppUsage | null;
  /** the same for windows counted in other categories than their app */
  windowShare: WindowUsage | null;
  /** previous comparable period per category id (same scaling as prevApps) */
  prevCats: Map<number, number>;
  /** 1 in the day view; recorded (non-empty) elapsed days in the week / range view */
  n: number;
  /** day view: the day's app seconds per clock hour (≤ 3600 each) */
  hours: number[];
  /** day view: the previous day's app seconds per clock hour */
  prevHours: number[];
  /** day view: apps of each clock hour, most used first (empty for idle hours / week view) */
  hourApps: AppUsage[][];
  /** daily app seconds, keyed yyyy-MM-dd, from `dailyStart` to refDay (zero-filled) */
  daily: Map<string, number>;
  dailyStart: string;
  /** hours of every day loaded for the page (day / week: the period, the previous period, the next day; range: only
   *  today when live — no per-day fan-out proportional to the range, §9.8.5 E) */
  hourMap: Map<string, number[]>;
  /** top apps over the 90 days ending refDay with zero-filled daily series from `trendStart` */
  trends: AppTrend[];
  trendStart: string;
  newApps: NewApp[];
  web: {
    summary: WebSummary | null;
    prevSoFar: number | null;
    /** sites of the period; when the period has none, of the 7 days ending refDay (`fallback`). Range mode: no page
   *  visits (one siteHourMatrix call instead of one pageVisits call per site): visits / pages are 0, topPages empty. */
    sites: SiteRow[];
    fallback: boolean;
    /** daily web seconds over the 180 days ending refDay */
    daily: Map<string, number>;
  } | null;
}

const byDay = (b: Bucket[]) => {
  const m = new Map<string, number>();
  for (const x of b) m.set(x.time.slice(0, 10), (m.get(x.time.slice(0, 10)) ?? 0) + x.seconds);
  return m;
};

/** First day of the month `n` months before the month of `date`. */
export function monthsBack(date: string, n: number): string {
  const d = parseYmd(date);
  return ymd(new Date(d.getFullYear(), d.getMonth() - n, 1));
}

export async function loadBento(r: CRange, webEnabled: boolean): Promise<BData> {
  const day = r.mode === "day";
  const liveDay = day && r.live;
  dropTopsOf(r.today);
  const range = r.mode === "range";
  const d24 = monthsBack(r.refDay, 24);
  const dailyStart = range && r.prevStart < d24 ? r.prevStart : d24;
  const t90 = sd(r.refDay, -89);
  const trendStart = range && r.start < t90 ? r.start : t90;
  const prevDays = range ? [] : daysBetween(r.prevStart, r.prevEnd);
  const hourDays = range ? (r.live ? [r.today] : []) : [...r.elapsed, sd(r.refDay, 1), ...prevDays];

  const [summary, apps, catTotals, prevCatsArr, dailyB, hourMap, newApps, prevAppsArr, trends, siteShare, windowShare] = await Promise.all([
    api.appSummary(r.start, r.refDay, r.prevStart, r.prevEnd),
    settle(api.appUsage(r.start, r.refDay, 80), [] as AppUsage[]),
    settle(api.categoryTotals(r.start, r.refDay), [] as CategoryTotal[]),
    settle(api.categoryTotals(r.prevStart, r.prevEnd), [] as CategoryTotal[]),
    settle(api.appSeries("day", dailyStart, r.refDay), [] as Bucket[]),
    hoursFor(hourDays, r.today),
    settle(insights.newApps(r.start, r.refDay), [] as NewApp[]),
    settle(api.appUsage(r.prevStart, r.prevEnd, 300), [] as AppUsage[]),
    settle(insights.appTrends(trendStart, r.refDay, 40), [] as AppTrend[]),
    settle(state.siteAppCats.size ? api.siteAppUsage(r.start, r.refDay) : null, null as SiteAppUsage | null),
    settle(state.windowRules.length ? api.windowUsage(r.start, r.refDay) : null, null as WindowUsage | null),
  ]);
  const hoursOf = (d: string) => hourMap.get(d) ?? zero24();
  const daily = byDay(dailyB);
  const nData = day ? 1 : Math.max(1, r.elapsed.filter((x) => (daily.get(x) ?? 0) > 0).length);
  const dayH = day ? hoursOf(r.anchor) : zero24();
  const hourAppsArr: AppUsage[][] = day
    ? await Promise.all(dayH.map((v, h) => (v >= 60 ? hourApps(r.anchor, h, r.today) : Promise.resolve([] as AppUsage[]))))
    : Array.from({ length: 24 }, () => [] as AppUsage[]);

  let webOut: BData["web"] = null;
  if (webEnabled) {
    const [s, sitesRaw, wd, wy] = await Promise.all([
      settle(api.webSummary(r.start, r.refDay, r.prevStart, r.prevEnd), null as WebSummary | null),
      settle(api.siteUsage(r.start, r.refDay, 18), [] as SiteUsage[]),
      settle(api.webSeries("day", sd(r.refDay, -179), r.refDay), [] as Bucket[]),
      settle(liveDay ? api.webSeries("hour", r.prevStart, r.prevStart).then(hourly) : null, null as number[] | null),
    ]);
    let sites0 = sitesRaw.filter((x) => x.seconds > 0);
    let fallback = false;
    let vs = r.start;
    if (!sites0.length) {
      vs = sd(r.refDay, -6);
      sites0 = (await settle(api.siteUsage(vs, r.refDay, 18), [] as SiteUsage[])).filter((x) => x.seconds > 0);
      fallback = sites0.length > 0;
    }
    const visits = range ? sites0.map(() => []) : await Promise.all(sites0.map((x) => settle(api.pageVisits(vs, r.refDay, x.site.id), [])));
    const matrix = range ? new Map((await settle(insights.siteHourMatrix(vs, r.refDay, 30), [] as SiteHourRow[])).map((m) => [m.site.id, m.hours])) : null;
    const hoursOfVisits = (list: { logTime: string; seconds: number }[]) => {
      const h = zero24();
      for (const v of list) {
        const k = Number((v.logTime ?? "").slice(11, 13));
        if (k >= 0 && k < 24) h[k] += v.seconds;
      }
      return h;
    };
    const topPagesOf = (site: SiteUsage, list: { title: string; url: string; seconds: number }[]) => {
      const host = (site.site.domain ?? "").toLowerCase();
      const m = new Map<string, number>();
      for (const v of list) {
        // "(3) 主页 / X": the unread counter some sites put in the title is not part of the page's name
        const t = (v.title ?? "").replace(/^\(\d+\+?\)\s*/, "").trim();
        if (!t || t.toLowerCase() === host || t.toLowerCase() === host.replace(/^www\./, "")) continue;
        m.set(t, (m.get(t) ?? 0) + v.seconds);
      }
      return [...m.entries()].sort((p, q) => q[1] - p[1]).slice(0, 4).map(([title, seconds]) => ({ title, seconds }));
    };
    const sites: SiteRow[] = sites0.map((x, i) => ({ ...x, visits: visits[i].length, pages: new Set(visits[i].map((v) => v.url)).size, topPages: topPagesOf(x, visits[i]), hours: matrix ? matrix.get(x.site.id) ?? zero24() : hoursOfVisits(visits[i]) }));
    webOut = { summary: s, prevSoFar: wy ? Math.round(soFar(wy)) : null, sites, fallback, daily: byDay(wd) };
  }

  const yh = liveDay ? hourMap.get(r.prevStart) : null;
  // live day: per-app / per-category "yesterday" scaled by the share of yesterday already behind us at this time of day
  const prevTotalAll = yh ? sum(yh) : 0;
  const scale = yh && prevTotalAll > 0 ? soFar(yh) / prevTotalAll : 1;
  const prevApps = new Map(prevAppsArr.map((a) => [a.app.id, a.seconds * scale]));
  const prevCats = new Map(prevCatsArr.map((c) => [c.categoryId, c.seconds * scale]));

  return {
    summary,
    prevSoFar: yh ? Math.round(soFar(yh)) : null,
    apps: apps.filter((a) => a.seconds > 0),
    prevApps,
    catTotals,
    siteShare,
    windowShare,
    prevCats,
    n: nData,
    hours: dayH,
    prevHours: day ? hoursOf(r.prevStart) : zero24(),
    hourApps: hourAppsArr,
    daily,
    dailyStart,
    hourMap,
    trends,
    trendStart,
    newApps,
    web: webOut,
  };
}

// ------------------------------------------------------------------ phase 2: insight-only data
/** first day the app-series API is asked for ("all history") */
const ALL_START = "2020-01-01";
/** results for ranges that end before today never change: cache them (key → value) */
const pastCache = new Map<string, unknown>();
async function cached<T>(key: string, past: boolean, f: () => Promise<T>, fallback: T): Promise<T> {
  checkStatsKey();
  if (past && pastCache.has(key)) return pastCache.get(key) as T;
  const v = await settle(f(), fallback);
  if (past) {
    if (pastCache.size > 300) pastCache.clear();
    pastCache.set(key, v);
  }
  return v;
}
const sumApps = (lists: AppUsage[][]): AppUsage[] => {
  const m = new Map<number, AppUsage>();
  for (const l of lists) for (const a of l) {
    const o = m.get(a.app.id);
    m.set(a.app.id, { app: a.app, seconds: (o?.seconds ?? 0) + a.seconds });
  }
  return [...m.values()].sort((a, b) => b.seconds - a.seconds);
};

export interface InsightExtra {
  /** hours of the baseline days (+ month-to-date, + the period's neighbours, + the prior same weekdays in week view) */
  hours: Map<string, number[]>;
  /** app totals over the baseline window (day: the 28 days before the period) */
  baseApps: AppUsage[];
  baseStart: string;
  baseEnd: string;
  /** daily app seconds over the whole history up to refDay (zero-filled from ALL_START) */
  allDaily: Map<string, number>;
  /** first recorded day */
  allStart: string;
  /** per-app daily seconds from allStart to refDay, for streak candidates (apps used on refDay / the day before) */
  appDaily: Map<number, number[]>;
  /** cumulative seconds per app up to refDay, summed from the logs (AppModels.TotalTime is stale) */
  cum: Map<number, number>;
  /** apps first used in the 45 days ending refDay; `seconds` = their whole (summed) history */
  young: NewApp[];
  /** week view: per-app seconds of this week and the 4 weeks before, each cut at the same elapsed point */
  weekApps: AppUsage[][];
  /** live day: rolling 7 days ending yesterday and the 28 days before that (sums) */
  roll: { cur: AppUsage[]; prev: AppUsage[] } | null;
  /** sites with daily series from `siteStart` to refDay */
  siteTrends: SiteTrend[];
  siteStart: string;
  /** average seconds per clock hour over the 28 days before the period, per app id (divided by `profileDays`) */
  profiles: Map<number, number[]>;
  profileDays: number;
  /** leading app of the first active hour of each of the 7 days before refDay (day view) */
  usualFirst: Map<string, AppUsage | null>;
}

/** range mode: rows that need per-day hours run only up to this many days (bounded hour fan-out) */
export const RANGE_HOUR_DAYS = 14;

export async function loadInsightExtra(r: CRange, b: BData, webEnabled: boolean, firstHourOf: (d: string, h: Map<string, number[]>) => number | null): Promise<InsightExtra> {
  const day = r.mode === "day";
  const past = r.refDay < r.today;
  const baseEnd = sd(r.start, -1);
  const baseStart = sd(r.start, -28);
  const monthStart = monthsBack(r.refDay, 0);
  const range = r.mode === "range";
  const len = lenOf(r);
  const e = range ? len : r.live ? r.elapsed.length : 7;
  // range: day hours (start / end shifts, late nights) only up to 14 days; longer ranges skip those rows
  const hourDays = day
    ? [...daysBetween(sd(r.refDay, -29), sd(r.refDay, 1)), ...daysBetween(monthStart, r.refDay)]
    : range && len > RANGE_HOUR_DAYS
      ? r.live ? [r.today] : []
      : [...daysBetween(sd(r.start, -28), sd(r.refDay, 1)), ...(range ? [] : daysBetween(monthStart, r.refDay))];
  const siteStart = sd(r.refDay, -89);
  const recentTop = (b.apps ?? []).slice(0, 6).map((a) => a.app.id);
  const hourTop = new Set<number>();
  for (const list of b.hourApps) for (const a of list) if (a.seconds >= 1200) hourTop.add(a.app.id);
  const profIds = [...new Set([...recentTop, ...hourTop])].slice(0, 10);
  const pStart = sd(r.start, -28);
  // streak candidates: apps used on refDay or the day before (from the 90-day trends)
  const ti = dayDiff(r.refDay, b.trendStart);
  const streakIds = b.trends.filter((t) => (t.series[ti] ?? 0) > 0 || (t.series[ti - 1] ?? 0) > 0).slice(0, 14).map((t) => t.app.id);
  const y1 = sd(r.today, -1);
  const weekStarts = day ? [] : windowStarts(r);

  const [hours, baseApps, allB, cumArr, young, siteTrends, profArr, appSer, roll, weekFull] = await Promise.all([
    hoursFor(hourDays, r.today),
    cached(`base|${baseStart}|${baseEnd}`, true, () => api.appUsage(baseStart, baseEnd, 400), [] as AppUsage[]),
    cached(`all|${r.refDay}`, past, () => api.appSeries("day", ALL_START, r.refDay), [] as Bucket[]),
    cached(`cum|${r.refDay}`, past, () => api.appUsage(ALL_START, r.refDay, 600), [] as AppUsage[]),
    cached(`young|${r.refDay}`, past, () => insights.newApps(sd(r.refDay, -44), r.refDay), [] as NewApp[]),
    settle(webEnabled ? insights.siteTrends(siteStart, r.refDay, 30) : null, [] as SiteTrend[]),
    Promise.all(profIds.map((id) => cached(`prof|${pStart}|${baseEnd}|${id}`, true, () => insights.hourProfile(pStart, baseEnd, id), zero24()))),
    Promise.all(streakIds.map((id) => cached(`ser|${id}|${r.refDay}`, past, () => api.appSeries("day", ALL_START, r.refDay, id).then((bs) => bs.map((x) => x.seconds)), [] as number[]))),
    day && r.live
      ? Promise.all([
          settle(api.appUsage(sd(y1, -6), y1, 400), [] as AppUsage[]),
          cached(`rollp|${y1}`, true, () => api.appUsage(sd(y1, -34), sd(y1, -7), 400), [] as AppUsage[]),
        ]).then(([cur, prev]) => ({ cur, prev }))
      : Promise.resolve(null),
    // week: the finished days of each week (the live week's last elapsed day is added per hour below); range: whole
    // windows of the range's length (the previous windows are complete, §9.8.5 B)
    Promise.all(weekStarts.map((ws, k) => {
      const n = range ? len : r.live ? e - 1 : 7;
      if (n <= 0) return Promise.resolve([] as AppUsage[]);
      const end = sd(ws, n - 1);
      return cached(`wk|${ws}|${end}`, k > 0 || end < r.today, () => api.appUsage(ws, end, 300), [] as AppUsage[]);
    })),
  ]);
  for (const [k, v] of b.hourMap) if (!hours.has(k)) hours.set(k, v);

  // week view, live: add each week's partial last day, hour by hour up to the current hour
  let weekApps: AppUsage[][] = weekFull;
  if (r.mode === "week" && r.live) {
    const cut = new Date().getHours();
    const partDays = weekStarts.map((ws) => sd(ws, e - 1));
    const more = await hoursFor(partDays.filter((x) => !hours.has(x)), r.today);
    for (const [k, v] of more) hours.set(k, v);
    const parts = await Promise.all(partDays.map((pd) => {
      const hh = hours.get(pd) ?? zero24();
      return Promise.all(Array.from({ length: cut }, (_, h) => (hh[h] >= 60 ? hourApps(pd, h, r.today) : Promise.resolve([] as AppUsage[])))).then(sumApps);
    }));
    weekApps = weekFull.map((l, k) => sumApps([l, parts[k]]));
  }

  const allDaily = byDay(allB);
  let allStart = r.refDay;
  for (const x of allB) if (x.seconds > 0) { allStart = x.time.slice(0, 10); break; }
  const off = dayDiff(allStart, ALL_START);
  const usualFirst = new Map<string, AppUsage | null>();
  if (day) {
    const prev7 = daysBetween(sd(r.refDay, -7), sd(r.refDay, -1));
    const firsts = prev7.map((d) => [d, firstHourOf(d, hours)] as const).filter((x): x is readonly [string, number] => x[1] != null);
    const lists = await Promise.all(firsts.map(([d, h]) => hourApps(d, h % 24, r.today)));
    firsts.forEach(([d], i) => usualFirst.set(d, lists[i][0] ?? null));
  }
  return {
    hours,
    baseApps,
    baseStart,
    baseEnd,
    allDaily,
    allStart,
    appDaily: new Map(streakIds.map((id, i) => [id, appSer[i].slice(off)])),
    cum: new Map(cumArr.map((a) => [a.app.id, a.seconds])),
    young,
    weekApps,
    roll,
    siteTrends,
    siteStart,
    profiles: new Map(profIds.map((id, i) => [id, profArr[i]])),
    profileDays: dayDiff(baseEnd, pStart) + 1,
    usualFirst,
  };
}
