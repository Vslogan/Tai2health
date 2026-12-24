<script setup lang="ts">
/**
 * MeterTable: dashboard-01 style ranked table with an inline meter column (12-dense-varied §4 "progress-bar table",
 * §5 D 应用排行 / H 网站). Dense 26px rows (`rowHeight`), icon + name, a coloured meter (row colour = category / web
 * colour), value, optional Δ and optional sparkline column. FILLS its container: with `fit` (default) it shows as many
 * rows as fit the available height (12 §3 "lists fill their card"). Pure HTML; colours are CSS expressions.
 *
 * Props:
 *   rows: MeterRow[]            { id, name, value, color?, icon?, kind?: "app" | "site", sub?, delta?, spark? }
 *                               delta = signed % (null → "新", undefined → no cell); spark = values (Sparkline)
 *   max?: number                meter denominator (default = largest value)
 *   total?: number              share denominator for `share` (default = sum)
 *   color?: string              default row colour (default var(--primary))
 *   format?: (v: number) => string   default durShort
 *   rowHeight?: number          px (default 26)
 *   meterHeight?: number        px (default 6)
 *   fit?: boolean               show only the rows that fit the height (default true)
 *   limit?: number              hard cap on rows (default 50)
 *   share?: boolean             "%" column (default false)
 *   delta?: boolean             Δ column (default: when any row has `delta`)
 *   spark?: boolean             sparkline column (default: when any row has `spark`)
 *   meterWidth?: string         meter column max CSS width (default "30%"; shrinks to 24px before the name does)
 *   header?: string[]           column header texts [name, meter, value, (Δ)] (default none)
 *   selected?: string | number | null
 *   emptyText?: string
 * Slots: icon="{ row }"  custom leading icon;  name="{ row }"  custom name cell
 * Emits: select(id)   hover(id | null)   menu({ id, event })
 */
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { t } from "../../i18n";
import AppIcon from "../AppIcon.vue";
import Sparkline from "./Sparkline.vue";
import MeterBar from "./MeterBar.vue";
import { durShort, pct } from "../../lib/charts";

export interface MeterRow {
  id: string | number;
  name: string;
  value: number;
  color?: string;
  icon?: string;
  kind?: "app" | "site";
  sub?: string;
  delta?: number | null;
  spark?: number[];
}

const props = withDefaults(
  defineProps<{
    rows: MeterRow[];
    max?: number;
    total?: number;
    color?: string;
    format?: (v: number) => string;
    rowHeight?: number;
    meterHeight?: number;
    fit?: boolean;
    limit?: number;
    share?: boolean;
    delta?: boolean;
    spark?: boolean;
    meterWidth?: string;
    header?: string[];
    selected?: string | number | null;
    emptyText?: string;
  }>(),
  {
    color: "var(--primary)",
    rowHeight: 26,
    meterHeight: 6,
    fit: true,
    limit: 50,
    share: false,
    delta: undefined,
    spark: undefined,
    meterWidth: "30%",
    selected: null,
  },
);
const emit = defineEmits<{ select: [id: string | number]; hover: [id: string | number | null]; menu: [p: { id: string | number; event: MouseEvent }] }>();
defineSlots<{ icon?: (p: { row: MeterRow }) => any; name?: (p: { row: MeterRow }) => any }>();

const box = ref<HTMLDivElement>();
const H = ref(0);
let ro: ResizeObserver | undefined;
onMounted(() => {
  ro = new ResizeObserver(() => (H.value = box.value?.clientHeight ?? 0));
  if (box.value) {
    ro.observe(box.value);
    H.value = box.value.clientHeight;
  }
});
onBeforeUnmount(() => ro?.disconnect());

const fmt = (v: number) => (props.format ? props.format(v) : durShort(v));
const sorted = computed(() => props.rows.filter((r) => r.value > 0).slice(0, props.limit));
const headH = computed(() => (props.header?.length ? 22 : 0));
const fitN = computed(() => {
  if (!props.fit || H.value <= 0) return sorted.value.length;
  return Math.max(1, Math.floor((H.value - headH.value + 1) / props.rowHeight));
});
const shown = computed(() => sorted.value.slice(0, fitN.value));
const peak = computed(() => props.max ?? Math.max(1, ...sorted.value.map((r) => r.value)));
const sum = computed(() => props.total ?? props.rows.reduce((a, r) => a + Math.max(0, r.value), 0));
const hasDelta = computed(() => props.delta ?? props.rows.some((r) => r.delta !== undefined));
const hasSpark = computed(() => props.spark ?? props.rows.some((r) => r.spark?.length));
const deltaText = (d: number | null | undefined) =>
  d === undefined ? "" : d === null ? t("cmp.cell.new") : d === 0 ? "0%" : `${d > 0 ? "+" : "−"}${Math.abs(d) >= 1000 ? Math.round(Math.abs(d) / 100) / 10 + "k" : Math.round(Math.abs(d))}%`;
const deltaCls = (d: number | null | undefined) => (d == null ? "nw" : d > 0 ? "up" : d < 0 ? "dn" : "");
const hov = ref<string | number | null>(null);
function enter(id: string | number) {
  hov.value = id;
  emit("hover", id);
}
function leave() {
  hov.value = null;
  emit("hover", null);
}
const cols = computed(() =>
  [
    "minmax(56px, 1fr)",
    `minmax(24px, ${props.meterWidth})`,
    "auto",
    props.share ? "34px" : "",
    hasDelta.value ? "38px" : "",
    hasSpark.value ? "52px" : "",
  ]
    .filter(Boolean)
    .join(" "),
);
</script>

<template>
  <div ref="box" class="mtb" :style="{ '--rh': rowHeight + 'px', '--cols': cols }">
    <div v-if="!shown.length" class="mtb-empty">{{ emptyText ?? t('common.noRecords') }}</div>
    <template v-else>
      <div v-if="header?.length" class="mtb-r mtb-h">
        <span v-for="(h, i) in header" :key="i" :class="{ r: i >= 2 }">{{ h }}</span>
      </div>
      <div
        v-for="r in shown"
        :key="r.id"
        class="mtb-r"
        :class="{ on: selected === r.id, off: hov != null && hov !== r.id }"
        @mouseenter="enter(r.id)"
        @mouseleave="leave"
        @click="emit('select', r.id)"
        @contextmenu.prevent="emit('menu', { id: r.id, event: $event })"
      >
        <span class="mtb-n">
          <slot name="icon" :row="r">
            <AppIcon v-if="r.icon !== undefined" :file="r.icon || undefined" :name="r.name" :size="14" :radius="r.kind === 'site' ? 7 : 3" />
            <i v-else class="sq" :style="{ background: r.color || color }" />
          </slot>
          <slot name="name" :row="r">
            <span class="nm" :title="r.name">{{ r.name }}</span>
            <span v-if="r.sub" class="sb">{{ r.sub }}</span>
          </slot>
        </span>
        <MeterBar :value="r.value" :max="peak" :color="r.color || color" :height="meterHeight" />
        <span class="v">{{ fmt(r.value) }}</span>
        <span v-if="share" class="p">{{ pct(r.value, sum) }}%</span>
        <span v-if="hasDelta" class="d" :class="deltaCls(r.delta)">{{ deltaText(r.delta) }}</span>
        <span v-if="hasSpark" class="s">
          <Sparkline v-if="r.spark?.length" :values="r.spark" :height="14" :color="r.color || color" :area="false" :dot="false" :stroke-width="1.5" />
        </span>
      </div>
    </template>
  </div>
</template>

<style scoped>
.mtb {
  display: flex;
  flex-direction: column;
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
}
.mtb-empty {
  flex: 1;
  display: grid;
  place-items: center;
  font-size: var(--fs-sm);
  color: var(--muted-foreground);
}
.mtb-r {
  flex: none;
  height: var(--rh);
  display: grid;
  grid-template-columns: var(--cols);
  align-items: center;
  column-gap: 8px;
  min-width: 0;
  padding: 0 2px;
  border-bottom: 1px solid var(--border-soft);
  font-size: var(--fs-base);
  cursor: pointer;
  transition: opacity 150ms, background-color 120ms;
}
.mtb-r:last-child {
  border-bottom: 0;
}
.mtb-r:not(.mtb-h):hover {
  background: color-mix(in oklab, var(--muted) 55%, transparent);
}
.mtb-r.on {
  background: var(--muted);
}
.mtb-r.off {
  opacity: 0.7;
}
.mtb-h {
  height: 22px;
  cursor: default;
  font-size: var(--fs-sm);
  color: var(--muted-foreground);
  border-bottom: 1px solid var(--border);
}
.mtb-h .r {
  text-align: right;
}
.mtb-n {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}
.sq {
  width: 8px;
  height: 8px;
  border-radius: 2px;
  flex: none;
}
.nm {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--foreground);
}
.sb {
  flex: none;
  font-size: var(--fs-sm);
  color: var(--muted-foreground);
}
.v,
.p,
.d {
  text-align: right;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
.v {
  font-weight: 500;
  color: var(--foreground);
  min-width: 40px;
}
.p,
.d {
  font-size: var(--fs-sm);
  color: var(--muted-foreground);
}
.d.up {
  color: var(--success);
}
.d.dn {
  color: var(--destructive);
}
.d.nw {
  color: var(--primary-text);
}
.s {
  display: flex;
  align-items: center;
  min-width: 0;
}
</style>
