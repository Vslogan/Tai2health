<script setup lang="ts">
// 分类成员页 /categories/:kind/:id (design 16 §1.2 + §8; mock cat_rd2/combo members mode, final shot
// tai_tools/cat_final/members.png). One screen, no page scroll:
//   left  (LW 340; < 1200: 290)  FactsCard 身份 + 事实 (FH = 310, sites 280) over HoursCard X几点用 + 成员的变化
//   middle (rest)                 MembersTable 成员 (RT2 = 44 + 28 + 32 × rows + 同目录 rows + 24 + 10, ≤ UH − 270)
//                                 over MonthsStack 两年里每月是谁在用
//   right (CW 380; < 1200: 300)   AddPanel 从未分类里加 (full height) + the 8 s undo toast just above its footer
// Top bar: "‹ 分类 / 社交" in #tb-title, PeriodNav 日/周/月/年/自定义 in #tb-period (URL ?p=&d= · ?p=custom&s=&e=).
// Data per period: app_catalog / site_catalog (period sums of every record) + all_apps / all_sites (members never used),
// catalog_sparks (近 30 天), category_hours, category_changes, category_near, uncategorized_hints, insight_lifelines.
// An app category also lists the websites (#400) and the windows of other apps counted in it: app_catalog_shared has
// their numbers and what they took out of their apps.
// Every move (加入 / 移出 / 移到… / drag) records [(id, old category)] and offers 撤销 (lib/categories moveTo / undoMove).
import { computed, ref, shallowRef, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import { t as tx } from "../i18n";
import { api, dataGen, type App, type CatalogKind, type CategoryHours, type MemberChange, type NearItem, type WebSite } from "../lib/api";
import { appMenu, siteMenu } from "../lib/actions";
import {
  buildBacklog,
  catNamed,
  catInfos,
  catOfId,
  catWords,
  codeSite,
  codeTitle,
  itemLink,
  knownCats,
  loadCatCatalog,
  loadCatItems,
  memberMonths,
  mergeItems,
  moveTo,
  shareSeries,
  siteCode,
  sliceMonths,
  undoMove,
  type Backlog,
  type MoveRecord,
  type UncRow,
} from "../lib/categories";
import { appItem, catalogRange, catOf, siteItem, type CatalogItem } from "../lib/catalog";
import { fail, loadCategories, state, toast } from "../lib/store";
import { confirmDeleteCategory } from "../lib/deleteCategory";
import { isLiveRange, rangeOf, selFromQuery, selToQuery, ymd, type Period, type Sel } from "../lib/time";
import { createCategory } from "../lib/newCategory";
import { openMenu, type MenuEntry } from "../lib/ui";
import CategoryEditor from "../components/CategoryEditor.vue";
import Icon from "../components/Icon.vue";
import PeriodNav from "../components/PeriodNav.vue";
import { Button, EmptyState, IconButton, Skeleton } from "../components/ui";
import { narrow } from "../components/appdetail/geo";
import { useSize } from "../components/overview/useSize";
import FactsCard from "../components/catmembers/FactsCard.vue";
import HoursCard from "../components/catmembers/HoursCard.vue";
import MembersTable from "../components/catmembers/MembersTable.vue";
import MonthsStack, { type StackRow } from "../components/catmembers/MonthsStack.vue";
import AddPanel from "../components/catmembers/AddPanel.vue";
import { memberRows, nearRows, type DragLoad } from "../components/catmembers/members";

const route = useRoute();
const router = useRouter();
const myPath = route.path;
const kind: CatalogKind = route.params.kind === "site" || route.params.kind === "web" ? "site" : "app";
const catId = Number(route.params.id) || 0;

// ------------------------------------------------------------------ period (URL ?p=&d= · ?p=custom&s=&e=; default 周)
const PERIODS: Period[] = ["day", "week", "month", "year", "custom"];
const readSel = () => selFromQuery(route.query, "p", PERIODS, "week");
const init = readSel();
const period = ref<Period>(init.period);
const anchor = ref<Date>(init.anchor);
const end = ref<Date | null>(init.end);
const sel = computed<Sel>(() => ({ period: period.value, anchor: anchor.value, end: period.value === "custom" ? end.value : null }));
watch(sel, (s) => {
  if (route.path !== myPath) return;
  const q = selToQuery(s, "p", "week", route.query);
  if (["p", "d", "s", "e"].every((k) => route.query[k] === q[k])) return;
  router.replace({ query: q });
});
watch(
  () => [route.query.p, route.query.d, route.query.s, route.query.e],
  () => {
    if (route.path !== myPath) return;
    const q = readSel();
    if (q.period !== period.value) period.value = q.period;
    if (ymd(q.anchor) !== ymd(anchor.value)) anchor.value = q.anchor;
    if ((q.end ? ymd(q.end) : "") !== (end.value ? ymd(end.value) : "")) end.value = q.end;
  },
);
const live = computed(() => isLiveRange(rangeOf(sel.value.period, sel.value.anchor, sel.value.end)));
const words = computed(() => catWords(sel.value));

// ------------------------------------------------------------------ category
const infos = computed(() => catInfos(kind));
const info = computed(() => infos.value.find((c) => c.id === catId) ?? null);
const cat = computed(() => info.value?.cat ?? null);
const isUnc = catId === 0;
const missing = computed(() => !isUnc && !info.value && (state.categories.length > 0 || state.webCategories.length > 0 || !!state.config));
const catName = (id: number) => infos.value.find((c) => c.id === id)?.name ?? tx("cat.uncategorized");

// ------------------------------------------------------------------ data
const items = shallowRef<CatalogItem[]>([]);
const allRecs = shallowRef<CatalogItem[]>([]);
const sparks = shallowRef(new Map<number, number[]>());
const hours = shallowRef<CategoryHours | null>(null);
const changes = shallowRef<MemberChange[]>([]);
const near = shallowRef<NearItem[]>([]);
const backlog = shallowRef<Backlog | null>(null);
/** Monthly seconds per record from `month0` ("yyyy-MM"). */
const monthly = shallowRef<{ month0: string; of: Map<number, number[]> }>({ month0: "", of: new Map() });
const loaded = ref(false);
const busy = ref(false);
let seq = 0;
let lastLoad = 0;
/** The page was read while its period was still running. */
let loadedLive = false;

/** Zero catalogue rows for records that never had time (members "没用的也都列着", 成员数 含从没用过的). */
async function loadAllRecords(): Promise<CatalogItem[]> {
  const zero = { firstDay: "", lastDay: "", lastUsed: "", days: 0, total: 0, period: 0, prev: 0, ignored: false };
  if (kind === "app") return (await api.allApps()).map((app: App) => appItem({ ...zero, app, background: false }));
  return catNamed((await api.allSites()).map((site: WebSite) => siteItem({ ...zero, site, local: false, topTitle: "" })));
}

async function load(silent = false) {
  const my = ++seq;
  const t = silent ? undefined : setTimeout(() => my === seq && (busy.value = true), 150);
  try {
    const range = catalogRange(sel.value);
    const mm = memberMonths(sel.value);
    const [{ items: cat0, shared }, recs, hrs, chg, nr, hints] = await Promise.all([
      loadCatItems(kind, range, mm.end),
      loadAllRecords(),
      api.categoryHours(kind, catId, range.start, range.dataEnd),
      api.categoryChanges(kind, catId, range.dataEnd),
      isUnc ? Promise.resolve([] as NearItem[]) : api.categoryNear(kind, catId),
      api.uncategorizedHints(kind, range.dataEnd),
    ]);
    if (my !== seq) return;
    const known = knownCats(kind);
    const ids = new Set(cat0.map((i) => i.id));
    const mine = [...cat0, ...recs.filter((r) => !ids.has(r.id))].filter((i) => catOf(i, known) === catId && i.id > 0).map((i) => i.id);
    // one call: tai-core filters the 30-day rows by id in a single pass (the batched loop cost ~120 round trips on
    // the site 未分类 page)
    const sp = new Map<number, number[]>();
    for (const s of mine.length ? await api.catalogSparks(kind, mine, range.dataEnd) : []) sp.set(s.id, s.d30);
    const lf = mine.length ? await api.lifelines(kind, mine, mm.end) : { month0: "", rows: [] };
    if (my !== seq) return;
    const mo = new Map(lf.rows.map((r) => [r.id, r.months]));
    shareSeries(sp, shared, "d30", catId);
    shareSeries(mo, shared, "months", catId);
    items.value = cat0;
    allRecs.value = recs;
    hours.value = hrs;
    changes.value = chg;
    near.value = nr;
    backlog.value = buildBacklog(kind, hints, cat0);
    sparks.value = sp;
    monthly.value = { month0: lf.month0 || (shared?.month0 ?? ""), of: mo };
    loaded.value = true;
    lastLoad = Date.now();
    loadedLive = range.live;
  } catch (e) {
    if (my === seq && !silent) fail(e);
  } finally {
    clearTimeout(t);
    if (my === seq) busy.value = false;
  }
}
load();
watch(sel, () => load());
// Moved by something that does not reload this page itself (现在归类 of a new category, its 撤销)
watch(dataGen, () => {
  const n = seq;
  setTimeout(() => n === seq && load(true), 200);
  if (siteRecs.value) void loadSites();
});
watch(
  () => state.tick,
  () => {
    // a live period, and once more after it has ended
    if ((live.value || loadedLive) && Date.now() - lastLoad >= 60_000) load(true);
  },
);

// ------------------------------------------------------------------ derived rows
const byId = computed(() => {
  const m = new Map<number, CatalogItem>();
  for (const r of allRecs.value) m.set(r.id, r);
  // windows of one app have the same code in every category
  for (const r of items.value) if (codeTitle(r.id) === null || r.categoryId === catId) m.set(r.id, r);
  return m;
});
// 从网站里加: every website by its code, read when that part is first opened
const siteRecs = shallowRef<Map<number, CatalogItem> | null>(null);
async function loadSites() {
  try {
    const all = await loadCatCatalog("site", catalogRange(sel.value));
    siteRecs.value = new Map(all.map((i) => [siteCode(i.id), { ...i, id: siteCode(i.id) }]));
  } catch (e) {
    fail(e);
  }
}
const recOf = (id: number) => byId.value.get(id) ?? siteRecs.value?.get(id);
/** Raw category of a record; of a website: the app category it is counted in. */
function rawCat(id: number): number {
  const site = codeSite(id);
  return site !== null ? (state.siteAppCats.get(site) ?? 0) : (byId.value.get(id)?.categoryId ?? 0);
}
const siteChoices = computed<UncRow[] | null>(() => {
  if (!siteRecs.value) return null;
  const free = [...siteRecs.value.values()]
    .filter((i) => !i.hidden && !i.ignored)
    .map((i) => ({ ...i, categoryId: rawCat(i.id) }))
    .filter((i) => i.categoryId !== catId);
  const rows = mergeItems(free, knownCats("app")).map((m) => ({
    ids: m.ids,
    name: m.name,
    short: m.short,
    period: m.period,
    total: m.total,
    recent: 0,
    first: m.firstDay,
    last: m.lastDay,
    hint: { id: m.ids[0], name: m.name, total: m.total, recent: 0, first: m.firstDay, last: m.lastDay, installer: false, local: false },
    note: m.cat ? tx("members.add.in", { cat: catName(m.cat) }) : m.items[0].sub,
    domain: m.items.map((i) => i.key).join(" "),
  }));
  return rows.sort((a, b) => b.total - a.total || b.ids[0] - a.ids[0]);
});
/** Display name + icon of any record id (catalogue, never-used records, or a hint's embedded record). */
function lookup(id: number): { name: string; iconFile: string } {
  const it = recOf(id);
  if (it) return { name: it.name, iconFile: it.iconFile };
  return { name: `#${id}`, iconFile: "" };
}
const rows = computed(() => {
  const known = knownCats(kind);
  const mine = [...byId.value.values()].filter((i) => catOf(i, known) === catId);
  return memberRows(mine, known, changes.value);
});
const nears = computed(() => nearRows(kind, near.value, byId.value, catName, (id) => lookup(id).name));
const via = computed(() => new Map(near.value.filter((n) => n.catId === 0).flatMap((n) => n.ids.map((id) => [id, nears.value.find((x) => x.ids[0] === n.ids[0])?.via ?? ""] as [number, string]))));
const allPeriod = computed(() => items.value.reduce((s, i) => s + i.period, 0));
const months = computed(() => memberMonths(sel.value).months);
const stack = computed<StackRow[]>(() => {
  const { month0, of: series } = monthly.value;
  if (!month0) return [];
  return rows.value.map((r) => {
    const sum = Array(months.value.length).fill(0);
    for (const id of r.ids) {
      const s = series.get(id);
      if (s) sliceMonths(s, month0, months.value).forEach((v, i) => (sum[i] += v));
    }
    return { key: r.key, id: r.ids[0], name: r.name, short: r.short, iconFile: r.iconFile, months: sum };
  });
});

// ------------------------------------------------------------------ layout (§1.2)
const page = ref<HTMLElement>();
const { h: pageH } = useSize(page);
const LW = computed(() => (narrow.value ? 290 : 340));
const CW = computed(() => (narrow.value ? 300 : 380));
const FH = computed(() => 14 + 30 + 10 + 4 + 30 * (kind === "app" && !isUnc ? 8 : 7) + 12);
const RT2 = computed(() => {
  const UH = pageH.value - 24;
  if (UH <= 0) return 300;
  const nn = isUnc ? 0 : Math.min(near.value.length, 6);
  const want = 44 + 28 + 32 * Math.max(1, rows.value.length) + (nn ? 28 + 32 * nn : 0) + 24 + 10;
  return Math.max(180, Math.min(want, UH - 262 - 8));
});

// ------------------------------------------------------------------ moves + undo (§8.6)
const addedIds = ref(new Set<number>());
const addedKeys = computed(() => new Set(rows.value.filter((r) => r.ids.some((id) => addedIds.value.has(id))).map((r) => r.key)));
interface UndoToast { id: number; text: string; rec: MoveRecord; added: number[] }
const undo = ref<UndoToast | null>(null);
let undoTimer: ReturnType<typeof setTimeout> | undefined;
let undoSeq = 0;
function showUndo(text: string, rec: MoveRecord, added: number[]) {
  clearTimeout(undoTimer);
  const id = ++undoSeq;
  undo.value = { id, text, rec, added };
  undoTimer = setTimeout(() => undo.value?.id === id && (undo.value = null), 8000);
}
async function move(ids: number[], to: number, label: string) {
  if (!ids.length) return;
  try {
    const rec = await moveTo(kind, ids, to, rawCat);
    const added = to === catId && !isUnc ? ids : [];
    if (added.length) addedIds.value = new Set([...addedIds.value, ...added]);
    if (to !== catId) {
      const s = new Set(addedIds.value);
      ids.forEach((id) => s.delete(id));
      addedIds.value = s;
    }
    showUndo(to === 0 && !isUnc ? tx("members.removed", { name: label, cat: catName(catId) }) : tx("cats.moved", { name: label, cat: catName(to) }), rec, added);
    addPanel.value?.clearSel();
    await load(true);
  } catch (e) {
    fail(e);
  }
}
async function doUndo() {
  const u = undo.value;
  if (!u) return;
  undo.value = null;
  clearTimeout(undoTimer);
  try {
    await undoMove(kind, u.rec);
    if (u.added.length) {
      const s = new Set(addedIds.value);
      u.added.forEach((id) => s.delete(id));
      addedIds.value = s;
    }
    toast(tx("common.undone"));
    await load(true);
  } catch (e) {
    fail(e);
  }
}
function pickTarget(ev: MouseEvent, ids: number[], label: string) {
  const known = knownCats(kind);
  const cur = new Set(ids.map((id) => catOfId(rawCat(id), known)));
  const only = cur.size === 1 ? [...cur][0] : null;
  const list: MenuEntry[] = infos.value
    .filter((c) => c.id !== 0)
    .map((c) => ({ label: c.name, checked: c.id === only, run: () => void move(ids, c.id, label) }));
  const none = ids.every((id) => codeSite(id) !== null) ? "apps.pick.none" : "cat.uncategorized";
  list.push("-", { label: tx(none), checked: only === 0, run: () => void move(ids, 0, label) });
  // #160: a new category for these, then the same move (+ undo)
  list.push({
    label: tx("menu.newCategory"),
    icon: "plus",
    run: async () => {
      const id = await createCategory(kind === "app" ? "app" : "web");
      if (id !== null) await move(ids, id, label);
    },
  });
  openMenu(ev, list);
}
const onAdd = (ids: number[], label: string) => move(ids, catId, label);
const onRemove = (ids: number[], label: string) => move(ids, 0, label);
const onDrop = (l: DragLoad) => move(l.ids, catId, l.label);
const addPanel = ref<InstanceType<typeof AddPanel>>();

// ------------------------------------------------------------------ navigation + menus
function openItem(id: number) {
  router.push(itemLink(kind, id, selToQuery(sel.value, "p", "week")));
}
function itemMenu(ev: MouseEvent, id: number) {
  const it = recOf(id);
  if (!it) return;
  const after = () => load(true);
  if (it.app) appMenu(ev, it.app, router, after).catch(fail);
  else if (it.site) siteMenu(ev, it.site, router, after).catch(fail);
  else if (codeTitle(id) !== null) openMenu(ev, [{ label: tx("cat.windows.show"), icon: "eye", run: () => openItem(id) }]);
}
function back() {
  const prev = String(window.history.state?.back ?? "");
  if (prev.startsWith("/categories") && !prev.startsWith("/categories/")) router.back();
  else router.push({ path: "/categories", query: { ...selToQuery(sel.value, "p", "week"), kind } });
}
const editing = ref(false);
const creating = ref(false);
async function onEditClose(saved: boolean) {
  editing.value = false;
  if (saved) await load(true);
}
async function removeCategory() {
  const c = cat.value;
  if (!c) return;
  try {
    if (!(await confirmDeleteCategory(kind, c.id, c.name))) return;
    if (kind === "app") await api.deleteCategory(c.id);
    else await api.deleteWebCategory(c.id);
    await loadCategories();
    toast(tx("cats.deleted", { name: c.name }));
    router.replace({ path: "/categories", query: { ...selToQuery(sel.value, "p", "week"), kind } });
  } catch (e) {
    fail(e);
  }
}
</script>

<template>
  <div class="cmp" :class="{ nar: narrow }">
    <Teleport to="#tb-title" defer>
      <span class="tb-crumb">
        <IconButton icon="left" size="sm" :title="tx('members.back')" @click="back" />
        <button v-if="!narrow" type="button" class="crumb" @click="back">{{ tx("nav.categories") }}</button>
        <span v-if="!narrow" class="crumb-sep">/</span>
        <span class="tb-nm truncate" :title="info?.name">{{ info?.name ?? (missing ? tx("members.notFound") : "…") }}</span>
      </span>
    </Teleport>
    <Teleport to="#tb-period" defer>
      <PeriodNav v-if="!missing" v-model:period="period" v-model:anchor="anchor" v-model:end="end" :periods="PERIODS" size="sm" hotkeys />
    </Teleport>

    <div v-if="missing" class="nf">
      <EmptyState icon="tag" :title="tx('members.missing')" :description="tx('members.missing.note')">
        <template #action><Button variant="primary" size="sm" icon="left" @click="back">{{ tx("members.missing.back") }}</Button></template>
      </EmptyState>
    </div>

    <div v-else ref="page" class="pg">
      <div class="lc" :style="{ width: LW + 'px' }">
        <template v-if="loaded && info">
          <div class="fw" :style="{ height: FH + 'px' }">
            <FactsCard
              :kind="kind"
              :info="info"
              :cat="cat"
              :rows="rows"
              :words="words"
              :all-period="allPeriod"
              @edit="editing = true"
              @create="creating = true"
              @remove="removeCategory"
            />
          </div>
          <div class="hw">
            <HoursCard
              :kind="kind"
              :name="info.name"
              :color="info.color"
              :within="words.within"
              :hours="hours"
              :changes="changes"
              :lookup="lookup"
              :busy="busy"
              @open="openItem"
            />
          </div>
        </template>
        <template v-else>
          <Skeleton :height="FH" :radius="8" />
          <Skeleton class="grow" :radius="8" />
        </template>
      </div>

      <div class="mc">
        <template v-if="loaded && info">
          <div class="tw" :style="{ height: RT2 + 'px' }">
            <MembersTable
              :kind="kind"
              :cat-name="info.name"
              :rows="rows"
              :near="nears"
              :sparks="sparks"
              :words="words"
              :added="addedKeys"
              :is-unc="isUnc"
              :busy="busy"
              @open="openItem"
              @menu="itemMenu"
              @remove="onRemove"
              @move-to="pickTarget"
              @add="onAdd"
              @drop="onDrop"
            />
          </div>
          <div class="kw">
            <MonthsStack :months="months" :rows="stack" :kind="kind" :busy="busy" />
          </div>
        </template>
        <template v-else>
          <Skeleton :height="300" :radius="8" />
          <Skeleton class="grow" :radius="8" />
        </template>
      </div>

      <div class="rc" :style="{ width: CW + 'px' }">
        <AddPanel
          v-if="loaded && info"
          ref="addPanel"
          :kind="kind"
          :backlog="backlog"
          :with-sites="kind === 'app' && !isUnc"
          :sites="siteChoices"
          :target="isUnc ? '' : info.name"
          :within="words.within"
          :cat-name="catName"
          :lookup="lookup"
          :via="via"
          :reserve="undo ? 44 : 0"
          :busy="busy"
          @open="openItem"
          @menu="itemMenu"
          @add="onAdd"
          @move-to="pickTarget"
          @need-sites="loadSites"
        />
        <Skeleton v-else class="grow" :radius="8" />
        <Transition name="ut">
          <div v-if="undo" :key="undo.id" class="undo" role="status">
            <Icon name="check" :size="13" />
            <span class="ut-t truncate">{{ undo.text }}</span>
            <span class="sp" />
            <button type="button" class="ut-b" @click="doUndo">{{ tx("common.undo") }}</button>
          </div>
        </Transition>
      </div>
    </div>

    <CategoryEditor v-if="editing && cat" :kind="kind === 'app' ? 'app' : 'web'" :value="cat" @close="onEditClose" />
    <CategoryEditor v-if="creating" :kind="kind === 'app' ? 'app' : 'web'" :value="null" @close="creating = false" />
  </div>
</template>

<style scoped>
.tb-crumb {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  min-width: 0;
  font-size: 12px;
}
.crumb {
  font-size: 12px;
  color: var(--muted-foreground);
  border-radius: var(--radius-sm);
  padding: 1px 3px;
  white-space: nowrap;
}
.crumb:hover {
  color: var(--foreground);
  background: var(--muted);
}
.crumb-sep {
  color: var(--subtle-foreground);
}
.tb-nm {
  max-width: 220px;
  font-weight: 600;
  color: var(--foreground);
}
@media (max-width: 1439px) {
  html:not(:lang(zh)) .crumb,
  html:not(:lang(zh)) .crumb-sep {
    display: none;
  }
}
.cmp {
  height: 100%;
  min-height: 0;
  background: var(--background);
}
.nf {
  padding-top: 60px;
}
/* page padding 12, gap 8, no page scroll */
.pg {
  height: 100%;
  min-height: 560px;
  box-sizing: border-box;
  padding: 12px;
  display: flex;
  gap: 8px;
}
.lc,
.mc,
.rc {
  min-height: 0;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.lc,
.rc {
  flex: none;
}
.mc {
  flex: 1;
  min-width: 0;
}
.rc {
  position: relative;
}
.fw,
.tw {
  flex: none;
  min-height: 0;
}
.hw,
.kw,
.grow {
  flex: 1;
  min-height: 0;
}
.undo {
  position: absolute;
  left: 12px;
  right: 12px;
  bottom: 42px;
  z-index: 5;
  height: 36px;
  border-radius: 8px;
  background: var(--foreground);
  color: var(--background);
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 0 12px;
  font-size: 12px;
  box-shadow: 0 8px 24px rgba(0, 0, 0, 0.2);
}
.ut-t {
  min-width: 0;
}
.sp {
  flex: 1;
}
.ut-b {
  flex: none;
  font-weight: 600;
  color: var(--background);
  text-decoration: underline;
  text-underline-offset: 3px;
}
.ut-enter-active,
.ut-leave-active {
  transition: opacity var(--dur-2, 160ms), transform var(--dur-2, 160ms);
}
.ut-enter-from,
.ut-leave-to {
  opacity: 0;
  transform: translateY(6px);
}
</style>
