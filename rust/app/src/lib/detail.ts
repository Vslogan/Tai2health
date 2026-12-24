// Shared wording + small helpers for the app / site detail pages (round-2 design A, owner pick 2026-12-19).
// Data: api.appDetail / api.siteDetail (types in lib/api.ts, backend tai-core detail.rs).
import type { DetailBand, DetailPeriod, DetailQuery, DetailTrend } from "./api";
import { t, tn } from "../i18n";
import { dateRange, dateText, num, wd } from "../i18n/fmt";
import { catalogRange } from "./catalog";
import { periodIn, periodName, periodRef, prevIn, prevName, prevRef } from "./period";
import { dayShort, parseYmd, rangeOf, today, ymd as ymdOf, type Sel } from "./time";

export type DetailKind = "app" | "site";

/** 用 (apps) / 看 (sites), for sentences the cards still put together themselves. */
export const verb = (k: DetailKind) => t(k === "site" ? "site.verb" : "app.verb");

/** The one 平时 definition every card uses (tooltip / help text). */
export const usualNote = () => t("detail.usualNote");

/** Arguments of api.appDetail / api.siteDetail for a selection (same previous period + cut hour as the Apps list). */
export function detailArgs(sel: Sel, now: Date = new Date()): DetailQuery {
  const r = catalogRange(sel, now);
  return { start: r.start, end: r.end, prevStart: r.prevStart, prevEnd: r.prevEnd, prevCutHour: r.prevCutHour };
}

/** Seconds → `45s` · `26m` · `2h 23m` · `12h` (>= 10 h: hours only) · `3,275h` · `0`. `short`: hours only from 1 h. */
export function dur(sec: number, short = false): string {
  if (!sec || sec <= 0) return "0";
  if (sec < 60) return `${Math.round(sec)}s`;
  const m = Math.round(sec / 60);
  if (m < 60) return `${m}m`;
  const h = Math.floor(m / 60);
  const mm = m % 60;
  if (h >= 1000) return `${num(h)}h`;
  if (h >= 10 || short) return `${h}h`;
  return mm ? `${h}h ${mm}m` : `${h}h`;
}

/** 12/13 */
export const md = (d: string | Date) => dateText("date.mdNum", d);
/** 12/13 this year, 2025/6/27 otherwise. */
export const ymdShort = (d: string | Date) => dayShort(d);
/** 周六 */
export const weekday = (d: string | Date) => wd((typeof d === "string" ? parseYmd(d) : d).getDay(), "short");
/** "yyyy-MM-dd HH" → { day, hour }. */
export function splitHour(k: string): { day: string; hour: number } {
  return { day: k.slice(0, 10), hour: Number(k.slice(11, 13)) || 0 };
}
/** Hour on the 6→30 axis as words: 8 点 · 次日 0 点 · 次日 1 点. */
export function hourWord(h: number): string {
  return h < 24 ? t("clock.h", { h }) : t("clock.nextDay", { h: h - 24 });
}
/** "yyyy-MM-dd HH" relative to now: 今天 13 点 · 昨天 23 点 · 3 天前 · 12/2 · 2025/6/27. */
export function relHour(k: string): string {
  const { day, hour } = splitHour(k);
  const n = Math.round((today().getTime() - parseYmd(day).getTime()) / 86400000);
  if (n === 0) return t("clock.today", { h: hour });
  if (n === 1) return t("clock.yesterday", { h: hour });
  if (n > 1 && n < 7) return tn("date.daysAgo", n);
  return ymdShort(day);
}

/** Short period noun used in titles: 12/13 · 今天 · 本周 · 12/7 那周 · 11 月 · 2026 年 · 12/1–12/9 (custom). */
export const periodShort = (sel: Sel) => periodName(periodRef(sel, "short"));
/** The same inside a sentence: on Dec 13 · this week · in December. */
export const periodWithin = (sel: Sel) => periodIn(periodRef(sel, "short"));

export type CmpTone = "up" | "down" | "same" | "none";
/** Headline chip: 比平时多 1h 32m · 是平时的 2.7 倍 · 比上周少 20m · 和平时差不多 · 平时没用 / 上周 3h.
 *  Day periods compare with `period.usual` (平时), longer ones with `period.prev`. 15 % either way = 差不多. */
export function compareText(p: DetailPeriod, sel: Sel, kind: DetailKind): { text: string; tone: CmpTone } {
  const was = sel.period === "day" ? p.usual : p.prev;
  if (was == null) return { text: "", tone: "none" };
  const cur = p.total;
  const prev = prevRef(sel, "detail");
  const ref = prevIn(prev);
  if (was <= 0 && cur > 0) return { text: t(`cmp.none.${kind}`, { ref: prevName(prev) }), tone: "up" };
  if (cur <= 0) return { text: was > 0 ? t("cmp.total", { ref: prevName(prev), dur: dur(was) }) : t(`cmp.alsoNone.${kind}`, { ref }), tone: "none" };
  // Chinese puts a space before a number: 比 11 月同期少
  const n = /^\d/.test(ref) ? "N" : "";
  const r = cur / was;
  if (r >= 0.85 && r <= 1.15) return { text: t(`cmp.same${n}`, { ref }), tone: "same" };
  if (r >= 1.8) return { text: t(`cmp.times${n}`, { ref, n: r.toFixed(1).replace(/\.0$/, "") }), tone: "up" };
  if (r > 1) return { text: t(`cmp.more${n}`, { ref, dur: dur(cur - was) }), tone: "up" };
  return { text: t(`cmp.less${n}`, { ref, dur: dur(was - cur) }), tone: "down" };
}

/** Bar vs its 平时 band: above (深色) / below / inside; tolerance = min(30 s, 3 % of the axis max). */
export function vsBand(v: number | null, b: DetailBand | null, axisMax: number): "above" | "below" | "inside" | "none" {
  if (v == null || v <= 0) return "none";
  if (!b) return "above";
  const tol = Math.min(30, axisMax * 0.03);
  if (v > b.hi + tol) return "above";
  if (v < b.lo - tol) return "below";
  return "inside";
}

/** Trend card subtitle (plain, one line). */
export const trendDesc = (tr: DetailTrend, kind: DetailKind): string => t(`detail.trend.${tr.unit}.${kind}`);

/** Trend axis label of one key: hour → "18" / "次日0"; day → "12/13"; month → "11月". */
export function trendKeyLabel(tr: DetailTrend, i: number): string {
  const k = tr.keys[i];
  if (tr.unit === "hour") {
    const { day, hour } = splitHour(k);
    return hour === 0 && day !== tr.keys[0].slice(0, 10) ? t("clock.axisNext") : String(hour);
  }
  return tr.unit === "day" ? md(k) : dateText("date.m", k);
}

/** Rank line: 第 1 / 10 个应用 · 占全部应用 46%（< 1 % → 不到全部应用的 1%）. */
export function rankText(p: DetailPeriod, kind: DetailKind): { rank: string; share: string } | null {
  if (!p.rank) return null;
  const sh = p.all ? p.total / p.all : 0;
  return {
    rank: t(`detail.rank.${kind}`, { n: p.rank, total: p.ranked }),
    share: sh >= 0.01 ? t(`detail.share.${kind}`, { p: Math.round(sh * 100) }) : t(`detail.shareTiny.${kind}`),
  };
}

/** Co-use multiplier vs 平时: "new" (平时 0), "×1.4", "×10+"; null when there is no 平时. `share` = hours / own hours. */
export function coMultiplier(share: number, base: number | null): string | null {
  if (base == null) return null;
  if (base <= 0) return "new";
  const x = share / base;
  return x >= 10 ? "×10+" : `×${x.toFixed(1).replace(/\.0$/, "")}`;
}
export const coText = (mult: string) => (mult === "new" ? t("detail.coNew") : mult);

/** Run bins labels (f card): 1 小时 · 2 小时 · 3 小时 · 4–5 小时 · 6 小时+. */
export const runBins = () => ([1, 2, 3, 4, 5] as const).map((i) => t(`detail.runBin.${i}`));
/** URL bins labels (w card): 不到 1 分钟 · 1–5 分钟 · 5–20 分钟 · 20 分钟以上. */
export const urlBins = () => ([1, 2, 3, 4] as const).map((i) => t(`detail.urlBin.${i}`));
/** A run this long is probably a window left open. */
export const RUN_IDLE_HOURS = 8;

/** 30 or 90 when `from..to` is that many days, else 0. */
export function rollingDays(from: string, to: string): number {
  const n = Math.round((parseYmd(to).getTime() - parseYmd(from).getTime()) / 86400000) + 1;
  return n === 30 || n === 90 ? n : 0;
}
/** Window words of a backend window `from..to` ending at the period end: 近 30 天 / 近 90 天 / 全部记录 / 12/1–12/13. */
export function windowWord(from: string, to: string, firstDay?: string): string {
  if (firstDay && from <= firstDay) return t("detail.allRecords");
  const n = rollingDays(from, to);
  return n ? tn("period.lastDays", n) : dateRange(from, to, "days");
}
/** The same inside a sentence: in the last 30 days. */
export function windowIn(from: string, to: string, firstDay?: string): string {
  if (firstDay && from <= firstDay) return t("detail.inAllRecords");
  const n = rollingDays(from, to);
  return n ? tn("period.in.lastDays", n) : t("period.in.range", { range: dateRange(from, to, "days") });
}

/** True when a backend window `from..to` IS the selected period (its end may be clipped at today), e.g. November =
 *  11/1–11/30: then cards say "11 月", never "近 30 天" (a 30-day month only looks like a rolling window). */
export function isPeriodWindow(sel: Sel, from: string, to: string): boolean {
  const r = rangeOf(sel.period, sel.anchor, sel.end);
  if (from !== ymdOf(r.start)) return false;
  const td = today();
  return to === ymdOf(r.end) || to === ymdOf(r.end > td ? td : r.end);
}
/** Window words for a card footer / legend: the period noun when the window is the period, else 近 30 / 90 天 or
 *  the explicit range (see windowWord). */
export function windowFor(sel: Sel, from: string, to: string, firstDay?: string): string {
  if (isPeriodWindow(sel, from, to)) return periodShort(sel);
  return windowWord(from, to, firstDay);
}

/** 日历 heatmap colour level 0–4 of a day: quartiles of the item's own used days (0 = not used). */
export function levels(values: number[]): (v: number) => number {
  const nz = values.filter((v) => v > 0).sort((a, b) => a - b);
  if (!nz.length) return () => 0;
  const q = (p: number) => nz[Math.min(nz.length - 1, Math.floor(p * nz.length))];
  const [a, b, c] = [q(0.25), q(0.5), q(0.75)];
  return (v) => (v <= 0 ? 0 : v <= a ? 1 : v <= b ? 2 : v <= c ? 3 : 4);
}

/** Merge equal neighbours of a row into blocks (时段 heatmap / gantt): [{ start, len, value }]. `same` decides equality
 *  (e.g. same level). Blocks must be drawn as ONE rect each (round only outer corners). */
export function mergeRuns<T>(row: T[], same: (a: T, b: T) => boolean): { start: number; len: number; value: T }[] {
  const out: { start: number; len: number; value: T }[] = [];
  for (let i = 0; i < row.length; i++) {
    const last = out[out.length - 1];
    if (last && last.start + last.len === i && same(last.value, row[i])) last.len++;
    else out.push({ start: i, len: 1, value: row[i] });
  }
  return out;
}

/** Yearly cumulative lines from `day0` + `daily`: one series per calendar year, [dayOfYear (1-based), cumulative s]. */
export function yearlyCumulative(day0: string, daily: number[]): Map<number, [number, number][]> {
  const out = new Map<number, [number, number][]>();
  if (!day0 || !daily.length) return out;
  const d = parseYmd(day0);
  let acc = 0;
  let year = d.getFullYear();
  for (let i = 0; i < daily.length; i++) {
    const x = new Date(d.getFullYear(), d.getMonth(), d.getDate() + i);
    if (x.getFullYear() !== year) {
      year = x.getFullYear();
      acc = 0;
    }
    acc += daily[i];
    const doy = Math.round((x.getTime() - new Date(year, 0, 1).getTime()) / 86400000) + 1;
    let s = out.get(year);
    if (!s) out.set(year, (s = []));
    s.push([doy, acc]);
  }
  return out;
}
