<script setup lang="ts">
// 分类 — design 16 (owner 2026-12-21 "直接做19"; mocks tai_tools/cat_rd2/combo, final shots tai_tools/cat_final/main_*.png).
//   top bar : "分类 · 本周 · 12/14–12/20" in #tb-title (hidden < 1200), PeriodNav 日/周/月/年/自定义 in #tb-period
//   layout  : left column WL (420 / < 1200: 330) = 分类列表 (height from the ledger fit, layout.ts) over 未分类 · 先归大头;
//             right 2 × 2 = 时间花在哪几类 (55 %) | 近 13 个月 ; 分类大事记 | 每天用得最多的是哪类 (equal halves).
//             Row 1 = 50.7 % of the usable height. No page scroll; every card sizes its drawing from its own box.
// URL state: kind=app|site, p / d | s / e (period). Moves (drag & drop, 移到…, 一键移到) go through lib/categories
// moveTo and show the undo toast (lib/store toastUndo) over the 未分类 card; everything reloads after a move.
import { computed, onMounted, ref, shallowRef, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import { t } from "../i18n";
import { api, dataGen, type UncHint } from "../lib/api";
import {
  catInfos,
  catOfId,
  catWords,
  fallbackRange,
  groupCatalog,
  isLowData,
  itemLink,
  knownCats,
  loadCatItems,
  loadCatPage,
  statsItems,
  loadShareMonths,
  moveTo,
  undoMove,
  type CatPage,
  type CatalogKind,
  type ShareMonth,
} from "../lib/categories";
import { catalogRange } from "../lib/catalog";
import { appMenu, siteMenu } from "../lib/actions";
import { hideTip } from "../lib/charts";
import { fail, loadCategories, state, toast, toastUndo } from "../lib/store";
import { confirmDeleteCategory } from "../lib/deleteCategory";
import { sameSelQuery, selFromQuery, selToQuery, ymd, type Period, type Sel } from "../lib/time";
import CategoryEditor from "../components/CategoryEditor.vue";
import PeriodNav from "../components/PeriodNav.vue";
import { Skeleton } from "../components/ui";
import CatLedger from "../components/categories/CatLedger.vue";
import CatUncCard from "../components/categories/CatUncCard.vue";
import CatMekko, { type MekkoFallback } from "../components/categories/CatMekko.vue";
import CatShareTrend from "../components/categories/CatShareTrend.vue";
import CatEvents from "../components/categories/CatEvents.vue";
import CatDayHeat from "../components/categories/CatDayHeat.vue";
import type { DragMembers } from "../components/categories/draw";
import { GAP, ledgerFit, mainGeom } from "../components/categories/layout";
import { useWindowWidth } from "../components/apps/useWindowWidth";
import { useSize } from "../components/overview/useSize";

const route = useRoute();
const router = useRouter();
const myPath = route.path;

// ------------------------------------------------------------------ URL state (kind, p / d | s / e)
const PERIODS: Period[] = ["day", "week", "month", "year", "custom"];
const readSel = () => selFromQuery(route.query, "p", PERIODS, "week");
const init = readSel();
const period = ref<Period>(init.period);
const anchor = ref<Date>(init.anchor);
const endD = ref<Date | null>(init.end);
const sel = computed<Sel>(() => ({ period: period.value, anchor: anchor.value, end: period.value === "custom" ? endD.value : null }));
const kind = ref<CatalogKind>(route.query.kind === "site" ? "site" : "app");

function writeQuery() {
  if (route.path !== myPath) return;
  const q = selToQuery(sel.value, "p", "week", route.query);
  if (kind.value === "site") q.kind = "site";
  else delete q.kind;
  if (sameSelQuery(q, route.query, "p") && (q.kind ?? "") === ((route.query.kind as string) ?? "")) return;
  router.replace({ query: q });
}
watch([sel, kind], writeQuery);
watch(
  () => [route.query.p, route.query.d, route.query.s, route.query.e, route.query.kind],
  () => {
    if (route.path !== myPath) return;
    const q = readSel();
    if (q.period !== period.value) period.value = q.period;
    if (ymd(q.anchor) !== ymd(anchor.value)) anchor.value = q.anchor;
    const e = q.end ? ymd(q.end) : null;
    if (e !== (endD.value ? ymd(endD.value) : null)) endD.value = q.end;
    const k: CatalogKind = route.query.kind === "site" ? "site" : "app";
    if (k !== kind.value) kind.value = k;
  },
);
const W = computed(() => catWords(sel.value));

// ------------------------------------------------------------------ data
const page = shallowRef<CatPage | null>(null);
const hints = shallowRef<UncHint[] | null>(null);
const months = shallowRef<ShareMonth[] | null>(null);
const fallback = shallowRef<MekkoFallback | null>(null);
const busy = ref(false);
const heatTick = ref(0);
let seq = 0;
let lastLoad = 0;
/** The page was read while its period was still running. */
let loadedLive = false;
async function load(withHints = true) {
  const my = ++seq;
  lastLoad = Date.now();
  busy.value = true;
  const k = kind.value;
  const s = sel.value;
  try {
    if (!state.categories.length && !state.webCategories.length) await loadCategories();
    const pP = loadCatPage(k, s);
    const mP = loadShareMonths(k, s);
    const hP = withHints || !hints.value ? api.uncategorizedHints(k, ymd(new Date())) : Promise.resolve(hints.value);
    const p = await pP;
    if (my !== seq) return;
    page.value = p;
    loadedLive = p.range.live;
    const [m, h] = await Promise.all([mP, hP]);
    if (my !== seq) return;
    months.value = m;
    hints.value = h;
    // 数据太少 (§4): the last 30 days for the mekko's right side
    if (isLowData(s, p.period)) {
      const r = fallbackRange(p.range);
      const items = statsItems((await loadCatItems(k, r)).items);
      if (my !== seq) return;
      const rows = groupCatalog(k, items, p.timeline);
      const days = await recordedDays(k, r.start, r.end);
      if (my !== seq) return;
      fallback.value = { rows, total: rows.reduce((a, x) => a + x.period, 0), days };
    } else fallback.value = null;
  } catch (e) {
    if (my === seq) fail(e);
  } finally {
    if (my === seq) busy.value = false;
  }
}
/** recorded days in [s, e] (any category time > 0), from the daily category series */
async function recordedDays(k: CatalogKind, s: string, e: string): Promise<number> {
  const days = k === "app" ? await api.categorySeries("day", s, e) : await api.webCategorySeries(s, e);
  return days.filter((b) => b.values.some(([, v]) => v > 0)).length;
}
watch([kind, sel], () => {
  hideTip();
  hints.value = null;
  void load(true);
});
// tracker minute: reload only a live period (once more after it has ended), at most once a minute (like AppDetail);
// the heat follows it
watch(
  () => state.tick,
  () => {
    if (!(catalogRange(sel.value).live || loadedLive) || Date.now() - lastLoad < 60_000) return;
    heatTick.value++;
    void load(false);
  },
);
// 「统计里不算已忽略的应用」 or the ignore list changed: the totals change
watch(
  () => JSON.stringify([state.config?.General.HideIgnoredInStats, state.config?.Behavior.IgnoreProcessList]),
  () => void load(false),
);
// Records deleted or moved by something that does not reload this page itself (撤销 clicked after coming back here)
watch(dataGen, () => {
  const n = seq;
  setTimeout(() => {
    if (n !== seq) return;
    heatTick.value++;
    void load(true);
  }, 200);
});
onMounted(() => void load(true));

// ------------------------------------------------------------------ layout
const root = ref<HTMLElement>();
const { w: pw, h: ph } = useSize(root);
const ww = useWindowWidth();
const narrow = computed(() => ww.value < 1200);
const geom = computed(() => mainGeom(pw.value, ph.value, narrow.value));
const usedCats = computed(() => (page.value?.rows ?? []).filter((r) => r.id !== 0 && r.period > 0).length);
const idleCats = computed(() => (page.value?.rows ?? []).filter((r) => r.id !== 0 && r.period <= 0).length);
const fit = computed(() => ledgerFit(geom.value, usedCats.value, idleCats.value));
/** right 2 × 2: columns a | b | c with mek = a + b, trd = c, events = a, heat = b + c (16 §1) */
const gridStyle = computed(() => {
  const g = geom.value;
  const b = Math.max(0, g.C1 - g.S1 - GAP);
  return {
    gridTemplateColumns: `${g.S1}px ${b}px minmax(0, 1fr)`,
    gridTemplateRows: `${g.R1}px minmax(0, 1fr)`,
  };
});
const counts = computed(() => ({ app: state.categories.length, site: state.webCategories.length }));

// ------------------------------------------------------------------ navigation
const periodQuery = () => selToQuery(sel.value, "p", "week");
function openCat(id: number) {
  hideTip();
  router.push({ path: `/categories/${kind.value}/${id}`, query: periodQuery() });
}
function openItem(id: number) {
  hideTip();
  router.push(itemLink(kind.value, id, periodQuery()));
}
function openItemMonth(p: { id: number; month: string }) {
  hideTip();
  router.push(itemLink(kind.value, p.id, { p: "month", d: `${p.month}-01` }));
}
function openDay(day: string) {
  hideTip();
  router.push({ path: "/apps", query: { p: "day", d: day, tab: kind.value === "app" ? "apps" : "sites" } });
}
async function itemMenu(p: { ev: MouseEvent; id: number }) {
  const it = page.value?.items.find((i) => i.id === p.id);
  const h = hints.value?.find((x) => x.id === p.id);
  if (kind.value === "app") {
    const a = it?.app ?? h?.app;
    if (a) await appMenu(p.ev, a, router, () => void load(true));
  } else {
    const s = it?.site ?? h?.site;
    if (s) await siteMenu(p.ev, s, router, () => void load(true));
  }
}

// ------------------------------------------------------------------ moves (+ undo)
const uncBox = ref<HTMLElement>();
function rawCat(id: number): number {
  return page.value?.items.find((i) => i.id === id)?.categoryId ?? 0;
}
async function move(ids: number[], to: number, label: string) {
  if (!ids.length) return;
  const k = kind.value;
  const known = knownCats(k);
  const target = catOfId(to, known);
  const name = target ? (catInfos(k).find((c) => c.id === target)?.name ?? "") : t("cat.uncategorized");
  try {
    const rec = await moveTo(k, ids, target, rawCat);
    const b = uncBox.value?.getBoundingClientRect();
    toastUndo(
      t("cats.moved", { name: label, cat: name }),
      async () => {
        await undoMove(k, rec);
        toast(t("common.undone"));
        heatTick.value++;
        await load(true);
      },
      b ? { left: b.left, bottom: b.bottom, width: b.width } : undefined,
    );
    heatTick.value++;
    await load(true);
  } catch (e) {
    fail(e);
  }
}
function onDrop(p: { to: number; drag: DragMembers }) {
  void move(p.drag.ids, p.to, p.drag.name);
}

// ------------------------------------------------------------------ edit / delete / create
const editing = ref<{ id: number | null } | null>(null);
const editValue = computed(() => {
  const e = editing.value;
  if (!e || e.id === null) return null;
  return (kind.value === "app" ? state.categories : state.webCategories).find((c) => c.id === e.id) ?? null;
});
async function onEditorClose(saved: boolean) {
  editing.value = null;
  if (saved) {
    await loadCategories();
    // 现在归类 may have moved some
    heatTick.value++;
    await load(true);
  }
}
async function removeCat(id: number) {
  const row = page.value?.rows.find((r) => r.id === id);
  if (!row) return;
  const name = row.info.name;
  try {
    if (!(await confirmDeleteCategory(kind.value, id, name))) return;
    if (kind.value === "app") await api.deleteCategory(id);
    else await api.deleteWebCategory(id);
    await loadCategories();
    toast(t("cats.deleted", { name }));
    await load(true);
  } catch (e) {
    fail(e);
  }
}

// ------------------------------------------------------------------ top bar
const tbTitle = computed(() => t("cats.title", { period: W.value.tag }));
</script>

<template>
  <div ref="root" class="cat-root">
    <Teleport to="#tb-title" defer>
      <span class="tb-t" :title="tbTitle">{{ tbTitle }}</span>
    </Teleport>
    <Teleport to="#tb-period" defer>
      <PeriodNav v-model:period="period" v-model:anchor="anchor" v-model:end="endD" :periods="PERIODS" hotkeys size="sm" />
    </Teleport>

    <div v-if="pw > 0" class="cg" :class="{ narrow }">
      <div class="lcol" :style="{ width: geom.WL + 'px' }">
      <div class="cell led" :style="{ height: fit.LH + 'px' }">
        <CatLedger
          v-if="page"
          v-model:kind="kind"
          :sel="sel"
          :page="page"
          :fit="fit"
          :narrow="narrow"
          :counts="counts"
          @open="openCat"
          @create="editing = { id: null }"
          @edit="editing = { id: $event }"
          @remove="removeCat"
          @drop="onDrop"
        />
        <Skeleton v-else class="sk" :radius="8" />
      </div>
      <div ref="uncBox" class="cell unc">
        <CatUncCard
          v-if="page"
          :kind="page.kind"
          :sel="sel"
          :page="page"
          :hints="hints"
          :narrow="narrow"
          @move="move($event.ids, $event.to, $event.label)"
          @open="openItem"
          @item-menu="itemMenu"
        />
        <Skeleton v-else class="sk" :radius="8" />
      </div>
      </div>
      <div class="rgrid" :style="gridStyle">
      <div class="cell mek">
        <CatMekko
          v-if="page"
          :kind="page.kind"
          :sel="sel"
          :page="page"
          :fallback="fallback"
          :low="isLowData(sel, page.period)"
          @open-cat="openCat"
          @open-item="openItem"
        />
        <Skeleton v-else class="sk" :radius="8" />
      </div>
      <div class="cell trd">
        <CatShareTrend v-if="page" :kind="page.kind" :sel="sel" :months="months" :page="page" @open-cat="openCat" @open-item="openItem" />
        <Skeleton v-else class="sk" :radius="8" />
      </div>
      <div class="cell evt">
        <CatEvents v-if="page" :kind="page.kind" :page="page" @open-cat="openCat" @open-item="openItemMonth" />
        <Skeleton v-else class="sk" :radius="8" />
      </div>
      <div class="cell hm">
        <CatDayHeat :kind="kind" :sel="sel" :tick="heatTick" @open-cat="openCat" @open-day="openDay" />
      </div>
    </div>
    </div>
    <CategoryEditor v-if="editing" :kind="kind === 'app' ? 'app' : 'web'" :value="editValue" @close="onEditorClose" />
  </div>
</template>

<style scoped>
.cat-root {
  height: 100%;
  min-height: 0;
  overflow: hidden;
  background: var(--background);
  position: relative;
}
/* page padding 12, gap 8, no page scroll (16 §1): left column WL (ledger LH over the 未分类 card) | right 2 × 2 */
.cg {
  height: 100%;
  box-sizing: border-box;
  padding: 12px;
  display: flex;
  gap: 8px;
}
.lcol {
  flex: none;
  min-height: 0;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.cell.led {
  flex: none;
}
.cell.unc {
  flex: 1;
}
.rgrid {
  flex: 1;
  min-width: 0;
  display: grid;
  gap: 8px;
  grid-template-areas:
    "mek mek trd"
    "evt hm hm";
}
.cell {
  min-width: 0;
  min-height: 0;
}
.cell.mek { grid-area: mek; }
.cell.trd { grid-area: trd; }
.cell.evt { grid-area: evt; }
.cell.hm { grid-area: hm; }
.sk {
  width: 100%;
  height: 100%;
}
.tb-t {
  font-size: 12px;
  font-weight: 500;
  color: var(--muted-foreground);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
@media (max-width: 1199px) {
  .tb-t {
    display: none;
  }
}
@media (max-width: 1439px) {
  html:not(:lang(zh)) .tb-t {
    display: none;
  }
}
</style>
