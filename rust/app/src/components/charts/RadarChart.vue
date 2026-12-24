<script setup lang="ts">
/**
 * RadarChart: shadcn radar chart (09 §3), e.g. weekday profile (一…日) or category mix. One or more series on shared
 * axes, 2px outline + 30% fill per series, dots on the vertices, dashed polygon grid in the border colour, muted
 * 10.5px axis names, shadcn tooltip card, square legend below when there are several series. ECharts via Chart.vue;
 * colours from the live palette (re-theme on dark toggle / `tai:palette`).
 *
 * Props:
 *   axes: string[]                      axis names (≥ 3), e.g. ["一","二","三","四","五","六","日"]
 *   series: RadarSeries[]               { key?, name, values (one per axis), color?, dashed? }
 *   max?: number                        shared max (default = largest value × 1.1, nice-rounded for durations)
 *   shape?: "polygon" | "circle"        grid shape (default polygon)
 *   dots?: boolean                      vertex dots (default true)
 *   fillOpacity?: number                area opacity (default 0.3; dashed series get ⅓)
 *   format?: (v: number) => string      tooltip formatter (default durShort)
 *   titles?: string[]                   tooltip names per axis (default = axes, e.g. "周一" instead of "一")
 *   legend?: boolean                    default: when there is more than one series
 *   height?: number | string            default 220 (includes the legend); "100%" fills the parent
 *   radius?: string                     radar radius (default "72%")
 *   emptyText?: string
 * Emits: pick(axisIndex)     click on an axis name
 *        select(seriesIndex) click on a series polygon
 */
import { computed } from "vue";
import Chart from "../Chart.vue";
import { TICK_FS, alpha, durShort, normalizeColor, resolveColor, tip, tipRow, tipTitle, tokens, type ChartEvent } from "../../lib/charts";

export interface RadarSeries {
  key?: string | number;
  name: string;
  values: number[];
  color?: string;
  dashed?: boolean;
}

const props = withDefaults(
  defineProps<{
    axes: string[];
    series: RadarSeries[];
    max?: number;
    shape?: "polygon" | "circle";
    dots?: boolean;
    fillOpacity?: number;
    format?: (v: number) => string;
    titles?: string[];
    legend?: boolean;
    height?: number | string;
    emptyText?: string;
    /** Radar radius (ECharts %; default "72%"). */
    radius?: string;
  }>(),
  { radius: "72%", shape: "polygon", dots: true, fillOpacity: 0.3, legend: undefined, height: 220 },
);
const emit = defineEmits<{ pick: [axisIndex: number]; select: [seriesIndex: number] }>();

const fmt = (v: number) => (props.format ? props.format(v) : durShort(v));
const list = computed(() => {
  const t = tokens();
  return props.series.map((s, i) => ({
    ...s,
    key: s.key ?? `${i}:${s.name}`,
    color: s.color ? (s.color.startsWith("var(") ? resolveColor(s.color) : normalizeColor(s.color)) : t.palette[i % 8],
    values: props.axes.map((_, k) => Math.max(0, Number(s.values[k]) || 0)),
  }));
});
const empty = computed(() => props.axes.length < 3 || !list.value.some((s) => s.values.some((v) => v > 0)));
const showLegend = computed(() => (props.legend ?? list.value.length > 1) && !empty.value);

const option = computed(() => {
  const t = tokens();
  const peak = Math.max(1, ...list.value.flatMap((s) => s.values));
  const max = props.max ?? niceTop(peak * 1.1);
  const titles = props.titles ?? props.axes;
  return {
    tooltip: {
      trigger: "item",
      formatter: (p: any) => {
        const s = list.value[p.seriesIndex];
        if (!s) return "";
        return tip(
          tipTitle(s.name),
          ...props.axes.map((_, k) => tipRow(null, titles[k] ?? props.axes[k], fmt(s.values[k]))),
        );
      },
    },
    radar: {
      shape: props.shape,
      triggerEvent: true,
      radius: props.radius,
      center: ["50%", "52%"],
      splitNumber: 4,
      indicator: props.axes.map((name) => ({ name, max })),
      axisName: { color: t.muted, fontSize: TICK_FS, fontFamily: t.font },
      axisNameGap: 4,
      splitLine: { lineStyle: { color: t.grid, type: [3, 3], width: 1 } },
      splitArea: { show: false },
      axisLine: { lineStyle: { color: t.grid, width: 1 } },
    },
    series: [
      {
        id: "radar",
        type: "radar",
        symbol: "circle",
        symbolSize: props.dots ? 5 : 0,
        emphasis: { focus: "self", lineStyle: { width: 2.5 } },
        blur: { lineStyle: { opacity: 0.35 }, areaStyle: { opacity: 0.08 }, itemStyle: { opacity: 0.35 } },
        animationDuration: 300,
        animationEasing: "cubicOut",
        data: list.value.map((s) => ({
          name: s.name,
          value: s.values,
          lineStyle: { color: s.color, width: 2, ...(s.dashed ? { type: [4, 3] } : {}) },
          itemStyle: { color: s.color, borderColor: t.card, borderWidth: 1.5 },
          areaStyle: { color: alpha(s.color, s.dashed ? props.fillOpacity / 3 : props.fillOpacity) },
        })),
      },
    ],
  };
});

/** Round a duration (seconds) up to a readable top: 1-2-5 steps in minutes / hours; plain counts in 1-2-5. */
function niceTop(v: number): number {
  const unit = v >= 7200 ? 3600 : v >= 120 ? 60 : 1;
  const x = v / unit;
  const p = Math.pow(10, Math.floor(Math.log10(Math.max(1e-9, x))));
  const m = [1, 1.5, 2, 2.5, 3, 4, 5, 6, 8, 10].find((k) => k * p >= x) ?? 10;
  return m * p * unit;
}

function onClick(e: ChartEvent) {
  if (e.componentType === "radar") {
    const i = props.axes.indexOf(e.name);
    if (i >= 0) emit("pick", i);
  } else if (e.componentType === "series" && e.dataIndex >= 0) emit("select", e.dataIndex);
}
</script>

<template>
  <div class="rc" :style="{ height: typeof height === 'number' ? height + 'px' : height }">
    <Chart class="rc-plot" :option="option" height="100%" :empty="empty" :empty-text="emptyText" @click="onClick" />
    <div v-if="showLegend" class="rc-lg">
      <span v-for="s in list" :key="s.key">
        <i :class="{ dash: s.dashed }" :style="{ background: s.dashed ? undefined : s.color, borderColor: s.color }" />{{ s.name }}
      </span>
    </div>
  </div>
</template>

<style scoped>
.rc {
  display: flex;
  flex-direction: column;
  width: 100%;
  min-width: 0;
  min-height: 0;
}
.rc > .rc-plot {
  flex: 1 1 0;
  min-height: 0;
}
.rc-lg {
  height: 16px;
  flex: none;
  display: flex;
  align-items: flex-end;
  justify-content: safe center;
  gap: 10px;
  font-size: var(--fs-tick, 10px);
  line-height: 14px;
  color: var(--muted-foreground);
  overflow: hidden;
}
.rc-lg span {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  white-space: nowrap;
}
.rc-lg i {
  width: 8px;
  height: 8px;
  border-radius: 2px;
  box-sizing: border-box;
  flex: none;
}
.rc-lg i.dash {
  background: transparent;
  border: 1.5px dashed;
}
</style>
