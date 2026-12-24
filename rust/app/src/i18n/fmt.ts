// Dates, clock times, numbers and the order of names. The language files say in which order the parts go (date.* clock.*
// num.*); Intl gives only the names of months and weekdays, the thousands separator and the sorting.
import { intlLocale, lang, t, type Key, type Params } from "./index";

export type DateKey = Extract<Key, `date.${string}`>;
export type WeekdayWidth = "short" | "narrow" | "long";

interface Names { mon: string[]; month: string[]; wd: Record<WeekdayWidth, string[]>; num: Intl.NumberFormat; sort: Intl.Collator }
const cache = new Map<string, Names>();
function names(): Names {
  const l = intlLocale();
  let n = cache.get(l);
  if (!n) {
    const list = (o: Intl.DateTimeFormatOptions, count: number, at: (i: number) => Date) => {
      const f = new Intl.DateTimeFormat(l, o);
      return Array.from({ length: count }, (_, i) => f.format(at(i)));
    };
    const months = (month: "short" | "long") => list({ month }, 12, (i) => new Date(2026, i, 1));
    // 2026-02-01 is a Sunday
    const days = (weekday: WeekdayWidth) => list({ weekday }, 7, (i) => new Date(2026, 1, 1 + i));
    n = {
      mon: months("short"),
      month: months("long"),
      wd: { short: days("short"), narrow: days("narrow"), long: days("long") },
      num: new Intl.NumberFormat(l),
      sort: new Intl.Collator(l),
    };
    cache.set(l, n);
  }
  return n;
}

// ------------------------------------------------------------------ dates

/** A date, or the start of "yyyy-MM-dd…" / "yyyy-MM". */
const toDate = (d: Date | string) => (typeof d === "string" ? new Date(+d.slice(0, 4), +d.slice(5, 7) - 1, +d.slice(8, 10) || 1) : d);
const pad = (n: number) => String(n).padStart(2, "0");

/** What a date text may use: y m d, yy mm dd (two digits), mon month (names), wd wdn wdl (weekday: short, narrow, long). */
export function dateParams(d: Date | string): Params {
  const x = toDate(d);
  const n = names();
  const [m, day, w] = [x.getMonth(), x.getDate(), x.getDay()];
  return { y: x.getFullYear(), m: m + 1, d: day, yy: pad(x.getFullYear() % 100), mm: pad(m + 1), dd: pad(day), mon: n.mon[m], month: n.month[m], wd: n.wd.short[w], wdn: n.wd.narrow[w], wdl: n.wd.long[w] };
}
export const dateText = (k: DateKey, d: Date | string): string => t(k, dateParams(d));

/** Name of a weekday, 0 = Sunday: 周一 / 一 / 星期一. */
export const wd = (i: number, w: WeekdayWidth): string => names().wd[w][i];
/** The seven names, Monday first. */
export const weekdays = (w: WeekdayWidth): string[] => [1, 2, 3, 4, 5, 6, 0].map((i) => wd(i, w));

/** The forms a range has in Chinese; other languages have one.
 *  num 11/20–12/14 · days the same, never with years · spaced 12/17 – 12/31 · tiny 12/7–13 · week 12/14–12/20 ·
 *  pad 12/01 – 12/14 · long 11月20日 – 12月14日 · plain the same, never with years · title 12月3日–9日 · hyphen 12月7日 - 12月13日 · iso 2026-12-07 – 12-13 */
export type RangeStyle = "num" | "days" | "spaced" | "tiny" | "week" | "pad" | "long" | "plain" | "title" | "hyphen" | "iso";

/** First to last day. Years show when one is not `thisYear`. */
export function dateRange(from: Date | string, to: Date | string, style: RangeStyle, thisYear = new Date().getFullYear()): string {
  const a = toDate(from);
  const b = toDate(to);
  const [ya, yb] = [a.getFullYear(), b.getFullYear()];
  const old = ya !== thisYear || yb !== thisYear;
  const oneMonth = ya === yb && a.getMonth() === b.getMonth();
  const near = (k: DateKey) => t(k, { ...dateParams(a), d2: b.getDate() });
  const join = (k: DateKey, ka: DateKey, kb: DateKey = ka) => t(k, { a: dateText(ka, a), b: dateText(kb, b) });
  if (!lang.value.startsWith("zh")) {
    const last: DateKey = old ? "date.ymd" : "date.md";
    if (oneMonth && a.getDate() === b.getDate()) return dateText(last, a);
    if (oneMonth) return near(old ? "date.range.nearYear" : "date.range.near");
    // a year both ends share is said once, at the end
    return join("date.range.spaced", ya === yb ? "date.md" : "date.ymd", last);
  }
  switch (style) {
    case "num":
      return join("date.range.tight", old ? "date.ymdNum" : "date.mdNum");
    case "days":
      return join("date.range.tight", "date.mdNum");
    case "spaced":
      return join("date.range.spaced", "date.mdNum");
    case "tiny":
      return oneMonth ? near("date.range.nearNum") : join("date.range.tight", "date.mdNum");
    case "week":
      return join("date.range.tight", old ? "date.ymdNum" : "date.mdNum", "date.mdNum");
    case "pad":
      return join("date.range.spaced", old ? "date.ymdPad" : "date.mdPad");
    case "long":
      return join("date.range.spaced", old ? "date.ymd" : "date.md");
    case "plain":
      return join("date.range.spaced", "date.md");
    case "title": {
      const y = ya !== thisYear;
      return oneMonth ? near(y ? "date.range.nearYear" : "date.range.near") : join("date.range.tight", y ? "date.ymd" : "date.md", "date.md");
    }
    case "hyphen":
      return join("date.range.hyphen", "date.md");
    case "iso":
      return join("date.range.spaced", "date.iso", "date.isoMd");
  }
}

// ------------------------------------------------------------------ clock times

type DayPart = "early" | "morning" | "forenoon" | "noon" | "afternoon" | "evening";
const partOf = (h: number): DayPart => (h < 5 ? "early" : h < 10 ? "morning" : h < 12 ? "forenoon" : h < 13 ? "noon" : h < 18 ? "afternoon" : "evening");
const h12 = (h: number) => (h > 12 ? h - 12 : h);

/** An hour in words: 早上 9 点. Also takes the hours after midnight as 24..29 (26 → 凌晨 2 点). */
export function clockWord(hour: number): string {
  const h = Math.round(hour);
  if (h === 24) return t("clock.w.midnight");
  if (h === 0) return t("clock.w.zero");
  if (h > 24) return t("clock.w.early", { h: h - 24 });
  return t(`clock.w.${partOf(h)}`, { h: h12(h) });
}
/** 8 点前后. */
export const aroundWord = (h: number): string => t("clock.around", { h: h > 24 ? h - 24 : h, w: clockWord(h) });
/** Clock hours [a, b): 下午 2–4 点 inside one part of the day, else 早上 9 点到下午 1 点. */
export function spanWord(a: number, b: number): string {
  const part = partOf(a);
  if (part !== partOf(b) || b > 24 || part === "noon") return t("clock.span.cross", { a: clockWord(a), b: clockWord(b) });
  const p = { a: h12(a), b: h12(b) };
  if (a === 0) return t("clock.span.fromMidnight", p);
  if (b === 24) return t("clock.span.toMidnight", p);
  return t(`clock.span.${part}`, p);
}
/** The part of the day an hour is in, inside a sentence: 早上 / in the morning. */
export const partIn = (h: number): string => t(`clock.part.${partOf(h)}`);

// ------------------------------------------------------------------ numbers, names

/** 1,234 */
export const num = (n: number): string => names().num.format(n);
/** 1.2k / 1.2万 */
export function compactNum(n: number): string {
  if (n < 1000) return String(n);
  const f = (by: number) => +(n / by).toFixed(1);
  return t(n >= 1e6 ? "num.million" : n >= 1e4 ? "num.tenK" : "num.oneK", { k: f(1e3), w: f(1e4), mil: f(1e6) });
}

const pinyin = new Intl.Collator("zh-CN");
const HAN = /^\p{Script=Han}/u;
/** Order of names in a list. Chinese names go by pinyin in every language. */
export const compareNames = (a: string, b: string): number => (HAN.test(a) && HAN.test(b) ? pinyin : names().sort).compare(a, b);
