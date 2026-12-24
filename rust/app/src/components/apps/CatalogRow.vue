<script setup lang="ts">
// One 30 px row of the Apps-page list (design 14 §2.4 / §2.6, mock final.png / final_hover.png).
// Cells: checkbox · icon + name (+ muted process / domain, hidden when it would get < 56 px) · 分类 (dot + name, caret on
// hover → inline dropdown) · 最近使用 · period time · 比上期 words · 一共 · 占比 · 第一次用 · 用过几天 · 常用时段 strip ·
// 近 30 天 bars · chevron. Sparks arrive lazily (`spark` undefined → the two visual cells stay empty).
import { computed } from "vue";
import { t, tn } from "../../i18n";
import type { Spark } from "../../lib/api";
import { cmpCell, durShort, firstDayText, lastUsedText, shareText, type CatalogItem } from "../../lib/catalog";
import type { Sel } from "../../lib/time";
import AppIcon from "../AppIcon.vue";
import Icon from "../Icon.vue";
import { cellName, subFits, type CatLook, type ColDef } from "./listCols";

/** Per-list context shared by every row (one object, so rows only re-render when it really changes). */
export interface RowCtx {
  sel: Sel;
  /** yyyy-MM-dd of the period start (比上期 新来的). */
  periodStart: string;
  /** Sum of period seconds over the visible rows (占比). */
  periodTotal: number;
  /** Days to divide the period time by for 日均; 0 = no average (a single day). */
  avgDays: number;
  now: Date;
  /** Show the muted process / domain (⋯ 进程名 / 域名). */
  showSub: boolean;
}

const props = defineProps<{
  item: CatalogItem;
  cols: ColDef[];
  gtc: string;
  nameW: number;
  ctx: RowCtx;
  look: CatLook;
  /** Icon colour for the bars / strip. */
  color: string;
  spark?: Spark;
  selected: boolean;
  /** ≥ 1 row selected: every row shows its (empty) checkbox. */
  selMode: boolean;
  /** Keyboard focus. */
  focused: boolean;
  /** This row's category dropdown is open. */
  catOpen: boolean;
  /** This row's context menu is open: keep the full hover look. */
  ctxOpen?: boolean;
}>();
const emit = defineEmits<{
  open: [e: MouseEvent];
  toggle: [e: MouseEvent];
  menu: [e: MouseEvent];
  cat: [el: HTMLElement];
}>();

const it = computed(() => props.item);
const has = (k: string) => props.cols.some((c) => c.key === k);
const sub = computed(() => (props.ctx.showSub && it.value.sub && subFits(props.nameW, it.value.name) ? it.value.sub : ""));
const tip = computed(() => (it.value.sub ? `${it.value.name} · ${it.value.sub}` : it.value.kind === "app" ? `${it.value.name} · ${it.value.key}` : it.value.name));
const last = computed(() => lastUsedText(it.value.lastUsed, props.ctx.now));
const cmp = computed(() => (has("cmp") ? cmpCell(it.value, props.ctx.sel, props.ctx.periodStart) : null));
const used = computed(() => it.value.period > 0);

const W30 = 60;
const H30 = 14;
const bars = computed(() => {
  const d = props.spark?.d30;
  if (!d || !has("tr")) return null;
  const mx = Math.max(...d);
  if (mx <= 0) return [];
  return d.map((v, i) => (v > 0 ? { x: i * 2, h: Math.max(1.5, (H30 * v) / mx) } : null)).filter((b): b is { x: number; h: number } => !!b);
});
const strip = computed(() => {
  const h = props.spark?.hours;
  if (!h || !has("pr")) return null;
  const mx = Math.max(...h);
  if (mx <= 0) return [];
  return h.map((v, i) => ({ x: i * 3.5, o: 0.06 + 0.84 * Math.pow(v / mx, 1.2) }));
});

function onClick(e: MouseEvent) {
  if (e.ctrlKey || e.metaKey || e.shiftKey) emit("toggle", e);
  else emit("open", e);
}
function onCat(e: MouseEvent) {
  e.stopPropagation();
  emit("cat", e.currentTarget as HTMLElement);
}
function onBox(e: MouseEvent) {
  e.stopPropagation();
  emit("toggle", e);
}
</script>

<template>
  <div
    class="crow"
    :class="{ sel: selected, idle: !used, kf: focused, selmode: selMode, ign: item.ignored, copen: catOpen, hov: ctxOpen }"
    :style="{ gridTemplateColumns: gtc }"
    role="row"
    :aria-selected="selected"
    @click="onClick"
    @contextmenu.prevent="emit('menu', $event)"
  >
    <template v-for="c in cols" :key="c.key">
      <div v-if="c.key === 'cb'" class="c cb" role="cell" @click="onBox" @mousedown.prevent>
        <span class="box" :class="{ on: selected }"><Icon v-if="selected" name="check" :size="10" :stroke="2.6" /></span>
      </div>
      <div v-else-if="c.key === 'name'" class="c name" role="cell">
        <Icon v-if="item.kind === 'site' && !item.iconFile" name="globe" :size="15" class="noic" />
        <AppIcon v-else :file="item.iconFile" :name="item.name" :size="16" :radius="3" />
        <span class="nm" :title="tip">{{ item.name }}</span>
        <span v-if="sub" class="sub">{{ sub }}</span>
      </div>
      <div v-else-if="c.key === 'cat'" class="c cat" role="cell" :title="t('menu.list.category')" @click="onCat">
        <i class="dot" :class="{ none: look.color === null }" :style="look.color ? { background: look.color } : undefined" />
        <span class="cn" :class="{ unc: look.id === 0 }">{{ cellName(look) }}</span>
        <span v-if="item.ignored" class="tag">{{ t("apps.ignored") }}</span>
        <Icon name="down" :size="10" :stroke="2.2" class="caret" />
      </div>
      <div v-else-if="c.key === 'last'" class="c last" role="cell" :class="{ mu: !last.recent }">{{ last.text }}</div>
      <div v-else-if="c.key === 't'" class="c r" role="cell">
        <b v-if="used">{{ durShort(item.period) }}</b><span v-else class="mu2">—</span>
        <span v-if="used && ctx.avgDays" class="avg" :title="tn('apps.avg.tip', ctx.avgDays, { dur: durShort(item.period / ctx.avgDays) })">{{ t("apps.avg", { dur: durShort(item.period / ctx.avgDays) }) }}</span>
      </div>
      <div v-else-if="c.key === 'cmp'" class="c cmp" role="cell">
        <span v-if="cmp" :class="`k-${cmp.kind}`">{{ cmp.text }}</span>
      </div>
      <div v-else-if="c.key === 'ever'" class="c r" role="cell">{{ durShort(item.total) }}</div>
      <div v-else-if="c.key === 'share'" class="c r" role="cell" :class="{ mu2: shareText(item.period, ctx.periodTotal) === '—' }">
        {{ shareText(item.period, ctx.periodTotal) }}
      </div>
      <div v-else-if="c.key === 'first'" class="c r mu" role="cell">{{ firstDayText(item.firstDay, ctx.now) }}</div>
      <div v-else-if="c.key === 'nd'" class="c r mu" role="cell">{{ tn("common.nDays", item.days) }}</div>
      <div v-else-if="c.key === 'pr'" class="c viz" role="cell">
        <svg v-if="strip && strip.length" width="84" height="12" aria-hidden="true">
          <rect v-for="(s, i) in strip" :key="i" :x="s.x" y="1" width="2.9" height="10" rx="1" :fill="color" :opacity="s.o" />
        </svg>
        <span v-else-if="strip" class="mu2">—</span>
      </div>
      <div v-else-if="c.key === 'tr'" class="c viz" role="cell">
        <svg v-if="bars && bars.length" :width="W30" :height="H30" aria-hidden="true">
          <line x1="0" :x2="W30" :y1="H30 - 0.5" :y2="H30 - 0.5" class="base" />
          <rect v-for="b in bars" :key="b.x" :x="b.x" :y="H30 - b.h" width="1.4" :height="b.h" :fill="color" />
        </svg>
        <span v-else-if="bars" class="mu2">—</span>
      </div>
      <div v-else-if="c.key === 'chev'" class="c chev" role="cell"><Icon name="right" :size="12" :stroke="2" /></div>
    </template>
  </div>
</template>

<style scoped>
.crow {
  display: grid;
  align-items: center;
  column-gap: 6px;
  height: 30px;
  padding: 0 8px;
  border-radius: 6px;
  font-size: 12px;
  font-variant-numeric: tabular-nums;
  cursor: pointer;
  white-space: nowrap;
}
.crow:hover,
.crow.copen,
.crow.hov {
  background: var(--muted);
}
.crow.sel {
  background: var(--row-sel);
}
.crow.sel:hover {
  background: color-mix(in oklab, var(--row-sel) 70%, var(--muted));
}
.crow.kf {
  box-shadow: inset 0 0 0 1px var(--ring);
}
.c {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}
.c.r {
  text-align: right;
}
.mu {
  color: var(--muted-foreground);
}
.mu2 {
  color: var(--subtle-foreground);
}
b {
  font-weight: 600;
}
/* second line of the period cell */
.avg {
  display: block;
  font-size: var(--fs-xs);
  line-height: 11px;
  color: var(--subtle-foreground);
}
.c.r:has(.avg) {
  line-height: 14px;
}

/* checkbox: visible on hover; everywhere in selection mode */
.c.cb {
  display: grid;
  place-items: center;
  overflow: visible;
  height: 100%;
}
.box {
  display: grid;
  place-items: center;
  width: 14px;
  height: 14px;
  border-radius: min(4px, 35%); /* never as round as a radio button */
  box-shadow: inset 0 0 0 1px var(--subtle-foreground);
  color: var(--btn-primary-foreground);
  opacity: 0;
}
.crow:hover .box,
.hov .box,
.selmode .box,
.kf .box {
  opacity: 1;
}
.box.on {
  opacity: 1;
  background: var(--btn-primary);
  box-shadow: none;
}

/* name */
.c.name {
  display: flex;
  align-items: center;
  gap: 8px;
}
.noic {
  flex: none;
  color: var(--subtle-foreground);
  margin: 0 0.5px;
}
.nm {
  font-weight: 500;
  overflow: hidden;
  text-overflow: ellipsis;
  flex: 0 1 auto;
  min-width: 48px;
  line-height: 22px;
}
.crow:hover .nm,
.hov .nm {
  text-decoration: underline;
  text-decoration-thickness: 1px;
  text-underline-offset: 3px;
  text-decoration-color: color-mix(in oklab, var(--foreground) 60%, transparent);
}
.idle .nm {
  font-weight: 400;
  color: var(--muted-foreground);
}
.sub {
  font-size: 11px;
  color: var(--subtle-foreground);
  overflow: hidden;
  text-overflow: ellipsis;
  flex: 0 10000 auto;
  min-width: 0;
}

/* 分类 */
.c.cat {
  display: flex;
  align-items: center;
  gap: 5px;
  height: 22px;
  border-radius: 4px;
}
.dot {
  flex: none;
  width: 7px;
  height: 7px;
  border-radius: 50%;
}
.dot.none {
  box-shadow: inset 0 0 0 1px var(--subtle-foreground);
}
.cn {
  font-size: 11.5px;
  color: var(--muted-foreground);
  overflow: hidden;
  text-overflow: ellipsis;
  min-width: 0;
}
.cn.unc {
  color: var(--subtle-foreground);
}
.crow:hover .cn,
.hov .cn,
.copen .cn {
  color: var(--foreground);
}
.caret {
  flex: none;
  color: var(--muted-foreground);
  display: none;
}
.crow:hover .caret,
.hov .caret,
.copen .caret {
  display: block;
}
.tag {
  flex: none;
  font-size: 10px;
  line-height: 14px;
  padding: 0 3px;
  border-radius: 3px;
  background: var(--muted);
  color: var(--muted-foreground);
}
.ign .nm {
  color: var(--muted-foreground);
}

/* 比上期 */
.c.cmp {
  padding-left: 6px;
  font-size: 11.5px;
}
.k-up {
  color: var(--cmp-up);
}
.k-down,
.k-none {
  color: var(--muted-foreground);
}
.k-same,
.k-empty {
  color: var(--subtle-foreground);
}

/* visuals */
.c.viz {
  padding-left: 14px;
  display: flex;
  align-items: center;
  overflow: visible;
}
.c.viz svg {
  display: block;
  overflow: visible;
}
.base {
  stroke: var(--border);
  stroke-width: 1;
}

.c.chev {
  display: grid;
  place-items: center;
  color: var(--foreground);
  opacity: 0;
  overflow: visible;
}
.crow:hover .chev,
.hov .chev,
.kf .chev {
  opacity: 0.85;
}
</style>
