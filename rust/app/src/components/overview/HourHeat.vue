<script setup lang="ts">
// E 时段热力 7×24 square grid (design/13 §8.2 heatmap width rule + §8.3 E). Owner: "热力图显然太宽了，缩小宽度" — the
// width comes from the cells, never from the card: cell = clamp(8, floor(min(availW / 24, availH / 7)) − 2, 22), cells
// are square, the grid is left-aligned and each day's total sits right after the last column. Compact mode (short
// labels "14一", totals "11h") when the full layout would push cells under 16px; in a narrow card (min window, or the
// page zoomed in) they get smaller than that rather than push the totals out.
// Cells may grow up to 1.9× taller than wide so the 7 rows fill the card height (no blank band under the axis).
// Primary = cell colour (5-step quantile ramp --heat-0..4, neutral → logo orange). Quiet secondary: the day total. The
// old column-sum strip is gone — it read as a clipped extra row and only repeated the footer's "最常在 x 点".
// A past day without records collapses into one dashed "无记录" bar; future days are outlined.
import { computed, ref, watchEffect } from "vue";
import { t } from "../../i18n";
import { dateText } from "../../i18n/fmt";
import { useSize } from "./useSize";
import { hideTip, hourRange, quantileLevels, showTip, textPx, tip, tipAppRow, tipRow, tipSub, tipTitle } from "../../lib/charts";
import { durShort } from "./fmt";
import { topAppsAt } from "./load";

const props = defineProps<{
  /** yyyy-MM-dd per row (bucket rows: the first day) */
  days: string[];
  titles: string[];
  /** rows × 24 seconds (bucket rows: per-day average); null = future row */
  values: (number[] | null)[];
  highlight?: number | null;
  /** row labels (default: "12/14 一" from `days`) and the label column width (default 40) */
  labels?: string[];
  labelW?: number;
  /** tooltip body under the title + 时长 row (default: the hour's top apps, fetched lazily per hour) */
  tipOf?: (row: number, hour: number) => string;
  /** label of the time row in the tooltip (default 时长; bucket rows: 每天平均) */
  valueLabel?: string;
  /** how much taller than wide a cell may grow to fill the height (default 1.9; few bucket rows pass more) */
  maxAspect?: number;
}>();
const emit = defineEmits<{ pick: [p: { row: number; day: string; hour: number; x: number; y: number }] }>();

const grid = computed(() => props.values.map((r) => (r ? Array.from({ length: 24 }, (_, h) => Math.max(0, Math.min(3600, r[h] ?? 0))) : null)));
const level = computed(() => quantileLevels(grid.value.flatMap((r) => r ?? [])));
const rowTot = computed(() => grid.value.map((r) => (r ? r.reduce((a, b) => a + b, 0) : null)));
const empty = computed(() => !grid.value.some((r) => r?.some((v) => v > 0)));

// ---------------------------------------------------------------- sizing
const root = ref<HTMLElement>();
const { w: boxW, h: boxH } = useSize(root);
const GAP = 2;
/** the given labels (weeks, months) are as wide in both modes */
const longest = computed(() => Math.ceil(Math.max(0, ...(props.labels ?? []).map((s) => textPx(s, "600 10px")))));
const FULL = computed(() => ({ label: Math.max(props.labelW ?? 40, longest.value), lgap: 6, tgap: 6, tot: 40 }));
const COMPACT = computed(() => ({ label: Math.max(24, longest.value), lgap: 4, tgap: 4, tot: 26 }));
const TICKS = 4 + 11; // gap + tick labels
const fit = (m: typeof FULL.value) => {
  const rows = Math.max(1, grid.value.length);
  const byW = (boxW.value - m.label - m.lgap - m.tgap - m.tot + GAP) / 24;
  const byH = (boxH.value - TICKS + GAP) / rows;
  return Math.floor(Math.min(byW, byH)) - GAP;
};
const compact = computed(() => fit(FULL.value) < 16);
const metrics = computed(() => (compact.value ? COMPACT.value : FULL.value));
const cell = computed(() => Math.max(8, Math.min(22, fit(metrics.value))));
/** rows fill the card's height (no blank band under the axis): a cell may grow up to 1.9× taller than wide; with many
 *  rows (months of a year, quarters) a row gets flatter than wide so every row still fits */
const cellH = computed(() => {
  const rows = Math.max(1, grid.value.length);
  // exact share of the height (rows × (h + row gap) + 11px tick row): fractional, so the last row ends on the axis
  // instead of leaving a floor() remainder of up to `rows` px under it (§9.6 no blank band)
  const byH = Math.floor(((boxH.value - 11) / rows - GAP) * 4) / 4;
  if (byH < cell.value) return Math.max(6, byH);
  return Math.max(cell.value, Math.min(Math.round(cell.value * (props.maxAspect ?? 1.9)), byH));
});
const gridW = computed(() => cell.value * 24 + GAP * 23);
const style = computed(() => ({
  "--cell": `${cell.value}px`,
  "--cellh": `${cellH.value}px`,
  gridTemplateColumns: `${metrics.value.label}px ${gridW.value}px ${metrics.value.tot}px`,
  gridTemplateRows: `repeat(${Math.max(1, grid.value.length)}, ${cellH.value}px) 11px`,
  columnGap: `${metrics.value.lgap}px`,
}));

const label = (day: string, r: number) => {
  if (props.labels) return props.labels[r] ?? "";
  return dateText(compact.value ? "date.rowDayTiny" : "date.rowDay", day);
};
const totText = (v: number | null) => {
  if (v == null || !(v > 0)) return "—";
  if (!compact.value) return durShort(v);
  return v >= 3600 ? `${Math.round(v / 3600)}h` : `${Math.round(v / 60)}m`;
};

// ---------------------------------------------------------------- hover / click
const hov = ref<{ r: number; c: number; x: number; y: number } | null>(null);
watchEffect(() => {
  const h = hov.value;
  if (!h) return;
  const day = props.days[h.r];
  const v = grid.value[h.r]?.[h.c] ?? 0;
  const head = tip(tipTitle(`${props.titles[h.r] ?? day} · ${hourRange(h.c)}`), tipRow(`var(--heat-${Math.max(1, level.value(v))})`, props.valueLabel ?? t("common.duration"), v > 0 ? durShort(v) : t("chart.noneDay")));
  let tail = "";
  if (v > 0 && props.tipOf) {
    tail = props.tipOf(h.r, h.c);
    if (tail) tail = `<div style="height:1px;background:var(--border);margin:4px 0"></div>${tail}`;
  } else if (v > 0 && day) {
    const top = topAppsAt(day, h.c, 3);
    tail = top == null ? tipSub("…") : top.map((a) => tipAppRow(a.app, durShort(a.seconds))).join("");
    if (tail) tail = `<div style="height:1px;background:var(--border);margin:4px 0"></div>${tail}`;
  }
  showTip({ clientX: h.x, clientY: h.y }, head + tail);
});
function onMove(ev: MouseEvent, r: number, c: number) {
  hov.value = { r, c, x: ev.clientX, y: ev.clientY };
}
function onLeave() {
  hov.value = null;
  hideTip();
}
function onClick(ev: MouseEvent, r: number, c: number) {
  const day = props.days[r];
  if (!day || !((grid.value[r]?.[c] ?? 0) > 0)) return;
  hideTip();
  hov.value = null;
  emit("pick", { row: r, day, hour: c, x: ev.clientX, y: ev.clientY });
}
</script>

<template>
  <div ref="root" class="hh-box">
    <div v-if="boxW > 0" class="hh" :class="{ empty, compact }" :style="style" @mouseleave="onLeave">
      <template v-for="(row, r) in grid" :key="r">
        <span class="rl" :class="{ hl: highlight === r }" :title="titles[r]">{{ label(days[r], r) }}</span>
        <span v-if="row && rowTot[r]! > 0" class="cells">
          <span
            v-for="c in 24"
            :key="c"
            class="c"
            :class="{ on: hov && hov.r === r && hov.c === c - 1 }"
            :style="{ background: `var(--heat-${level(row[c - 1])})` }"
            @mousemove="onMove($event, r, c - 1)"
            @click="onClick($event, r, c - 1)"
          />
        </span>
        <span v-else-if="row" class="none-row">{{ t("chart.noneDay") }}</span>
        <span v-else class="cells">
          <span v-for="c in 24" :key="c" class="c fut" />
        </span>
        <span class="rt tnum" :class="{ hl: highlight === r }">{{ totText(rowTot[r]) }}</span>
      </template>
      <span />
      <span class="ticks">
        <span v-for="c in 24" :key="c">{{ (c - 1) % 6 === 0 ? c - 1 : "" }}</span>
      </span>
      <span />
    </div>
    <div v-if="empty" class="none">{{ t("common.noRecords") }}</div>
  </div>
</template>

<style scoped>
.hh-box {
  position: relative;
  width: 100%;
  height: 100%;
  min-height: 0;
  overflow: hidden;
}
.hh {
  display: grid;
  row-gap: 2px;
  justify-content: start;
  align-content: start;
}
.rl,
.rt {
  display: flex;
  align-items: center;
  font-size: 10px;
  line-height: 1;
  color: var(--muted-foreground);
  white-space: nowrap;
}
.rl {
  justify-content: flex-end;
}
.rl.hl,
.rt.hl {
  color: var(--foreground);
  font-weight: 600;
}
.rt {
  justify-content: flex-start;
}
.cells,
.ticks {
  display: grid;
  grid-template-columns: repeat(24, var(--cell));
  column-gap: 2px;
}
.c {
  width: var(--cell);
  height: var(--cellh, var(--cell));
  border-radius: 3px;
  cursor: pointer;
  transition: background-color 200ms;
}
.c.fut {
  background: transparent;
  box-shadow: inset 0 0 0 1px var(--border-soft);
  cursor: default;
}
.c.on {
  box-shadow: inset 0 0 0 1.5px var(--foreground);
}
.none-row {
  display: flex;
  align-items: center;
  justify-content: center;
  border: 1px dashed var(--border);
  border-radius: 3px;
  font-size: 10px;
  color: var(--muted-foreground);
  background: color-mix(in oklab, var(--muted) 40%, transparent);
}
.hh.empty .c {
  opacity: 0.6;
}
.ticks span {
  font-size: 10px;
  line-height: 11px;
  color: var(--muted-foreground);
  white-space: nowrap;
}
.none {
  position: absolute;
  inset: 0;
  display: grid;
  place-items: center;
  font-size: var(--fs-sm);
  color: var(--muted-foreground);
  pointer-events: none;
}
</style>
