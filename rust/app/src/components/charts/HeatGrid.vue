<script setup lang="ts">
/**
 * HeatGrid: N × M heat matrix (12-dense-varied §4: "7×24 heatmap" — days/weekdays × hours). Rounded cells on a 5-level
 * quantile ramp from the neutral muted cell to the FULL colour (`--heat-0..4` for the primary, `--heat-web-*` for
 * var(--web), else color-mix of `color` over `--heat-0`), so palette re-rolls re-theme live (pure HTML + CSS vars).
 * Cells stretch to fill the container (fill both axes); sparse column ticks; optional less → more legend.
 *
 * Props:
 *   rows: string[]                    row labels (e.g. ["一","二",…] or ["12/08", …])
 *   values: number[][]                rows × cols (seconds by default); missing cells = 0
 *   cols?: string[]                   column labels (default "0".."23")
 *   colTicks?: number[]               columns that show their label (default [0, 6, 12, 18] for 24 cols, else every ⌈n/6⌉)
 *   color?: string                    ramp colour (default var(--primary) → --heat-*; var(--web) → --heat-web-*)
 *   format?: (v: number) => string    tooltip value (default dur)
 *   rowTitles?: string[]              tooltip titles per row (default = rows)
 *   colTitle?: (c: number) => string  tooltip column text (default "HH:00–HH+1:00" for 24 cols, else cols[c])
 *   tooltip?: boolean                 built-in tooltip card on hover (default true)
 *   legend?: boolean                  "少 ▢▢▢▢▢ 多" under the grid (default false)
 *   gap?: number                      px between cells (default 2)
 *   radius?: number                   cell corner radius px (default 2)
 *   rowLabelWidth?: number            px (default auto = widest label)
 *   selected?: [number, number] | null   outlined cell
 *   highlightRow?: number | null      row label in foreground + bold (e.g. today)
 *   height?: number | string          default "100%"
 *   emptyText?: string
 * Emits: hover({ row, col, value, event } | null)   pick({ row, col, value, event })   (click a cell)
 */
import { computed, ref } from "vue";
import { t } from "../../i18n";
import { dur } from "../../lib/time";
import { corner } from "../../lib/corners";
import { hideTip, hourRange, quantileLevels, showTip, tip, tipRow, tipTitle } from "../../lib/charts";

export interface HeatCellEvent {
  row: number;
  col: number;
  value: number;
  event: MouseEvent;
}

const props = withDefaults(
  defineProps<{
    rows: string[];
    values: number[][];
    cols?: string[];
    colTicks?: number[];
    color?: string;
    format?: (v: number) => string;
    rowTitles?: string[];
    colTitle?: (c: number) => string;
    tooltip?: boolean;
    legend?: boolean;
    gap?: number;
    radius?: number;
    rowLabelWidth?: number;
    selected?: [number, number] | null;
    highlightRow?: number | null;
    height?: number | string;
    emptyText?: string;
  }>(),
  {
    color: "var(--primary)",
    tooltip: true,
    legend: false,
    gap: 2,
    radius: 2,
    selected: null,
    highlightRow: null,
    height: "100%",
  },
);
const emit = defineEmits<{ hover: [e: HeatCellEvent | null]; pick: [e: HeatCellEvent] }>();

const nCols = computed(() => props.cols?.length ?? Math.max(24, ...props.values.map((r) => r?.length ?? 0)));
const colLabels = computed(() => props.cols ?? Array.from({ length: nCols.value }, (_, i) => String(i)));
const ticks = computed(() => {
  if (props.colTicks) return new Set(props.colTicks);
  const n = nCols.value;
  const step = n === 24 ? 6 : Math.max(1, Math.ceil(n / 6));
  return new Set(Array.from({ length: n }, (_, i) => i).filter((i) => i % step === 0));
});
const grid = computed(() => props.rows.map((_, r) => Array.from({ length: nCols.value }, (_, c) => Math.max(0, Number(props.values[r]?.[c]) || 0))));
const flat = computed(() => grid.value.flat());
const empty = computed(() => !flat.value.some((v) => v > 0));
const level = computed(() => quantileLevels(flat.value));

/** Ramp step k (0..4) as a live CSS expression. */
const PCT = [0, 28, 52, 76, 100];
function rampVar(k: number): string {
  const c = props.color.replace(/\s+/g, "");
  if (c === "var(--primary)" || c === "var(--palette-primary)") return `var(--heat-${k})`;
  if (c === "var(--web)") return `var(--heat-web-${k})`;
  if (k === 0) return "var(--heat-0)";
  return k === 4 ? props.color : `color-mix(in oklab, ${props.color} ${PCT[k]}%, var(--heat-0))`;
}
const ramp = computed(() => [0, 1, 2, 3, 4].map(rampVar));

const fmt = (v: number) => (props.format ? props.format(v) : dur(v));
const colText = (c: number) => (props.colTitle ? props.colTitle(c) : nCols.value === 24 ? hourRange(c) : colLabels.value[c]);
const hov = ref<[number, number] | null>(null);

function onMove(ev: MouseEvent, r: number, c: number) {
  const v = grid.value[r][c];
  if (!hov.value || hov.value[0] !== r || hov.value[1] !== c) {
    hov.value = [r, c];
    emit("hover", { row: r, col: c, value: v, event: ev });
  }
  if (props.tooltip) showTip(ev, tip(tipTitle(`${props.rowTitles?.[r] ?? props.rows[r]} · ${colText(c)}`), tipRow(ramp.value[Math.max(1, level.value(v))], t("common.duration"), v > 0 ? fmt(v) : t("chart.noneDay"))));
}
function onLeave() {
  hov.value = null;
  emit("hover", null);
  hideTip();
}
function onClick(ev: MouseEvent, r: number, c: number) {
  emit("pick", { row: r, col: c, value: grid.value[r][c], event: ev });
}
const isSel = (r: number, c: number) => !!props.selected && props.selected[0] === r && props.selected[1] === c;
const rootStyle = computed(() => ({
  height: typeof props.height === "number" ? props.height + "px" : props.height,
  "--hg-gap": props.gap + "px",
  "--hg-r": corner(props.radius) + "px",
  "--hg-lw": props.rowLabelWidth ? props.rowLabelWidth + "px" : "max-content",
  "--hg-cols": nCols.value,
  "--hg-rows": Math.max(1, props.rows.length),
}));
</script>

<template>
  <div class="hg" :style="rootStyle">
    <div class="hg-body" :class="{ empty }" @mouseleave="onLeave">
      <template v-for="(row, r) in grid" :key="r">
        <span class="hg-rl" :class="{ hl: highlightRow === r }" :title="rowTitles?.[r]">{{ rows[r] }}</span>
        <span class="hg-row">
          <span
            v-for="(v, c) in row"
            :key="c"
            class="hg-c"
            :class="{ sel: isSel(r, c), on: hov && hov[0] === r && hov[1] === c }"
            :style="{ background: ramp[level(v)] }"
            @mousemove="onMove($event, r, c)"
            @click="onClick($event, r, c)"
          />
        </span>
      </template>
      <span class="hg-rl" />
      <span class="hg-ticks">
        <span v-for="(l, c) in colLabels" :key="c" class="hg-t">{{ ticks.has(c) ? l : "" }}</span>
      </span>
    </div>
    <div v-if="empty" class="hg-empty">{{ emptyText ?? t('common.noRecords') }}</div>
    <div v-if="legend" class="hg-lg">
      <span>{{ t('chart.less') }}</span>
      <i v-for="k in 5" :key="k" :style="{ background: ramp[k - 1] }" />
      <span>{{ t('chart.more') }}</span>
    </div>
  </div>
</template>

<style scoped>
.hg {
  position: relative;
  display: flex;
  flex-direction: column;
  gap: 4px;
  width: 100%;
  min-width: 0;
  min-height: 0;
}
.hg-body {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template-columns: var(--hg-lw) minmax(0, 1fr);
  /* N data rows share the height; the tick row is auto */
  grid-template-rows: repeat(var(--hg-rows), minmax(0, 1fr)) auto;
  row-gap: var(--hg-gap);
  column-gap: 4px;
}
.hg-body.empty .hg-c {
  opacity: 0.6;
}
.hg-rl {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  min-height: 0;
  overflow: hidden;
  font-size: var(--fs-tick, 10px);
  line-height: 1;
  color: var(--muted-foreground);
  white-space: nowrap;
}
.hg-rl.hl {
  color: var(--foreground);
  font-weight: 600;
}
.hg-row,
.hg-ticks {
  display: grid;
  grid-template-columns: repeat(var(--hg-cols), minmax(0, 1fr));
  column-gap: var(--hg-gap);
  min-width: 0;
  min-height: 0;
}
.hg-c {
  min-height: 2px;
  border-radius: var(--hg-r);
  cursor: pointer;
  transition: background-color 200ms, box-shadow 120ms;
}
.hg-c.on {
  box-shadow: inset 0 0 0 1.5px var(--foreground);
}
.hg-c.sel {
  box-shadow: inset 0 0 0 1.5px var(--foreground), 0 0 0 1px var(--card);
}
.hg-t {
  font-size: var(--fs-tick, 10px);
  line-height: 12px;
  color: var(--muted-foreground);
  white-space: nowrap;
  overflow: visible;
}
.hg-empty {
  position: absolute;
  inset: 0;
  display: grid;
  place-items: center;
  font-size: var(--fs-sm);
  color: var(--muted-foreground);
  pointer-events: none;
}
.hg-lg {
  flex: none;
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 3px;
  font-size: var(--fs-tick, 10px);
  line-height: 12px;
  color: var(--muted-foreground);
}
.hg-lg i {
  width: 9px;
  height: 9px;
  border-radius: 2px;
}
.hg-lg span:first-child {
  margin-right: 2px;
}
.hg-lg span:last-child {
  margin-left: 2px;
}
</style>
