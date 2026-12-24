// Apps page (design 14) — data contract for the all-time list and its charts.
// Rust: crates/tai-core/src/catalog.rs (+ filter.rs background / local rules), commands in src-tauri/src/insight_app.rs.
// Everything period-aware takes a `Sel` (lib/time) so the list, the scope row and the charts word things the same way.
import {
  api,
  type App,
  type CatalogKind,
  type CatalogRow,
  type SiteCatalogRow,
  type WebSite,
} from "./api";
import { t as tx, tn, type Key } from "../i18n";
import { compareNames, dateText } from "../i18n/fmt";
import { displayName, siteName } from "./actions";
import { nonePrev, periodIn, periodName, periodRef, vsPrev } from "./period";
import { addDays, dayShort, isLiveRange, parseYmd, previousRange, rangeOf, spanDays, today, weekStart, ymd, type Range, type Sel } from "./time";

// ------------------------------------------------------------------ types

export type CatalogTab = "apps" | "sites";
export type Scope = "all" | "used" | "stale";
/** 排序 menu options + the clickable column headers (`cat`, `cmp`, `nd`). `share` sorts like `t`. */
export type SortKey = "last" | "t" | "ever" | "first" | "name" | "cat" | "cmp" | "nd";
export type SortDir = "asc" | "desc";
export interface SortState { key: SortKey; dir: SortDir }

/** One list row, apps and sites alike. Seconds everywhere. */
export interface CatalogItem {
  kind: CatalogKind;
  id: number;
  /** Display name: app alias / description / process (process if the description is > 40 chars); site alias / title / domain. */
  name: string;
  /** Muted second text: app `chatgpt.exe` (only when it differs from the name; the process when there is an alias),
   *  site domain. "" when it would repeat the name. */
  sub: string;
  /** Process name (apps) or domain (sites). */
  key: string;
  iconFile: string;
  /** Raw category id (may point at a deleted category; see `catOf`). */
  categoryId: number;
  firstDay: string;
  lastDay: string;
  /** "yyyy-MM-dd HH:mm". */
  lastUsed: string;
  days: number;
  total: number;
  period: number;
  prev: number;
  /** 后台程序 (apps) / 本机地址 (sites): hidden unless the ⋯ switch is on. */
  hidden: boolean;
  ignored: boolean;
  app?: App;
  site?: WebSite;
  /** Sites: the most-visited page title (all time). */
  topTitle?: string;
  /** On the categories pages: what went to websites in app categories or, with `windows`, to the app's windows in other
   *  categories (already taken off the seconds above). */
  taken?: { period: number; prev: number; total: number; windows: boolean };
}

/** Ranges for one catalogue call. Dates are yyyy-MM-dd. */
export interface CatalogRange {
  start: string;
  end: string;
  prevStart: string;
  prevEnd: string;
  /** Live periods: the last previous day counts hours < this (the current hour). null = whole days. */
  prevCutHour: number | null;
  live: boolean;
  /** min(period end, today): the end for sparks, 很久没用 and the charts. */
  dataEnd: string;
}

/** List state shared by the URL (`tab q scope cat sort dir`) and localStorage (`tab`, `sort`/`dir`). */
export interface ListState {
  tab: CatalogTab;
  q: string;
  scope: Scope;
  /** null = 全部分类; 0 = 未分类. */
  cat: number | null;
  sort: SortKey;
  dir: SortDir;
}

/** Cell text of 比上期 plus its look: up = orange (多 / 倍 / 新来的), down = muted (少), same = subtle (差不多),
 *  none = muted grey (…没用), empty = subtle `—` (both 0). */
export type CmpKind = "up" | "down" | "same" | "none" | "empty";
export interface CmpCell { text: string; kind: CmpKind }

/** ⋯ menu column keys (name is fixed). `sub` = 进程名 / 域名. */
export type ColumnKey = "cat" | "last" | "t" | "cmp" | "ever" | "tr" | "share" | "first" | "nd" | "pr" | "sub";
export const ALL_COLUMNS: ColumnKey[] = ["cat", "last", "t", "cmp", "ever", "tr", "share", "first", "nd", "pr", "sub"];
/** Shown by default; the width rule (§2.4: < 1800 drops share/first/nd/pr, narrow drops cmp → ever → cat) applies on top. */

export interface CatalogPrefs {
  /** ⋯ 显示后台程序 / 显示本机地址. */
  showHidden: boolean;
  /** ⋯ 显示已忽略的. */
  showIgnored: boolean;
}

// ------------------------------------------------------------------ constants

/** 很久没用 = last day more than this many days before the period end. */
export const STALE_DAYS = 60;
/** 常一起用的: a clock hour counts when an item had at least this much (§4). */
export const CO_USE_MIN_SECS: Record<CatalogKind, number> = { app: 300, site: 180 };
export const SPARK_BATCH = 40;

export const LS_KEYS = {
  tab: "apps.tab",
  sort: "apps.sort",
  /** {showHidden, showIgnored} per tab. */
  prefs: "apps.prefs",
  colsApps: "apps.cols.apps",
  colsSites: "apps.cols.sites",
  narrowTabs: "apps.narrowTabs",
  swarmFold: "apps.swarmFold",
} as const;

/** Default scope = the period's used items (14 §13: "今日" (or the day / 本周 …) first and default; `?scope=all` still works). */
export const DEFAULT_SCOPE: Scope = "used";
const DEFAULT_STATE: ListState = { tab: "apps", q: "", scope: DEFAULT_SCOPE, cat: null, sort: "last", dir: "desc" };

export const tabKind = (t: CatalogTab): CatalogKind => (t === "apps" ? "app" : "site");

// ------------------------------------------------------------------ ranges + loaders

/** Period, previous period and cut hour for `sel` (§2.4 "live-period comparison is cut at the current hour").
 *  day → the day before; week → the 7 days before (live: up to the same weekday); month → previous month (live: up to
 *  the same day of month); year → previous year (live: up to the same date); custom → the equal-length range before. */
export function catalogRange(sel: Sel, now: Date = new Date()): CatalogRange {
  const r = rangeOf(sel.period, sel.anchor, sel.end);
  const t = today();
  const live = isLiveRange(r);
  const dataEnd = r.end > t ? t : r.end;
  let prev: Range;
  switch (sel.period) {
    case "day":
      prev = { start: addDays(r.start, -1), end: addDays(r.start, -1) };
      break;
    case "week":
      prev = { start: addDays(r.start, -7), end: addDays(dataEnd, -7) };
      break;
    case "month": {
      const ps = new Date(r.start.getFullYear(), r.start.getMonth() - 1, 1);
      const last = new Date(r.start.getFullYear(), r.start.getMonth(), 0);
      const same = new Date(ps.getFullYear(), ps.getMonth(), Math.min(dataEnd.getDate(), last.getDate()));
      prev = { start: ps, end: live ? same : last };
      break;
    }
    case "year": {
      const ps = new Date(r.start.getFullYear() - 1, 0, 1);
      const pe = live ? new Date(ps.getFullYear(), dataEnd.getMonth(), Math.min(dataEnd.getDate(), new Date(ps.getFullYear(), dataEnd.getMonth() + 1, 0).getDate())) : new Date(ps.getFullYear(), 11, 31);
      prev = { start: ps, end: pe };
      break;
    }
    case "custom":
      prev = previousRange("custom", sel.anchor, sel.end);
      break;
  }
  return {
    start: ymd(r.start),
    end: ymd(r.end),
    prevStart: ymd(prev.start),
    prevEnd: ymd(prev.end),
    prevCutHour: live ? now.getHours() : null,
    live,
    dataEnd: ymd(dataEnd),
  };
}

function appName(a: App): string {
  const n = displayName(a);
  return n.length > 40 ? a.name : n;
}

const squash = (s: string) => s.replace(/\s+/g, "").toLowerCase();

export function appItem(r: CatalogRow): CatalogItem {
  const name = appName(r.app);
  const proc = r.app.name;
  // Alias set → the process is useful context; otherwise only when the name does not already contain it.
  const sub = r.app.alias?.trim() ? proc : proc && !squash(name).includes(squash(proc)) ? `${proc.toLowerCase()}.exe` : "";
  return {
    kind: "app",
    id: r.app.id,
    name,
    sub,
    key: proc,
    iconFile: r.app.iconFile,
    categoryId: r.app.categoryId,
    firstDay: r.firstDay,
    lastDay: r.lastDay,
    lastUsed: r.lastUsed,
    days: r.days,
    total: r.total,
    period: r.period,
    prev: r.prev,
    hidden: r.background,
    ignored: r.ignored,
    app: r.app,
  };
}

/** A page title as a short row name: drops a leading unread counter ("(3) 主页 / X" → "主页 / X"). */
export function shortTitle(t: string): string {
  return t.replace(/^\s*[(（]\d+[)）]\s*/, "").trim();
}

/** Site row: the alias, else the site's best page TITLE (14 §13: "网站最好就直接显示出标题"), else the stored name;
 *  the domain is the muted second text. */
export function siteItem(r: SiteCatalogRow): CatalogItem {
  const name = r.site.alias?.trim() || shortTitle(r.topTitle ?? "") || siteName(r.site);
  return {
    kind: "site",
    id: r.site.id,
    name,
    sub: r.site.domain && r.site.domain !== name ? r.site.domain : "",
    key: r.site.domain,
    iconFile: r.site.iconFile,
    categoryId: r.site.categoryId,
    firstDay: r.firstDay,
    lastDay: r.lastDay,
    lastUsed: r.lastUsed,
    days: r.days,
    total: r.total,
    period: r.period,
    prev: r.prev,
    hidden: r.local,
    ignored: r.ignored,
    site: r.site,
    topTitle: r.topTitle ?? "",
  };
}

/** The whole catalogue for a tab (newest first). Cache per (kind, range) in the page; refetch on the tracker tick when live. */
export async function loadCatalog(kind: CatalogKind, range: CatalogRange): Promise<CatalogItem[]> {
  const { start, end, prevStart, prevEnd, prevCutHour } = range;
  if (kind === "app") return (await api.appCatalog(start, end, prevStart, prevEnd, prevCutHour)).map(appItem);
  return (await api.siteCatalog(start, end, prevStart, prevEnd, prevCutHour)).map(siteItem);
}


// ------------------------------------------------------------------ short names

const SHORT: Record<string, string> = {
  "T3 Code (Beta)": "T3 Code",
  "DeepSeek Harness": "DeepSeek",
  "PowerToys.Runner": "PowerToys",
  FlutterPlugins: "Flutter",
  SamsungMagician: "Magician",
  "网易UU远程服务": "UU远程服务",
  "Opera GX Internet Browser": "Opera GX",
  "Steam Client WebHelper": "Steam",
  "QQ音乐 听我想听": "QQ音乐",
  idea64: "IDEA",
  datagrip64: "DataGrip",
  webstorm64: "WebStorm",
  "qemu-system-x86_64-headless": "qemu",
  "Antigravity - Agentic Desktop Application": "Antigravity",
  "Google Gemini": "Gemini",
  "Wukogroup Core": "Wukogroup",
  "Caporia Core": "Caporia",
  "Telegram My": "my.telegram",
  "Google Chrome": "Chrome",
  "Telegram Desktop": "Telegram",
  "Visual Studio Code": "VS Code",
  "Microsoft Edge": "Edge",
  "PyCharm Professional Edition": "PyCharm",
  "OpenVPN Connect": "OpenVPN",
  "Google Mail": "Gmail",
  "The Interactive Disassembler": "IDA",
  Smspool: "SMSPool",
  "Caporia Api": "Caporia API",
  "Localhost:18767": "localhost:18767",
  "Google Aistudio": "AI Studio",
  "Openainotopen Starport": "Starport",
  "Windows host process (Rundll32)": "Rundll32",
  "qemu-system-x86_64": "qemu",
};
/** The ones whose short name depends on the language. */
const SHORT_KEY: Record<string, Key> = {
  "流迹 FlowTrace": "short.flowTrace",
  "Signin Ap-northeast-1": "short.awsSignIn",
  "Bilibili T": "short.bilibiliPosts",
  "Windows 资源管理器": "short.explorer",
  "Windows Terminal Host": "short.terminal",
  WXWork: "short.weCom",
  WeChatAppEx: "short.weChatMini",
  WeChatDataAnalysis: "short.weChatData",
  "辅助功能屏幕键盘": "short.screenKeyboard",
  Xiaohongshu: "short.xiaohongshu",
  Goofish: "short.goofish",
  "Google Accounts": "short.googleAccount",
  Sspai: "short.sspai",
  "Weixin Mp": "short.officialAccounts",
  BaiduNetdisk: "short.baiduNetdisk",
  BaiduNetdiskUnite: "short.baiduNetdisk",
  "File Picker UI Host": "short.filePicker",
  "mspaint.exe": "short.paint",
};
/** Short display name (design 14 / 16 §3.4), the one table for every page: `T3 Code (Beta)` → `T3 Code`; `Telegram Desktop` → `Telegram`; known long names → their common short form. */
export function shortName(n: string): string {
  if (SHORT[n]) return SHORT[n];
  if (SHORT_KEY[n]) return tx(SHORT_KEY[n]);
  let s = n.replace(/\s*[(（][^)）]*[)）]\s*$/, "").replace(/\s+Desktop$/i, "");
  if (/^(Google|Microsoft)\s+\S/.test(s)) s = s.replace(/^(Google|Microsoft)\s+/, "");
  return s || n;
}

// ------------------------------------------------------------------ filtering

/** NFKC (full-width → half-width) + lower case + no spaces. */
export function normText(s: string): string {
  return s.normalize("NFKC").toLowerCase().replace(/\s+/g, "");
}

/** Search: every space-separated term must appear in name / process / alias / description / title / domain.
 *  Case- and width-insensitive. Empty query matches everything. */
export function matchQuery(item: CatalogItem, q: string): boolean {
  const terms = q.normalize("NFKC").toLowerCase().split(/\s+/).filter(Boolean);
  if (!terms.length) return true;
  const fields = item.app
    ? [item.name, item.app.name, item.app.alias, item.app.description, item.sub]
    : [item.name, item.site?.title ?? "", item.site?.domain ?? "", item.site?.alias ?? "", item.topTitle ?? ""];
  const hay = normText(fields.join("\u0001"));
  return terms.every((t) => hay.includes(t.replace(/\s+/g, "")));
}

/** Category used for filtering / sorting: ids not in `known` → 0 (未分类). */
export function catOf(item: CatalogItem, known: Set<number>): number {
  return item.categoryId && known.has(item.categoryId) ? item.categoryId : 0;
}

/** Rows the list shows for the ⋯ switches (before search / scope / category). */
export function visibleItems(items: CatalogItem[], prefs: CatalogPrefs): CatalogItem[] {
  return items.filter((r) => (prefs.showHidden || !r.hidden) && (prefs.showIgnored || !r.ignored));
}

/** Count of rows hidden only by the 后台程序 / 本机地址 switch (footer `另有 559 个后台程序没显示`). */
export const hiddenCount = (items: CatalogItem[], prefs: CatalogPrefs) =>
  prefs.showHidden ? 0 : items.filter((r) => r.hidden && (prefs.showIgnored || !r.ignored)).length;

/** Days between a yyyy-MM-dd and `end` (yyyy-MM-dd). */
function daysBetween(from: string, end: string): number {
  return Math.round((parseYmd(end).getTime() - parseYmd(from).getTime()) / 86400000);
}

export const isUsed = (item: CatalogItem) => item.period > 0;
/** 很久没用: last active day more than 60 days before `dataEnd` (= min(period end, today)). */
export const isStale = (item: CatalogItem, dataEnd: string) => daysBetween(item.lastDay, dataEnd) > STALE_DAYS;

export function scopeTest(scope: Scope, dataEnd: string): (item: CatalogItem) => boolean {
  if (scope === "used") return isUsed;
  if (scope === "stale") return (r) => isStale(r, dataEnd);
  return () => true;
}

/** Counts for the quick-scope row; pass the rows after the 分类 filter (§2.2 "the counts follow the 分类 filter"). */
export function scopeCounts(items: CatalogItem[], dataEnd: string): { all: number; used: number; stale: number } {
  let used = 0;
  let stale = 0;
  for (const r of items) {
    if (isUsed(r)) used++;
    if (isStale(r, dataEnd)) stale++;
  }
  return { all: items.length, used, stale };
}

/** Category menu: `[catId, count]` by count desc, 未分类 (0) last. */
export function categoryCounts(items: CatalogItem[], known: Set<number>): [number, number][] {
  const m = new Map<number, number>();
  for (const r of items) {
    const c = catOf(r, known);
    m.set(c, (m.get(c) ?? 0) + 1);
  }
  return [...m.entries()].sort((a, b) => (a[0] === 0 ? 1 : 0) - (b[0] === 0 ? 1 : 0) || b[1] - a[1] || a[0] - b[0]);
}

// ------------------------------------------------------------------ sorting

/** First click on a header = this direction; names asc, everything else (times, durations, counts) desc. */
export function naturalDir(key: SortKey): SortDir {
  return key === "name" || key === "cat" ? "asc" : "desc";
}

/** New array, sorted. Ties → last used desc → id. `catName` is needed for the `cat` key. */
export function sortRows(items: CatalogItem[], sort: SortState, catName: (item: CatalogItem) => string = () => ""): CatalogItem[] {
  const sign = sort.dir === "asc" ? 1 : -1;
  const num = (f: (r: CatalogItem) => number) => (a: CatalogItem, b: CatalogItem) => f(a) - f(b);
  const str = (f: (r: CatalogItem) => string) => (a: CatalogItem, b: CatalogItem) => (f(a) < f(b) ? -1 : f(a) > f(b) ? 1 : 0);
  const cmp: Record<SortKey, (a: CatalogItem, b: CatalogItem) => number> = {
    last: str((r) => r.lastUsed),
    t: num((r) => r.period),
    ever: num((r) => r.total),
    first: str((r) => r.firstDay),
    name: (a, b) => compareNames(a.name, b.name),
    cat: (a, b) => compareNames(catName(a), catName(b)),
    cmp: num((r) => r.period - r.prev),
    nd: num((r) => r.days),
  };
  const f = cmp[sort.key];
  return [...items].sort((a, b) => sign * f(a, b) || (b.lastUsed < a.lastUsed ? -1 : b.lastUsed > a.lastUsed ? 1 : 0) || a.id - b.id);
}

/** Header click: same key → flip; new key → its natural direction. */
export function clickSort(cur: SortState, key: SortKey): SortState {
  return cur.key === key ? { key, dir: cur.dir === "asc" ? "desc" : "asc" } : { key, dir: naturalDir(key) };
}

// ------------------------------------------------------------------ wording (§2.2 / §2.4)

/** The period as a short noun: 今天 / 这天 / 本周 / 12/7 那周 / 这个月 / 11 月 / 今年 / 2025 年 / 这段时间.
 *  今天 / 本周 / 这个月 / 今年 only when the period really is the current one. */
export const periodWord = (sel: Sel) => periodName(periodRef(sel, "word"));

/** Quick-scope label (14 §13, owner: "今天用过改为今日"): 今日 / 12/14 / 本周 / 12/7 那周 / 本月 / 11 月 / 今年 /
 *  2025 年 / 这段时间. The count follows it in the scope row. */
export const scopeLabel = (sel: Sel) => periodName(periodRef(sel, "scope"));

/** 最近使用 divider of the table (14 §13): 今天 · 昨天 · 前天 · 本周早些时候 · 上周 · 12 月 (this year's months) ·
 *  2025 年 (older). Consecutive rows sorted by last use fall into contiguous buckets. */
export function lastUsedBucket(lastUsed: string, now: Date = new Date()): string {
  const t = parseYmd(lastUsed);
  const day0 = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  const dd = Math.round((day0.getTime() - t.getTime()) / 86400000);
  if (dd <= 0) return tx("date.today");
  if (dd === 1) return tx("date.yesterday");
  if (dd === 2) return tx("date.dayBefore");
  const ws = weekStart(day0);
  if (t >= ws) return tx("list.earlierThisWeek");
  if (t >= addDays(ws, -7)) return tx("period.name.lastWeek");
  return dateText(t.getFullYear() === now.getFullYear() ? "date.mSp" : "date.ySp", t);
}

/** 排序 menu option; `t`: 这天用得最多 / 本周用得最多 / 11 月用得最多 … */
export const sortLabel = (key: SortKey, sel: Sel): string => tx(`list.sort.${key}`, { period: periodIn(periodRef(sel, "word")) });
/** The 5 options of the 排序 menu, in order. */
export const SORT_MENU: SortKey[] = ["last", "t", "ever", "first", "name"];

/** Period column header (50 px): 12/14 · 今天 · 本周 · 12/7 周 · 12 月 · 2026 · 这段时间. */
export const periodHeader = (sel: Sel) => periodName(periodRef(sel, "head"));

/** 比上期 header: 比前一天 / 比昨天这时 / 比上一周 / 比上周这时 / 比 10 月 / 比上月这时 / 比 2025 年 / 比去年这时 / 比前 25 天.
 *  One short word where that does not fit the column; the full one (`vsPrev`) is then its hover text. */
export const cmpHeader = (sel: Sel) => tx("period.vsHead", { vs: vsPrev(sel) });

/** 近 30 天 column header: `近 30 天`, or `11 月每天` for a past month (the 30 bars then end on the month's last day). */
export function trendHeader(sel: Sel): string {
  const r = rangeOf(sel.period, sel.anchor, sel.end);
  return sel.period === "month" && !isLiveRange(r) ? dateText("date.monthDaily", r.start) : tn("period.lastDays", 30);
}

/** One short duration style for the page (seconds in): `<1m` · `26m` · `2h 23m` · `2h` · `12h` (>= 10 h: hours only) · `0`. */
export function durShort(sec: number): string {
  const m0 = sec / 60;
  if (m0 <= 0) return "0";
  if (m0 < 0.5) return "<1m";
  const m = Math.round(m0);
  if (m < 60) return `${m}m`;
  const h = Math.floor(m / 60);
  const mm = m % 60;
  if (h >= 10) return `${h}h`;
  return mm ? `${h}h ${mm}m` : `${h}h`;
}

/** 比上期 cell (§2.4). `periodStart` = yyyy-MM-dd of the period start (for 新来的). */
export function cmpCell(item: CatalogItem, sel: Sel, periodStart: string): CmpCell {
  const t = item.period / 60;
  const p = item.prev / 60;
  if (t <= 0 && p <= 0) return { text: "—", kind: "empty" };
  if (t > 0 && item.firstDay >= periodStart) return { text: tx("list.new"), kind: "up" };
  if (p <= 0) return { text: nonePrev(sel, "list"), kind: "none" };
  if (t <= 0) return p >= 1 ? { text: tx("cmp.cell.less", { dur: durShort(item.prev) }), kind: "down" } : { text: "—", kind: "empty" };
  if (Math.abs(t - p) < Math.max(5, 0.15 * p)) return { text: tx("cmp.cell.same"), kind: "same" };
  if (t >= 2 * p && p >= 10) return { text: tx("cmp.cell.times", { n: Math.round(t / p) }), kind: "up" };
  return t > p ? { text: tx("cmp.cell.more", { dur: durShort(item.period - item.prev) }), kind: "up" } : { text: tx("cmp.cell.less", { dur: durShort(item.prev - item.period) }), kind: "down" };
}

/** "yyyy-MM-dd HH:mm" → Date (local). */
export function parseLastUsed(s: string): Date {
  const d = parseYmd(s);
  const hh = Number(s.slice(11, 13)) || 0;
  const mi = Number(s.slice(14, 16)) || 0;
  d.setHours(hh, mi, 0, 0);
  return d;
}

/** 最近使用 cell: 刚刚 / 56 分钟前 / 2 小时前 / 昨天 / 前天 / 3 天前 / 12/8 / 2025/12/17.
 *  `recent` = today or yesterday (normal ink); older is muted. */
export function lastUsedText(lastUsed: string, now: Date = new Date()): { text: string; recent: boolean } {
  const t = parseLastUsed(lastUsed);
  const mins = (now.getTime() - t.getTime()) / 60000;
  const day0 = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  const tDay = new Date(t.getFullYear(), t.getMonth(), t.getDate());
  const dd = Math.round((day0.getTime() - tDay.getTime()) / 86400000);
  const recent = dd <= 1;
  if (mins < 2) return { text: tx("date.justNow"), recent };
  if (mins < 60) return { text: tx("date.minAgo", { n: Math.floor(mins) }), recent };
  if (dd <= 0) return { text: tx("date.hAgo", { n: Math.floor(mins / 60) }), recent };
  if (dd === 1) return { text: tx("date.yesterday"), recent };
  if (dd === 2) return { text: tx("date.dayBefore"), recent };
  if (dd < 7) return { text: tn("date.daysAgo", dd), recent };
  return { text: dayShort(t, now), recent };
}

/** 第一次用 cell: `5/20` this year, else `2024/5/24`. */
export const firstDayText = (day: string, now: Date = new Date()): string => dayShort(day, now);

/** 占比 cell: `20%` · `<1%` · `—` (under 30 s or no period total). */
export function shareText(sec: number, periodTotal: number): string {
  if (periodTotal <= 0 || sec < 30) return "—";
  const p = sec / periodTotal;
  return p >= 0.005 ? `${Math.round(p * 100)}%` : "<1%";
}

// ------------------------------------------------------------------ chart windows (§7.4)

/** Window of the ridgeline / arcs / swarm (§7.4, same as the mock's fdata.py): 日 / 周 / 自定义 ≤ 31 天 → `days` (30, 90;
 *  arcs on sites: 60) calendar days ending at dataEnd = min(period end, today); 月 / 年 / 自定义 > 31 天 → the period.
 *  `dropToday` (ridgeline): while live, end the window yesterday (a half day would dilute the averages) — the start
 *  stays put, so the window is one day shorter. */
export function chartWindow(sel: Sel, days = 30, dropToday = false): { start: string; end: string; isPeriod: boolean } {
  const r = rangeOf(sel.period, sel.anchor, sel.end);
  const t = today();
  const dataEnd = r.end > t ? t : r.end;
  const live = isLiveRange(r);
  if (sel.period === "month" || sel.period === "year" || (sel.period === "custom" && spanDays(r) > 31)) {
    const end = dropToday && live && dataEnd > r.start ? addDays(dataEnd, -1) : dataEnd;
    return { start: ymd(r.start), end: ymd(end), isPeriod: true };
  }
  const start = addDays(dataEnd, -(days - 1));
  return { start: ymd(start), end: ymd(dropToday && live ? addDays(dataEnd, -1) : dataEnd), isPeriod: false };
}

// ------------------------------------------------------------------ URL + localStorage (§2.7)

const SCOPES: Scope[] = ["all", "used", "stale"];
const SORTS: SortKey[] = ["last", "t", "ever", "first", "name", "cat", "cmp", "nd"];

function q1(v: unknown): string | undefined {
  const s = Array.isArray(v) ? v[0] : v;
  return typeof s === "string" ? s : undefined;
}

function lsGet<T>(key: string): T | null {
  try {
    return JSON.parse(localStorage.getItem(key) ?? "null") as T | null;
  } catch {
    return null;
  }
}
function lsSet(key: string, v: unknown) {
  try {
    localStorage.setItem(key, JSON.stringify(v));
  } catch {
    /* storage full / disabled: state just is not remembered */
  }
}

/** Read the list state: URL first; `tab` and `sort`/`dir` fall back to localStorage, `q`/`scope`/`cat` to defaults. */
export function readListState(query: Record<string, unknown>): ListState {
  const s: ListState = { ...DEFAULT_STATE };
  const tab = q1(query.tab) ?? lsGet<string>(LS_KEYS.tab) ?? undefined;
  if (tab === "apps" || tab === "sites") s.tab = tab;
  s.q = q1(query.q) ?? "";
  const scope = q1(query.scope);
  if (scope && (SCOPES as string[]).includes(scope)) s.scope = scope as Scope;
  const cat = q1(query.cat);
  if (cat !== undefined && /^\d+$/.test(cat)) s.cat = Number(cat);
  const saved = lsGet<SortState>(LS_KEYS.sort);
  const sort = q1(query.sort) ?? saved?.key;
  if (sort && (SORTS as string[]).includes(sort)) {
    s.sort = sort as SortKey;
    const dir = q1(query.dir) ?? (q1(query.sort) ? undefined : saved?.dir);
    s.dir = dir === "asc" || dir === "desc" ? dir : naturalDir(s.sort);
  }
  return s;
}

/** Query for `s`: `base` (e.g. route.query, so p/d/s/e stay) minus our keys, plus non-default values. */
export function listStateToQuery(s: ListState, base: Record<string, unknown> = {}): Record<string, string> {
  const own = ["tab", "q", "scope", "cat", "sort", "dir"];
  const out: Record<string, string> = {};
  for (const [k, v] of Object.entries(base)) if (!own.includes(k) && typeof v === "string") out[k] = v;
  if (s.tab !== DEFAULT_STATE.tab) out.tab = s.tab;
  if (s.q) out.q = s.q;
  if (s.scope !== DEFAULT_STATE.scope) out.scope = s.scope;
  if (s.cat !== null) out.cat = String(s.cat);
  if (s.sort !== DEFAULT_STATE.sort || s.dir !== DEFAULT_STATE.dir) {
    out.sort = s.sort;
    if (s.dir !== naturalDir(s.sort)) out.dir = s.dir;
  }
  return out;
}

/** Remember `tab` and `sort`/`dir` (call on every change; q/scope/cat are URL-only). */
export function saveListState(s: ListState) {
  lsSet(LS_KEYS.tab, s.tab);
  lsSet(LS_KEYS.sort, { key: s.sort, dir: s.dir } satisfies SortState);
}

/** True when the two queries carry the same list keys (skip no-op router.replace). */
export function sameListQuery(a: Record<string, unknown>, b: Record<string, unknown>): boolean {
  return ["tab", "q", "scope", "cat", "sort", "dir"].every((k) => q1(a[k]) === q1(b[k]));
}

export function loadPrefs(tab: CatalogTab): CatalogPrefs {
  const all = lsGet<Partial<Record<CatalogTab, CatalogPrefs>>>(LS_KEYS.prefs) ?? {};
  return { showHidden: !!all[tab]?.showHidden, showIgnored: !!all[tab]?.showIgnored };
}
export function savePrefs(tab: CatalogTab, p: CatalogPrefs) {
  const all = lsGet<Partial<Record<CatalogTab, CatalogPrefs>>>(LS_KEYS.prefs) ?? {};
  all[tab] = p;
  lsSet(LS_KEYS.prefs, all);
}

export function saveColumns(tab: CatalogTab, cols: ColumnKey[] | null) {
  const key = tab === "apps" ? LS_KEYS.colsApps : LS_KEYS.colsSites;
  if (cols === null) localStorage.removeItem(key);
  else lsSet(key, cols);
}

/** < 1200 px tabbed chart cards: which tab each card shows (0 / 1). */
export function loadNarrowTabs(): [number, number] {
  const v = lsGet<[number, number]>(LS_KEYS.narrowTabs);
  return Array.isArray(v) && v.length === 2 ? [v[0] ? 1 : 0, v[1] ? 1 : 0] : [0, 0];
}
export const saveNarrowTabs = (v: [number, number]) => lsSet(LS_KEYS.narrowTabs, v);
