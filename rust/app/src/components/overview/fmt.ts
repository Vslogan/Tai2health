// Copy + formatting helpers for the shadcn bento overview (design/11-shadcn-bento.md).
import { t as tx, tn } from "../../i18n";
import { dateRange, dateText, wd } from "../../i18n/fmt";
import { dur, parseYmd, today, weekStart, ymd } from "../../lib/time";
import { sd, type CRange } from "./data";

/** "6h 39m" / "45m" / "8s". */
export const durShort = (s: number) => dur(s, true);
/** Signed "+1h 12m" / "−20m". */
export const signedDur = (s: number) => (s >= 0 ? "+" : "−") + durShort(Math.abs(s));
export const hh2 = (h: number) => `${String(h).padStart(2, "0")}:00`;
export const pctOf = (part: number, total: number) => (total > 0 ? Math.round((part / total) * 100) : 0);

export function greeting(h = new Date().getHours()): string {
  return tx(`ov.greet.${h < 6 ? "night" : h < 11 ? "morning" : h < 13 ? "noon" : h < 18 ? "afternoon" : "evening"}`);
}

/** 周一 */
export const weekdayOf = (date: string) => wd(parseYmd(date).getDay(), "short");
/** 12月3日 */
export const md = (date: string): string => dateText("date.md", date);

/** Which name a day has; "day" = its date. */
export const dayId = (date: string, t = ymd(today())) => (date === t ? "today" : date === sd(t, -1) ? "yesterday" : date === sd(t, -2) ? "dayBefore" : "day");
/** Which name a week has; "week" = its dates. */
export function weekId(r: CRange): "thisWeek" | "lastWeek" | "week" {
  const tw = ymd(weekStart(parseYmd(r.today)));
  return r.start === tw ? "thisWeek" : r.start === sd(tw, -7) ? "lastWeek" : "week";
}

export function dayTitle(date: string, t = ymd(today())): string {
  const id = dayId(date, t);
  return id === "day" ? dateText(date.slice(0, 4) === t.slice(0, 4) ? "date.md" : "date.ymd", date) : tx(`date.${id}`);
}

export function weekTitle(r: CRange): string {
  const id = weekId(r);
  return id === "week" ? dateRange(r.start, r.end, "title", +r.today.slice(0, 4)) : tx(`period.name.${id}`);
}

/** Words for the period and for what it is compared with. `noun` is a label (今天 / 本周 / 12月3日 / 这 25 天), the others go
 *  into a sentence: `nounIn` the same period, `prev` what Δ compares with (昨天同时 / 上周同期 / 前一天 / 前 25 天), `prevName`
 *  the whole previous period, for legends (昨天 / 上周). */
export interface Words { noun: string; nounIn: string; prev: string; prevName: string }
export function wordsOf(r: CRange): Words {
  const same = (noun: string, nounIn: string, prev: string): Words => ({ noun, nounIn, prev, prevName: prev });
  if (r.mode === "range") {
    const n = r.days.length;
    return same(tn("period.name.days", n), tn("period.in.days", n), tn("period.prev.days", n));
  }
  if (r.mode === "week") {
    const noun = weekTitle(r);
    const id = weekId(r);
    if (id === "week") return same(noun, tx("period.in.range", { range: noun }), tx("period.prev.prevWeek"));
    if (id === "lastWeek") return same(noun, tx("period.in.lastWeek"), tx("period.prev.weekBeforeLast"));
    return { noun, nounIn: tx("period.in.thisWeek"), prev: tx(r.live ? "period.prev.lastWeekSame" : "period.prev.lastWeek"), prevName: tx("period.prev.lastWeek") };
  }
  const noun = dayTitle(r.anchor, r.today);
  const id = dayId(r.anchor, r.today);
  if (id === "day") return same(noun, tx("period.in.date", { date: noun }), tx("period.prev.dayBefore"));
  if (id === "today") return { noun, nounIn: tx("period.in.today"), prev: tx("period.prev.yesterdaySame"), prevName: tx("period.prev.yesterday") };
  return same(noun, tx(`period.in.${id}`), tx(id === "yesterday" ? "period.prev.twoDaysAgo" : "period.prev.dayBefore"));
}

/** Category data colour as a CSS variable (09-shadcn-random §2: categories use --chart-1..8 by their stable position in
 *  the category list, 未分类 neutral, 其他 (-1) the "other" grey). Used directly in style attributes, so a re-rolled
 *  palette re-themes every chart without recomputing. */
export function catVar(id: number, order: number[]): string {
  if (id === 0) return "var(--chart-uncategorized)";
  if (id < 0) return "var(--chart-other)";
  const i = order.indexOf(id);
  return `var(--chart-${((i >= 0 ? i : Math.abs(id)) % 8) + 1})`;
}

/** Δ badge payload: cur vs base (seconds); null when there is no baseline. */
export function deltaOf(cur: number, base: number | null | undefined, title?: string, minAbs = 120): { dir: "up" | "down" | "flat"; text: string; title?: string } | null {
  if (base == null || !(base > 0)) return null;
  const d = cur - base;
  if (Math.abs(d) < minAbs || Math.abs(d) / base < 0.03) return { dir: "flat", text: tx("ui.delta.same"), title };
  const p = Math.round((Math.abs(d) / base) * 100);
  return { dir: d > 0 ? "up" : "down", text: p >= 1000 ? `${d > 0 ? "+" : "−"}${durShort(Math.abs(d))}` : `${d > 0 ? "+" : "−"}${p}%`, title };
}

// ------------------------------------------------------------------ hour-precision spans (Tai stores hourly rows)

/** Hours with less than this many seconds count as unused (window-switch noise). */
export const MIN_HOUR_SEC = 120;
/** "Days" for first → last run 05:00 → 05:00 so a late night belongs to the evening before. */
export const DAY_START = 5;
export interface Span { first: number; last: number }

/** First / last active clock hour of a 05→05 day on a 5..29 scale (first = start of the first used hour, last = end
 *  of the last one). */
export function spanOf(day: number[] | undefined, next: number[] | undefined): Span | null {
  const seq: number[] = [];
  for (let h = DAY_START; h < 24; h++) seq.push(day?.[h] ?? 0);
  for (let h = 0; h < DAY_START; h++) seq.push(next?.[h] ?? 0);
  let fi = -1;
  let li = -1;
  seq.forEach((v, i) => {
    if (v >= MIN_HOUR_SEC) {
      if (fi < 0) fi = i;
      li = i;
    }
  });
  if (fi < 0) return null;
  return { first: DAY_START + fi, last: DAY_START + li + 1 };
}
/** 5..29 scale → clock hour: 26 → 2. */
export const hourNum = (h: number) => {
  const x = Math.round(h);
  return x > 24 ? x - 24 : x;
};
/** "8–24 点" / "9–次日 2 点". */
export function spanText(s: Span, approx = false): string {
  const hours = tx(Math.round(s.last) > 24 ? "clock.hoursNext" : "clock.hours", { a: hourNum(s.first), b: hourNum(s.last) });
  return approx ? tx("clock.about", { hours }) : hours;
}
export const spanHours = (s: Span) => Math.max(1, Math.round(s.last) - Math.round(s.first));

/** Signed duration in words: "多 2h 31m" / "少 20m" / "差不多". */
export function moreLess(cur: number, base: number, eps = 300): { dir: "up" | "down" | "flat"; text: string } {
  const d = cur - base;
  if (Math.abs(d) < eps) return { dir: "flat", text: tx("cmp.cell.same") };
  return { dir: d > 0 ? "up" : "down", text: tx(d > 0 ? "cmp.cell.more" : "cmp.cell.less", { dur: durShort(Math.abs(d)) }) };
}

// ------------------------------------------------------------------ site labels

const IPV4 = /^\d{1,3}(\.\d{1,3}){3}$/;
/**
 * Display name of a site. The tracker derives titles from host parts, which turns IP hosts into junk ("0 127" for
 * 127.0.0.1:5173, "221 124" for 124.221.7.201:8888). An alias wins; IP / localhost hosts and digit-only titles show the
 * host as written (`127.0.0.1:5173`, `localhost:18767`); otherwise the title, falling back to the domain.
 */
export function siteLabel(s: { alias?: string | null; title?: string | null; domain?: string | null }): string {
  if (s.alias) return s.alias;
  const dom = (s.domain ?? "").trim();
  const host = dom.replace(/:\d+$/, "").replace(/^\[|\]$/g, "");
  if (dom && (IPV4.test(host) || host === "localhost" || host.includes(":"))) return dom;
  const t = (s.title ?? "").trim();
  if (!t || /^[\d\s.]+$/.test(t)) return dom || t || tx("common.unknownSite");
  // a title the tracker built from host parts that reads like machinery ("Signin Ap-northeast-1",
  // "Googlevideo Rr1---sn-…"): a word with a digit + hyphen, or a long dashed word → the site's own domain
  // (the last two labels, "amazon.com"; three for short second-level names like "com.cn")
  if (dom && t.split(/\s+/).some((w) => /\d/.test(w) && /-/.test(w) || /-{2,}/.test(w))) {
    const labels = host.split(".").filter(Boolean);
    const k = labels.length >= 3 && labels[labels.length - 2].length <= 3 ? 3 : 2;
    return labels.slice(-k).join(".") || dom;
  }
  return t;
}

/** Range title for the top bar: "11月20日 – 12月14日" (years when not this year). */
export const rangeTitle = (r: CRange): string => dateRange(r.start, r.end, "long", +r.today.slice(0, 4));
