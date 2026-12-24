// Shared data + geometry helpers for the 4 Apps-page chart cards (design 14 §3–§6, mock apps_rd4/fw/fgen.py).
// Everything is in seconds unless a name says minutes. Windows per period follow §7.4 (lib/catalog chartWindow).
import { onBeforeUnmount, ref, shallowRef, watch, type Ref } from "vue";
import type { Router } from "vue-router";
import { tn } from "../../i18n";
import { dateText } from "../../i18n/fmt";
import { api, dataGen, type App, type CatalogKind, type WebSite } from "../../lib/api";
import { displayName, siteName } from "../../lib/actions";
import { logError } from "../../lib/errlog";
import { periodIn, periodName, periodRef } from "../../lib/period";
import { categoryOf, state, webCategoryOf } from "../../lib/store";
import { isLiveRange, parseYmd, rangeOf, selToQuery, spanDays, today, ymd, type Sel } from "../../lib/time";

// ------------------------------------------------------------------ items

export interface Item {
  kind: CatalogKind;
  id: number;
  name: string;
  /** Short label for tight chart gutters (`Google Chrome` → `Chrome`); the tooltip shows `name`. */
  short: string;
  iconFile: string;
  /** Category colour (fallback for the icon colour). */
  cat: string;
}

export { shortName } from "../../lib/catalog";
import { shortName } from "../../lib/catalog";

export function appMeta(a: App): Item {
  const n = displayName(a);
  const name = n.length > 40 ? a.name : n;
  return { kind: "app", id: a.id, name, short: shortName(name), iconFile: a.iconFile, cat: categoryOf(a.categoryId).color };
}
export function siteMeta(s: WebSite): Item {
  const name = siteName(s);
  return { kind: "site", id: s.id, name, short: shortName(name), iconFile: s.iconFile, cat: webCategoryOf(s.categoryId).color };
}
export function metaOf(kind: CatalogKind, id: number, app?: App, site?: WebSite): Item {
  if (app) return appMeta(app);
  if (site) return siteMeta(site);
  return { kind, id, name: `#${id}`, short: `#${id}`, iconFile: "", cat: "" };
}

export interface Use { item: Item; seconds: number }

/** Items with time in [start, end], most first. Background apps / local sites dropped unless `showHidden`. Apps left
 *  out of statistics are kept: the 明细 charts do not follow 「统计里不算已忽略的应用」 (like 常一起用的 and the
 *  lifelines, which read unfiltered rows). */
export async function usageOf(kind: CatalogKind, start: string, end: string, showHidden: boolean): Promise<Use[]> {
  if (end < start) return [];
  if (kind === "app") {
    const rows = await api.appUsage(start, end, undefined, undefined, true);
    return rows.filter((u) => u.seconds > 0 && (showHidden || !u.background)).map((u) => ({ item: appMeta(u.app), seconds: u.seconds }));
  }
  const rows = await api.siteUsage(start, end);
  return rows
    .filter((u) => u.site.id !== 0 && u.seconds > 0 && (showHidden || !u.local))
    .map((u) => ({ item: siteMeta(u.site), seconds: u.seconds }));
}

// ------------------------------------------------------------------ period facts + wording

export interface PeriodFacts {
  /** Period start, yyyy-MM-dd. */
  start: string;
  /** min(period end, today). */
  end: string;
  live: boolean;
  /** Days from start to `end` (0 for a future period). */
  days: number;
  /** 今天 / 这天 / 本周 / 12/7 那周 / 这个月 / 11 月 / 今年 / 2025 年 / 这段时间. */
  word: string;
  /** The same inside a sentence. */
  within: string;
  /** 月 / 年 / 自定义 > 31 天: the charts use the period itself as their window (§7.4). */
  long: boolean;
}

export function periodFacts(sel: Sel): PeriodFacts {
  const r = rangeOf(sel.period, sel.anchor, sel.end);
  const t = today();
  const end = r.end > t ? t : r.end;
  const future = r.start > t;
  return {
    start: ymd(r.start),
    end: ymd(end),
    live: isLiveRange(r),
    days: future ? 0 : spanDays({ start: r.start, end }),
    word: periodName(periodRef(sel, "word")),
    within: periodIn(periodRef(sel, "word")),
    long: sel.period === "month" || sel.period === "year" || (sel.period === "custom" && spanDays(r) > 31),
  };
}

/** Name of the window: `近 30 天` or, when the window is the period, the period word (`11 月`). */
export const windowWord = (pf: PeriodFacts, days: number) => (pf.long ? pf.word : tn("period.lastDays", days));
/** The same inside a sentence. */
export const windowIn = (pf: PeriodFacts, days: number) => (pf.long ? pf.within : tn("period.in.lastDays", days));

export const dayDiff = (a: string, b: string) => Math.round((parseYmd(b).getTime() - parseYmd(a).getTime()) / 86400000);
export const mdText = (s: string) => dateText("date.mdNum", s);

// ------------------------------------------------------------------ navigation

/** Row / icon click → `/app/:id` or `/site/:id`, carrying the current period (`?p=day&d=2026-12-14`). */
export function openItem(router: Router, kind: CatalogKind, id: number, sel: Sel) {
  void router.push({ path: `/${kind}/${id}`, query: selToQuery(sel, "p", "week") });
}

// ------------------------------------------------------------------ text helpers (mock `tw`)

/** Rough text width: CJK = size, narrow glyphs 0.33·size, others 0.58·size. */
export function textW(s: string, size = 11): number {
  let w = 0;
  for (const ch of s) w += ch.codePointAt(0)! > 0x2e80 ? size : size * (" .,:;/|il1".includes(ch) ? 0.33 : 0.58);
  return w;
}
/** Cut `s` with an ellipsis so it fits `max` px at `size`. */
export function fitText(s: string, max: number, size = 11): string {
  if (textW(s, size) <= max) return s;
  const chars = [...s];
  while (chars.length > 1 && textW(chars.join("") + "…", size) > max) chars.pop();
  return chars.join("") + "…";
}

let uidN = 0;
export const uid = (p = "tc") => `${p}${++uidN}`;

// ------------------------------------------------------------------ loader

/** Loads when `key()` changes, when records were deleted or merged, and on the tracker tick while `live()` (once more
 *  after that has ended). Keeps the previous data while reloading. */
export function useChartData<T>(key: () => string, load: () => Promise<T>, live: () => boolean) {
  const data = shallowRef<T | null>(null) as Ref<T | null>;
  const loading = ref(false);
  const failed = ref(false);
  let ticket = 0;
  let dead = false;
  let loadedLive = false;
  async function run() {
    const s = ++ticket;
    const isLive = live();
    loading.value = true;
    try {
      const v = await load();
      if (s === ticket && !dead) {
        data.value = v;
        loadedLive = isLive;
        failed.value = false;
      }
    } catch (e) {
      if (s === ticket && !dead) {
        failed.value = true;
        console.warn("[apps chart]", e);
        logError("apps chart", e, "", "warn");
      }
    } finally {
      if (s === ticket && !dead) loading.value = false;
    }
  }
  watch(key, run, { immediate: true });
  watch(
    () => state.tick,
    () => {
      if (live() || loadedLive) void run();
    },
  );
  watch(dataGen, () => {
    const n = ticket;
    setTimeout(() => n === ticket && !dead && void run(), 200);
  });
  onBeforeUnmount(() => (dead = true));
  return { data, loading, failed, reload: run };
}
