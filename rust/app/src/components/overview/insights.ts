// 洞察 engine for the overview (design/13-header-insights.md §9, §9.1 data rules, §9.2 plain language, §9.5 copy —
// §9.5 is authoritative for every visible word). Dense grouped rows: [icon] [one plain sentence with ONE bold number]
// [small muted tag saying what "平时" was] [optional micro visual: pair · spark14 · dots · when24].
// Rules + notability scoring, computed locally from real data. Every template returns candidates with
// score = W × clamp(strength, 0, 1.5); a row is "significant" when its own thresholds pass AND score ≥ 0.35, otherwise it
// is a fallback (FB) that only fills a group's minimum or slots left after every significant row (§9.1.4).
//
// Groups: day {今天/昨天/周X/这天} · 应用 · 小纪录; week 这周 · 应用 · 小纪录; range 这 N 天 · 应用 · 小纪录 (like week, over
// windows of N days; per-day-hour rows only up to 14 days); live morning 今天 · 最近一周 · 小纪录.
// "平时": day = the average day over the last 4 weeks (days the computer was used); live = the same, cut at the same
// time of day; week = the previous 4 weeks each cut at the same weekday and hour; live morning group 2 = the last 7 days
// ending yesterday vs the 28 days before.
//
// Words (§9.5.2): clock words (早上 9 点), plain amounts (快一小时), ratio phrases (是平时的 4 倍 / 只有平时的一半多),
// plain shares (一半多 / 四分之三). Never green / red (more or less screen time is neither good nor bad), never ranks,
// never 中位 / 均值 / 同期 / 阈值 / ±Δ. Never 专注/focus, goals or productivity. Cumulative numbers come from summed logs
// (AppModels.TotalTime is stale). Tai stores app time per clock hour, so every time of day is hour precision.
import { t, tn } from "../../i18n";
import { cap } from "../../i18n/core";
import { aroundWord, clockWord, dateParams, dateRange, dateText, partIn, spanWord } from "../../i18n/fmt";
import type { App, AppUsage } from "../../lib/api";
import type { AppTrend } from "../../lib/insights";
import { displayName } from "../../lib/actions";
import { logError } from "../../lib/errlog";
import { parseYmd } from "../../lib/time";
import { dayDiff, daysBetween, lenOf, sd, soFar, sum, windowStarts, type CRange } from "./data";
import { durShort, siteLabel, spanOf } from "./fmt";
import { RANGE_HOUR_DAYS, type BData, type InsightExtra } from "./load";
import { amt, amtOf, frac as fracW, fracOf, refIn, tot, wordFirst, type Ref } from "./words";

export type Group = 1 | 2 | 3;
export type Family =
  | "total" | "run" | "startend" | "late" | "gap" | "conc" | "recap" | "first"
  | "riser" | "faller" | "young" | "new" | "comeback" | "dropped" | "apphour" | "site"
  | "streak" | "apphigh" | "rank" | "milestone";
export type Glyph = "sigma" | "timer" | "sunrise" | "moon" | "layers" | "trophy" | "calendar";
export interface Subject {
  kind: "app" | "site" | "cat" | "none";
  id: number;
  icon?: string;
  /** display name (letter avatar when there is no icon) */
  name?: string;
  /** category id (apps: their category) */
  cat?: number;
}
/** The four visuals that read without a legend (§9.5.2). */
export type Visual =
  /** now (subject colour) vs usual (muted), one shared scale; live = hatched end */
  | { kind: "pair"; now: number; usual: number; live?: boolean }
  /** the last 14 days (null = computer not used that day, a gap), today's dot; no mean line */
  | { kind: "spark14"; values: (number | null)[] }
  /** one dot per day: used / not used / computer not used */
  | { kind: "dots"; cells: ("on" | "off" | "none")[] }
  /** 24 cells for this day only; highlighted hours [a, b) in the subject colour, other used hours muted */
  | { kind: "when24"; hours: number[]; span: [number, number] };

export interface Insight {
  id: string;
  family: Family;
  group: Group;
  tier: "sig" | "fb";
  score: number;
  /** novelty key: template + subject + the number that matters */
  key: string;
  /** what the row is about (caps + click target) */
  subject: Subject;
  /** what the icon column shows: an app / site icon, or a day-level glyph */
  mark: Subject | Glyph;
  /** the full sentence: `**x**` = the one bold number, `[[name]]` = an app / site name (weight 500, never bold) */
  headline: string;
  /** small muted tag: what "平时" was ("平时 9h 46m", "上次 12/12"); may be empty */
  context: string;
  /** narrower variants (used when the full one does not fit, and always at the smallest size) */
  short?: { headline?: string; context?: string };
  visual?: Visual;
  /** tooltip: the full sentence, then what "平时" means here in words */
  tip: string[];
  to?: string;
  /** always the first row of its group */
  pin?: boolean;
}
export interface InsightGroup {
  group: Group;
  label: string;
  rows: Insight[];
}
export interface InsightResult {
  groups: InsightGroup[];
  /** fewer than 7 recorded days in total */
  young: number | null;
  /** muted header note: 和你平时比 / 和前几周比 */
  basis: string;
}

export interface InsightCtx {
  r: CRange;
  b: BData;
  x: InsightExtra;
  now: Date;
  webEnabled: boolean;
}

const H = 3600;
const M = 60;
const NONE: Subject = { kind: "none", id: 0 };
const zero24 = () => new Array(24).fill(0) as number[];
const clamp = (v: number, a: number, b: number) => Math.max(a, Math.min(b, v));
const mean = (xs: number[]) => (xs.length ? sum(xs) / xs.length : 0);
const median = (xs: number[]) => {
  if (!xs.length) return 0;
  const s = [...xs].sort((a, b) => a - b);
  const m = s.length >> 1;
  return s.length % 2 ? s[m] : (s[m - 1] + s[m]) / 2;
};
const nm = (a: App) => displayName(a).replace(/\*/g, "").replace(/\[\[|\]\]/g, "").trim() || a.name;
const md = (d: string) => dateText("date.mdNum", d);
/** 周二 / Tuesday */
const wdOf = (d: string) => dateText("date.wdWord", d);
const list = (xs: (string | number)[]) => xs.join(t("common.listSep"));
/** strip the markers for tooltips */
const plain = (s: string) => s.replace(/\*\*|\[\[|\]\]/g, "");

// ------------------------------------------------------------------ word helpers (§9.5.2)
/** a usual hour that may be a half (7.5 → around 8) */
const usualAt = (u: number) => ({ around: u % 1 !== 0, h: Math.ceil(u) });
/** "8 点前后" / "早上 8 点" */
function usualWord(u: number): string {
  const { around, h } = usualAt(u);
  return around ? aroundWord(h) : clockWord(h);
}
/** 平时早上 8 点, but a space before a number: 平时 8 点前后 */
const usualForm = (u: number) => (usualAt(u).around ? "num" : "word");
/** the part of the day a span mostly sits in (its midpoint) */
const spanPart = (a: number, b: number) => partIn(Math.floor((a + b - 1) / 2));
/** 平时这时候 6h 47m */
const refTag = (ref: Ref, dur: string) => cap(t("cmp.total", { ref: refIn(ref), dur }));
const isWeeks = (ref: Ref) => ref.id === "weeks" || ref.id === "weeksNow";
type VsStep = "rare" | "same" | "times" | "nearDouble" | "more" | "less" | "halfPlus" | "underHalf" | "third" | "fourth" | "scrap" | "none";
/** how x compares with u; finer around "the same" than the category card (./words vsKind) */
function vsStep(x: number, u: number): VsStep {
  if (u < 3 * M) return x >= 10 * M ? "rare" : "same";
  const r = x / u;
  if (Math.abs(x - u) < 3 * M || (r >= 0.95 && r < 1.05)) return "same";
  if (r >= 1.9) return "times";
  if (r >= 1.7) return "nearDouble";
  if (r >= 1.05) return "more";
  if (r >= 0.65) return "less";
  if (r >= 0.5) return "halfPlus";
  if (r >= 0.4) return "underHalf";
  if (r >= 0.25) return "third";
  if (r >= 0.2) return "fourth";
  return r >= 0.1 ? "scrap" : "none";
}
/** 2.5 / 3 / 4: halves only below three times */
const timesOf = (r: number) => (r < 3 ? Math.round(r * 2) / 2 : Math.round(r));
/** compare x with u, phrased against `ref` */
export function vs(x: number, u: number, ref: Ref): string {
  const step = vsStep(x, u);
  const d = Math.abs(x - u);
  if (step !== "more" && step !== "less") return t(`vs.${step}`, { ref: refIn(ref), n: timesOf(x / u) });
  // Chinese: 多了快一小时, 比前几周多了 1.5 小时, but 比平时多 1.5 小时
  return t(`vs.${step}.${wordFirst(amtOf(d)) ? "word" : isWeeks(ref) ? "weeks" : "num"}`, { ref: refIn(ref), amt: amt(d) });
}
/** G1 sentence with the comparison as the bold part (the total itself is on the 屏幕时间 card):
 *  周一比平时多用了 **1.5 小时** / 这周比前几周这时候少了 **4 个多小时** / 昨天只用了平时的 **一半多** */
function vsHead(who: string, x: number, u: number, ref: Ref): string {
  if (u < 3 * M) return t("ins.head.plain", { who, dur: tot(x) });
  const step = vsStep(x, u);
  const p = { who, ref: refIn(ref), n: timesOf(x / u), amt: amt(x - u) };
  switch (step) {
    case "more":
    case "less": return t(`ins.head.${step}.${isWeeks(ref) ? "weeks" : "day"}`, p);
    case "rare": // only below 3 minutes, handled above
    case "same": return t("ins.head.same", p);
    case "fourth":
    case "scrap": return t("ins.head.scrap", p);
    default: return t(`ins.head.${step}`, p);
  }
}
/** a share in plain words (0..1): 一半多 / 三分之二 / 四分之三, otherwise 62% */
export const frac = (p: number) => fracW(p * 100);
/** a stretch of days: 9 天 / 3 周 / 两个多月 */
export function ago(n: number): string {
  if (n < 14) return tn("common.nDays", n);
  if (n < 28) return tn("common.nWeeks", Math.floor(n / 7));
  return t(`ins.ago.${n < 60 ? "month" : n < 90 ? "months2" : n < 180 ? "months3" : "halfYear"}`);
}

const SYS = /^(explorer|tai|tai-app|lockapp|searchhost|searchapp|shellexperiencehost|startmenuexperiencehost|applicationframehost|textinputhost|dwm|systemsettings)$/i;
const INSTALLER = /setup|install|update|uninst|\.tmp$|^tai-app$/i;
const BROWSERS = /^(msedge|chrome|firefox|brave|opera|vivaldi|iexplore|360se|360chrome|qqbrowser|sogouexplorer|2345explorer|liebao|maxthon|arc)$/i;
const appSubject = (a: App): Subject => ({ kind: "app", id: a.id, icon: a.iconFile || undefined, name: nm(a), cat: a.categoryId });

interface Cand {
  id: string;
  family: Family;
  group: Group;
  key: string;
  subject?: Subject;
  mark: Subject | Glyph;
  headline: string;
  context: string;
  short?: { headline?: string; context?: string };
  visual?: Visual;
  tip: string[];
  to?: string;
  pin?: boolean;
  w: number;
  strength: number;
  /** the template's own thresholds passed (§8.3 / §9.1.5) */
  sig: boolean;
}
function mk(c: Cand): Insight {
  const score = c.w * clamp(c.strength, 0, 1.5);
  return {
    id: c.id,
    family: c.family,
    group: c.group,
    key: c.key,
    subject: c.subject ?? NONE,
    mark: c.mark,
    headline: c.headline,
    context: c.context,
    short: c.short,
    visual: c.visual,
    tip: [plain(c.headline), ...c.tip].filter(Boolean),
    to: c.to,
    pin: c.pin,
    score,
    tier: c.sig && score >= 0.35 ? "sig" : "fb",
  };
}

// ------------------------------------------------------------------ shared derived values
interface Cmp {
  mode: "day" | "week" | "roll";
  /** per-app value of the period (day / week: seconds; roll: daily mean) */
  cur: Map<number, number>;
  /** per-app baseline in the same unit */
  base: Map<number, number>;
  /** week: per-app seconds of the 4 prior same periods, oldest first */
  weeks: Map<number, number>[];
  /** roll: recorded days in the two windows */
  curDays: string[];
  prevDays: string[];
}
function derive(c: InsightCtx) {
  const { r, b, x, now } = c;
  const day = r.mode === "day";
  /** custom range (§9.8.5 E): handled like the week view over windows of `len` days */
  const range = r.mode === "range";
  const len = lenOf(r);
  /** range: how many earlier windows the comparison uses (4 when ≤ 28 days, else the previous range only) */
  const nWin = range ? windowStarts(r).length - 1 : 4;
  /** the period: 这周 / 这 25 天, as a label and inside a sentence */
  const pnoun = range ? tn("period.name.days", len) : t("ins.week.name");
  const pnounIn = range ? tn("period.in.days", len) : t("ins.week.in");
  /** days are called by their date, not by their weekday */
  const byDate = range && len > 7;
  /** a day inside a multi-day period: 周二 (week) / 12/3 (range) */
  const dayWord = (x: string) => (byDate ? md(x) : wdOf(x));
  const dayIn = (x: string) => (byDate ? t("period.in.day", dateParams(x)) : dateText("date.onWd", x));
  const liveDay = day && r.live;
  const hoursOf = (d: string) => x.hours.get(d) ?? b.hourMap.get(d) ?? zero24();
  const dailyOf = (d: string) => x.allDaily.get(d) ?? b.daily.get(d) ?? 0;
  const rec = (d: string) => dailyOf(d) > 0;
  /** recorded days among the 28 before the period */
  const baseDays = daysBetween(sd(r.start, -28), sd(r.start, -1)).filter(rec);
  /** live: the current clock hour (hours before it are complete) */
  const cut = r.live ? now.getHours() : 24;
  /** live morning: today so far < 1h, or before 11:00 */
  const morning = liveDay && (sum(b.hours) < H || now.getHours() < 11);
  /** live day: share of a usual day already behind us, mean over the baseline days */
  const frac = liveDay
    ? mean(baseDays.map((d) => {
        const h = hoursOf(d);
        const t = sum(h);
        return t > 0 ? soFar(h, now) / t : 0;
      }).filter((v) => v > 0)) || 1
    : 1;
  const trendBy = new Map<number, AppTrend>(b.trends.map((t) => [t.app.id, t]));
  const tIdx = (d: string) => dayDiff(d, b.trendStart);
  const tVal = (id: number, d: string) => {
    const t = trendBy.get(id);
    const i = tIdx(d);
    return t && i >= 0 ? (t.series[i] ?? 0) : 0;
  };
  const apps = new Map<number, App>();
  const addA = (list: { app: App }[]) => {
    for (const a of list) if (!apps.has(a.app.id)) apps.set(a.app.id, a.app);
  };
  addA(b.apps);
  addA(x.baseApps);
  addA(b.trends);
  addA(x.young);
  addA(b.newApps);
  for (const l of x.weekApps) addA(l);
  if (x.roll) {
    addA(x.roll.cur);
    addA(x.roll.prev);
  }
  const periodSec = new Map<number, number>(b.apps.map((a) => [a.app.id, a.seconds]));
  const youngBy = new Map(x.young.map((n) => [n.app.id, n]));
  const ageOf = (id: number) => {
    const n = youngBy.get(id);
    return n ? dayDiff(r.refDay, n.firstSeen) + 1 : null;
  };
  const profOf = (id: number) => {
    const p = x.profiles.get(id);
    return p ? p.map((v) => (v * x.profileDays) / Math.max(1, baseDays.length)) : null;
  };
  const appHours = (id: number) => b.hourApps.map((l) => l.find((a) => a.app.id === id)?.seconds ?? 0);
  const recordedAll = Math.max([...x.allDaily.values()].filter((v) => v > 0).length, [...b.daily.values()].filter((v) => v > 0).length);
  const y1 = sd(r.today, -1);
  /** how a day is called in sentences (§9.5.1) */
  const nounOf = (dd: string) => (dd === r.today ? t("date.today") : dd === y1 ? t("date.yesterday") : dayDiff(r.today, dd) < 7 ? wdOf(dd) : t("period.name.thatDay"));
  const nounInOf = (dd: string) => (dd === r.today ? t("period.in.today") : dd === y1 ? t("period.in.yesterday") : dayDiff(r.today, dd) < 7 ? dateText("date.onWd", dd) : t("period.in.thatDay"));
  const noun = !day ? pnoun : nounOf(r.anchor);
  const nounIn = !day ? pnounIn : nounInOf(r.anchor);

  // ---- per-app comparison
  let cmp: Cmp;
  const toMap = (l: AppUsage[], div = 1) => new Map<number, number>(l.map((a) => [a.app.id, a.seconds / div]));
  if (morning && x.roll) {
    const curDays = daysBetween(sd(y1, -6), y1).filter(rec);
    const prevDays = daysBetween(sd(y1, -34), sd(y1, -7)).filter(rec);
    cmp = { mode: "roll", cur: toMap(x.roll.cur, Math.max(1, curDays.length)), base: toMap(x.roll.prev, Math.max(1, prevDays.length)), weeks: [], curDays, prevDays };
  } else if (!day) {
    const weeks = x.weekApps.slice(1).map((l) => toMap(l)).reverse();
    const used = weeks.filter((m) => sum([...m.values()]) > 0);
    const base = new Map<number, number>();
    for (const m of used) for (const [id, v] of m) base.set(id, (base.get(id) ?? 0) + v / used.length);
    cmp = { mode: "week", cur: toMap(x.weekApps[0] ?? []), base, weeks, curDays: [], prevDays: [] };
  } else {
    cmp = { mode: "day", cur: periodSec, base: toMap(x.baseApps, Math.max(1, baseDays.length) / frac), weeks: [], curDays: [], prevDays: [] };
  }
  /** the word for "usual" in app rows */
  const ref: Ref = range
    ? nWin > 1 ? { id: "spans" } : { id: "prevDays", n: len }
    : { id: cmp.mode === "week" ? (r.live ? "weeksNow" : "weeks") : cmp.mode === "roll" ? "before" : liveDay ? "usualNow" : "usual" };
  /** what "平时" means, in words (tooltip line 2) */
  const basisTip = range
    ? nWin > 1 ? tn("ins.basis.spans", len, { k: nWin }) : tn("ins.basis.prevDays", len, { range: dateRange(r.prevStart, r.prevEnd, "days") })
    : cmp.mode === "week"
    ? r.live ? t("ins.basis.weeksNow", { wd: wdOf(r.today), cw: clockWord(cut) }) : t("ins.basis.weeks")
    : cmp.mode === "roll" ? tn("ins.basis.roll", cmp.curDays.length, { range: dateRange(sd(y1, -6), y1, "days"), k: cmp.prevDays.length })
    : tn(liveDay ? "ins.basis.usualNow" : "ins.basis.usual", baseDays.length);
  /** the app is ≥ 75% of a named category this period: its row would repeat the 分类 card's row */
  const catSec = new Map<number, number>(b.catTotals.map((t) => [t.categoryId, t.seconds]));
  const gave = new Map([...(b.siteShare?.browsers ?? []), ...(b.windowShare?.hosts ?? [])].map((x) => [x.id, x.seconds]));
  const ownsCat = (a: App) =>
    a.categoryId > 0 && (catSec.get(a.categoryId) ?? 0) > 0 && ((periodSec.get(a.id) ?? 0) - (gave.get(a.id) ?? 0)) / catSec.get(a.categoryId)! >= 0.75;
  return { range, len, nWin, pnoun, pnounIn, byDate, dayWord, dayIn, ownsCat, day, liveDay, morning, hoursOf, dailyOf, rec, baseDays, cut, frac, trendBy, tIdx, tVal, apps, periodSec, ageOf, profOf, appHours, recordedAll, y1, noun, nounIn, cmp, ref, basisTip };
}
type D = ReturnType<typeof derive>;

/** the app's daily values for the 14 days ending `end` (null = the computer was not used that day) */
function spark(d: D, id: number, end: string): (number | null)[] {
  return daysBetween(sd(end, -13), end).map((x) => (d.rec(x) ? d.tVal(id, x) : null));
}
/** longest run of consecutive hours with ≥ `th` seconds (hours before `cut`) */
function longestRun(h: number[], th: number, cut = 24): [number, number] {
  let best: [number, number] = [0, 0];
  let s = -1;
  for (let i = 0; i <= Math.min(24, cut); i++) {
    if (i < Math.min(24, cut) && h[i] >= th) {
      if (s < 0) s = i;
    } else if (s >= 0) {
      if (i - s > best[1] - best[0]) best = [s, i];
      s = -1;
    }
  }
  return best;
}

// ================================================================== group 1: {noun} / 这周 (day-level glyphs)
/** G1 total vs 平时 (always row 1). G7 weekday comparison replaces its comparison when it tells a different story. */
function g1(c: InsightCtx, d: D): Cand[] {
  const { r, now } = c;
  const base: Pick<Cand, "id" | "family" | "group" | "mark" | "pin" | "w" | "strength" | "sig"> = { id: "total_vs_base", family: "total", group: 1, mark: "sigma", pin: true, w: 1, strength: 0, sig: false };
  if (d.range) {
    // custom range: the range total vs the equal windows before it (whole windows; a live range counts today so far)
    const winVal = (ws: string) => sum(daysBetween(ws, sd(ws, d.len - 1)).map(d.dailyOf));
    const cur = sum(r.days.map(d.dailyOf));
    const prev = windowStarts(r).slice(1).reverse().map(winVal).filter((v) => v > 0);
    const p = { period: d.pnoun, dur: tot(cur), avg: tot(cur / d.len) };
    if (!prev.length || (d.nWin > 1 && prev.length < 2)) {
      const avg = t("ins.total.avg", { dur: p.avg });
      return [{ ...base, key: "g1r:none", headline: t("ins.total.all", p), context: avg, short: { headline: t("ins.total.short", p), context: avg }, tip: [] }];
    }
    const m = mean(prev);
    return [{
      ...base, key: `g1r:${Math.round((cur - m) / 900)}`,
      headline: vsHead(d.pnoun, cur, m, d.ref), context: refTag(d.ref, tot(m)),
      short: { headline: t("ins.total.short", p), context: t("ins.usual", { dur: tot(m) }) },
      visual: { kind: "pair", now: cur, usual: m, live: r.live },
      tip: [t("ins.total.tip.range", p), d.basisTip, prev.length > 1 ? t("ins.total.tip.spans", { list: list(prev.map(tot)), avg: tot(m) }) : "", r.live ? t("ins.total.tip.notOver") : ""].filter(Boolean),
    }];
  }
  if (!d.day) {
    const e = r.live ? r.elapsed.length : 7;
    const weekVal = (ws: string) => {
      let s = 0;
      for (let i = 0; i < e; i++) {
        const x = sd(ws, i);
        s += r.live && i === e - 1 ? sum(d.hoursOf(x).slice(0, d.cut)) : d.dailyOf(x);
      }
      return s;
    };
    const cur = weekVal(r.start);
    const prev = [4, 3, 2, 1].map((k) => weekVal(sd(r.start, -7 * k))).filter((v) => v > 0);
    const p = { period: d.pnoun, dur: tot(cur) };
    const lead = t(r.live ? "ins.total.soFar" : "ins.total.all", p);
    if (prev.length < 2) {
      return [{ ...base, key: "g1w:none", headline: lead, context: t("ins.total.noneWeek"), short: { headline: t("ins.total.short", p), context: t("ins.total.noneWeek.short") }, tip: [] }];
    }
    const m = mean(prev);
    const ref: Ref = { id: r.live ? "weeksNow" : "weeks" };
    return [{
      ...base, key: `g1w:${Math.round((cur - m) / 900)}`,
      headline: vsHead(d.pnoun, cur, m, ref), context: refTag(ref, tot(m)),
      short: { headline: t("ins.total.short", p), context: t("ins.usual", { dur: tot(m) }) },
      visual: { kind: "pair", now: cur, usual: m, live: r.live },
      tip: [plain(lead), d.basisTip, t("ins.total.tip.weeks", { list: list(prev.map(tot)), avg: tot(m) })],
    }];
  }
  // day / live day. Live: today so far (from 05:00) vs the same stretch of a usual day, cut at the current minute.
  const H0 = now.getHours();
  const lo = d.liveDay && H0 >= 5 ? 5 : 0;
  const mf = now.getMinutes() / 60;
  const valOf = (x: string) => {
    if (!d.liveDay) return d.dailyOf(x);
    const h = d.hoursOf(x);
    return sum(h.slice(lo, H0)) + (h[H0] ?? 0) * mf;
  };
  const cur = d.liveDay ? sum(c.b.hours.slice(lo)) : d.dailyOf(r.anchor);
  const vals = d.baseDays.map(valOf);
  if (vals.length < 5) {
    const head = t("ins.head.plain", { who: d.liveDay ? t("ins.todaySoFar") : d.noun, dur: tot(cur) });
    return [{ ...base, key: "g1:none", headline: head, context: t("ins.total.noneDay"), short: { headline: t("ins.total.used", { dur: tot(cur) }), context: t("ins.total.noneDay.short") }, tip: [] }];
  }
  const m = mean(vals);
  if (d.liveDay) {
    return [{
      ...base, key: `g1:live:${Math.round((cur - m) / 600)}`,
      headline: cur >= 30 * M ? vsHead(t("ins.todaySoFar"), cur, m, { id: "usualNow" }) : t("ins.head.plain", { who: t("ins.todaySoFar"), dur: tot(cur) }), context: refTag({ id: "usualNow" }, tot(m)),
      short: { headline: t("ins.total.now", { dur: tot(cur) }), context: t("ins.usual", { dur: tot(m) }) },
      visual: { kind: "pair", now: cur, usual: m, live: true },
      tip: [t("ins.total.tip.today", { dur: tot(cur) }), t("ins.basis.avgNow", { basis: d.basisTip, dur: tot(m) })],
    }];
  }
  let ref: Ref = { id: "usual" };
  let ctx = t("ins.usual", { dur: tot(m) });
  let shortCtx = ctx;
  let u = m;
  const tip = [t("ins.basis.avg", { basis: d.basisTip, dur: tot(m) })];
  // G7: same weekday over the previous 8 weeks (day view only)
  const wd = wdOf(r.anchor);
  const same = [1, 2, 3, 4, 5, 6, 7, 8].map((k) => sd(r.anchor, -7 * k)).filter(d.rec).map(d.dailyOf);
  if (same.length >= 4) {
    const wm = mean(same);
    const dw = cur - wm;
    const delta = cur - m;
    tip.unshift(t("ins.total.tip.day", { who: d.noun, dur: tot(cur) }));
    tip.push(tn("ins.usualWd.tip", same.length, { wd, dur: tot(wm) }));
    if (Math.abs(dw) >= 10 * M && (Math.sign(dw) !== Math.sign(delta) || Math.abs(dw) >= 2 * Math.abs(delta))) {
      ref = { id: "usualWeekday", wd: parseYmd(r.anchor).getDay() };
      ctx = t("ins.usualWd", { wd, dur: tot(wm) });
      shortCtx = t("ins.usualWd.short", { wd, dur: tot(wm) });
      u = wm;
    }
  }
  return [{
    ...base, key: `g1:${Math.round((cur - u) / 600)}`,
    headline: vsHead(d.noun, cur, u, ref), context: ctx,
    short: { headline: t("ins.total.used", { dur: tot(cur) }), context: shortCtx },
    visual: { kind: "pair", now: cur, usual: u }, tip,
  }];
}

/** G2 longest unbroken stretch (hours with ≥ 30m) vs the usual daily longest (day view, not live morning). */
function g2(c: InsightCtx, d: D): Cand[] {
  if (!d.day || d.morning) return [];
  const TH = 30 * M;
  const h = d.hoursOf(c.r.anchor);
  const [a, bb] = longestRun(h, TH, d.cut);
  const n = bb - a;
  const runs = d.baseDays.map((x) => {
    const [s, e] = longestRun(d.hoursOf(x), TH);
    return e - s;
  });
  if (runs.length < 5) return [];
  const med = Math.round(median(runs));
  if (n < 3 || n <= med) return [];
  return [{
    id: "longest_run", family: "run", group: 1, key: `g2:${a}:${n}`, mark: "timer",
    headline: tn("ins.run", n, { a: clockWord(a), b: clockWord(bb) }), context: tn("ins.run.usual", med),
    short: { headline: tn("ins.run.short", n), context: tn("ins.usualHours", med) },
    visual: { kind: "when24", hours: h, span: [a, bb] },
    tip: [t("ins.run.rule"), tn("ins.run.tip", med)],
    w: 0.7, strength: (n - med) / 4, sig: true,
  }];
}

/** G3 start / end of the day moved ≥ 2h from the usual (day: the day; week: the most shifted day). */
function g3(c: InsightCtx, d: D): Cand[] {
  const { r } = c;
  if (d.morning || (d.range && d.len > RANGE_HOUR_DAYS)) return [];
  const spanFor = (x: string) => spanOf(d.hoursOf(x), d.hoursOf(sd(x, 1)));
  const base = d.baseDays.map(spanFor).filter((s): s is NonNullable<typeof s> => !!s);
  if (base.length < 5) return [];
  const uf = median(base.map((s) => s.first));
  const ul = median(base.map((s) => s.last));
  type Hit = { day: string; kind: "start" | "end"; delta: number; h: number };
  const hits: Hit[] = [];
  const days = d.day ? [r.anchor] : r.elapsed;
  for (const x of days) {
    const s = spanFor(x);
    if (!s) continue;
    const late = s.first - Math.ceil(uf);
    const early = s.first - Math.floor(uf);
    const df = late > 0 ? late : early < 0 ? early : 0;
    if (Math.abs(df) >= 2) hits.push({ day: x, kind: "start", delta: df, h: s.first });
    // the end is only known once the day (and its 0–4 点 tail) is over
    const finished = x < r.today && !(x === d.y1 && c.now.getHours() < 5);
    if (finished) {
      const dl = s.last > ul ? s.last - Math.ceil(ul) : s.last - Math.floor(ul);
      if (Math.abs(dl) >= 2) hits.push({ day: x, kind: "end", delta: dl, h: s.last });
    }
  }
  if (!hits.length) return [];
  const hit = hits.sort((a, b) => Math.abs(b.delta) - Math.abs(a.delta))[0];
  const n = Math.abs(hit.delta);
  const cw = clockWord(hit.h);
  /** with its day in front, unless the page is about that day */
  const on = (text: string) => (d.day ? cap(text) : t(d.byDate ? "ins.onDay.date" : "ins.onDay.wd", { day: d.dayWord(hit.day), text }));
  const kind = `ins.${hit.kind}.${hit.delta > 0 ? "late" : "early"}` as const;
  const u = hit.kind === "start" ? uf : ul;
  /** short usual hour: "8 点" (a half reads as the next hour), past midnight on the 24h clock */
  const hu = t("clock.h", { h: Math.ceil(u) % 24 });
  const hrs = d.hoursOf(hit.day);
  // the highlighted hour: the first used hour, or the last one (5..29 scale → that day's clock; past midnight shows 23)
  const hh = hit.kind === "start" ? hit.h : Math.min(23, hit.h - 1);
  return [{
    id: "start_end_shift", family: "startend", group: 1, key: `g3:${hit.day}:${hit.kind}:${hit.h}`, mark: hit.kind === "start" ? "sunrise" : "moon",
    headline: on(tn(kind, n, { cw })), context: t(`ins.${hit.kind}.usual.${usualForm(u)}`, { w: usualWord(u) }),
    short: { headline: on(t(`${kind}.short`, { cw })), context: t(`ins.${hit.kind}.usual.num`, { w: hu }) },
    visual: { kind: "when24", hours: hrs, span: [hh, hh + 1] },
    tip: [t(`ins.${hit.kind}.tip`, { basis: d.basisTip, w: usualWord(u) }), t("ins.hourRule")],
    w: 0.7, strength: n / 4, sig: true,
  }];
}

/** G4 late night (0–4 点 of the calendar day) with the count this month (week: nights this week). */
function g4(c: InsightCtx, d: D): Cand[] {
  const { r, b } = c;
  if (d.morning || (d.range && d.len > RANGE_HOUR_DAYS)) return [];
  const lateOf = (x: string) => sum(d.hoursOf(x).slice(0, 5));
  const TH = 20 * M;
  const monthStart = `${r.refDay.slice(0, 8)}01`;
  const month = daysBetween(monthStart, r.refDay);
  const baseLate = d.baseDays.map(lateOf);
  const lastHour = (x: string) => d.hoursOf(x).slice(0, 5).reduce((m, v, h) => (v >= 120 ? h : m), 0);
  if (d.day) {
    const xv = lateOf(r.anchor);
    if (xv < TH) return [];
    const habitual = baseLate.length >= 5 && baseLate.filter((v) => v >= TH).length / baseLate.length >= 0.6;
    if (habitual && Math.abs(xv - median(baseLate)) < 30 * M) return [];
    const nth = month.filter((x) => lateOf(x) >= TH).indexOf(r.anchor) + 1;
    let prevLate = "";
    for (let k = 1; k <= 60 && !prevLate; k++) if (lateOf(sd(r.anchor, -k)) >= TH) prevLate = sd(r.anchor, -k);
    const drv = new Map<number, { app: App; s: number }>();
    for (let i = 0; i < 5; i++) for (const a of b.hourApps[i] ?? []) drv.set(a.app.id, { app: a.app, s: (drv.get(a.app.id)?.s ?? 0) + a.seconds });
    const top = [...drv.values()].sort((p, q) => q.s - p.s)[0];
    const dom = top && top.s / xv >= 0.5 ? top : null;
    const last = nth > 1 && prevLate ? t("ins.last", { date: md(prevLate) }) : "";
    const p = { dur: tot(xv), h: lastHour(r.anchor) + 1 };
    return [{
      id: "late_night", family: "late", group: 1, key: `g4:${r.anchor}`, mark: dom ? appSubject(dom.app) : "moon",
      headline: nth > 1 ? tn("ins.late.nth", nth, p) : t("ins.late.first", p),
      context: last,
      short: { headline: t("ins.late.short", p), context: last },
      visual: { kind: "when24", hours: d.hoursOf(r.anchor), span: [0, Math.min(5, lastHour(r.anchor) + 1)] },
      tip: [dom ? t("ins.late.tip.app", { ...p, name: nm(dom.app) }) : t("ins.late.tip", p), t("ins.late.rule")],
      w: 0.75, strength: xv / H + (nth >= 3 ? 0.2 : 0), sig: true,
    }];
  }
  const nights = r.elapsed.filter((x) => lateOf(x) >= TH);
  if (nights.length < 2) return [];
  const latest = Math.max(...nights.map(lastHour)) + 1;
  // previous windows with loaded hours (the 28 days before the period)
  const wins = windowStarts(r).slice(1).filter((ws) => ws >= sd(r.start, -28));
  const prevN = wins.map((ws) => daysBetween(ws, sd(ws, d.len - 1)).filter((x) => lateOf(x) >= TH).length);
  const pm = mean(prevN);
  return [{
    id: "late_night", family: "late", group: 1, key: `g4w:${nights.length}`, mark: "moon",
    headline: tn("ins.nights", nights.length, { period: d.pnounIn }), context: t("ins.nights.latest", { h: latest }),
    short: { headline: tn("ins.nights.short", nights.length), context: t("ins.nights.latest.short", { h: latest }) },
    tip: [list(nights.map(d.dayWord)), prevN.length ? tn(d.range ? "ins.nights.before.range" : "ins.nights.before.week", prevN.length, { list: list(prevN) }) : "", t("ins.nights.rule")].filter(Boolean),
    w: 0.75, strength: nights.length / 3 - pm / 4 + 0.2, sig: nights.length > pm + 1,
  }];
}

/** overnight gap (hours) before day `x`: last active hour before x 05:00 → first active hour from x 05:00 */
function nightGap(d: D, x: string, cut = 24): { last: number; first: number; g: number } | null {
  const p = d.hoursOf(sd(x, -1));
  const t = d.hoursOf(x);
  const seq = [...p.slice(5, 24), ...t.slice(0, 24)];
  const lim = 19 + Math.min(24, cut);
  let last = -1;
  for (let i = 0; i < 24; i++) if (seq[i] >= 120) last = i;
  let first = -1;
  for (let i = 24; i < lim; i++) if (seq[i] >= 120) { first = i; break; }
  if (last < 0 || first < 0) return null;
  return { last, first, g: first - last - 1 };
}
/** G5 time away overnight vs usual ("离开电脑", never 睡). FB in live mode. */
function g5(c: InsightCtx, d: D): Cand[] {
  if (!d.day) return [];
  const { r } = c;
  const gp = nightGap(d, r.anchor, d.liveDay ? d.cut + 1 : 24);
  if (!gp) return [];
  const us = d.baseDays.filter((x) => d.rec(sd(x, -1))).map((x) => nightGap(d, x)).filter((v): v is NonNullable<typeof v> => !!v).map((v) => v.g);
  if (us.length < 5) return [];
  const u = Math.round(median(us));
  const diff = gp.g - u;
  const sig = Math.abs(diff) >= 1.5;
  if (!sig && !d.liveDay) return [];
  // seq index → clock: 0..18 = previous day 5..23, 19..23 = this day 0..4
  const lastClock = gp.last <= 18 ? gp.last + 5 : gp.last - 19;
  const isToday = r.anchor === r.today;
  const left = gp.last <= 18
    ? lastClock >= 18
      ? t(isToday ? "ins.gap.left.lastNight" : "ins.gap.left.nightBefore", { h: lastClock - 12 })
      : t(isToday ? "ins.gap.left.yesterday" : "ins.gap.left.dayBefore", { cw: clockWord(lastClock) })
    : lastClock === 0 ? t("ins.gap.left.midnight") : t("ins.gap.left.early", { h: lastClock });
  const back = gp.first - 19;
  return [{
    id: "rest_gap", family: "gap", group: 1, key: `g5:${r.anchor}:${gp.g}`, mark: "moon",
    headline: tn("ins.gap", gp.g, { left }), context: tn("ins.usualHours", u),
    short: { headline: tn("ins.gap.short", gp.g), context: tn("ins.usualHours", u) },
    visual: { kind: "pair", now: gp.g, usual: u },
    tip: [t("ins.gap.back", { cw: clockWord(back) }), tn("ins.gap.tip", u, { basis: d.basisTip })],
    w: 0.55, strength: Math.abs(diff) / 3, sig,
  }];
}

/** top-3 share of one period from per-app seconds */
function top3(m: Map<number, number>): { share: number; ids: number[]; total: number } {
  const list = [...m.entries()].filter(([, v]) => v > 0).sort((a, b) => b[1] - a[1]);
  const total = sum(list.map(([, v]) => v));
  return { share: total > 0 ? sum(list.slice(0, 3).map(([, v]) => v)) / total : 0, ids: list.slice(0, 3).map(([id]) => id), total };
}
/** G6 concentration: the share of the top 3 apps vs usual (FB; significant from 8 points). */
function g6(c: InsightCtx, d: D): Cand[] {
  if (d.morning) return [];
  let cur: ReturnType<typeof top3>;
  let usualVals: number[];
  if (d.day) {
    cur = top3(d.periodSec);
    usualVals = d.baseDays.map((x) => {
      const vals = c.b.trends.map((a) => d.tVal(a.app.id, x)).sort((a, b) => b - a);
      const all = d.dailyOf(x);
      return all > 0 ? Math.min(1, sum(vals.slice(0, 3)) / all) : 0;
    }).filter((v) => v > 0);
  } else {
    cur = top3(d.cmp.cur);
    usualVals = d.cmp.weeks.map((m) => top3(m)).filter((x) => x.total > 0).map((x) => x.share);
  }
  if (cur.total < H || usualVals.length < 2) return [];
  const u = mean(usualVals);
  const diff = (cur.share - u) * 100;
  const names = cur.ids.map((id) => (d.apps.get(id) ? nm(d.apps.get(id)!) : "?"));
  const f = frac(cur.share);
  return [{
    id: "concentration", family: "conc", group: 1, key: `g6:${Math.round(cur.share * 20)}`, mark: "layers",
    headline: t(diff <= -8 ? "ins.top3.spread" : diff >= 8 ? "ins.top3.close" : "ins.top3", { f }), context: t(fracOf(u * 100).k === "pct" ? "ins.top3.usual.pct" : "ins.top3.usual.word", { f: frac(u) }),
    short: { headline: t("ins.top3.short", { f }), context: t("ins.top3.usual.short", { p: Math.round(u * 100) }) },
    visual: { kind: "pair", now: cur.share, usual: u },
    tip: [t("ins.top3.tip", { list: list(names), p: Math.round(cur.share * 100), u: Math.round(u * 100) })],
    w: 0.6, strength: Math.abs(diff) / 15, sig: Math.abs(diff) >= 8,
  }];
}

/** G8 yesterday recap (live morning only): yesterday vs usual + its start. */
function g8(c: InsightCtx, d: D): Cand[] {
  if (!d.liveDay) return [];
  const y = d.y1;
  const x = d.dailyOf(y);
  if (!(x > 0)) return [];
  const bd = daysBetween(sd(y, -28), sd(y, -1)).filter(d.rec).map(d.dailyOf);
  if (bd.length < 5) return [];
  const u = mean(bd);
  const d90 = daysBetween(sd(y, -89), y).filter(d.rec).map(d.dailyOf);
  const asc = [...d90].sort((a, b) => a - b);
  const k = Math.min(asc.indexOf(x) + 1, asc.length - asc.lastIndexOf(x));
  const s = spanOf(d.hoursOf(y), d.hoursOf(c.r.today));
  const base = d.baseDays.map((dd) => spanOf(d.hoursOf(dd), d.hoursOf(sd(dd, 1)))).filter((v): v is NonNullable<typeof v> => !!v);
  const uf = median(base.map((v) => v.first));
  const r = x / u;
  let start: "late" | "early" | "" = "";
  if (s && base.length >= 5) start = s.first - Math.ceil(uf) >= 2 ? "late" : s.first - Math.floor(uf) <= -2 ? "early" : "";
  const headline = r < 0.9 && s && start
    ? t(`ins.yesterday.${start}`, { dur: tot(x), cw: clockWord(s.first) })
    : t(r < 0.9 ? "ins.yesterday.less" : "ins.yesterday", { dur: tot(x), vs: vs(x, u, { id: "usual" }) });
  const usual = t("ins.usual", { dur: tot(u) });
  return [{
    id: "yesterday_recap", family: "recap", group: 1, key: `g8:${y}`, mark: "calendar",
    headline, context: usual, short: { headline: t("ins.total.short", { period: t("date.yesterday"), dur: tot(x) }), context: usual },
    visual: { kind: "pair", now: x, usual: u },
    tip: [tn("ins.yesterday.tip", bd.length, { dur: tot(u) })],
    w: 0.6, strength: Math.max(Math.abs(1 - r) * 1.5, k <= 5 ? 0.8 : 0) + 0.3, sig: k <= 5 || Math.abs(1 - r) >= 0.25,
  }];
}

/** G9 the first app of the day, when it is not one of the usual first apps. */
function g9(c: InsightCtx, d: D): Cand[] {
  if (!d.day || d.morning) return [];
  const hours = c.b.hourApps;
  const fh = hours.findIndex((l, h) => h >= 5 && l.length > 0 && l[0].seconds >= 10 * M && !SYS.test(l[0].app.name));
  if (fh < 0) return [];
  const a = hours[fh][0];
  const usual = [...c.x.usualFirst.values()].filter((v): v is AppUsage => !!v).map((v) => v.app.id);
  if (usual.length < 4) return [];
  if (usual.filter((id) => id === a.app.id).length / usual.length >= 0.25) return [];
  const counts = new Map<number, number>();
  for (const id of usual) counts.set(id, (counts.get(id) ?? 0) + 1);
  const ua = [...counts.entries()].sort((p, q) => q[1] - p[1])[0];
  const uApp = ua ? d.apps.get(ua[0]) ?? [...c.x.usualFirst.values()].find((v) => v?.app.id === ua[0])?.app : undefined;
  const name = nm(a.app);
  return [{
    id: "first_app", family: "first", group: 1, key: `g9:${a.app.id}`, subject: appSubject(a.app), mark: appSubject(a.app),
    headline: t("ins.first", { period: d.nounIn, name, cw: clockWord(fh) }), context: uApp ? t("ins.first.usual", { name: nm(uApp) }) : "",
    short: { headline: t("ins.first.short", { name }), context: uApp ? t("ins.first.usual.short", { name: nm(uApp) }) : "" },
    visual: { kind: "when24", hours: d.appHours(a.app.id), span: [fh, fh + 1] },
    tip: [t("ins.first.tip", { list: list([...c.x.usualFirst.values()].filter((v): v is AppUsage => !!v).map((v) => nm(v.app))) })],
    to: `/app/${a.app.id}`, w: 0.45, strength: 0.85, sig: true,
  }];
}

// ================================================================== group 2: 应用 / 最近一周 (app icons)
/** live morning: the rolling 7-day daily mean vs the 28 recorded days before (pinned first row of group 2) */
function gRoll(_c: InsightCtx, d: D): Cand[] {
  if (d.cmp.mode !== "roll") return [];
  const cur = d.cmp.curDays.map(d.dailyOf);
  const prev = d.cmp.prevDays.map(d.dailyOf);
  if (!cur.length || prev.length < 5) return [];
  const a = mean(cur);
  const p = mean(prev);
  return [{
    id: "roll_total", family: "total", group: 2, key: `roll:${Math.round((a - p) / 600)}`, mark: "sigma", pin: true,
    headline: t("ins.roll", { dur: tot(a), vs: vs(a, p, { id: "before" }) }), context: t("ins.beforePerDay", { dur: tot(p) }),
    short: { headline: t("ins.roll.short", { dur: tot(a) }), context: t("ins.before", { dur: tot(p) }) },
    visual: { kind: "spark14", values: daysBetween(sd(d.y1, -13), d.y1).map((x) => (d.rec(x) ? d.dailyOf(x) : null)) },
    tip: [d.basisTip],
    w: 1, strength: 0, sig: false,
  }];
}

/** A1 / A2 risers and fallers vs 平时 (top one of each stays as FB down to 15%). */
function aMovers(_c: InsightCtx, d: D): Cand[] {
  const cm = d.cmp;
  const out: Cand[] = [];
  const ids = new Set<number>([...cm.cur.keys(), ...cm.base.keys()]);
  const minAbs = cm.mode === "week" ? 30 * M : 15 * M;
  const scale = 1.5 * H;
  const roll = cm.mode === "roll";
  for (const id of ids) {
    const app = d.apps.get(id);
    if (!app || SYS.test(app.name) || INSTALLER.test(app.name)) continue;
    if (cm.mode !== "roll" && d.ownsCat(app)) continue;
    const age = d.ageOf(id);
    if (age != null && age < 28) continue;
    const xv = cm.cur.get(id) ?? 0;
    const bv = cm.base.get(id) ?? 0;
    const dd = xv - bv;
    const rel = Math.abs(dd) / Math.max(bv, 1);
    if (Math.abs(dd) < 10 * M || rel < 0.15) continue;
    const up = dd > 0;
    const name = nm(app);
    let visual: Visual = { kind: "pair", now: xv, usual: bv, live: d.liveDay };
    let part = "";
    let note = "";
    if (roll) {
      visual = { kind: "spark14", values: spark(d, id, d.y1) };
    } else if (cm.mode === "day" && up && !d.liveDay) {
      // concentrated rise: ≥ 60% of the gain inside ≤ 3 adjacent hours → show when
      const prof = d.profOf(id);
      if (prof) {
        const ah = d.appHours(id);
        let best = { s: 0, n: 1, v: -Infinity };
        for (let n = 1; n <= 3; n++) for (let s = 0; s + n <= 24; s++) {
          const v = sum(ah.slice(s, s + n)) - sum(prof.slice(s, s + n));
          if (v > best.v + 5 * M * (n - best.n)) best = { s, n, v };
        }
        if (best.v >= 0.6 * dd) {
          visual = { kind: "when24", hours: ah, span: [best.s, best.s + best.n] };
          part = spanPart(best.s, best.s + best.n);
          note = t("ins.app.when", { span: spanWord(best.s, best.s + best.n) });
        }
      }
    }
    const p = { name, dur: tot(xv), vs: vs(xv, bv, d.ref) };
    const usual = { dur: tot(bv) };
    let headline: string;
    if (xv <= 0) headline = t(roll ? "ins.app.zero.roll" : cm.mode === "week" ? "ins.app.zero.period" : "ins.app.zero", { name, period: d.pnounIn });
    else if (roll) headline = t("ins.app.roll", p);
    else if (cm.mode === "week") headline = t("ins.app.period", { ...p, period: d.pnounIn });
    else if (up) headline = part ? t("ins.app.up.part", { ...p, part }) : t("ins.app.up", p);
    else headline = t(vsStep(xv, bv) === "none" ? "ins.app.none" : "ins.app.down", p);
    out.push({
      id: up ? "app_riser" : "app_faller", family: up ? "riser" : "faller", group: 2, key: `a1:${id}:${Math.round(dd / 600)}`,
      subject: appSubject(app), mark: appSubject(app), headline, context: roll ? t("ins.beforePerDay", usual) : refTag(d.ref, tot(bv)),
      short: { headline: t(roll ? "ins.app.perDay" : "ins.app.short", p), context: t(roll ? "ins.before" : "ins.usual", usual) },
      visual,
      tip: [note, d.basisTip].filter(Boolean),
      to: `/app/${id}`, w: 0.8, strength: Math.abs(dd) / scale, sig: Math.abs(dd) >= minAbs && rel >= 0.25,
    });
  }
  return out;
}

/** A3 a young app (first used ≤ 45 days ago) that already piled up hours (summed logs). */
function aYoung(c: InsightCtx, d: D): Cand[] {
  const { r } = c;
  const out: Cand[] = [];
  for (const n of c.x.young) {
    if (n.firstSeen >= r.start || SYS.test(n.app.name) || INSTALLER.test(n.app.name)) continue;
    const age = dayDiff(r.refDay, n.firstSeen) + 1;
    const cum = n.seconds;
    if (age > 45 || cum < 5 * H) continue;
    const trend = d.trendBy.get(n.app.id);
    const days = daysBetween(n.firstSeen, r.refDay);
    const used = trend ? days.filter((x) => d.tVal(n.app.id, x) > 0).length : 0;
    const name = nm(n.app);
    const roll = d.cmp.mode === "roll";
    const avg = { dur: tot(roll ? d.cmp.cur.get(n.app.id) ?? 0 : 0) };
    const since = { date: md(n.firstSeen) };
    const p = { dur: durShort(cum), days: age, used };
    out.push({
      id: "young_app", family: "young", group: 2, key: `a3:${n.app.id}:${Math.floor(cum / (5 * H))}`, subject: appSubject(n.app), mark: appSubject(n.app),
      headline: t("ins.young", { name, ago: ago(age), amt: amt(cum) }),
      context: roll ? t("ins.young.perDay", avg) : t("ins.young.since", since),
      short: { headline: t("ins.young.short", { name, amt: amt(cum) }), context: roll ? t("ins.perDay", avg) : t("ins.since", since) },
      visual: trend ? { kind: "spark14", values: spark(d, n.app.id, r.refDay) } : undefined,
      tip: [used ? t("ins.young.tip.avg", { ...p, avg: tot(cum / used) }) : t("ins.young.tip", p)],
      to: `/app/${n.app.id}`, w: 0.8, strength: Math.min(1.5, cum / (20 * H)) * (age <= 30 ? 1 : 0.75), sig: true,
    });
  }
  return out;
}

/** A4 the first ever use of an app inside the period. */
function aNew(c: InsightCtx, d: D): Cand[] {
  if (d.morning) return [];
  const found = c.b.newApps.filter((n) => n.seconds >= 10 * M && !INSTALLER.test(n.app.name) && !INSTALLER.test(nm(n.app)) && !SYS.test(n.app.name));
  return found.map((n) => {
    const ah = d.day ? d.appHours(n.app.id) : zero24();
    const fh = ah.findIndex((v) => v > 0);
    let lh = fh;
    ah.forEach((v, h) => v > 0 && (lh = h));
    const name = nm(n.app);
    return {
      id: "new_app", family: "new", group: 2, key: `a4:${n.app.id}`, subject: appSubject(n.app), mark: appSubject(n.app),
      headline: t("ins.new", { name, dur: tot(n.seconds) }),
      context: t("ins.new.start", { at: d.day && fh >= 0 ? clockWord(fh) : d.dayWord(n.firstSeen) }),
      short: { headline: t("ins.new.short", { name }), context: d.day && fh >= 0 ? t("ins.new.fromHour", { h: fh }) : t("ins.new.fromDay", { day: d.dayWord(n.firstSeen) }) },
      visual: d.day && fh >= 0 ? { kind: "when24", hours: ah, span: [fh, lh + 1] } : undefined,
      tip: [t("ins.new.tip", { date: md(n.firstSeen) }), t("ins.new.rule")],
      to: `/app/${n.app.id}`, w: 0.8, strength: n.seconds / H, sig: true,
    } satisfies Cand;
  });
}

/** A5 an app back after a break of ≥ 14 days. */
function aComeback(c: InsightCtx, d: D): Cand[] {
  // a long range has no "before" inside the 90-day trends: skip
  if (d.morning || (d.range && d.len > 62)) return [];
  const out: Cand[] = [];
  const si = d.tIdx(c.r.start);
  for (const a of c.b.trends) {
    const xv = d.periodSec.get(a.app.id) ?? 0;
    if (xv < 15 * M || SYS.test(a.app.name)) continue;
    let last = -1;
    for (let i = Math.min(si, a.series.length) - 1; i >= 0; i--) if (a.series[i] > 0) { last = i; break; }
    let gap: number;
    if (last >= 0) gap = si - last - 1;
    else if ((c.x.cum.get(a.app.id) ?? 0) - sum(a.series) > 120 && d.ageOf(a.app.id) == null) gap = Math.max(si, 90);
    else continue;
    if (gap < 14) continue;
    const name = nm(a.app);
    const before = last >= 0 ? t("ins.last", { date: md(sd(c.b.trendStart, last)) }) : "";
    out.push({
      id: "comeback_app", family: "comeback", group: 2, key: `a5:${a.app.id}`, subject: appSubject(a.app), mark: appSubject(a.app),
      headline: t("ins.back", { ago: ago(gap), name, dur: tot(xv) }),
      context: before || t("ins.back.long"),
      short: { headline: t("ins.back.short", { name }), context: before || t("ins.back.long.short") },
      tip: [t("ins.back.rule")],
      to: `/app/${a.app.id}`, w: 0.75, strength: Math.min(1, gap / 60) * Math.min(1, xv / (30 * M)) + 0.2, sig: true,
    });
  }
  return out;
}

/** A6 an app used daily before that has not been opened for ≥ 7 days. */
function aDropped(c: InsightCtx, d: D): Cand[] {
  const end = d.tIdx(c.r.refDay);
  const out: Cand[] = [];
  for (const a of c.b.trends) {
    if (SYS.test(a.app.name)) continue;
    let last = -1;
    for (let i = end; i >= 0; i--) if (a.series[i] > 0) { last = i; break; }
    if (last < 0) continue;
    const n = end - last;
    if (n < 7) continue;
    const prior = a.series.slice(Math.max(0, last - 27), last + 1);
    const recN = prior.filter((_, k) => d.rec(sd(c.b.trendStart, Math.max(0, last - 27) + k))).length;
    const used = prior.filter((v) => v > 0).length;
    const avg = sum(prior) / Math.max(1, recN);
    if (used < 5 || avg < 20 * M) continue;
    const name = nm(a.app);
    out.push({
      id: "dropped_app", family: "dropped", group: 2, key: `a6:${a.app.id}:${n}`, subject: appSubject(a.app), mark: appSubject(a.app),
      headline: tn("ins.dropped", n, { name }), context: t("ins.dropped.was", { dur: tot(avg) }),
      short: { headline: tn("ins.dropped.short", n, { name }), context: t("ins.dropped.was.short", { dur: tot(avg) }) },
      visual: { kind: "spark14", values: spark(d, a.app.id, c.r.refDay) },
      tip: [t("ins.dropped.tip", { date: md(sd(c.b.trendStart, last)) })],
      to: `/app/${a.app.id}`, w: 0.6, strength: Math.min(1, n / 14) * Math.min(1, avg / H) + 0.25, sig: true,
    });
  }
  return out;
}

/** A7 an app in hours where it is normally absent (day view, not live morning). */
function aHour(c: InsightCtx, d: D): Cand[] {
  if (!d.day || d.morning) return [];
  const out: Cand[] = [];
  // the top riser carries its own "when" strip (A1), so A7 is folded into it (§9.1.5)
  let top = { id: -1, dd: 0 };
  for (const [id, xv] of d.cmp.cur) {
    const dd = xv - (d.cmp.base.get(id) ?? 0);
    if (dd > top.dd && (d.ageOf(id) ?? 99) >= 28) top = { id, dd };
  }
  const seen = new Set<number>([top.id]);
  for (const hour of c.b.hourApps) for (const a of hour) {
    if (seen.has(a.app.id) || SYS.test(a.app.name)) continue;
    seen.add(a.app.id);
    const prof = d.profOf(a.app.id);
    if (!prof) continue;
    const ah = d.appHours(a.app.id);
    let best: { s: number; n: number; x: number; u: number; st: number } | null = null;
    for (let n = 1; n <= 3; n++) for (let s = 0; s + n <= 24; s++) {
      const win = ah.slice(s, s + n);
      if (win.some((v) => v < 5 * M)) continue;
      const xv = sum(win);
      const u = sum(prof.slice(s, s + n));
      if (xv < 20 * M || u > xv / 3) continue;
      const st = (xv / (40 * M)) * (1 - u / xv);
      if (!best || st > best.st) best = { s, n, x: xv, u, st };
    }
    if (!best) continue;
    const name = nm(a.app);
    const p = { name, span: spanWord(best.s, best.s + best.n), dur: tot(best.x), usual: tot(best.u) };
    out.push({
      id: "app_hour", family: "apphour", group: 2, key: `a7:${a.app.id}:${best.s}`, subject: appSubject(a.app), mark: appSubject(a.app),
      headline: t(best.u < 5 * M ? "ins.hour.rare" : "ins.hour.low", p),
      context: t("ins.hour.usual", { dur: p.usual }),
      short: { headline: t("ins.hour.short", p), context: t("ins.usual", { dur: p.usual }) },
      visual: { kind: "when24", hours: ah, span: [best.s, best.s + best.n] },
      tip: [d.basisTip],
      to: `/app/${a.app.id}`, w: 0.7, strength: best.st, sig: true,
    });
  }
  return out;
}

/** web data is usable: web ÷ browser-app time is at least 0.6 × its usual ratio (never shown itself, §2) */
function webOk(c: InsightCtx, d: D): boolean {
  const web = c.b.web;
  if (!c.webEnabled || !web || web.fallback) return false;
  const bIds = c.b.trends.filter((a) => BROWSERS.test(a.app.name)).map((a) => a.app.id);
  if (!bIds.length) return false;
  const curDays = d.day ? [c.r.anchor] : c.r.elapsed;
  const br = sum(curDays.flatMap((x) => bIds.map((id) => d.tVal(id, x))));
  const wv = web.summary?.totalSeconds ?? 0;
  const bBr = sum(d.baseDays.flatMap((x) => bIds.map((id) => d.tVal(id, x))));
  const bWeb = sum(d.baseDays.map((x) => web.daily.get(x) ?? 0));
  if (wv < 10 * M || br <= 0 || bBr <= 0 || bWeb <= 0) return false;
  return wv / br >= 0.6 * (bWeb / bBr);
}
/** A8 a site far above / below its usual daily level (web-coverage guard). */
function aSite(c: InsightCtx, d: D): Cand[] {
  if (d.morning || (d.range && d.len > 62) || !webOk(c, d)) return [];
  const si = (x: string) => dayDiff(x, c.x.siteStart);
  const out: Cand[] = [];
  const curDays = d.day ? [c.r.anchor] : c.r.elapsed.filter(d.rec);
  for (const s of c.x.siteTrends) {
    const xv = (d.day ? 1 : curDays.length) * mean(curDays.map((x) => s.series[si(x)] ?? 0));
    const bv = (d.day ? 1 : curDays.length) * mean(d.baseDays.map((x) => s.series[si(x)] ?? 0)) * d.frac;
    const dd = xv - bv;
    const rel = Math.abs(dd) / Math.max(bv, 1);
    if (Math.abs(dd) < 10 * M || rel < 0.15 || !(bv > 0)) continue;
    const name = siteLabel(s.site);
    const sub: Subject = { kind: "site", id: s.site.id, icon: s.site.iconFile || undefined, name };
    const p = { name, dur: tot(xv), vs: vs(xv, bv, { id: "usual" }) };
    const usual = t("ins.usual", { dur: tot(bv) });
    out.push({
      id: "site_shift", family: "site", group: 2, key: `a8:${s.site.id}:${Math.round(dd / 600)}`, subject: sub, mark: sub,
      headline: d.day ? t("ins.site.day", p) : t("ins.site.period", { ...p, period: d.pnounIn }), context: usual,
      short: { headline: t("ins.app.short", p), context: usual },
      visual: { kind: "pair", now: xv, usual: bv, live: d.liveDay },
      tip: [tn("ins.basis.usual", d.baseDays.length)],
      to: `/site/${s.site.id}`, w: 0.7, strength: Math.abs(dd) / (1.5 * H), sig: Math.abs(dd) >= 15 * M && rel >= 0.25,
    });
  }
  return out.sort((a, b) => b.strength - a.strength).slice(0, 2);
}

// ================================================================== group 3: 小纪录
/** R1 current streak at the selected day (days the computer was not used do not break it; ubiquitous apps skipped). */
function rStreak(c: InsightCtx, d: D): Cand[] {
  const { r, x } = c;
  const out: Cand[] = [];
  const i0 = (dd: string) => dayDiff(dd, x.allStart);
  for (const [id, series] of x.appDaily) {
    const app = d.apps.get(id);
    if (!app || SYS.test(app.name)) continue;
    const v = (dd: string) => series[i0(dd)] ?? 0;
    let n = 0;
    let start = r.refDay;
    let pending = false;
    let total = 0;
    for (let dd = r.refDay; dd >= x.allStart; dd = sd(dd, -1)) {
      if (!d.rec(dd)) continue;
      if (v(dd) > 0) {
        n++;
        total += v(dd);
        start = dd;
        continue;
      }
      if (dd === r.today && r.live && n === 0) {
        pending = true;
        continue;
      }
      break;
    }
    if (n <= 5) continue;
    // longest, first use and how common the app is
    let best = 0;
    let run = 0;
    let first = "";
    let active = 0;
    let recSince = 0;
    for (let dd = x.allStart; dd <= r.refDay; dd = sd(dd, 1)) {
      const used = v(dd) > 0;
      if (used && !first) first = dd;
      if (!d.rec(dd)) continue;
      if (first) recSince++;
      if (used) {
        active++;
        run++;
        best = Math.max(best, run);
      } else if (!(dd === r.today && r.live)) run = 0;
    }
    if (recSince > 0 && active / recSince >= 0.9) continue;
    const avg = total / n;
    if (avg < 10 * M) continue;
    const isRec = n >= best;
    const since = { date: md(start) };
    const name = nm(app);
    const cells = daysBetween(sd(r.refDay, -13), r.refDay).map((dd) => (!d.rec(dd) ? "none" : v(dd) > 0 ? "on" : "off") as "on" | "off" | "none");
    out.push({
      id: "streak", family: "streak", group: 3, key: `r1:${id}:${n}`, subject: appSubject(app), mark: appSubject(app),
      headline: tn("ins.streak", n, { name }),
      context: pending ? t("ins.streak.pending") : isRec ? t("ins.streak.record", since) : tn("ins.streak.longest", best),
      short: { headline: tn("ins.streak.short", n), context: pending ? t("ins.streak.pending.short") : isRec ? t("ins.since", since) : tn("ins.streak.longest.short", best) },
      visual: { kind: "dots", cells },
      tip: [t("ins.streak.tip", { ...since, dur: tot(avg) }), t("ins.streak.rule")],
      to: `/app/${id}`, w: 0.85, strength: Math.min(1, n / 30) * Math.min(1, avg / H) + (isRec ? 0.3 : 0), sig: true,
    });
  }
  return out;
}

/** R2 an app's most in N days (day view, finished days). */
function rAppHigh(c: InsightCtx, d: D): Cand[] {
  if (!d.day || c.r.live) return [];
  const out: Cand[] = [];
  const i = d.tIdx(c.r.anchor);
  for (const a of c.b.apps.slice(0, 10)) {
    const trend = d.trendBy.get(a.app.id);
    if (!trend || a.seconds < 30 * M || SYS.test(a.app.name)) continue;
    let j = i - 1;
    while (j >= 0 && trend.series[j] < a.seconds) j--;
    const n = i - j;
    if (n < 21) continue;
    const name = nm(a.app);
    const p = { name, dur: tot(a.seconds), ago: j >= 0 ? ago(n) : t("ins.ago.months3") };
    const last = j >= 0 ? md(sd(c.b.trendStart, j)) : "";
    out.push({
      id: "app_n_day_high", family: "apphigh", group: 3, key: `r2:${a.app.id}:${c.r.anchor}`, subject: appSubject(a.app), mark: appSubject(a.app),
      headline: t("ins.high", p),
      context: last && t("ins.high.last", { date: last }),
      short: { headline: t("ins.high.short", p), context: last && t("ins.last", { date: last }) },
      visual: { kind: "spark14", values: spark(d, a.app.id, c.r.anchor) },
      tip: [last && t("ins.high.tip", { date: last, dur: tot(trend.series[j]) })],
      to: `/app/${a.app.id}`, w: 0.5, strength: Math.min(1.5, n / 90) * Math.min(1, a.seconds / H), sig: true,
    });
  }
  return out;
}

/** R3 how the day sits in the last 3 months (significant only near either end; FB in the middle). Week: the most extreme finished day. */
function rRank(c: InsightCtx, d: D): Cand[] {
  const { r } = c;
  if (d.morning || (d.day && r.live)) return [];
  const days = d.day ? [r.anchor] : r.elapsed.filter((x) => x < r.today && d.rec(x));
  let best: { day: string; k: number; short: boolean; vals: number[]; x: number; pos: number } | null = null;
  for (const day of days) {
    const x = d.dailyOf(day);
    if (!(x > 0)) continue;
    const vals = daysBetween(sd(day, -89), day).filter(d.rec).map(d.dailyOf);
    if (vals.length < 21) continue;
    const asc = [...vals].sort((a, b) => a - b);
    const kS = asc.indexOf(x) + 1;
    const kL = asc.length - asc.lastIndexOf(x);
    const short = kS < kL;
    const k = short ? kS : kL;
    if (!best || k < best.k) best = { day, k, short, vals, x, pos: (kS - 1) / Math.max(1, asc.length - 1) };
  }
  if (!best) return [];
  const who = d.day ? d.noun : d.byDate ? t("ins.rank.who", { date: md(best.day) }) : d.dayWord(best.day);
  const lo = Math.min(...best.vals);
  const hi = Math.max(...best.vals);
  const med = median(best.vals);
  const end = best.k <= 5;
  if (!end && (best.pos < 0.3 || best.pos > 0.7)) return [];
  let headline: string;
  let short: string;
  let ctx: string;
  let sctx: string;
  if (end) {
    const side = best.short ? "less" : "more";
    const limit = { dur: tot(best.short ? lo : hi) };
    headline = best.k === 1 ? t(`ins.rank.top.${side}`, { who }) : tn(`ins.rank.few.${side}`, best.k - 1, { who });
    short = t(`ins.rank.short.${side}`);
    ctx = t(`ins.rank.limit.${side}`, limit);
    sctx = t(`ins.rank.limit.${side}.short`, limit);
  } else {
    headline = t("ins.rank.mid", { who });
    short = t("ins.rank.mid.short");
    ctx = t("ins.rank.typical", { dur: tot(med) });
    sctx = tot(med);
  }
  return [{
    id: "day_rank", family: "rank", group: 3, key: `r3:${best.day}:${best.k}`, mark: "calendar",
    headline, context: ctx, short: { headline: short, context: sctx },
    tip: [t("ins.rank.tip.day", { day: dateText("date.mdNumW", best.day), dur: tot(best.x) }), tn("ins.rank.tip", best.vals.length, { dur: tot(med) })],
    w: d.day ? 0.6 : 0.4, strength: end ? 0.7 + (5 - best.k) * 0.1 : 0.3, sig: end,
  }];
}

const MILESTONES = [100, 250, 500, 1000, 2000, 3000, 5000];
/** R4 cumulative milestones crossed inside the period: an app's hours, or this year passing last year's total. */
function rMilestone(c: InsightCtx, d: D): Cand[] {
  const { r, x } = c;
  const out: Cand[] = [];
  // window in which a crossing counts
  const wStart = d.liveDay ? sd(r.today, -6) : r.start;
  const wEnd = r.refDay;
  const when = (day: string) => (!d.day ? d.dayIn(day) : day === r.today ? t("period.in.today") : day === d.y1 ? t("period.in.yesterday") : dayDiff(r.today, day) < 7 ? dateText("date.onWd", day) : t("period.in.day", dateParams(day)));
  // year total vs last year (Nov–Dec only)
  const Y = Number(r.refDay.slice(0, 4));
  const mon = Number(r.refDay.slice(5, 7));
  if (mon >= 11) {
    const daysPrev = daysBetween(`${Y - 1}-01-01`, `${Y - 1}-12-31`);
    const prevTot = sum(daysPrev.map(d.dailyOf));
    const prevRec = daysPrev.filter(d.rec).length;
    if (prevRec >= 100 && prevTot > 0) {
      let acc = 0;
      let cross = "";
      for (const day of daysBetween(`${Y}-01-01`, r.refDay)) {
        acc += d.dailyOf(day);
        if (!cross && acc >= prevTot) cross = day;
      }
      const ph = Math.round(prevTot / H);
      const p = { y: Y, date: md(r.refDay), dur: durShort(acc), prev: durShort(prevTot) };
      if (cross && cross >= wStart && cross <= wEnd) {
        const n = Math.round(acc / H);
        out.push({
          id: "year_total", family: "milestone", group: 3, key: `r4y:${Y}`, mark: "trophy",
          headline: tn("ins.year", n), context: tn("ins.year.passed", ph, { when: when(cross) }),
          short: { headline: tn("ins.year.short", n), context: t("ins.year.passed.short", { when: when(cross) }) },
          tip: [t("ins.year.tip", p)],
          w: 0.8, strength: 1, sig: true,
        });
      } else if (!cross) {
        const gap = prevTot - acc;
        const dayMean = mean(d.baseDays.map(d.dailyOf));
        if (gap > 0 && dayMean > 0 && gap < 3 * dayMean) {
          out.push({
            id: "year_total", family: "milestone", group: 3, key: `r4y:${Y}:near`, mark: "trophy",
            headline: cap(t("ins.year.near", { amt: amt(gap) })), context: tn("ins.year.last", ph),
            short: { headline: cap(t("ins.year.near.short", { amt: amt(gap) })), context: t("ins.year.last.short", { n: ph }) },
            tip: [t("ins.year.near.tip", { ...p, gap: durShort(gap) })],
            w: 0.5, strength: 0.6, sig: false,
          });
        }
      }
    }
  }
  // app hours
  const periodOf = (id: number) => (d.cmp.mode === "roll" ? (d.cmp.cur.get(id) ?? 0) * d.cmp.curDays.length : d.periodSec.get(id) ?? 0);
  const cands = new Map<number, App>();
  for (const a of c.b.apps.slice(0, 15)) cands.set(a.app.id, a.app);
  for (const n of x.young) cands.set(n.app.id, n.app);
  const firstOf = new Map(x.young.map((n) => [n.app.id, n.firstSeen]));
  for (const [id, app] of cands) {
    const end = x.cum.get(id) ?? 0;
    const start = end - periodOf(id);
    const age = d.ageOf(id);
    const ms = age != null ? [10, 20, 50, ...MILESTONES] : MILESTONES;
    ms.forEach((m, k) => {
      if (!(start < m * H && m * H <= end)) return;
      const f = firstOf.get(id);
      out.push({
        id: "milestone", family: "milestone", group: 3, key: `r4:${id}:${m}`, subject: appSubject(app), mark: appSubject(app),
        headline: tn("ins.sum", m, { name: nm(app) }), context: f ? t("ins.sum.since", { date: md(f) }) : "",
        short: { headline: tn("ins.sum.short", m, { name: nm(app) }), context: f ? t("ins.since", { date: md(f) }) : "" },
        tip: [t("ins.sum.tip", { dur: durShort(end) })],
        to: `/app/${id}`, w: 0.8, strength: 0.5 + 0.1 * k, sig: true,
      });
    });
  }
  return out;
}

const TEMPLATES: ((c: InsightCtx, d: D) => Cand[])[] = [g1, g2, g3, g4, g5, g6, g8, g9, gRoll, aMovers, aYoung, aNew, aComeback, aDropped, aHour, aSite, rStreak, rAppHigh, rRank, rMilestone];
/** display order inside group 1: the day's story, not the score */
const G1_ORDER = ["total_vs_base", "longest_run", "start_end_shift", "late_night", "rest_gap", "yesterday_recap", "concentration", "first_app"];

// ------------------------------------------------------------------ novelty (live periods only)
const SEEN_KEY = "tai.ov.seen.v1";
type Seen = Record<string, string[]>;
function readSeen(): Seen {
  try {
    return JSON.parse(localStorage.getItem(SEEN_KEY) ?? "{}") as Seen;
  } catch {
    return {};
  }
}
export function markShown(list: Insight[], today: string) {
  const s = readSeen();
  for (const i of list) {
    if (i.pin) continue;
    const ds = s[i.key] ?? [];
    if (!ds.includes(today)) s[i.key] = [...ds, today].slice(-4);
  }
  for (const k of Object.keys(s)) if (!s[k].some((d) => d >= sd(today, -7))) delete s[k];
  try {
    localStorage.setItem(SEEN_KEY, JSON.stringify(s));
  } catch {
    /* ignore */
  }
}

// ------------------------------------------------------------------ selection (§9.1.4)
function select(all: Insight[], n: number, morning: boolean): Insight[] {
  const maxG: Record<Group, number> = { 1: morning ? Math.min(3, Math.ceil(0.4 * n)) : Math.ceil(0.4 * n), 2: Math.ceil(0.45 * n), 3: n };
  const out: Insight[] = [];
  const cnt: Record<Group, number> = { 1: 0, 2: 0, 3: 0 };
  const fam = new Map<Family, number>();
  const subj = new Map<string, Group[]>();
  const famMax = (f: Family) => (f === "riser" || f === "faller" ? 2 : 1);
  const can = (i: Insight, relax = false) => {
    if (out.length >= n || out.includes(i)) return false;
    if (!relax && cnt[i.group] >= maxG[i.group]) return false;
    if (morning && i.group === 1 && cnt[1] >= 3) return false;
    // the two pinned totals (today, the last week) are different families of facts
    if (!i.pin && (fam.get(i.family) ?? 0) >= famMax(i.family)) return false;
    if (i.subject.kind !== "none") {
      const gs = subj.get(`${i.subject.kind}:${i.subject.id}`) ?? [];
      // one row per subject; 小纪录 may add a second one for a subject shown elsewhere
      if (gs.length && !(i.group === 3 && gs.length === 1 && gs[0] !== 3)) return false;
    }
    return true;
  };
  const add = (i: Insight) => {
    out.push(i);
    cnt[i.group]++;
    if (!i.pin) fam.set(i.family, (fam.get(i.family) ?? 0) + 1);
    if (i.subject.kind !== "none") {
      const k = `${i.subject.kind}:${i.subject.id}`;
      subj.set(k, [...(subj.get(k) ?? []), i.group]);
    }
  };
  const rank = (a: Insight, b: Insight) => (a.tier === b.tier ? b.score - a.score : a.tier === "sig" ? -1 : 1);
  const sorted = [...all].sort(rank);
  for (const i of sorted) if (i.pin && can(i)) add(i);
  for (const g of [1, 2, 3] as Group[]) if (!cnt[g]) {
    const best = sorted.find((i) => i.group === g && can(i));
    if (best) add(best);
  }
  for (const i of sorted) if (i.tier === "sig" && can(i)) add(i);
  for (const i of sorted) if (i.tier === "fb" && can(i)) add(i);
  for (const i of sorted) if (can(i, true)) add(i);
  return out;
}

// ------------------------------------------------------------------ entry
export function buildInsights(c: InsightCtx, limit: number): InsightResult {
  const d = derive(c);
  const { r } = c;
  const basis = d.day ? t("ins.vsYou") : !d.range ? t("ov.cats.vs.weeks") : d.nWin > 1 ? t("ov.cats.vs.spans") : tn("ov.cats.vs.prevDays", d.len);
  if (d.recordedAll < 7) return { groups: [], young: d.recordedAll, basis };
  const seen = r.live ? readSeen() : {};
  const y2 = sd(r.today, -2);
  let all: Insight[] = [];
  for (const template of TEMPLATES) {
    let rows: Cand[] = [];
    try {
      rows = template(c, d);
    } catch (e) {
      console.warn("insight template failed", template.name, e);
      logError(`insight ${template.name}`, e, "", "warn");
    }
    for (const cand of rows) {
      const ins = mk(cand);
      const ds = seen[ins.key];
      if (ds && ds.includes(d.y1) && ds.includes(y2)) ins.score *= 0.6;
      all.push(ins);
    }
  }
  // G5 and a late start tell one fact twice (§9.5.3): keep the start
  if (d.day && all.some((i) => i.id === "start_end_shift" && i.key.includes(":start:") && i.key.includes(r.anchor))) all = all.filter((i) => i.id !== "rest_gap");
  const out = select(all, Math.max(1, limit), d.morning);
  const labels: Record<Group, string> = { 1: d.day ? d.noun : d.pnoun, 2: d.cmp.mode === "roll" ? t("ins.group.roll") : t("common.apps"), 3: t("ins.group.records") };
  const rank = (a: Insight, b: Insight) => (a.pin !== b.pin ? (a.pin ? -1 : 1) : a.tier === b.tier ? b.score - a.score : a.tier === "sig" ? -1 : 1);
  const g1rank = (a: Insight, b: Insight) => G1_ORDER.indexOf(a.id) - G1_ORDER.indexOf(b.id);
  const groups = ([1, 2, 3] as Group[])
    .map((g) => ({ group: g, label: labels[g], rows: out.filter((i) => i.group === g).sort(g === 1 ? g1rank : rank) }))
    .filter((g) => g.rows.length > 0);
  return { groups, young: null, basis };
}
