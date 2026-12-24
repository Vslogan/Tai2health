<script setup lang="ts">
// 分类列表 (design 16 §2, mock cat_rd2/combo p2.ledger). No title row: tool row (应用 | 网站 · search · + 新建), summary
// row (本周 46h · 已归类 46% · legend), then 未分类 (always first) and the used categories by period time — emoji ·
// name + N 个 · time · share · 比较词 · a progress line with a 1.5 px tick at the previous period. Unused categories:
// a two-column grid (上次 M/D) or, when the card has no room, one folded line that opens the same grid in a popover.
// Every row is a drop target for dragged 未分类 rows (MIME application/x-tai-members); click → members page,
// right-click → 编辑… / 设提醒… / 删除 (not on 未分类). Row heights come from the page's ledger fit (layout.ts).
import { computed, ref } from "vue";
import { t as tx, tn } from "../../i18n";
import T from "../../i18n/T";
import { catWords, cmpWord, lastText, nMembers, type CatPage, type CatRow, type CatalogKind } from "../../lib/categories";
import { normText } from "../../lib/catalog";
import { hideTip, showTip, tip, tipRow, tipTitle, tipDivider } from "../../lib/charts";
import { categoryTarget, reminderItem } from "../../lib/reminders";
import type { Sel } from "../../lib/time";
import { openMenu } from "../../lib/ui";
import { Button, Popover, SearchInput, Segmented } from "../ui";
import CatIcon from "./CatIcon.vue";
import { dur, hasDrag, readDrag, tipNote, type DragMembers } from "./draw";
import type { LedgerFit } from "./layout";

const props = defineProps<{
  kind: CatalogKind;
  sel: Sel;
  page: CatPage | null;
  fit: LedgerFit;
  narrow: boolean;
  /** category counts of both kinds (未分类 excluded) for the 应用 | 网站 tabs */
  counts: { app: number; site: number };
}>();
const emit = defineEmits<{
  "update:kind": [k: CatalogKind];
  open: [catId: number];
  create: [];
  edit: [catId: number];
  remove: [catId: number];
  drop: [p: { to: number; drag: DragMembers }];
}>();

const q = ref("");
const W = computed(() => catWords(props.sel));
const kindOpts = computed(() => [
  { value: "app", label: tx("common.apps"), count: props.counts.app },
  { value: "site", label: tx("common.sites"), count: props.counts.site },
]);
const kindModel = computed({
  get: () => props.kind,
  set: (v: string) => emit("update:kind", v === "site" ? "site" : "app"),
});

/** search: category name, or any member name (then only the matching members count for the tooltip highlight) */
const matchOf = computed(() => {
  const t = normText(q.value);
  const m = new Map<number, string[]>();
  if (!t || !props.page) return null;
  for (const r of props.page.rows) {
    if (normText(r.info.name).includes(t)) m.set(r.id, []);
    else {
      const hits = r.rows.filter((x) => normText(x.name).includes(t) || normText(x.short).includes(t)).map((x) => x.short);
      if (hits.length) m.set(r.id, hits);
    }
  }
  return m;
});
const rows = computed(() => (props.page?.rows ?? []).filter((r) => !matchOf.value || matchOf.value.has(r.id)));
const used = computed(() => rows.value.filter((r) => r.id === 0 || r.period > 0));
const idle = computed(() => rows.value.filter((r) => r.id !== 0 && r.period <= 0));
const tmax = computed(() => Math.max(1, ...(props.page?.rows ?? []).flatMap((r) => [r.period, r.prev])));
const total = computed(() => props.page?.period ?? 0);
const covered = computed(() => (total.value > 0 ? Math.round((100 * (props.page?.classified ?? 0)) / total.value) : 0));

function share(r: CatRow): string {
  if (!total.value || r.period / total.value < 0.01) return "";
  return `${Math.round((100 * r.period) / total.value)}%`;
}
const cmp = (r: CatRow) => cmpWord(r.period, r.prev, props.sel);

// ---------------------------------------------------------------- tooltip
const HEAD = "color:var(--muted-foreground);margin:2px 0";
function rowTip(ev: MouseEvent, r: CatRow) {
  const per = r.rows.filter((m) => m.period > 0).slice(0, 3);
  const all = [...r.rows].sort((a, b) => b.total - a.total).slice(0, 3);
  const hits = matchOf.value?.get(r.id) ?? [];
  showTip(
    ev,
    tip(
      tipTitle(`${r.info.name} · ${nMembers(props.kind, r.members, r.sites, r.windows)}`),
      per.length > 0 && tipNote(tx("cats.most", { period: W.value.within }), HEAD),
      ...per.map((m) => tipRow(null, m.short, dur(m.period), { icon: m.iconFile, kind: m.kind })),
      all.length > 0 && tipDivider(),
      all.length > 0 && tipNote(tx("cats.mostEver"), HEAD),
      ...all.map((m) => tipRow(null, m.short, dur(m.total), { icon: m.iconFile, kind: m.kind, muted: true })),
      hits.length > 0 && tipDivider(),
      hits.length > 0 && tipNote(tx("cats.list.match", { names: hits.slice(0, 6).join(tx("common.listSep")) }), "font-size:11px;color:var(--foreground)"),
      tipNote(tx(r.id ? "cats.list.rowTip" : "cats.tip.members"), "margin-top:4px"),
    ),
  );
}

// ---------------------------------------------------------------- menu
function menu(ev: MouseEvent, r: CatRow) {
  if (!r.id) return;
  ev.preventDefault();
  hideTip();
  openMenu(ev, [
    { label: tx("menu.edit"), icon: "edit", run: () => emit("edit", r.id) },
    reminderItem(categoryTarget(props.kind, r.info)),
    { label: tx("common.delete"), icon: "trash", danger: true, run: () => emit("remove", r.id) },
  ]);
}

// ---------------------------------------------------------------- drop
const over = ref<number | null>(null);
function dragOver(e: DragEvent, id: number) {
  if (!hasDrag(e)) return;
  e.preventDefault();
  if (e.dataTransfer) e.dataTransfer.dropEffect = "move";
  over.value = id;
}
function dragLeave(e: DragEvent, id: number) {
  const to = e.relatedTarget as Node | null;
  if (to && (e.currentTarget as HTMLElement).contains(to)) return;
  if (over.value === id) over.value = null;
}
function onDrop(e: DragEvent, id: number) {
  e.preventDefault();
  over.value = null;
  const d = readDrag(e);
  if (d && d.kind === props.kind) emit("drop", { to: id, drag: d });
}

const idleOpen = ref(false);
const rowStyle = computed(() => ({
  height: props.fit.row + "px",
  gridTemplateRows: `${props.fit.row >= 32 ? props.fit.row - 14 : props.fit.row - 9}px ${props.fit.row >= 32 ? 14 : 9}px`,
}));
</script>

<template>
  <section class="led" :class="{ nar: narrow }" :title="tx('cats.list.tip')">
    <div class="lh">
      <Segmented v-model="kindModel" :options="kindOpts" />
      <SearchInput v-model="q" class="srch" size="sm" :placeholder="tx(`cats.list.search.${kind}`)" :debounce="120" />
      <span class="sp" />
      <Button size="sm" icon="plus" @click="emit('create')">{{ tx("cats.list.new") }}</Button>
    </div>
    <div class="lsub">
      <span>{{ W.pw }} <b>{{ dur(total) }}</b></span>
      <span><T k="cats.list.covered" :p="{ p: covered }" /></span>
      <span class="sp" />
      <span class="lg"><i class="lgb" />{{ W.pw }}<i class="lgt" />{{ tx("period.prevHead", { period: W.prev }) }}</span>
    </div>
    <div class="lrows">
      <div
        v-for="r in used"
        :key="r.id"
        class="lrow"
        :class="{ unc: r.id === 0, tgt: over === r.id }"
        :style="rowStyle"
        @click="emit('open', r.id)"
        @contextmenu="menu($event, r)"
        @mouseenter="rowTip($event, r)"
        @mousemove="rowTip($event, r)"
        @mouseleave="hideTip"
        @dragover="dragOver($event, r.id)"
        @dragleave="dragLeave($event, r.id)"
        @drop="onDrop($event, r.id)"
      >
        <span class="e"><CatIcon :id="r.id" :icon-file="r.info.iconFile" :color="r.info.color" :size="17" /></span>
        <span class="n"><b>{{ r.info.name }}</b><em>{{ tx("cats.list.n", { n: r.members + r.sites + r.windows }) }}</em></span>
        <span class="tm">{{ dur(r.period) }}</span>
        <span class="sh">{{ share(r) }}</span>
        <span class="cmp" :class="cmp(r).kind">{{ cmp(r).text }}<span v-if="cmp(r).ratio" class="x"> {{ cmp(r).ratio }}</span></span>
        <span class="lbar">
          <i :class="{ h: r.id === 0 }" :style="{ width: (100 * r.period) / tmax + '%', background: r.id ? r.info.color : undefined }" />
          <b v-if="r.prev > 0" :style="{ left: (100 * r.prev) / tmax + '%' }" />
        </span>
        <span v-if="over === r.id" class="drop">{{ tx("cats.list.drop") }}</span>
      </div>
      <template v-if="idle.length">
        <template v-if="!fit.compactIdle">
          <div class="lsec">{{ tn("cats.list.idle", idle.length, { period: W.within }) }}</div>
          <div class="idles">
            <div
              v-for="r in idle"
              :key="r.id"
              class="lidle"
              :class="{ tgt: over === r.id }"
              :style="{ height: fit.idleH + 'px' }"
              @click="emit('open', r.id)"
              @contextmenu="menu($event, r)"
              @mouseenter="rowTip($event, r)"
              @mousemove="rowTip($event, r)"
              @mouseleave="hideTip"
              @dragover="dragOver($event, r.id)"
              @dragleave="dragLeave($event, r.id)"
              @drop="onDrop($event, r.id)"
            >
              <CatIcon :id="r.id" :icon-file="r.info.iconFile" :color="r.info.color" :size="15" :op="0.55" />
              <span class="n">{{ r.info.name }}<em>{{ tx("cats.list.n", { n: r.members + r.sites + r.windows }) }}</em></span>
              <span class="lw">{{ lastText(r.lastAny) }}</span>
            </div>
          </div>
        </template>
        <Popover v-else v-model:open="idleOpen" placement="bottom" align="start" :width="380" padding="sm">
          <template #trigger="{ toggle }">
            <div class="idl1" @click="toggle">
              <span>{{ tx("cats.list.idleMore", { n: idle.length, period: W.within }) }}</span>
              <span class="ems"><CatIcon v-for="r in idle.slice(0, 8)" :key="r.id" :id="r.id" :icon-file="r.info.iconFile" :color="r.info.color" :size="13" :op="0.6" /></span>
              <span class="sp" />
              <span class="chev">›</span>
            </div>
          </template>
          <div class="idles pop">
            <div
              v-for="r in idle"
              :key="r.id"
              class="lidle"
              :class="{ tgt: over === r.id }"
              @click="(idleOpen = false), emit('open', r.id)"
              @contextmenu="menu($event, r)"
              @dragover="dragOver($event, r.id)"
              @dragleave="dragLeave($event, r.id)"
              @drop="onDrop($event, r.id)"
            >
              <CatIcon :id="r.id" :icon-file="r.info.iconFile" :color="r.info.color" :size="15" :op="0.55" />
              <span class="n">{{ r.info.name }}<em>{{ tx("cats.list.n", { n: r.members + r.sites + r.windows }) }}</em></span>
              <span class="lw">{{ lastText(r.lastAny) }}</span>
            </div>
          </div>
        </Popover>
      </template>
      <div v-if="matchOf && !rows.length" class="none">{{ tx(`cats.list.none.${kind}`, { q }) }}</div>
    </div>
    <div v-if="fit.hint" class="lhint">{{ tx(`cats.list.hint.${kind}`) }}</div>
  </section>
</template>

<style scoped>
.led {
  height: 100%;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  background: var(--card);
  border: 1px solid var(--card-border);
  border-radius: 8px;
  box-shadow: var(--shadow-card);
  font-size: 12px;
}
.lh {
  height: 40px;
  flex: none;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 12px 0;
}
.srch {
  flex: 0 1 150px;
  min-width: 60px;
}
.sp {
  flex: 1;
}
/* what has no room (the legend first) wraps below and is hidden */
.lsub {
  height: 28px;
  flex: none;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0 14px;
  padding: 0 14px;
  overflow: hidden;
  line-height: 28px;
  font-size: 11.5px;
  color: var(--muted-foreground);
  white-space: nowrap;
}
.lsub :deep(b) {
  color: var(--foreground);
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}
.lg {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 10.5px;
  color: var(--subtle-foreground);
}
.lgb {
  width: 14px;
  height: 3px;
  border-radius: 2px;
  background: var(--muted-foreground);
  margin-left: 4px;
}
.lgt {
  width: 1.5px;
  height: 9px;
  background: var(--foreground);
  margin-left: 8px;
}
.lrows {
  flex: 1;
  min-height: 0;
  overflow-x: hidden;
  overflow-y: auto;
  scrollbar-width: thin;
  padding: 0 4px 4px;
}
.lrow {
  position: relative;
  display: grid;
  grid-template-columns: 22px minmax(60px, 1fr) 52px 34px 128px;
  align-items: center;
  column-gap: 6px;
  padding: 0 8px;
  border-radius: 6px;
  cursor: pointer;
}
.nar .lrow {
  grid-template-columns: 22px minmax(60px, 1fr) 52px 96px;
}
html:not(:lang(zh)) .nar .lrow {
  grid-template-columns: 22px minmax(60px, 1fr) 52px 88px;
}
.lrow:hover {
  background: var(--hover);
}
.lrow.unc {
  background: var(--cat-zone);
}
.lrow .e {
  grid-row: 1;
  display: grid;
  place-items: center;
}
.n {
  display: flex;
  align-items: baseline;
  gap: 6px;
  min-width: 0;
  white-space: nowrap;
  overflow: hidden;
}
.lrow .n b {
  font-weight: 600;
  font-size: 12.5px;
  overflow: hidden;
  text-overflow: ellipsis;
}
.n em {
  font-style: normal;
  font-size: 10.5px;
  color: var(--subtle-foreground);
}
.tm {
  text-align: right;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}
.sh {
  text-align: right;
  font-size: 11px;
  color: var(--muted-foreground);
  font-variant-numeric: tabular-nums;
}
.nar .sh {
  display: none;
}
.cmp {
  font-size: 11px;
  white-space: nowrap;
  padding-left: 6px;
  overflow: hidden;
  text-overflow: ellipsis;
}
.cmp.up {
  color: var(--primary-text);
}
.cmp.down {
  color: var(--muted-foreground);
}
.cmp.same {
  color: var(--subtle-foreground);
}
.cmp .x {
  color: var(--subtle-foreground);
  margin-left: 3px;
}
.lbar {
  grid-column: 2 / -1;
  grid-row: 2;
  position: relative;
  height: 3px;
  border-radius: 2px;
  background: var(--border-soft);
  align-self: start;
  margin-top: 2px;
}
.lbar i {
  position: absolute;
  left: 0;
  top: 0;
  bottom: 0;
  border-radius: 2px;
}
.lbar i.h {
  background: repeating-linear-gradient(135deg, var(--chart-uncategorized) 0 1.5px, transparent 1.5px 4px);
  box-shadow: inset 0 0 0 0.6px var(--chart-uncategorized);
}
.lbar b {
  position: absolute;
  top: -3px;
  width: 1.5px;
  height: 9px;
  background: var(--foreground);
  border-radius: 1px;
}
.tgt,
.lrow.tgt,
.lrow.unc.tgt {
  background: var(--cat-drop);
  box-shadow: inset 0 0 0 1px var(--cat-dropb);
}
.drop {
  position: absolute;
  right: 8px;
  top: 4px;
  font-size: 11px;
  font-weight: 600;
  background: var(--foreground);
  color: var(--card);
  border-radius: 5px;
  padding: 1px 7px;
  pointer-events: none;
}
.lsec {
  height: 24px;
  display: flex;
  align-items: flex-end;
  padding: 0 10px 4px;
  font-size: 11px;
  color: var(--subtle-foreground);
  border-top: 1px solid var(--border-soft);
  margin-top: 4px;
}
.idles {
  display: grid;
  grid-template-columns: 1fr 1fr;
  column-gap: 4px;
}
.nar .idles:not(.pop) {
  grid-template-columns: 1fr 1fr 1fr;
}
.idles.pop .lidle {
  height: 28px;
}
.lidle {
  position: relative;
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 0 8px;
  border-radius: 6px;
  font-size: 12px;
  color: var(--muted-foreground);
  white-space: nowrap;
  min-width: 0;
  cursor: pointer;
}
.lidle:hover {
  background: var(--hover);
}
.lidle .n {
  gap: 5px;
}
.nar .idles:not(.pop) .lidle .n em {
  display: none;
}
.lidle .lw {
  margin-left: auto;
  font-size: 10.5px;
  color: var(--subtle-foreground);
}
.idl1 {
  height: 30px;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 0 10px;
  margin-top: 4px;
  border-top: 1px solid var(--border-soft);
  font-size: 11.5px;
  color: var(--muted-foreground);
  cursor: pointer;
  white-space: nowrap;
}
.idl1:hover {
  background: var(--hover);
  border-radius: 6px;
}
.ems {
  display: flex;
  gap: 4px;
}
.chev {
  color: var(--subtle-foreground);
}
.lhint {
  height: 22px;
  flex: none;
  display: flex;
  align-items: center;
  padding: 0 14px 4px;
  font-size: 11px;
  color: var(--subtle-foreground);
  white-space: nowrap;
  overflow: hidden;
}
.none {
  padding: 16px 10px;
  color: var(--muted-foreground);
  font-size: 12px;
}
</style>
