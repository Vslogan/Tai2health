// Names of the chosen period and of what it is compared with. Code passes these references around and compares their ids;
// the words are in the language files (period.*).
import { t, tn } from "../i18n";
import { cap } from "../i18n/core";
import { dateParams, dateRange } from "../i18n/fmt";
import { isLiveRange, rangeOf, spanDays, ymd, type Period, type Sel } from "./time";

/** For a period: its id while it is still going on, and once it is over. */
type Ids<T> = Record<Period, readonly [now: T, past: T]>;
function pick<T>(ids: Ids<T>, sel: Sel) {
  const r = rangeOf(sel.period, sel.anchor, sel.end);
  return { id: ids[sel.period][isLiveRange(r) ? 0 : 1], r, n: spanDays(r) };
}

// ------------------------------------------------------------------ the period

export type PeriodId =
  | "today" | "todayShort" | "thatDay" | "day" | "thisWeek" | "weekOf" | "weekHead" | "thatWeek" | "thisMonth" | "thisMonthLong" | "month" | "thisYear"
  | "year" | "yearHead" | "span" | "days" | "range";
/** First and last day (yyyy-MM-dd) and their number. */
export interface PeriodRef { id: PeriodId; a: string; b: string; n: number }

/** word: 今天 / 这天 / 12/7 那周 / 这个月 / 这段时间 · scope: 今日 / 12/14 / 本月 · short: the period's own name even while it
 *  goes on, 12 月 / 2026 年 / 12/1–12/9 · head (narrow columns): 12/7 周 / 12 月 / 2026 · cat: 这天 / 那周 / 本月 / 这 9 天. */
export type PeriodStyle = "word" | "scope" | "short" | "head" | "cat";
const PERIOD: Record<PeriodStyle, Ids<PeriodId>> = {
  word: { day: ["today", "thatDay"], week: ["thisWeek", "weekOf"], month: ["thisMonthLong", "month"], year: ["thisYear", "year"], custom: ["span", "span"] },
  scope: { day: ["todayShort", "day"], week: ["thisWeek", "weekOf"], month: ["thisMonth", "month"], year: ["thisYear", "year"], custom: ["span", "span"] },
  short: { day: ["today", "day"], week: ["thisWeek", "weekOf"], month: ["month", "month"], year: ["year", "year"], custom: ["range", "range"] },
  head: { day: ["today", "day"], week: ["thisWeek", "weekHead"], month: ["month", "month"], year: ["yearHead", "yearHead"], custom: ["span", "span"] },
  cat: { day: ["today", "thatDay"], week: ["thisWeek", "thatWeek"], month: ["thisMonth", "month"], year: ["thisYear", "year"], custom: ["days", "days"] },
};
export function periodRef(sel: Sel, style: PeriodStyle): PeriodRef {
  const { id, r, n } = pick(PERIOD[style], sel);
  return { id, a: ymd(r.start), b: ymd(r.end), n };
}
/** On its own, as a label: 本周 / This week. */
export function periodName(p: PeriodRef): string {
  if (p.id === "range") return dateRange(p.a, p.b, "days");
  return p.id === "days" ? tn("period.name.days", p.n) : t(`period.name.${p.id}`, dateParams(p.a));
}
/** Inside a sentence; other languages put it at the end: in the week of Dec 7. */
export function periodIn(p: PeriodRef): string {
  if (p.id === "range") return t("period.in.range", { range: periodName(p) });
  return p.id === "days" ? tn("period.in.days", p.n) : t(`period.in.${p.id}`, dateParams(p.a));
}

// ------------------------------------------------------------------ what it is compared with

export type PrevId = "usual" | "yesterdayNow" | "dayBefore" | "lastWeekNow" | "lastWeek" | "weekBefore" | "monthNow" | "month" | "lastYearNow" | "year" | "days";
/** `d` = first day of the month or year meant. */
export interface PrevRef { id: PrevId; d: string; n: number }

const PREV: Record<"detail" | "cat", Ids<PrevId>> = {
  detail: { day: ["usual", "usual"], week: ["lastWeekNow", "lastWeek"], month: ["monthNow", "month"], year: ["lastYearNow", "year"], custom: ["days", "days"] },
  cat: { day: ["yesterdayNow", "dayBefore"], week: ["lastWeekNow", "weekBefore"], month: ["monthNow", "month"], year: ["lastYearNow", "year"], custom: ["days", "days"] },
};
const VS: Ids<"yesterdayNow" | "dayBefore" | "lastWeekNow" | "weekBefore" | "lastMonthNow" | "month" | "lastYearNow" | "year" | "days"> = {
  day: ["yesterdayNow", "dayBefore"], week: ["lastWeekNow", "weekBefore"], month: ["lastMonthNow", "month"], year: ["lastYearNow", "year"], custom: ["days", "days"],
};
type NoneId = "yesterdayNow" | "yesterday" | "dayBefore" | "lastWeek" | "weekBefore" | "lastMonth" | "month" | "lastYear" | "year" | "before";
const NONE: Record<"list" | "cat", Ids<NoneId>> = {
  list: { day: ["yesterdayNow", "dayBefore"], week: ["lastWeek", "weekBefore"], month: ["lastMonth", "month"], year: ["lastYear", "year"], custom: ["before", "before"] },
  cat: { day: ["yesterday", "dayBefore"], week: ["lastWeek", "weekBefore"], month: ["month", "month"], year: ["lastYear", "year"], custom: ["before", "before"] },
};
/** First day of the month / year before the period. */
const before = (sel: Sel, start: Date) => (sel.period === "year" ? new Date(start.getFullYear() - 1, 0, 1) : new Date(start.getFullYear(), start.getMonth() - 1, 1));

export function prevRef(sel: Sel, style: "detail" | "cat"): PrevRef {
  const { id, r, n } = pick(PREV[style], sel);
  return { id, d: ymd(before(sel, r.start)), n };
}
/** Inside a sentence: 上周这时 / last week by now. */
export const prevIn = (p: PrevRef): string => (p.id === "days" ? tn("period.prev.days", p.n) : t(`period.prev.${p.id}`, dateParams(p.d)));
/** As a label. */
export const prevName = (p: PrevRef): string => cap(prevIn(p));

/** 比昨天这时 / 比 10 月 / 比前 25 天. */
export function vsPrev(sel: Sel): string {
  const { id, r, n } = pick(VS, sel);
  return id === "days" ? tn("period.vs.days", n) : t(`period.vs.${id}`, dateParams(before(sel, r.start)));
}
/** 昨天这时没用 / 10 月没用 / 之前没用. */
export function nonePrev(sel: Sel, style: "list" | "cat"): string {
  const { id, r } = pick(NONE[style], sel);
  return t(`period.none.${id}`, dateParams(before(sel, r.start)));
}
