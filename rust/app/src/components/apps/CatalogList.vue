<script setup lang="ts">
// ====================================================================================================================
// CatalogList — the list card of the 明细 page (design 14 §2, §13; mocks apps_rd4/final*.png).
// Left column, full height, grid area `t`. Holds the whole all-time catalogue; the period drives the period columns,
// the quick-scope counts and the row dimming.
// Views (§13):
//   feed   — scope 今日/这天用过… (the default) + sort 最近使用: rows grouped under clock-hour dividers
//            ("15:00 – 16:00 ──── 3 个应用 · 52m", plus a day header for multi-day periods). 应用 = apps used in that
//            hour (api.appHourCells); 网站 = the PAGES visited in that hour with their titles (insights.webHistory, paged).
//   table  — any other scope / sort; with 最近使用 the rows sit under last-used dividers (今天 · 昨天 · … · 11 月).
//
//   <CatalogList v-model:tab="tab" v-model:show-background="showBg" :sel="sel" :range="range" />
//
// Props
//   sel      : Sel            the page period (wording: 这天 / 本周 / 12/7 那周 / 11 月 …, headers, 比上期 words)
//   range    : CatalogRange   optional; default catalogRange(sel). Period + previous period + live cut hour + dataEnd.
//   syncUrl  : boolean        default true: tab/q/scope/cat/sort/dir live in the route query (§2.7, router.replace,
//                             other keys such as p/d/s/e are kept) and tab + sort are remembered in localStorage.
// Models
//   tab            : "apps" | "sites"   which catalogue is shown (the charts follow it)
//   showBackground : boolean            the ⋯ 显示后台程序 / 显示本机地址 switch of the CURRENT tab (charts follow the same
//                                       rule, §7.5). Stored per tab in localStorage `apps.prefs`; the list writes it on
//                                       mount and on every tab switch, the parent may also set it.
// Emits
//   changed  : []   categories / aliases / ignore list / data changed from this list (charts may want to reload).
//   stats    : {total, stale} | null   the current tab's visible count and its 很久没用 count (lifeline footer).
// Exposes
//   reload(), focusSearch()
// ====================================================================================================================
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, shallowRef, watch } from "vue";
import { onBeforeRouteLeave, useRoute, useRouter } from "vue-router";
import { t as tx, tn } from "../../i18n";
import { api, dataGen, type Spark } from "../../lib/api";
import { appListMenu, ignoreMany, selectionMenu, setSiteAppCategory, siteAppEntries, siteListMenu, toggleIgnoreSite, type ListMenuCtx } from "../../lib/actions";
import type { AppHourCell } from "../../lib/api";
import { NEW_CATEGORY, createCategory } from "../../lib/newCategory";
import { insights, type WebHistoryRow } from "../../lib/insights";
import {
  LS_KEYS,
  SPARK_BATCH,
  catOf,
  catalogRange,
  categoryCounts,
  clickSort,
  cmpHeader,
  durShort,
  hiddenCount,
  listStateToQuery,
  loadCatalog,
  loadPrefs,
  matchQuery,
  periodHeader,
  readListState,
  sameListQuery,
  saveColumns,
  saveListState,
  savePrefs,
  scopeCounts,
  scopeLabel,
  scopeTest,
  sortRows,
  tabKind,
  trendHeader,
  visibleItems,
  type CatalogItem,
  type CatalogPrefs,
  type CatalogRange,
  type CatalogTab,
  type ColumnKey,
  type ListState,
  type SortKey,
  type SortState,
} from "../../lib/catalog";
import { iconColor } from "../../lib/iconColor";
import { fail, state, toast } from "../../lib/store";
import { copyText, menu, openMenu } from "../../lib/ui";
import { periodIn, periodRef, vsPrev } from "../../lib/period";
import { addDays, dur, parseYmd, selToQuery, spanDays, today, ymd, type Sel } from "../../lib/time";
import Icon from "../Icon.vue";
import { Button, Skeleton } from "../ui";
import { openPopovers } from "../ui/dialogs";
import BatchBar from "./BatchBar.vue";
import CatalogRow, { type RowCtx } from "./CatalogRow.vue";
import CatalogToolbar from "./CatalogToolbar.vue";
import CatPicker from "./CatPicker.vue";
import FeedRow from "./FeedRow.vue";
import { ENTRY_H, entryId, feedSummary, groupByHour, hourOf, isRowEntry, matchPage, plainEntries, withBuckets, type Entry, type FeedIn, type RowEntry } from "./feed";
import { avatarName, pathOf } from "../web/webUtil";
import MoreMenu from "./MoreMenu.vue";
import ScopeTabs from "./ScopeTabs.vue";
import { catList, defaultColumns, layoutColumns, type CatLook, type LayoutKey } from "./listCols";
import { useWindowWidth } from "./useWindowWidth";

const props = withDefaults(defineProps<{ sel: Sel; range?: CatalogRange | null; syncUrl?: boolean }>(), { range: null, syncUrl: true });
const tabModel = defineModel<CatalogTab>("tab", { default: "apps" });
const showBackground = defineModel<boolean>("showBackground", { default: false });
const emit = defineEmits<{
  changed: [];
  /** the current tab's visible total (tab count, ignores 分类) and its 很久没用 count — for the lifeline footer */
  stats: [v: { total: number; stale: number } | null];
}>();

const route = useRoute();
const router = useRouter();
const ww = useWindowWidth();
const tier = computed<"narrow" | "mid" | "wide">(() => (ww.value >= 1800 ? "wide" : ww.value < 1200 ? "narrow" : "mid"));

// ------------------------------------------------------------------ list state (URL + localStorage, §2.7)
const ls = reactive<ListState>(readListState(props.syncUrl ? route.query : {}));
const kind = computed(() => tabKind(ls.tab));
/** "56 分钟前" stays fresh; also moves the live 比上期 cut hour forward (the range key changes once an hour). */
const now = ref(new Date());
const rng = computed<CatalogRange>(() => props.range ?? catalogRange(props.sel, now.value));

/** The route this list lives on: never touch another page's URL (e.g. while navigating to /app/:id). */
const ownPath = route.path;
watch(
  () => ({ ...ls }),
  (s) => {
    saveListState(s);
    if (props.syncUrl && route.path === ownPath) {
      const q = listStateToQuery(s, route.query as Record<string, unknown>);
      if (!sameListQuery(q, route.query as Record<string, unknown>)) router.replace({ query: q });
    }
  },
);
watch(
  () => route.query,
  (q) => {
    if (!props.syncUrl || route.path !== ownPath) return;
    if (sameListQuery(q as Record<string, unknown>, listStateToQuery(ls))) return;
    Object.assign(ls, readListState(q as Record<string, unknown>));
  },
);
// tab <-> v-model
tabModel.value = ls.tab;
watch(() => ls.tab, (t) => (tabModel.value = t));
watch(tabModel, (t) => t && t !== ls.tab && (ls.tab = t));

const sortState = computed<SortState>({
  get: () => ({ key: ls.sort, dir: ls.dir }),
  set: (v) => {
    ls.sort = v.key;
    ls.dir = v.dir;
  },
});

// ------------------------------------------------------------------ ⋯ prefs + columns (per tab)
const prefsBy = reactive<Record<CatalogTab, CatalogPrefs>>({ apps: loadPrefs("apps"), sites: loadPrefs("sites") });
const prefs = computed<CatalogPrefs>({
  get: () => prefsBy[ls.tab],
  set: (p) => {
    prefsBy[ls.tab] = p;
    savePrefs(ls.tab, p);
  },
});
showBackground.value = prefs.value.showHidden;
watch(() => prefs.value.showHidden, (v) => (showBackground.value = v));
watch(showBackground, (v) => v !== prefs.value.showHidden && (prefs.value = { ...prefs.value, showHidden: v }));

function storedColumns(tab: CatalogTab): ColumnKey[] | null {
  try {
    const raw = localStorage.getItem(tab === "apps" ? LS_KEYS.colsApps : LS_KEYS.colsSites);
    const v = raw ? JSON.parse(raw) : null;
    return Array.isArray(v) ? v : null;
  } catch {
    return null;
  }
}
const colsBy = reactive<Record<CatalogTab, ColumnKey[] | null>>({ apps: storedColumns("apps"), sites: storedColumns("sites") });
/** Stored choice, else the width tier's default (< 1800 base set, ≥ 1800 + 占比 · 第一次用 · 用过几天 · 常用时段). */
const chosen = computed<ColumnKey[]>({
  get: () => colsBy[ls.tab] ?? defaultColumns(tier.value === "wide"),
  set: (v) => {
    colsBy[ls.tab] = v;
    saveColumns(ls.tab, v);
  },
});
function resetColumns() {
  colsBy[ls.tab] = null;
  saveColumns(ls.tab, null);
}

// ------------------------------------------------------------------ data
const cache = new Map<string, CatalogItem[]>();
const CACHE_MAX = 6;
const rangeKey = (k: string, r: CatalogRange) => `${k}|${r.start}|${r.end}|${r.prevStart}|${r.prevEnd}|${r.prevCutHour ?? ""}`;
const data = shallowRef<Record<CatalogTab, CatalogItem[] | null>>({ apps: null, sites: null });
const loading = ref(false);
const failed = ref(false);
/** The rows were read while the period was still running. */
let loadedLive = false;
let seq = 0;

async function fetchTab(tab: CatalogTab, force: boolean): Promise<CatalogItem[]> {
  const r = rng.value;
  const key = rangeKey(tab, r);
  if (!force) {
    const hit = cache.get(key);
    if (hit) return hit;
  }
  const rows = await loadCatalog(tabKind(tab), r);
  cache.set(key, rows);
  // each visited period keeps a whole catalogue (8000+ site rows): keep only the last few
  while (cache.size > CACHE_MAX) cache.delete(cache.keys().next().value!);
  return rows;
}

/** `quiet`: a live refresh of the same period — keep the rows as they are (no dimming) until the new numbers arrive. */
async function load(force = false, quiet = false) {
  const my = ++seq;
  const tab = ls.tab;
  const other: CatalogTab = tab === "apps" ? "sites" : "apps";
  if (force) cache.clear();
  const key = rangeKey(tab, rng.value);
  const live = rng.value.live;
  if (!quiet && !cache.has(key)) loading.value = true;
  failed.value = false;
  try {
    const rows = await fetchTab(tab, false);
    if (my !== seq) return;
    data.value = { ...data.value, [tab]: rows };
    loadedLive = live;
    loading.value = false;
    // the other tab's count (tab label) in the background — the count does not depend on the period, so fetch it only
    // once (every DB query shares one connection: a needless site_catalog per period step queues everything behind it)
    if (data.value[other] !== null) return;
    const o = await fetchTab(other, false).catch(() => null);
    if (my !== seq || !o) return;
    data.value = { ...data.value, [other]: o };
  } catch (e) {
    if (my !== seq) return;
    loading.value = false;
    failed.value = true;
    fail(e);
  }
}
const reload = () => load(true);

let rangeTimer: ReturnType<typeof setTimeout> | undefined;
watch(
  () => rangeKey("", rng.value),
  (_k, old) => {
    // the live cut hour moving on (once an hour) is not a new period: keep the selection
    const span = (k: string) => k.split("|").slice(1, 3).join("|");
    if (old && span(old) === span(rangeKey("", rng.value))) {
      refreshSparks();
      load(false, true);
      return;
    }
    clearSelection();
    resetSparks();
    // dim the old rows at once; query after the period has settled (holding ← / → queues nothing)
    if (!cache.has(rangeKey(ls.tab, rng.value))) loading.value = true;
    clearTimeout(rangeTimer);
    rangeTimer = setTimeout(() => load(false), 120);
  },
);
watch(
  () => ls.tab,
  () => {
    clearSelection();
    kf.value = -1;
    closeCat();
    if (scroller.value) scroller.value.scrollTop = 0;
    load(false);
  },
);
// live period: re-query on the tracker's tick, and once more after it has ended (the time up to midnight)
watch(
  () => state.tick,
  () => {
    const last = !rng.value.live;
    if (last && !loadedLive) return;
    cache.clear();
    refreshSparks();
    load(false, true);
    if (feedMode.value) {
      if (ls.tab === "apps") loadCells(true);
      // pages: re-read the first page only at the top (no jump under the cursor)
      else if (scrollTop.value < 24) loadPages(true);
      else if (last) loadPages(true, pages.value.length);
    }
    // no tick comes for the tab / view that is not shown: it loads again when opened
    if (last && (!feedMode.value || ls.tab === "sites")) cellsFor.value = "";
    if (last && (!feedMode.value || ls.tab === "apps")) pagesFor.value = "";
  },
);
// records deleted or merged, here or elsewhere: the hours of past days change too
watch(dataGen, () => {
  cache.clear();
  cellCache.clear();
  const n = seq;
  setTimeout(() => {
    refreshSparks();
    if (n === seq) load(true, true);
    if (feedMode.value && ls.tab === "apps") loadCells(true);
    else cellsFor.value = "";
    if (feedMode.value && ls.tab === "sites") loadPages(true, pages.value.length);
    else pagesFor.value = "";
  }, 200);
});
// ignore list changed elsewhere (context menu, settings) → the ignored flags change
watch(
  () => JSON.stringify([state.config?.Behavior.IgnoreProcessList ?? [], state.config?.Behavior.IgnoreURLList ?? []]),
  () => {
    cache.clear();
    // both tabs' ignored flags may have changed
    data.value = { ...data.value, [ls.tab === "apps" ? "sites" : "apps"]: null };
    load(false);
  },
);

let clock: ReturnType<typeof setInterval> | undefined;
onMounted(() => {
  load(false);
  clock = setInterval(() => (now.value = new Date()), 60_000);
});

// ------------------------------------------------------------------ pipeline: visible → 分类 → scope → search → sort
const items = computed(() => data.value[ls.tab] ?? []);
const cats = computed<CatLook[]>(() => {
  void state.dark; // colours are theme-normalised
  return catList(kind.value);
});
const lookById = computed(() => new Map(cats.value.map((c) => [c.id, c])));
const known = computed(() => new Set(cats.value.filter((c) => c.id !== 0).map((c) => c.id)));
/** `catOf` gives a known id or 0, and `cats` has both. */
const lookOf = (it: CatalogItem) => lookById.value.get(catOf(it, known.value))!;
// a 分类 id this tab does not know (stale URL, the other tab's numbering) would show 未分类 and match nothing
watch(
  [known, () => ls.cat],
  () => {
    if (ls.cat !== null && ls.cat !== 0 && cats.value.length > 1 && !known.value.has(ls.cat)) ls.cat = null;
  },
  { immediate: true },
);
/** User click on 应用 | 网站: the two tabs number their categories separately, so the 分类 filter does not carry over.
 *  (Back navigation restores tab + cat together through the route watcher, which does not come through here.) */
function pickTab(t: CatalogTab) {
  if (t === ls.tab) return;
  ls.cat = null;
  ls.tab = t;
}

const base = computed(() => visibleItems(items.value, prefs.value));
const catCountMap = computed(() => new Map(categoryCounts(base.value, known.value)));
const byCat = computed(() => (ls.cat === null ? base.value : base.value.filter((r) => catOf(r, known.value) === ls.cat)));
const counts = computed(() => scopeCounts(byCat.value, rng.value.dataEnd));
const filtered = computed(() => {
  const test = scopeTest(ls.scope, rng.value.dataEnd);
  const q = ls.q.trim();
  return byCat.value.filter((r) => test(r) && (!q || matchQuery(r, q)));
});
const rows = computed(() => {
  const look = lookById.value;
  const kn = known.value;
  return sortRows(filtered.value, sortState.value, (r) => look.get(catOf(r, kn))!.name);
});
const filterOn = computed(() => !!ls.q.trim() || ls.scope !== "all" || ls.cat !== null);
const periodTotal = computed(() => base.value.reduce((s, r) => s + r.period, 0));
const hiddenN = computed(() => hiddenCount(items.value, prefs.value));
const hiddenTotal = computed(() => items.value.filter((r) => r.hidden).length);
const tabCounts = computed(() => ({
  apps: data.value.apps ? visibleItems(data.value.apps, prefsBy.apps).length : null,
  sites: data.value.sites ? visibleItems(data.value.sites, prefsBy.sites).length : null,
}));
watch(
  () => {
    if (!data.value[ls.tab]) return null;
    return { total: base.value.length, stale: scopeCounts(base.value, rng.value.dataEnd).stale };
  },
  (v) => emit("stats", v),
  { immediate: true, deep: true },
);
const noSites = computed(() => ls.tab === "sites" && !loading.value && !failed.value && data.value.sites !== null && data.value.sites.length === 0);

// ------------------------------------------------------------------ columns + geometry
const scroller = ref<HTMLElement>();
const boxW = ref(600);
const viewH = ref(600);
const scrollTop = ref(0);
let ro: ResizeObserver | undefined;
onMounted(() => {
  const el = scroller.value;
  if (!el) return;
  const measure = () => {
    boxW.value = el.clientWidth - 4; // padding-left 4 (the scrollbar takes the right margin)
    viewH.value = el.clientHeight;
  };
  measure();
  ro = new ResizeObserver(measure);
  ro.observe(el);
});
const layout = computed(() => layoutColumns(chosen.value, boxW.value, multiDay.value));
const has = (k: LayoutKey) => layout.value.cols.some((c) => c.key === k);

const HEAD_H = 28;
const OVERSCAN = 8;

// ------------------------------------------------------------------ 明细 feed (14 §13)
/** Default view: used-in-period scope + 最近使用 (newest first) → rows grouped by clock hour. */
const feedMode = computed(() => ls.scope === "used" && ls.sort === "last" && ls.dir === "desc");
/** Table sorted by 最近使用 (other scopes / oldest first): dividers by last-used bucket. */
const bucketMode = computed(() => !feedMode.value && ls.sort === "last");
const multiDay = computed(() => rng.value.start !== rng.value.end);
/** 日均 (#185): days of the period up to today; 0 = a single day, no average. */
const avgDays = computed(() =>
  multiDay.value ? Math.max(1, spanDays({ start: parseYmd(rng.value.start), end: parseYmd(rng.value.dataEnd) })) : 0,
);
/** A single-day feed — and a running week / month (it may hold one quiet day) — keeps going into the 6 days before
 *  the period (like a browser history: 今日 / 本周 never leave the list blank); those days sit under faint headers. */
const PRIOR_DAYS = 6;
const focusDay = computed(() => (rng.value.start === rng.value.end ? rng.value.start : ""));
const extendBack = computed(() => !!focusDay.value || (rng.value.live && props.sel.period !== "year"));
/** Feed span: period start (extended: 6 days earlier) .. min(period end, today); "" end = nothing recorded yet. */
const feedSpan = computed(() => {
  const end = rng.value.dataEnd < rng.value.start ? "" : rng.value.dataEnd;
  const start = extendBack.value && end ? ymd(addDays(parseYmd(rng.value.start), -PRIOR_DAYS)) : rng.value.start;
  return { start, end };
});
const feedKey = computed(() => `${feedSpan.value.start}|${feedSpan.value.end}`);
/** Search / 分类 on: page through the history in bigger steps (matches can be sparse). */
const narrowed = computed(() => !!ls.q.trim() || ls.cat !== null);

// 应用: (hour, app, seconds) cells of the whole span — small (a year ≈ 40k cells, < 100 ms). Finished spans are cached.
const cellCache = new Map<string, AppHourCell[]>();
const cells = shallowRef<AppHourCell[] | null>(null);
const cellsFor = ref("");
const cellsLoading = ref(false);
let cellSeq = 0;
async function loadCells(force = false) {
  const key = feedKey.value;
  const { start, end } = feedSpan.value;
  const my = ++cellSeq;
  const hit = force ? undefined : cellCache.get(key);
  if (hit || !end) {
    cells.value = hit ?? [];
    cellsFor.value = key;
    cellsLoading.value = false;
    return;
  }
  cellsLoading.value = true;
  const finished = end < ymd(today());
  try {
    const v = await api.appHourCells(start, end);
    if (my !== cellSeq) return;
    if (finished) cellCache.set(key, v);
    while (cellCache.size > 4) cellCache.delete(cellCache.keys().next().value!);
    cells.value = v;
    cellsFor.value = key;
  } catch (e) {
    if (my === cellSeq) fail(e);
  } finally {
    if (my === cellSeq) cellsLoading.value = false;
  }
}

// 网站: merged page visits (page × clock hour), newest first, paged like the history feed
const PAGE = 400;
const PAGE_NARROW = 2000;
const pages = shallowRef<WebHistoryRow[]>([]);
const pageTotal = ref(0);
const pagesFor = ref("");
const pagesLoading = ref(false);
let pageSeq = 0;
/** `limit`: first page size on a reset (back from a detail page: as many rows as were loaded when leaving). */
async function loadPages(reset: boolean, limit?: number) {
  const key = feedKey.value;
  const { start, end } = feedSpan.value;
  if (!reset && (pagesLoading.value || pagesFor.value !== key || pages.value.length >= pageTotal.value)) return;
  const my = reset ? ++pageSeq : pageSeq;
  if (!end) {
    pages.value = [];
    pageTotal.value = 0;
    pagesFor.value = key;
    pagesLoading.value = false;
    return;
  }
  pagesLoading.value = true;
  try {
    const size = Math.max(narrowed.value ? PAGE_NARROW : PAGE, reset ? (limit ?? 0) : 0);
    const page = await insights.webHistory(start, end, size, reset ? 0 : pages.value.length);
    if (my !== pageSeq) return;
    pageTotal.value = page.total;
    pages.value = reset ? page.rows : pages.value.concat(page.rows);
    pagesFor.value = key;
  } catch (e) {
    if (my === pageSeq) fail(e);
  } finally {
    if (my === pageSeq) pagesLoading.value = false;
  }
}

let feedTimer: ReturnType<typeof setTimeout> | undefined;
function ensureFeed() {
  if (!feedMode.value) return;
  if (ls.tab === "apps") {
    if (cellsFor.value !== feedKey.value) loadCells();
  } else if (pagesFor.value !== feedKey.value) loadPages(true, backPages());
}
// a new period settles first (holding ← / → queues nothing); tab / view switches load at once
watch(feedKey, () => {
  clearTimeout(feedTimer);
  feedTimer = setTimeout(ensureFeed, 120);
});
watch([feedMode, () => ls.tab], ensureFeed);
onMounted(ensureFeed);

const itemById = computed(() => new Map(items.value.map((r) => [r.id, r])));
// a selected app that was merged into another one is gone
watch(itemById, (m) => {
  const left = [...selected.value].filter((id) => m.has(id));
  if (left.length < selected.value.size) selected.value = new Set(left);
});
const groupOpt = computed(() => ({
  multiDay: multiDay.value,
  focusDay: focusDay.value || undefined,
  priorBefore: extendBack.value ? rng.value.start : undefined,
  focusWord: rng.value.live ? tx("period.in.today") : periodIn(periodRef(props.sel, "head")),
}));
const feedEntries = computed<Entry[]>(() => {
  if (!data.value[ls.tab]) return [];
  const q = ls.q.trim();
  const ok = new Set(byCat.value.map((r) => r.id));
  const byId = itemById.value;
  const list: FeedIn[] = [];
  if (ls.tab === "apps") {
    const okQ = q ? new Set(byCat.value.filter((r) => matchQuery(r, q)).map((r) => r.id)) : ok;
    for (const c of cells.value ?? []) {
      const it = byId.get(c.id);
      if (!it || !okQ.has(c.id)) continue;
      const hour = hourOf(c.hour);
      list.push({ hour, secs: c.seconds, uid: "a" + c.id, e: { k: "app", key: `a${hour}|${c.id}`, hour, item: it, secs: c.seconds } });
    }
    return groupByHour(list, { ...groupOpt.value, partialLast: false });
  }
  // one row per (hour, site, title): the same page title opened from several URLs in one hour is one line
  const ps = pages.value;
  const merged = new Map<string, FeedIn & { e: Extract<Entry, { k: "page" }> }>();
  for (let i = 0; i < ps.length; i++) {
    const p = ps[i];
    const it = byId.get(p.siteId) ?? null;
    // a page whose site is not in the catalogue only shows without a 分类 filter (or under 未分类)
    if (it ? !ok.has(it.id) : ls.cat !== null && ls.cat !== 0) continue;
    if (q && !matchPage(p, it, q)) continue;
    const hour = hourOf(p.logTime);
    const key = `p${hour}|${p.siteId || p.domain}|${pageTitle(p)}`;
    const m = merged.get(key);
    if (m) {
      m.secs += p.seconds;
      m.e.secs += p.seconds;
      if (!m.e.urls.includes(p.url)) m.e.urls.push(p.url);
      continue;
    }
    const f = { hour, secs: p.seconds, uid: key, e: { k: "page" as const, key, hour, page: p, item: it, secs: p.seconds, urls: [p.url] } };
    merged.set(key, f);
    list.push(f);
  }
  return groupByHour(list, { ...groupOpt.value, partialLast: ps.length < pageTotal.value });
});
/** The feed has nothing to show yet: first load, or (網站) the loaded pages matched nothing and more are coming. */
const feedWaiting = computed(() => {
  if (!feedMode.value) return false;
  if (!data.value[ls.tab]) return true;
  if (ls.tab === "apps") return cellsFor.value !== feedKey.value && !cells.value?.length;
  if (pagesFor.value !== feedKey.value) return !pages.value.length;
  return !feedEntries.value.length && pages.value.length < pageTotal.value;
});
const feedBusy = computed(() =>
  feedMode.value && (ls.tab === "apps" ? cellsFor.value !== feedKey.value : pagesFor.value !== feedKey.value),
);

// ------------------------------------------------------------------ entries: feed · table with dividers · plain table
const entries = computed<Entry[]>(() => {
  if (feedMode.value) return feedEntries.value;
  return bucketMode.value ? withBuckets(rows.value, now.value) : plainEntries(rows.value);
});
/** Offsets (px) of every entry, entry index of each row, row index of each entry (-1 = a divider). */
const geo = computed(() => {
  const es = entries.value;
  const off = new Array<number>(es.length + 1);
  off[0] = 0;
  const rowsAt: number[] = [];
  const rowOf = new Array<number>(es.length);
  for (let i = 0; i < es.length; i++) {
    off[i + 1] = off[i] + ENTRY_H[es[i].k];
    if (isRowEntry(es[i])) {
      rowOf[i] = rowsAt.length;
      rowsAt.push(i);
    } else rowOf[i] = -1;
  }
  return { off, rowsAt, rowOf };
});
/** Rows in display order (keyboard, shift-select). */
const rowList = computed<RowEntry[]>(() => geo.value.rowsAt.map((i) => entries.value[i] as RowEntry));
/** Distinct ids in view (an app shows under every hour it was used). */
const viewIds = computed(() => [...new Set(rowList.value.map(entryId).filter((id) => id > 0))]);
const headH = computed(() => (feedMode.value ? 0 : HEAD_H));
const bodyH = computed(() => geo.value.off[entries.value.length] ?? 0);
/** Largest entry index whose top is <= y. */
function indexAt(y: number): number {
  const o = geo.value.off;
  let lo = 0;
  let hi = Math.max(0, o.length - 2);
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (o[mid] <= y) lo = mid;
    else hi = mid - 1;
  }
  return lo;
}
const win = computed(() => {
  const n = entries.value.length;
  const top = Math.max(0, scrollTop.value - headH.value);
  const start = Math.max(0, indexAt(top) - OVERSCAN);
  const end = Math.min(n, indexAt(top + viewH.value) + 1 + OVERSCAN);
  return { start, end };
});
const slice = computed(() => entries.value.slice(win.value.start, win.value.end));
const atEnd = computed(() => scrollTop.value + viewH.value >= headH.value + bodyH.value - 2);
let raf = 0;
function onScroll() {
  if (raf) return;
  raf = requestAnimationFrame(() => {
    raf = 0;
    scrollTop.value = scroller.value?.scrollTop ?? 0;
    closeCat();
  });
}
watch(
  () => [ls.q, ls.scope, ls.cat, ls.sort, ls.dir],
  () => {
    if (scroller.value) scroller.value.scrollTop = 0;
    scrollTop.value = 0;
    kf.value = -1;
    openedKey.value = null;
  },
);
// 网站 feed: load the next history page near the bottom (or while filters leave the loaded pages empty)
watch(
  () => [feedMode.value, ls.tab, scrollTop.value, viewH.value, bodyH.value, pagesLoading.value, pagesFor.value] as const,
  () => {
    if (!feedMode.value || ls.tab !== "sites" || pagesLoading.value || pagesFor.value !== feedKey.value) return;
    if (pages.value.length >= pageTotal.value) return;
    if (bodyH.value - scrollTop.value - viewH.value < 600) loadPages(false);
  },
);
/** Thin sticky line of the feed: the day / hour at the viewport top + what is loaded. */
const ctxLine = computed(() => {
  const es = entries.value;
  let day = "";
  let hour = "";
  // at the very top the first header is in view already: name the period instead of repeating that header
  if (scrollTop.value < 2) return { day: periodHeader(props.sel), hour: "", meta: feedMeta.value };
  for (let i = Math.min(indexAt(scrollTop.value), es.length - 1); i >= 0; i--) {
    const e = es[i];
    if (!hour && e.k === "hour") {
      hour = e.label;
      if (!multiDay.value && !focusDay.value) break;
    }
    if (e.k === "day") {
      day = e.label;
      break;
    }
  }
  // single day: rows above the first faint day header are the selected day itself
  if (!day && !multiDay.value) day = periodHeader(props.sel);
  return { day, hour, meta: feedMeta.value };
});
/** Right side of the context line: what the period itself shows — "17 个网页 · 25m" / "20 个应用 · 11h" (rows in
 *  view, each clock hour capped at 60 m; not per scroll frame: a year holds ~40k rows). */
const feedMeta = computed(() => {
  const { n, secs } = feedSummary(feedEntries.value, rng.value.start, rng.value.dataEnd);
  const more = ls.tab === "sites" && pages.value.length < pageTotal.value && !extendBack.value;
  return countText(n, secs, more);
});
/** 3 个应用 · 52m; `more`: further pages are still to come, 400+ 个网页. */
function countText(n: number, secs: number, more = false): string {
  const count = tn(ls.tab === "apps" ? "common.nApps" : "common.nPages", more ? 2 : n, { n: more ? `${n}+` : n });
  return `${count} · ${dur(secs, true)}`;
}
const pageTitle = (p: WebHistoryRow) => p.title?.trim() || pathOf(p.url, p.domain);
/** Grey second text of a page row: the site (alias / domain), unless the title already says just that. */
function pageSub(p: WebHistoryRow): string {
  const sub = p.siteAlias || p.domain;
  const t = pageTitle(p).toLowerCase();
  return t === sub.toLowerCase() || t === p.domain.toLowerCase() || t === pathOf(p.url, p.domain).toLowerCase() ? "" : sub;
}

/** The period inside a sentence. */
const inPeriod = computed(() => periodIn(periodRef(props.sel, "word")));
/** The second part of a feed row's tooltip: its hour and, over several days, the 日均 of the app (or of the page's site). */
function hourTip(secs: number, it: CatalogItem | null, k: "apps.tip.avg" | "apps.tip.avgSite"): string {
  const hour = tx("apps.tip.hour", { dur: dur(secs) });
  return avgDays.value && it?.period ? `${hour}\n${tx(k, { period: inPeriod.value, dur: durShort(it.period / avgDays.value) })}` : hour;
}
function pageTip(e: Extract<Entry, { k: "page" }>): string {
  const urls = e.urls.slice(0, 6);
  if (e.urls.length > 6) urls.push(tx("apps.tip.urls", { n: e.urls.length }));
  return [pageTitle(e.page), ...urls, hourTip(e.secs, e.item, "apps.tip.avgSite")].join("\n");
}

const headers = computed<Record<LayoutKey, string>>(() => ({
  cb: "",
  name: tx(ls.tab === "apps" ? "common.app" : "common.site"),
  cat: tx("common.category"),
  last: tx("list.sort.last"),
  t: periodHeader(props.sel),
  cmp: cmpHeader(props.sel),
  ever: tx("apps.col.ever"),
  share: tx("common.share"),
  first: tx("list.sort.first"),
  nd: tx("list.sort.nd"),
  pr: tx("apps.col.pr"),
  tr: trendHeader(props.sel),
  chev: "",
}));
const cmpFull = computed(() => vsPrev(props.sel));
const moreLabels = computed(() => ({ t: periodHeader(props.sel), cmp: cmpFull.value, tr: trendHeader(props.sel) }));
function headClick(k: SortKey | undefined) {
  if (k) sortState.value = clickSort(sortState.value, k);
}
const isActiveHead = (key: LayoutKey, s?: SortKey) => !!s && s === ls.sort && key !== "share";

const rowCtx = computed<RowCtx>(() => ({
  sel: props.sel,
  periodStart: rng.value.start,
  periodTotal: periodTotal.value,
  avgDays: avgDays.value,
  now: now.value,
  showSub: chosen.value.includes("sub"),
}));

// ------------------------------------------------------------------ icon colours (bars / strip): icon colour or neutral ink
const colors = reactive(new Map<string, string>());
const pendingColor = new Set<string>();
function colorOf(file: string): string {
  if (!file) return "var(--chart-ink)";
  const c = colors.get(file);
  if (c) return c;
  if (!pendingColor.has(file)) {
    pendingColor.add(file);
    iconColor(file).then(
      (hex) => colors.set(file, hex ?? "var(--chart-ink)"),
      () => colors.set(file, "var(--chart-ink)"),
    );
  }
  return "var(--chart-ink)";
}

// ------------------------------------------------------------------ sparks (lazy, visible rows only, §7.2)
const sparks = shallowRef(new Map<number, Spark>());
const sparkKey = computed(() => `${kind.value}|${rng.value.dataEnd}`);
let sparkFor = "";
const sparkPending = new Set<number>();
let sparkTimer: ReturnType<typeof setTimeout> | undefined;
/** ids whose spark was loaded for the current generation (a live refresh keeps the old bars until new ones arrive). */
const sparkFresh = new Set<number>();
/** Drop loaded sparks (range / tab change) and load the visible rows again. */
function resetSparks() {
  sparks.value = new Map();
  sparkFresh.clear();
  sparkPending.clear();
  sparkGen++;
  queueSparks();
}
/** Live tick: keep the bars on screen, reload them in place. */
function refreshSparks() {
  sparkFresh.clear();
  sparkPending.clear();
  sparkGen++;
  queueSparks();
}
let sparkGen = 0;
watch(sparkKey, resetSparks);
function queueSparks() {
  clearTimeout(sparkTimer);
  sparkTimer = setTimeout(loadVisibleSparks, 90);
}
async function loadVisibleSparks() {
  if (!has("tr") && !has("pr")) return;
  const key = sparkKey.value;
  const gen = sparkGen;
  if (key !== sparkFor) {
    sparkFor = key;
    sparkPending.clear();
    sparkFresh.clear();
  }
  const k = kind.value;
  const end = rng.value.dataEnd;
  const need = sliceIds.value.filter((id) => !sparkFresh.has(id) && !sparkPending.has(id));
  if (!need.length) return;
  need.forEach((id) => sparkPending.add(id));
  for (let i = 0; i < need.length; i += SPARK_BATCH) {
    const batch = need.slice(i, i + SPARK_BATCH);
    try {
      const got = await api.catalogSparks(k, batch, end);
      if (sparkKey.value !== key || sparkGen !== gen) return;
      const m = new Map(sparks.value);
      for (const s of got) m.set(s.id, s);
      batch.forEach((id) => sparkFresh.add(id));
      sparks.value = m;
    } catch {
      batch.forEach((id) => sparkPending.delete(id));
    }
  }
}
const sliceIds = computed(() => slice.value.flatMap((e) => (e.k === "row" ? [e.item.id] : [])));
watch(() => [sliceIds.value.join(","), has("tr") || has("pr")], queueSparks);

// ------------------------------------------------------------------ selection + keyboard (§2.6)
const selected = ref(new Set<number>());
/** Shift-click anchor, kept as an id: search / scope / 分类 / sort change the row indexes. */
const anchorId = ref<number | null>(null);
const kf = ref(-1);
const focused = ref(false);
/** Focus ring only while navigating with the keyboard (a mouse click does not draw it). */
const kbd = ref(false);
function clearSelection() {
  if (selected.value.size) selected.value = new Set();
  anchorId.value = null;
}
function toggleRow(i: number, e?: MouseEvent) {
  const list = rowList.value;
  const r = list[i];
  if (!r) return;
  const id = entryId(r);
  if (!id) return;
  const s = new Set(selected.value);
  const a = anchorId.value === null ? -1 : list.findIndex((x) => entryId(x) === anchorId.value);
  if (e?.shiftKey && a >= 0) {
    const [lo, hi] = a < i ? [a, i] : [i, a];
    for (let j = lo; j <= hi; j++) {
      const x = entryId(list[j]);
      if (x) s.add(x);
    }
  } else {
    if (s.has(id)) s.delete(id);
    else s.add(id);
    anchorId.value = id;
  }
  selected.value = s;
  kf.value = i;
  scroller.value?.focus({ preventScroll: true });
}
const selInView = computed(() => viewIds.value.filter((id) => selected.value.has(id)).length);
const allSel = computed(() => viewIds.value.length > 0 && selInView.value === viewIds.value.length);
function headBox() {
  if (allSel.value) clearSelection();
  else selected.value = new Set([...selected.value, ...viewIds.value]);
}

function detailPath(r: CatalogItem) {
  return { path: `/${r.kind === "app" ? "app" : "site"}/${r.id}`, query: selToQuery(props.sel, "p", "week") };
}
function openRow(r: CatalogItem) {
  router.push(detailPath(r));
}
/** A page row opens its site's detail page (the browser when the page has no site). */
function openPage(p: WebHistoryRow) {
  if (p.siteId) router.push({ path: `/site/${p.siteId}`, query: selToQuery(props.sel, "p", "week") });
  else api.openUrl(p.url).catch(fail);
}
function openEntry(e: RowEntry) {
  openedKey.value = e.key;
  if (e.k === "page") openPage(e.page);
  else openRow(e.item);
}
/** The row last opened (click / Enter): keeps a ring after coming back from its detail page. */
const openedKey = ref<string | null>(null);

function ensureVisible(i: number) {
  const el = scroller.value;
  const p = geo.value.rowsAt[i];
  if (!el || p === undefined) return;
  const h = ENTRY_H[entries.value[p].k];
  const top = headH.value + geo.value.off[p];
  if (top - headH.value < el.scrollTop) el.scrollTop = top - headH.value;
  else if (top + h + 26 > el.scrollTop + el.clientHeight) el.scrollTop = top + h + 26 - el.clientHeight;
}
function onKey(e: KeyboardEvent) {
  if (e.target !== scroller.value) return;
  kbd.value = true;
  const n = rowList.value.length;
  switch (e.key) {
    case "ArrowDown":
    case "ArrowUp": {
      e.preventDefault();
      if (!n) return;
      const d = e.key === "ArrowDown" ? 1 : -1;
      kf.value = kf.value < 0 ? (d > 0 ? 0 : n - 1) : Math.max(0, Math.min(n - 1, kf.value + d));
      ensureVisible(kf.value);
      return;
    }
    case "Home":
    case "End":
      e.preventDefault();
      if (!n) return;
      kf.value = e.key === "Home" ? 0 : n - 1;
      ensureVisible(kf.value);
      return;
    case "Enter":
      if (kf.value >= 0 && rowList.value[kf.value]) {
        e.preventDefault();
        openEntry(rowList.value[kf.value]);
      }
      return;
    case " ":
      if (kf.value >= 0) {
        e.preventDefault();
        toggleRow(kf.value);
      }
      return;
    case "Escape":
      if (selected.value.size) {
        e.preventDefault();
        e.stopPropagation();
        clearSelection();
      }
      return;
  }
}

// ------------------------------------------------------------------ category changes
const busy = ref(false);
/** Assign `catId` to `ids`; NEW_CATEGORY opens 新建分类 first and assigns the new one (#160). False when nothing was
 *  assigned (cancelled / failed). */
async function setCategory(ids: number[], catId: number): Promise<boolean> {
  if (!ids.length) return false;
  if (catId === NEW_CATEGORY) {
    const id = await createCategory(kind.value === "app" ? "app" : "web");
    if (id === null) return false;
    catId = id;
  }
  busy.value = true;
  try {
    if (kind.value === "app") await api.setAppCategory(ids, catId);
    else await api.setSiteCategory(ids, catId);
    const set = new Set(ids);
    const tab = ls.tab;
    const patch = (r: CatalogItem): CatalogItem =>
      set.has(r.id)
        ? { ...r, categoryId: catId, app: r.app ? { ...r.app, categoryId: catId } : r.app, site: r.site ? { ...r.site, categoryId: catId } : r.site }
        : r;
    const next = (data.value[tab] ?? []).map(patch);
    data.value = { ...data.value, [tab]: next };
    for (const [k, v] of cache) if (k.startsWith(tab + "|")) cache.set(k, v.map(patch));
    const cat = lookById.value.get(catId)?.name ?? tx("cat.uncategorized");
    toast(ids.length > 1 ? tx("apps.movedMany", { n: ids.length, cat }) : tx("apps.moved", { cat }));
    emit("changed");
    return true;
  } catch (e) {
    fail(e);
    return false;
  } finally {
    busy.value = false;
  }
}
async function batchCategory(catId: number) {
  if (await setCategory([...selected.value], catId)) clearSelection();
}
/** 网站 tab: the app categories a website can be counted in (#400). */
const appCats = computed<CatLook[]>(() => {
  void state.dark;
  return kind.value === "site" ? catList("app").filter((c) => c.id !== 0) : [];
});
const appCatOf = (siteId: number) => state.siteAppCats.get(siteId) ?? 0;
async function countIn(ids: number[], catId: number): Promise<boolean> {
  busy.value = true;
  const ok = await setSiteAppCategory(ids, catId);
  busy.value = false;
  if (ok) emit("changed");
  return ok;
}
async function batchAppCategory(catId: number) {
  if (await countIn([...selected.value], catId)) clearSelection();
}
async function batchIgnore() {
  const chosenRows = items.value.filter((r) => selected.value.has(r.id));
  if (!chosenRows.length) return;
  const ok = await ignoreMany(kind.value, chosenRows.map((r) => r.name), chosenRows.map((r) => r.key));
  if (!ok) return;
  clearSelection();
  emit("changed");
  await reload();
}

// inline 分类 dropdown (one at a time)
const catPop = ref<{ id: number; key: string; left: number; top: number } | null>(null);
const catPanel = ref<HTMLElement>();
async function openCat(r: CatalogItem, el: HTMLElement, key = r.kind + r.id) {
  if (catPop.value?.key === key) return closeCat();
  const b = el.getBoundingClientRect();
  catPop.value = { id: r.id, key, left: -9999, top: -9999 };
  await nextTick();
  const p = catPanel.value?.getBoundingClientRect();
  if (!p || catPop.value?.key !== key) return;
  const under = b.bottom + 4;
  const top = under + p.height > window.innerHeight - 6 ? Math.max(6, b.top - 4 - p.height) : under;
  catPop.value = { id: r.id, key, left: Math.max(6, Math.min(b.left - 4, window.innerWidth - p.width - 6)), top };
}
function closeCat() {
  catPop.value = null;
}
const catMe = Symbol();
watch(catPop, (p) => (p ? openPopovers.add(catMe) : openPopovers.delete(catMe)));
function onDocDown(e: PointerEvent) {
  if (catPop.value && !catPanel.value?.contains(e.target as Node)) {
    const cell = (e.target as HTMLElement).closest?.(".c.cat, .frow .cat");
    if (!cell) closeCat();
  }
}
function onDocKey(e: KeyboardEvent) {
  if (e.key === "Escape" && catPop.value) {
    e.stopPropagation();
    closeCat();
  }
}
onMounted(() => {
  window.addEventListener("pointerdown", onDocDown, true);
  window.addEventListener("keydown", onDocKey, true);
  window.addEventListener("resize", closeCat);
});
onBeforeUnmount(() => {
  openPopovers.delete(catMe);
  window.removeEventListener("pointerdown", onDocDown, true);
  window.removeEventListener("keydown", onDocKey, true);
  window.removeEventListener("resize", closeCat);
  ro?.disconnect();
  clearInterval(clock);
  clearTimeout(sparkTimer);
  clearTimeout(rangeTimer);
  clearTimeout(feedTimer);
  if (raf) cancelAnimationFrame(raf);
});

// ------------------------------------------------------------------ back from a detail page: same scroll position
const SCROLL_KEY = "apps.scroll:";
interface BackState { y: number; pages: number; opened: string | null }
function readBack(): BackState | null {
  try {
    const v = JSON.parse(sessionStorage.getItem(SCROLL_KEY + route.fullPath) ?? "null");
    return v && typeof v === "object" ? (v as BackState) : null;
  } catch {
    return null;
  }
}
const back0 = readBack();
/** Back from a detail page: load as many history rows as were there (deep scroll positions survive). */
const backPages = () => (back0 && !restored ? back0.pages : undefined);
onBeforeRouteLeave((_to, from) => {
  try {
    const st: BackState = { y: scroller.value?.scrollTop ?? 0, pages: pages.value.length, opened: openedKey.value };
    sessionStorage.setItem(SCROLL_KEY + from.fullPath, JSON.stringify(st));
  } catch {
    /* not remembered */
  }
});
let restored = false;
// back from a detail page: restore once the rows (catalogue + feed data, all the pages loaded before) are there
watch(
  () =>
    entries.value.length > 0 &&
    !feedWaiting.value &&
    (!feedMode.value || ls.tab !== "sites" || (pagesFor.value === feedKey.value && !pagesLoading.value)),
  (ready) => ready && restoreScroll(),
);
function restoreScroll() {
  if (restored) return;
  restored = true;
  try {
    sessionStorage.removeItem(SCROLL_KEY + route.fullPath);
  } catch {
    /* ignore */
  }
  if (!back0) return;
  if (back0.opened && entries.value.some((e) => e.key === back0.opened)) openedKey.value = back0.opened;
  const y = back0.y;
  if (!(y > 0)) return;
  nextTick(() => {
    const el = scroller.value;
    if (!el) return;
    el.scrollTop = y;
    scrollTop.value = el.scrollTop;
  });
}
const catPopItem = computed(() => (catPop.value ? items.value.find((r) => r.id === catPop.value!.id) : undefined));
async function pickInline(id: number | null) {
  const r = catPopItem.value;
  closeCat();
  if (r && id !== null && id !== catOf(r, known.value)) await setCategory([r.id], id);
}
async function pickInlineApp(id: number) {
  const r = catPopItem.value;
  closeCat();
  if (r && id !== appCatOf(r.id)) await countIn([r.id], id);
}

// ------------------------------------------------------------------ right-click (§2.6)
/** The row whose context menu is open keeps its hover look (the menu acts on it). */
const ctxKey = ref<string | null>(null);
watch(menu, (v, o) => {
  if (!v && o) ctxKey.value = null;
});
const ctxOpenKey = computed(() => (menu.value ? ctxKey.value : null));
function onMenu(e: MouseEvent, en: RowEntry, i: number) {
  kf.value = i;
  ctxKey.value = en.key;
  const id = entryId(en);
  const pickCats = cats.value.map((c) => ({ id: c.id, name: c.name }));
  if (id && selected.value.has(id) && selected.value.size > 1) {
    const ids = [...selected.value];
    const more = kind.value === "site" ? siteAppEntries(e, ids, () => (clearSelection(), emit("changed"))) : [];
    selectionMenu(e, ids.length, pickCats, (cid) => void setCategory(ids, cid).then((ok) => ok && clearSelection()), () => void batchIgnore(), more);
    return;
  }
  if (en.k === "page") return pageMenu(e, en.page, en.item, pickCats);
  const r = en.item;
  const ctx: ListMenuCtx = {
    open: () => openRow(r),
    categories: pickCats,
    current: catOf(r, known.value),
    setCategory: async (cid) => void (await setCategory([r.id], cid)),
    after: () => {
      emit("changed");
      reload();
    },
  };
  if (r.app) appListMenu(e, r.app, ctx).catch(fail);
  else if (r.site) siteListMenu(e, r.site, ctx).catch(fail);
}
/** Page row (14 §13): 打开网页 · 复制网址 · 复制标题 · ─ · 查看网站 · 改分类 › · 算进应用分类 › · 忽略这个网站. */
function pageMenu(ev: MouseEvent, p: WebHistoryRow, it: CatalogItem | null, pickCats: { id: number; name: string }[]) {
  const at = { clientX: ev.clientX, clientY: ev.clientY } as MouseEvent;
  const site = it?.site;
  const ig = !!it?.ignored;
  const cur = it ? catOf(it, known.value) : null;
  openMenu(ev, [
    { label: tx("apps.page.open"), icon: "external", run: () => api.openUrl(p.url).catch(fail) },
    { label: tx("apps.page.copyUrl"), icon: "copy", run: () => copyText(p.url).then(() => toast(tx("common.copied")), fail) },
    { label: tx("apps.page.copyTitle"), icon: "copy", disabled: !p.title, run: () => copyText(p.title).then(() => toast(tx("common.copied")), fail) },
    "-",
    { label: tx("apps.page.site"), icon: "chart", disabled: !p.siteId, run: () => openPage(p) },
    {
      label: tx("menu.list.category"),
      icon: "tag",
      shortcut: "›",
      disabled: !it,
      run: () =>
        openMenu(at, [
          ...pickCats.map((c) => ({ label: c.name, checked: c.id === cur, run: () => it && void setCategory([it.id], c.id) })),
          "-",
          { label: tx("menu.newCategory"), icon: "plus", run: () => it && void setCategory([it.id], NEW_CATEGORY) },
        ]),
    },
    ...siteAppEntries(ev, it ? [it.id] : [], () => emit("changed")),
    {
      label: tx(ig ? "menu.unignore" : "menu.list.ignoreSite"),
      icon: ig ? "eye" : "eyeoff",
      disabled: !site,
      run: async () => {
        if (!site) return;
        await toggleIgnoreSite(site, !ig);
        emit("changed");
        reload();
      },
    },
  ]);
}

/** Empty view → 看全部: clear search + 分类 and show every item. */
function resetFilters() {
  ls.q = "";
  ls.scope = "all";
  ls.cat = null;
}
/** BatchBar's 符合 N 个: shown when anything narrows the list (the default scope counts as a filter too). */
const filterCount = computed(() => (filterOn.value ? viewIds.value.length : null));

const toolbar = ref<InstanceType<typeof CatalogToolbar>>();
defineExpose({ reload, focusSearch: () => toolbar.value?.focusSearch() });
</script>

<template>
  <section class="clist" :class="{ dark: state.dark }" :aria-label="tx('apps.list')">
    <CatalogToolbar
      ref="toolbar"
      :tab="ls.tab"
      v-model:q="ls.q"
      v-model:cat="ls.cat"
      v-model:sort="sortState"
      :counts="tabCounts"
      :cats="cats"
      :cat-counts="catCountMap"
      :all-count="base.length"
      :sel="sel"
      :tier="tier"
      @update:tab="pickTab"
    >
      <template #more>
        <MoreMenu v-model:columns="chosen" v-model:prefs="prefs" :tab="ls.tab" :labels="moreLabels" :hidden-total="hiddenTotal" @reset="resetColumns" />
      </template>
    </CatalogToolbar>
    <ScopeTabs v-model="ls.scope" :used-label="scopeLabel(sel)" :used="counts.used" :stale="counts.stale" :loading="loading" />

    <div class="tb2">
      <div v-if="feedMode" class="ctx" aria-hidden="true">
        <span v-if="ctxLine.day" class="cd">{{ ctxLine.day }}</span>
        <span v-if="ctxLine.hour" class="ch tnum">{{ ctxLine.hour }}</span>
        <span class="sp" />
        <span class="cm tnum">{{ ctxLine.meta }}</span>
      </div>
      <div
        ref="scroller"
        class="scr"
        :class="{ feed: feedMode }"
        tabindex="0"
        role="grid"
        :aria-rowcount="rowList.length"
        @scroll.passive="onScroll"
        @keydown="onKey"
        @focus="focused = true"
        @pointerdown="kbd = false"
        @blur="focused = false"
      >
        <div v-if="!feedMode" class="th" role="row" :style="{ gridTemplateColumns: layout.gtc }">
          <template v-for="c in layout.cols" :key="c.key">
            <div v-if="c.key === 'cb'" class="h cb" role="columnheader">
              <button
                type="button"
                class="box"
                :class="{ on: selected.size > 0, idle: selected.size === 0 }"
                :title="tx(allSel ? 'apps.selectNone' : 'apps.selectAll')"
                :aria-label="tx(allSel ? 'apps.selectNone' : 'apps.selectAll')"
                @click="headBox"
              >
                <Icon v-if="allSel" name="check" :size="10" :stroke="2.6" />
                <Icon v-else-if="selected.size > 0" name="minus" :size="10" :stroke="2.8" />
              </button>
            </div>
            <div
              v-else
              class="h"
              role="columnheader"
              :class="[`a-${c.align}`, c.key, { act: isActiveHead(c.key, c.sort), sortable: !!c.sort }]"
              :aria-sort="isActiveHead(c.key, c.sort) ? (ls.dir === 'asc' ? 'ascending' : 'descending') : undefined"
              :title="c.key === 'cmp' && headers.cmp !== cmpFull ? cmpFull : undefined"
              @click="headClick(c.sort)"
            >
              <span class="ht">{{ headers[c.key] }}</span>
              <svg v-if="isActiveHead(c.key, c.sort)" width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" aria-hidden="true">
                <path :d="ls.dir === 'desc' ? 'M12 5v14M6 13l6 6 6-6' : 'M12 19V5M6 11l6-6 6 6'" />
              </svg>
            </div>
          </template>
        </div>

        <div v-if="(loading && !items.length) || feedWaiting" class="sk">
          <div v-for="i in 14" :key="i" class="skr"><Skeleton :width="16" :height="16" :radius="4" /><Skeleton :width="90 + ((i * 37) % 80)" :height="10" /><span class="sp" /><Skeleton :width="60" :height="10" /></div>
        </div>
        <div v-else-if="failed && !items.length" class="empty">
          <span>{{ tx("apps.failed") }}</span>
          <button type="button" class="lnk" @click="reload">{{ tx("common.retry") }}</button>
        </div>
        <div v-else-if="noSites" class="empty">
          <span>{{ tx("apps.noSites") }}</span>
          <Button size="sm" @click="router.push('/settings#web')">{{ tx("apps.toSettings") }}</Button>
        </div>
        <div v-else-if="!entries.length" class="empty">
          <span v-if="feedMode && !ls.q.trim() && ls.cat === null">{{ tx(`apps.empty.${kind}`, { period: inPeriod }) }}</span>
          <span v-else>{{ tx(`apps.noMatch.${kind}`) }}</span>
          <button v-if="filterOn" type="button" class="lnk" @click="resetFilters">{{ tx("apps.showAll") }}</button>
        </div>
        <div v-else class="vbody" :class="{ busy: loading || feedBusy }" :style="{ height: bodyH + 'px' }">
          <div class="vwin" :style="{ transform: `translateY(${geo.off[win.start]}px)` }">
            <template v-for="(e, j) in slice" :key="e.key">
              <div v-if="e.k === 'note'" class="g-note">{{ e.label }}</div>
              <div v-else-if="e.k === 'day'" class="g-day" :class="{ prior: e.prior }">
                <span class="dl">{{ e.label }}</span>
                <span class="dm tnum">{{ countText(e.n, e.secs) }}</span>
              </div>
              <div v-else-if="e.k === 'hour'" class="g-hr">
                <span class="hl tnum">{{ e.label }}</span>
                <span class="hm tnum">{{ countText(e.n, e.secs, e.partial) }}</span>
              </div>
              <div v-else-if="e.k === 'bucket'" class="g-hr bk">
                <span class="hl">{{ e.label }}</span>
                <span class="hm tnum">{{ tn(`apps.nItems.${kind}`, e.n) }}</span>
              </div>
              <CatalogRow
                v-else-if="e.k === 'row'"
                :item="e.item"
                :cols="layout.cols"
                :gtc="layout.gtc"
                :name-w="layout.nameW"
                :ctx="rowCtx"
                :look="lookOf(e.item)"
                :color="colorOf(e.item.iconFile)"
                :spark="sparks.get(e.item.id)"
                :selected="selected.has(e.item.id)"
                :sel-mode="selected.size > 0"
                :focused="(focused && kbd && kf === geo.rowOf[win.start + j]) || openedKey === e.key"
                :cat-open="catPop?.key === e.key"
                :ctx-open="ctxOpenKey === e.key"
                @open="openEntry(e)"
                @toggle="toggleRow(geo.rowOf[win.start + j], $event)"
                @menu="onMenu($event, e, geo.rowOf[win.start + j])"
                @cat="openCat(e.item, $event, e.key)"
              />
              <FeedRow
                v-else-if="e.k === 'app'"
                :icon="e.item.iconFile"
                :icon-name="e.item.name"
                :title="e.item.name"
                :sub="e.item.sub"
                :look="lookOf(e.item)"
                :secs="e.secs"
                :tip="`${e.item.name} · ${e.item.key}\n${hourTip(e.secs, e.item, 'apps.tip.avg')}`"
                :selected="selected.has(e.item.id)"
                :sel-mode="selected.size > 0"
                :focused="(focused && kbd && kf === geo.rowOf[win.start + j]) || openedKey === e.key"
                :cat-open="catPop?.key === e.key"
                :ctx-open="ctxOpenKey === e.key"
                :muted="e.item.ignored"
                @open="openEntry(e)"
                @toggle="toggleRow(geo.rowOf[win.start + j], $event)"
                @menu="onMenu($event, e, geo.rowOf[win.start + j])"
                @cat="openCat(e.item, $event, e.key)"
              />
              <FeedRow
                v-else-if="e.k === 'page'"
                :icon="e.page.iconFile"
                :icon-name="avatarName(e.page.domain)"
                :globe="!e.page.iconFile"
                :title="pageTitle(e.page)"
                :sub="pageSub(e.page)"
                :secs="e.secs"
                :tip="pageTip(e)"
                :selected="!!e.page.siteId && selected.has(e.page.siteId)"
                :sel-mode="selected.size > 0"
                :focused="(focused && kbd && kf === geo.rowOf[win.start + j]) || openedKey === e.key"
                :ctx-open="ctxOpenKey === e.key"
                :muted="!!e.item?.ignored"
                @open="openEntry(e)"
                @toggle="toggleRow(geo.rowOf[win.start + j], $event)"
                @menu="onMenu($event, e, geo.rowOf[win.start + j])"
              />
            </template>
          </div>
        </div>
        <div v-if="feedMode && ls.tab === 'sites' && pagesLoading && pages.length" class="more">{{ tx("apps.loadingMore") }}</div>
      </div>
      <div v-show="!atEnd && entries.length > 0" class="fade" />
    </div>

    <BatchBar
      v-if="selected.size > 0"
      :count="selected.size"
      :cats="cats"
      :matched="filterCount"
      :app-cats="appCats"
      :app-none="[...selected].some((id) => appCatOf(id) > 0)"
      :busy="busy"
      @set-category="batchCategory"
      @set-app-category="batchAppCategory"
      @ignore="batchIgnore"
      @clear="clearSelection"
    />
    <div v-else class="lfoot">
      <span v-if="hiddenN > 0">{{ tn(`apps.hidden.${kind}`, hiddenN) }}</span>
      <span class="sp" />
      <span class="hint">{{ tx("apps.hint") }}</span>
    </div>

    <Teleport to="body">
      <div v-if="catPop && catPopItem" ref="catPanel" class="catpop" :style="{ left: catPop.left + 'px', top: catPop.top + 'px' }">
        <CatPicker
          :cats="cats"
          :current="catOf(catPopItem, known)"
          check
          create
          :app-cats="appCats"
          :app-current="appCatOf(catPopItem.id)"
          :app-none="appCatOf(catPopItem.id) > 0"
          @pick="pickInline"
          @pick-app="pickInlineApp"
        />
      </div>
    </Teleport>
  </section>
</template>

<style scoped>
.clist {
  grid-area: t;
  position: relative;
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  background: var(--card);
  border: 1px solid var(--card-border);
  border-radius: var(--card-radius, 8px);
  box-shadow: var(--shadow-card);
  font-size: 12px;
  /* list-only colours (mock final.png): orange for 多 / 倍 / 新来的, a warm tint for selected rows */
  --cmp-up: var(--skin-cmp-up, #c2410c);
  --row-sel: var(--skin-row-sel, #fff4ed);
}
.clist.dark {
  --cmp-up: var(--skin-cmp-up, #fb923c);
  --row-sel: var(--skin-row-sel, #2a1a10);
}
.tb2 {
  position: relative;
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}
.scr {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overflow-x: hidden;
  padding-left: 4px;
  outline: none;
  overscroll-behavior: contain;
}
.scr::-webkit-scrollbar {
  width: 4px;
}
.scr::-webkit-scrollbar-track {
  margin-top: 28px; /* the thumb runs below the sticky header */
}
.scr.feed::-webkit-scrollbar-track {
  margin-top: 0;
}
/* 明细 feed (14 §13): sticky context line + day / hour dividers like the old 网站 history feed */
.ctx {
  flex: none;
  display: flex;
  align-items: center;
  gap: 8px;
  height: 24px;
  padding: 0 16px 0 12px;
  font-size: 11px;
  color: var(--muted-foreground);
  border-top: 1px solid var(--border-soft);
  border-bottom: 1px solid var(--border-soft);
  white-space: nowrap;
  overflow: hidden;
}
.ctx .cd {
  font-weight: 600;
  color: var(--foreground);
}
.ctx .ch {
  color: var(--foreground);
}
.ctx .cm {
  overflow: hidden;
  text-overflow: ellipsis;
}
.g-day {
  display: flex;
  align-items: flex-end;
  gap: 8px;
  height: 30px;
  padding: 0 8px 4px;
  font-size: 12px;
  white-space: nowrap;
}
.g-day .dl {
  font-weight: 600;
}
/* a day before the selected single day: quieter, with a hairline above (the list goes on like a history) */
.g-day.prior {
  color: var(--muted-foreground);
  border-top: 1px dashed var(--border);
  margin-top: 0;
}
.g-day.prior .dl {
  color: var(--muted-foreground);
}
.g-note {
  display: flex;
  align-items: center;
  height: 28px;
  padding: 0 8px;
  font-size: 11.5px;
  color: var(--muted-foreground);
  white-space: nowrap;
}
.g-day .dm {
  margin-left: auto;
  font-size: 11px;
  color: var(--muted-foreground);
}
.g-hr {
  display: flex;
  align-items: center;
  gap: 8px;
  height: 24px;
  padding: 0 8px;
  font-size: 11px;
  color: var(--muted-foreground);
  white-space: nowrap;
}
.g-hr.bk {
  height: 26px;
  padding-top: 2px;
}
.g-hr .hl {
  font-weight: 600;
}
.g-hr::after {
  content: "";
  order: 1;
  flex: 1;
  height: 1px;
  background: var(--border-soft);
}
.g-hr .hm {
  order: 2;
}
.more {
  padding: 4px 8px;
  font-size: 11px;
  color: var(--muted-foreground);
  text-align: center;
}
.scr::-webkit-scrollbar-thumb {
  background-color: var(--input-strong);
  border-radius: 2px;
}
.scr::-webkit-scrollbar-thumb:hover {
  background-color: var(--muted-foreground);
}
.th {
  position: sticky;
  top: 0;
  z-index: 2;
  display: grid;
  align-items: center;
  column-gap: 6px;
  height: 28px;
  padding: 0 8px;
  background: var(--card);
  border-top: 1px solid var(--border-soft);
  border-bottom: 1px solid var(--border);
  font-size: 11px;
  color: var(--muted-foreground);
  white-space: nowrap;
}
.h {
  display: flex;
  align-items: center;
  gap: 3px;
  min-width: 0;
  overflow: hidden;
}
.h.sortable {
  cursor: pointer;
}
.h.sortable:hover {
  color: var(--foreground);
}
.h.a-r {
  justify-content: flex-end;
}
.h.cmp {
  padding-left: 6px;
}
.h.tr,
.h.pr {
  padding-left: 14px;
}
.ht {
  overflow: hidden;
  text-overflow: ellipsis;
}
.h.act {
  color: var(--foreground);
  font-weight: 600;
}
.h.cb {
  display: grid;
  place-items: center;
  overflow: visible;
}
.box {
  display: grid;
  place-items: center;
  width: 14px;
  height: 14px;
  border-radius: min(4px, 35%); /* never as round as a radio button */
  box-shadow: inset 0 0 0 1px var(--subtle-foreground);
  color: var(--btn-primary-foreground);
  cursor: pointer;
}
.box.idle {
  opacity: 0.6;
}
.box.idle:hover {
  opacity: 1;
}
.box.on {
  background: var(--btn-primary);
  box-shadow: none;
}
.vbody {
  position: relative;
  transition: opacity 0.15s;
}
/* the rows still hold the previous period while the new one loads */
.vbody.busy {
  opacity: 0.45;
}
.vwin {
  position: absolute;
  left: 0;
  right: 0;
  top: 0;
  will-change: transform;
}
.fade {
  position: absolute;
  left: 0;
  right: 4px;
  bottom: 0;
  height: 26px;
  pointer-events: none;
  background: linear-gradient(to bottom, color-mix(in oklab, var(--card) 0%, transparent), var(--card));
}
.sk {
  padding: 4px 8px;
}
.skr {
  display: flex;
  align-items: center;
  gap: 8px;
  height: 30px;
  padding: 0 8px 0 30px;
}
.sp {
  flex: 1;
}
.empty {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 10px;
  height: 120px;
  color: var(--muted-foreground);
  font-size: 12px;
  white-space: nowrap;
}
.lnk {
  color: var(--foreground);
  text-decoration: underline;
  text-underline-offset: 3px;
  text-decoration-color: color-mix(in oklab, var(--foreground) 40%, transparent);
  cursor: pointer;
}
.lfoot {
  height: 30px;
  flex: none;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 0 12px;
  margin: 0 4px;
  font-size: 11.5px;
  color: var(--muted-foreground);
  border-top: 1px solid var(--border-soft);
  white-space: nowrap;
  overflow: hidden;
}
.hint {
  color: var(--subtle-foreground);
  overflow: hidden;
  text-overflow: ellipsis;
}
.catpop {
  position: fixed;
  z-index: var(--z-popover);
  padding: 4px;
  border-radius: var(--radius-lg);
  background: var(--popover);
  border: 1px solid var(--border);
  box-shadow: var(--shadow-pop);
}
</style>
