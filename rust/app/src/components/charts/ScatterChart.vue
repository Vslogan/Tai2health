<script setup lang="ts">
/**
 * ScatterChart: labelled scatter / bubble (12-dense-varied §5 @1920: apps — days used vs avg minutes/day, top 8
 * labelled). Flat filled dots (85% opacity, card-coloured 1px ring), optional bubble size, dashed horizontal grid,
 * muted 10px ticks, the top `labelTop` points (by `size` or y) carry a small text label, compact shadcn tooltip. ECharts
 * via Chart.vue; point colours are CSS expressions resolved per theme (re-theme on dark toggle / `tai:palette`).
 *
 * Props:
 *   points: ScatterPoint[]        { id, name, x, y, size?, color? (default var(--chart-N) by index), sub? }
 *   xLabel?: string; yLabel?: string     axis names in the tooltip (default "x" / "y")
 *   xFormat?: (v: number) => string      default compact number
 *   yFormat?: (v: number) => string      default durShort
 *   xLog?: boolean                       log x axis (default false)
 *   labelTop?: number                    labelled points (default 8)
 *   sizeRange?: [number, number]         px diameter range when points carry `size` (default [6, 18])
 *   median?: boolean                     dashed median cross-lines (default false)
 *   height?: number | string             default "100%"
 *   emptyText?: string
 * Emits: select(id)   hover(id | null)
 */
import { computed } from "vue";
import Chart from "../Chart.vue";
import { ANIM, GRID_DASH, TICK_FS, alpha, compactNum, cssColor, durShort, tip, tipRow, tipSub, tipTitle, tokens, type ChartEvent } from "../../lib/charts";

export interface ScatterPoint {
  id: string | number;
  name: string;
  x: number;
  y: number;
  size?: number;
  color?: string;
  sub?: string;
}

const props = withDefaults(
  defineProps<{
    points: ScatterPoint[];
    xLabel?: string;
    yLabel?: string;
    xFormat?: (v: number) => string;
    yFormat?: (v: number) => string;
    xLog?: boolean;
    labelTop?: number;
    sizeRange?: [number, number];
    median?: boolean;
    height?: number | string;
    emptyText?: string;
  }>(),
  { xLabel: "x", yLabel: "y", xLog: false, labelTop: 8, sizeRange: () => [6, 18], median: false, height: "100%" },
);
const emit = defineEmits<{ select: [id: string | number]; hover: [id: string | number | null] }>();

const xf = (v: number) => (props.xFormat ? props.xFormat(v) : compactNum(Math.round(v)));
const yf = (v: number) => (props.yFormat ? props.yFormat(v) : durShort(v));
const pts = computed(() => props.points.filter((p) => Number.isFinite(p.x) && Number.isFinite(p.y) && (!props.xLog || p.x > 0)));
const empty = computed(() => !pts.value.length);
const med = (a: number[]) => {
  const s = a.slice().sort((x, y) => x - y);
  const m = s.length >> 1;
  return s.length ? (s.length % 2 ? s[m] : (s[m - 1] + s[m]) / 2) : 0;
};

const option = computed(() => {
  const t = tokens();
  const list = pts.value;
  const hasSize = list.some((p) => p.size != null);
  const smax = Math.max(1, ...list.map((p) => p.size ?? 0));
  const [s0, s1] = props.sizeRange;
  const rank = list
    .slice()
    .sort((a, b) => (hasSize ? (b.size ?? 0) - (a.size ?? 0) : b.y - a.y))
    .slice(0, props.labelTop)
    .map((p) => p.id);
  const labelled = new Set(rank);
  const axisLabel = { color: t.muted, fontSize: TICK_FS, margin: 6 };
  return {
    grid: { left: 4, right: 10, top: 10, bottom: 4, outerBoundsMode: "same", outerBoundsContain: "axisLabel" },
    tooltip: {
      trigger: "item",
      formatter: (p: any) => {
        const d = list[p.dataIndex];
        if (!d) return "";
        return tip(tipTitle(d.name), tipRow(p.color, props.xLabel, xf(d.x)), tipRow(null, props.yLabel, yf(d.y)), d.sub && tipSub(d.sub));
      },
    },
    xAxis: {
      type: props.xLog ? "log" : "value",
      scale: !props.xLog,
      axisLine: { show: false },
      axisTick: { show: false },
      splitLine: { show: false },
      axisLabel: { ...axisLabel, formatter: (v: number) => xf(v), hideOverlap: true },
    },
    yAxis: {
      type: "value",
      splitNumber: 3,
      axisLine: { show: false },
      axisTick: { show: false },
      splitLine: { show: true, lineStyle: { color: t.grid, type: GRID_DASH } },
      axisLabel: { ...axisLabel, formatter: (v: number) => yf(v) },
    },
    series: [
      {
        id: "sc",
        type: "scatter",
        data: list.map((p, i) => {
          const c = cssColor(p.color || `var(--chart-${(i % 8) + 1})`);
          return {
            value: [p.x, p.y],
            symbolSize: hasSize ? s0 + (s1 - s0) * Math.sqrt(Math.max(0, p.size ?? 0) / smax) : 8,
            itemStyle: { color: alpha(c, 0.85), borderColor: t.card, borderWidth: 1 },
            label: labelled.has(p.id)
              ? { show: true, formatter: p.name.length > 10 ? p.name.slice(0, 9) + "…" : p.name, position: "right", distance: 3, color: t.fg, fontSize: TICK_FS, fontFamily: t.font }
              : { show: false },
          };
        }),
        labelLayout: { hideOverlap: true },
        emphasis: { scale: 1.3, focus: "none" },
        animationDuration: ANIM.enter,
        animationEasing: ANIM.easing,
        ...(props.median && list.length > 2
          ? {
              markLine: {
                silent: true,
                symbol: "none",
                animation: false,
                lineStyle: { color: t.avg, type: GRID_DASH, width: 1 },
                label: { show: false },
                data: [{ xAxis: med(list.map((p) => p.x)) }, { yAxis: med(list.map((p) => p.y)) }],
              },
            }
          : {}),
      },
    ],
  };
});

function onClick(e: ChartEvent) {
  const p = pts.value[e.dataIndex];
  if (p) emit("select", p.id);
}
function onHover(e: ChartEvent | null) {
  emit("hover", e && e.dataIndex >= 0 ? (pts.value[e.dataIndex]?.id ?? null) : null);
}
</script>

<template>
  <Chart :option="option" :height="height" :empty="empty" :empty-text="emptyText" @click="onClick" @hover="onHover" />
</template>
