<script setup lang="ts">
// 未分类 · 先归大头 (design 16 §3, mock cat_rd2/combo p3.sortcard). Header: title · `本周 25h 没归类` · Segmented
// `本周用过 22 | 全部 573`. Body: the staircase (§3.1: dark = classified share, hatch = 未分类, the first 3 items as
// steps with their icon above and the cumulative share below — or the checked rows), one sentence, then 28 px rows
// (§3.2: checkbox · icon · short name · hint · since · time) as many as fit, `还有 N 个 · 18m ›` (opens an in-card
// scroll list), and — with room left — the faint `本周没用，但近 30 天用过` rows. 全部 = a virtual list of every
// uncategorised item (上次 M/D · all-time). Rows drag onto the ledger (MIME application/x-tai-members); click = detail
// page, right-click = app / site menu. Foot: `另有 344 个安装 / 更新程序 · 一键移到 其他` (sites: 本机地址 · 一起移到…),
// or the selection bar `已选 3 个 1h 2m 移到… 取消` while rows are checked.
import { computed, ref, watch } from "vue";
import { t as tx, tn } from "../../i18n";
import { dateText } from "../../i18n/fmt";
import T from "../../i18n/T";
import { createCategory } from "../../lib/newCategory";
import {
  buildBacklog,
  catInfos,
  catWords,
  hintWord,
  lastText,
  nItems,
  nameKey,
  sinceText,
  staircase,
  takenText,
  type Backlog,
  type CatPage,
  type CatalogKind,
  type UncRow,
} from "../../lib/categories";
import type { UncHint } from "../../lib/api";
import { hideTip, showTip, tip, tipRow, tipTitle } from "../../lib/charts";
import type { Sel } from "../../lib/time";
import { openMenu } from "../../lib/ui";
import AppIcon from "../AppIcon.vue";
import type { Sh } from "../appdetail/geo";
import { Checkbox, Segmented } from "../ui";
import CatCard from "./CatCard.vue";
import CatPlot, { type PlotIcon } from "./CatPlot.vue";
import VirtualList from "./VirtualList.vue";
import { HATCH, dur, setDrag, tipNote, tw, useElSize, type FootText } from "./draw";

const props = defineProps<{
  kind: CatalogKind;
  sel: Sel;
  page: CatPage | null;
  hints: UncHint[] | null;
  narrow: boolean;
}>();
const emit = defineEmits<{
  /** move `ids` to category `to` (label = what the toast names) */
  move: [p: { ids: number[]; to: number; label: string }];
  open: [id: number];
  itemMenu: [p: { ev: MouseEvent; id: number }];
}>();

const W = computed(() => catWords(props.sel));
const backlog = computed<Backlog | null>(() => (props.hints && props.page ? buildBacklog(props.kind, props.hints, props.page.items) : null));
const unc = computed(() => props.page?.rows.find((r) => r.id === 0)?.period ?? 0);
const total = computed(() => props.page?.period ?? 0);
const classified = computed(() => props.page?.classified ?? 0);

// ---------------------------------------------------------------- rows (sites: local addresses fold into one row)
interface Row extends UncRow {
  key: string;
  local?: number;
}
const LOCAL_KEY = "local";
const usedRows = computed<Row[]>(() => {
  const b = backlog.value;
  if (!b) return [];
  const rows: Row[] = b.used.map((r) => ({ ...r, key: `i${r.ids[0]}` }));
  if (props.kind === "site" && b.localUsed.length >= 2) {
    const per = new Map(props.page?.items.map((i) => [i.id, i.period]) ?? []);
    const secs = b.localUsed.reduce((s, id) => s + (per.get(id) ?? 0), 0);
    const name = tx("cats.local");
    const lr: Row = {
      key: LOCAL_KEY, ids: b.localUsed, name, short: name, period: secs, total: 0, recent: 0, first: "", last: "",
      hint: { id: b.localUsed[0], name, total: 0, recent: 0, first: "", last: "", installer: false, local: true }, local: b.localUsed.length,
    };
    const i = rows.findIndex((r) => r.period <= secs);
    rows.splice(i < 0 ? rows.length : i, 0, lr);
  }
  return rows;
});
const recentRows = computed<Row[]>(() => (backlog.value?.recent ?? []).map((r) => ({ ...r, key: `i${r.ids[0]}` })));
const allRows = computed<Row[]>(() => (backlog.value?.all ?? []).map((r) => ({ ...r, key: `i${r.ids[0]}` })));

const scope = ref<"used" | "all">("used");
watch(() => props.kind, () => {
  scope.value = "used";
  selected.value = new Map();
  expanded.value = false;
});
const scopeOpts = computed(() => [
  { value: "used", label: tx("cats.unc.used", { period: W.value.within }), count: usedRows.value.length },
  { value: "all", label: tx("common.all"), count: backlog.value?.allCount ?? 0 },
]);

// ---------------------------------------------------------------- selection
const selected = ref(new Map<string, Row>());
const selRows = computed(() => [...selected.value.values()]);
const selIds = computed(() => selRows.value.flatMap((r) => r.ids));
const selSecs = computed(() => selRows.value.reduce((s, r) => s + (r.period || r.recent || r.total), 0));
function toggle(r: Row, on: boolean) {
  const m = new Map(selected.value);
  if (on) m.set(r.key, r);
  else m.delete(r.key);
  selected.value = m;
}
watch(
  () => [props.page, props.hints],
  () => {
    // keep the selection only for rows that are still uncategorised
    const keep = new Set([...usedRows.value, ...recentRows.value, ...allRows.value].map((r) => r.key));
    const m = new Map([...selected.value].filter(([k]) => keep.has(k)));
    if (m.size !== selected.value.size) selected.value = m;
  },
);

// ---------------------------------------------------------------- names
const catName = (id: number) => catInfos(props.kind).find((c) => c.id === id)?.name ?? tx("cat.uncategorized");
const itemById = computed(() => new Map((props.page?.items ?? []).map((i) => [i.id, i])));
const hintById = computed(() => new Map((props.hints ?? []).map((h) => [h.id, h])));
const tlById = computed(() => {
  const m = new Map<number, string>();
  for (const it of props.page?.timeline.items ?? []) for (const id of it.ids) m.set(id, it.name);
  return m;
});
const nameOf = (id: number) => itemById.value.get(id)?.name ?? tlById.value.get(id) ?? hintById.value.get(id)?.name ?? "";
const iconOf = (id: number) => {
  const h = hintById.value.get(id);
  return itemById.value.get(id)?.iconFile ?? h?.app?.iconFile ?? h?.site?.iconFile ?? "";
};
function hint(r: Row): string {
  if (r.local) return tx("cats.unc.nLocal", { n: r.local, period: W.value.within });
  return hintWord(props.kind, r, catName, nameOf, props.narrow);
}

// ---------------------------------------------------------------- staircase (§3.1)
const stairBox = ref<HTMLElement>();
const { w: sw } = useElSize(stairBox);
const BH = 12;
const BY = 20;
const stair = computed(() => {
  const pw = sw.value;
  const shapes: Sh[] = [];
  const icons: PlotIcon[] = [];
  if (pw <= 0 || total.value <= 0) return { shapes, icons, steps: 0, reach: 0 };
  const src = selRows.value.length ? selRows.value.filter((r) => r.period > 0) : usedRows.value;
  const st = staircase(total.value, classified.value, src, pw, selRows.value.length ? 99 : 3, selRows.value.length ? 1 : 18);
  const xs = pw * st.base;
  shapes.push({ t: "r", x: 0, y: BY, w: xs, h: BH, rx: 2, cls: "cov" });
  shapes.push({ t: "r", x: xs, y: BY, w: pw - xs, h: BH, rx: 2, fill: HATCH, stroke: "var(--cat-hatch)", sw: 0.6 });
  const ends: { x: number; cum: number }[] = [];
  st.steps.forEach((s, k) => {
    const x0 = pw * s.x0;
    const x1 = pw * s.x1;
    shapes.push({ t: "r", x: x0 + 1, y: BY, w: Math.max(1, x1 - x0 - 2), h: BH, rx: 2, cls: selRows.value.length ? "seg1 on" : "seg1" });
    if (x1 - x0 >= 16) icons.push({ key: `s${k}`, x: (x0 + x1) / 2 - 7, y: BY - 16, size: 14, kind: props.kind, file: iconOf(s.ids[0]), name: nameOf(s.ids[0]) });
    ends.push({ x: x1, cum: s.cum });
  });
  // labels: last, first, then the middle ones; skip overlaps / centres < 28 px apart
  const order = ends.length ? [ends.length - 1, ...(ends.length > 1 ? [0] : []), ...ends.map((_, i) => i).slice(1, -1)] : [];
  const placed: [number, number][] = [];
  for (const k of order) {
    const { x, cum } = ends[k];
    const t = `${Math.round(100 * cum)}%`;
    const w = tw(t, 10);
    const tx = Math.min(x, pw - w / 2);
    const a = tx - w / 2;
    const b = tx + w / 2;
    if (placed.some(([p, q]) => !(b + 4 < p || a - 4 > q) || Math.abs(tx - (p + q) / 2) < 28)) continue;
    placed.push([a, b]);
    shapes.push({ t: "l", x1: x, x2: x, y1: BY + BH, y2: BY + BH + 4, cls: "axl" });
    shapes.push({ t: "x", x: tx, y: BY + BH + 14, s: t, a: "middle", cls: "ax b" });
  }
  return { shapes, icons, steps: st.steps.length, reach: st.reach };
});
const sentence = computed((): FootText => {
  const s = stair.value;
  const period = W.value.within;
  const p = Math.round(100 * s.reach);
  if (selRows.value.length) return { k: "cats.unc.sel", n: selRows.value.length, p: { p } };
  if (s.steps) return { k: "cats.unc.top", n: s.steps, p: { p }, grey: props.narrow ? "" : tx("cats.unc.dark") };
  if (usedRows.value.length) return { k: "cats.unc.short", p: { period, dur: dur(unc.value) } };
  return { k: `cats.unc.none.${props.kind}`, p: { period } };
});

// ---------------------------------------------------------------- rows that fit
const rowsBox = ref<HTMLElement>();
const { h: rh } = useElSize(rowsBox);
const expanded = ref(false);
const RH = 28;
const RH_MIN = 24;
/** Rows that fit: everything at 28 px when it fits; else as many rows as fit at >= 24 px (the last = 还有 N 个),
 *  stretched to fill the box exactly (`rowH`), so no blank strip is left under the list. */
const fitted = computed(() => {
  const avail = rh.value;
  const items = usedRows.value;
  if (items.length * RH <= avail) {
    const left = avail - items.length * RH;
    const nRecent = left - 22 >= RH ? Math.floor((left - 22) / RH) : 0;
    return { listed: items, more: 0, moreSecs: 0, recent: recentRows.value.slice(0, nRecent), rowH: RH };
  }
  const n = Math.max(3, Math.floor(avail / RH_MIN));
  const listed = items.slice(0, Math.min(items.length, n - 1));
  const more = items.length - listed.length;
  const rows = listed.length + (more > 0 ? 1 : 0);
  const rowH = Math.max(RH_MIN, Math.min(RH, Math.floor((avail / rows) * 10) / 10));
  const moreSecs = items.slice(listed.length).reduce((s, r) => s + r.period, 0);
  return { listed, more, moreSecs, recent: [] as Row[], rowH };
});

// ---------------------------------------------------------------- row events
function dragRow(e: DragEvent, r: Row) {
  const rows = selected.value.has(r.key) ? selRows.value : [r];
  const ids = rows.flatMap((x) => x.ids);
  setDrag(e, { kind: props.kind, ids, name: rows.length > 1 ? nItems(props.kind, rows.length) : r.short, n: rows.length });
  hideTip();
}
function openRow(r: Row) {
  if (r.local) {
    toggle(r, !selected.value.has(r.key));
    return;
  }
  emit("open", r.ids[0]);
}
function rowMenu(ev: MouseEvent, r: Row) {
  ev.preventDefault();
  hideTip();
  if (r.local) return;
  emit("itemMenu", { ev, id: r.ids[0] });
}
function rowTip(ev: MouseEvent, r: Row) {
  const taken = takenText(r.ids.flatMap((id) => itemById.value.get(id) ?? []));
  const extra = r.ids.length > 1 ? r.ids.slice(0, 5).map((id) => tipRow(null, nameOf(id) || `#${id}`, "", { icon: iconOf(id), kind: props.kind, muted: true })) : [];
  showTip(
    ev,
    tip(
      tipTitle(r.name),
      r.period > 0 && tipRow(null, W.value.pw, dur(r.period)),
      taken && tipNote(taken, "color:var(--muted-foreground)"),
      r.recent > 0 && tipRow(null, tn("period.lastDays", 30), dur(r.recent)),
      r.total > 0 && tipRow(null, tx("detail.allRecords"), dur(r.total)),
      r.first && tipRow(null, tx("cats.unc.first"), dateText("date.iso", r.first)),
      ...extra,
      tipNote(tx("cats.unc.drag"), "margin-top:4px"),
    ),
  );
}

// ---------------------------------------------------------------- moves
const cats = computed(() => catInfos(props.kind));
function moveMenu(ev: MouseEvent, ids: number[], label: string) {
  openMenu(ev, [
    ...cats.value.filter((c) => c.id !== 0).map((c) => ({ label: c.name, run: () => emit("move", { ids, to: c.id, label }) })),
    "-",
    // #160: a new category for these, then the same move (+ undo toast)
    {
      label: tx("menu.newCategory"),
      icon: "plus",
      run: async () => {
        const id = await createCategory(props.kind === "app" ? "app" : "web");
        if (id !== null) emit("move", { ids, to: id, label });
      },
    },
  ]);
}
function moveSel(ev: MouseEvent) {
  if (!selIds.value.length) return;
  const label = selRows.value.length === 1 ? selRows.value[0].short : nItems(props.kind, selRows.value.length);
  moveMenu(ev, selIds.value, label);
}

/** the user's own category for the rest, whatever language it was named in */
const OTHER = ["其他", "其它", "other", "others"];
const other = computed(() => cats.value.find((c) => c.id !== 0 && OTHER.includes(nameKey(c.name))) ?? null);
const junk = computed(() => backlog.value?.junk ?? []);
const junkLabel = computed(() => tn(`cats.nJunk.${props.kind}`, junk.value.length));
function moveJunk(ev: MouseEvent) {
  if (!junk.value.length) return;
  if (props.kind === "app" && other.value) emit("move", { ids: junk.value, to: other.value.id, label: junkLabel.value });
  else moveMenu(ev, junk.value, junkLabel.value);
}
const desc = computed(() => tx("cats.unc.desc", { period: W.value.within, dur: dur(unc.value) }));
</script>

<template>
  <CatCard :title="tx('cats.unc.title')" :desc="desc" flush>
    <template #tools>
      <Segmented v-model="scope" :options="scopeOpts" size="sm" />
    </template>
    <div class="ub">
      <template v-if="scope === 'used'">
        <div ref="stairBox" class="stair">
          <CatPlot v-if="sw > 0" :w="sw" :h="BY + BH + 17" :shapes="stair.shapes" :icons="stair.icons" />
          <div class="sline">
            <T :k="sentence.k" :n="sentence.n" :p="sentence.p" /><span v-if="sentence.grey" class="mu2">{{ sentence.grey }}</span>
          </div>
        </div>
        <div ref="rowsBox" class="urows" :class="{ scroll: expanded }" :style="{ '--rh': (expanded ? RH : fitted.rowH) + 'px' }">
          <template v-for="r in expanded ? usedRows : fitted.listed" :key="r.key">
            <div
              class="urow"
              :class="{ sel: selected.has(r.key) }"
              draggable="true"
              @dragstart="dragRow($event, r)"
              @click="openRow(r)"
              @contextmenu="rowMenu($event, r)"
              @mouseenter="rowTip($event, r)"
              @mousemove="rowTip($event, r)"
              @mouseleave="hideTip"
            >
              <span @click.stop><Checkbox :model-value="selected.has(r.key)" @update:model-value="toggle(r, $event)" /></span>
              <span v-if="r.local" class="loc">#</span>
              <AppIcon v-else :file="iconOf(r.ids[0])" :name="r.name" :size="16" :radius="kind === 'site' ? 8 : 4" outline />
              <span class="un">{{ r.short }}</span>
              <span class="uh" :class="{ like: !!r.hint.like && r.ids.length === 1 }">{{ hint(r) }}</span>
              <span class="sp" />
              <span v-if="!narrow" class="uf">{{ sinceText(r.first) }}</span>
              <b class="ut">{{ dur(r.period) }}</b>
            </div>
          </template>
          <div v-if="!expanded && fitted.more > 0" class="urow more" @click="expanded = true">
            <span class="lnk2">{{ tx("cats.unc.more", { n: fitted.more, dur: dur(fitted.moreSecs) }) }}</span>
          </div>
          <div v-if="expanded" class="urow more" @click="expanded = false"><span class="lnk2">{{ tx("cats.unc.fold") }}</span></div>
          <template v-if="(expanded ? recentRows : fitted.recent).length">
            <div class="udiv">{{ tx("cats.unc.recent", { period: W.within }) }}</div>
            <div
              v-for="r in expanded ? recentRows : fitted.recent"
              :key="r.key"
              class="urow dim"
              :class="{ sel: selected.has(r.key) }"
              draggable="true"
              @dragstart="dragRow($event, r)"
              @click="openRow(r)"
              @contextmenu="rowMenu($event, r)"
              @mouseenter="rowTip($event, r)"
              @mousemove="rowTip($event, r)"
              @mouseleave="hideTip"
            >
              <span @click.stop><Checkbox :model-value="selected.has(r.key)" @update:model-value="toggle(r, $event)" /></span>
              <AppIcon :file="iconOf(r.ids[0])" :name="r.name" :size="16" :radius="kind === 'site' ? 8 : 4" outline />
              <span class="un">{{ r.short }}</span>
              <span class="uh" :class="{ like: !!r.hint.like && r.ids.length === 1 }">{{ hint(r) }}</span>
              <span class="sp" />
              <span v-if="!narrow" class="uf">{{ tn("period.lastDays", 30) }}</span>
              <b class="ut">{{ dur(r.recent) }}</b>
            </div>
          </template>
        </div>
      </template>
      <VirtualList v-else class="vall" :items="allRows" :row-height="28" :item-key="(r: Row) => r.key">
        <template #default="{ item: r }">
          <div
            class="urow"
            :class="{ sel: selected.has(r.key), dim: !r.total }"
            draggable="true"
            @dragstart="dragRow($event, r)"
            @click="openRow(r)"
            @contextmenu="rowMenu($event, r)"
            @mouseenter="rowTip($event, r)"
            @mousemove="rowTip($event, r)"
            @mouseleave="hideTip"
          >
            <span @click.stop><Checkbox :model-value="selected.has(r.key)" @update:model-value="toggle(r, $event)" /></span>
            <AppIcon :file="iconOf(r.ids[0])" :name="r.name" :size="16" :radius="kind === 'site' ? 8 : 4" outline />
            <span class="un">{{ r.short }}</span>
            <span class="uh" :class="{ like: !!r.hint.like && r.ids.length === 1 }">{{ hint(r) }}</span>
            <span class="sp" />
            <span v-if="!narrow" class="uf">{{ lastText(r.last) }}</span>
            <b class="ut">{{ dur(r.total) }}</b>
          </div>
        </template>
      </VirtualList>
      <div v-if="selRows.length" class="ufoot sbar">
        <b>{{ tx("common.nSelected", { n: selRows.length }) }}</b>
        <span class="mu">{{ dur(selSecs) }}</span>
        <span class="sp" />
        <button type="button" class="bb" @click="moveSel">{{ tx("menu.moveTo") }} ▾</button>
        <button type="button" class="bb ghost" @click="selected = new Map()">{{ tx("common.cancel") }}</button>
      </div>
      <div v-else class="ufoot">
        <span class="mu">{{ tn(`cats.unc.junk.${kind}`, junk.length) }}</span>
        <span class="sp" />
        <button v-if="junk.length" type="button" class="lnk" @click="moveJunk">
          {{ kind === "app" ? (other ? tx("cats.unc.moveAll", { cat: other.name }) : tx("menu.moveTo")) : tx("cats.unc.moveTogether") }}
        </button>
      </div>
    </div>
  </CatCard>
</template>

<style scoped>
.ub {
  height: 100%;
  display: flex;
  flex-direction: column;
  padding: 0 12px;
  font-size: 12px;
}
.stair {
  flex: none;
  padding-top: 2px;
}
.sline {
  font-size: 11.5px;
  color: var(--muted-foreground);
  height: 20px;
  display: flex;
  align-items: center;
  white-space: nowrap;
  overflow: hidden;
}
.sline :deep(b) {
  color: var(--foreground);
  margin-left: 3px;
  font-weight: 600;
}
.mu2 {
  color: var(--subtle-foreground);
  margin-left: 6px;
  font-size: 11px;
}
.urows {
  flex: 1;
  min-height: 0;
  margin: 2px -6px 0;
  overflow: hidden;
}
.urows.scroll {
  overflow-y: auto;
}
.vall {
  flex: 1;
  min-height: 0;
  margin: 2px -6px 0;
}
.urow {
  height: var(--rh, 28px);
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 0 6px;
  border-radius: 6px;
  white-space: nowrap;
  cursor: pointer;
}
.urow:hover {
  background: var(--hover);
}
.urow.sel {
  background: var(--cat-sel);
}
.un {
  font-weight: 500;
  overflow: hidden;
  text-overflow: ellipsis;
  min-width: 0;
  flex: 0 1 auto;
}
.uh {
  font-size: 10.5px;
  color: var(--subtle-foreground);
  overflow: hidden;
  text-overflow: ellipsis;
  min-width: 0;
  flex: 0 100 auto;
}
.uh.like {
  color: var(--muted-foreground);
}
.sp {
  flex: 1;
}
.uf {
  font-size: 11px;
  color: var(--muted-foreground);
  flex: none;
}
.ut {
  width: 44px;
  text-align: right;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  flex: none;
}
.urow.dim .un {
  color: var(--muted-foreground);
  font-weight: 400;
}
.urow.dim .ut {
  color: var(--muted-foreground);
  font-weight: 500;
}
.urow.more {
  cursor: pointer;
}
.lnk2 {
  font-size: 11.5px;
  color: var(--muted-foreground);
  padding-left: 21px;
}
.loc {
  width: 16px;
  height: 16px;
  display: grid;
  place-items: center;
  border-radius: 50%;
  box-shadow: inset 0 0 0 1px var(--subtle-foreground);
  font-size: 10px;
  color: var(--muted-foreground);
  flex: none;
}
.udiv {
  font-size: 11px;
  color: var(--subtle-foreground);
  height: 22px;
  display: flex;
  align-items: flex-end;
  padding: 0 6px 3px;
  border-top: 1px solid var(--border-soft);
  margin-top: 2px;
}
.ufoot {
  height: 34px;
  flex: none;
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 11.5px;
  border-top: 1px solid var(--border-soft);
  margin: 0 -12px;
  padding: 0 12px;
  white-space: nowrap;
}
.ufoot b {
  font-weight: 600;
}
.mu {
  color: var(--muted-foreground);
}
.lnk {
  border: 0;
  background: none;
  padding: 0;
  font: inherit;
  color: var(--foreground);
  font-weight: 600;
  text-decoration: underline;
  text-underline-offset: 3px;
  text-decoration-color: var(--subtle-foreground);
  cursor: pointer;
}
.bb {
  height: 24px;
  padding: 0 9px;
  border-radius: 6px;
  border: 0;
  background: var(--foreground);
  color: var(--card);
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font: inherit;
  font-size: 11.5px;
  cursor: pointer;
}
.bb.ghost {
  background: none;
  color: var(--foreground);
  box-shadow: inset 0 0 0 1px var(--border);
}
</style>
