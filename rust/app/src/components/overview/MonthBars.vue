<script setup lang="ts">
// M 近 12 月 (design/13 §8.3 M): 12 vertical bars = daily average per recorded day of each
// month. Past months --chart-2 (navy), the month of the selected period --chart-1 (orange); a partial current month gets
// a dashed outline. Quiet secondary: a short muted tick on each bar at the same month last year.
import { computed } from "vue";
import Chart from "../Chart.vue";
import { ANIM, GRID_DASH, TICK_FS, alpha, cssColor, durAxis, tokens, type CalloutFn } from "../../lib/charts";
import { corner } from "../../lib/corners";

export interface MonthBar {
  key: string;
  label: string;
  /** daily average per recorded day (seconds); null = no record */
  avg: number | null;
  /** same month last year */
  lastYear: number | null;
  hi: boolean;
  partial: boolean;
}
const props = defineProps<{ bars: MonthBar[]; height: number; callout?: CalloutFn }>();
const emit = defineEmits<{ pick: [index: number] }>();

const option = computed(() => {
  const t = tokens();
  const c1 = cssColor("var(--chart-1)");
  const c2 = cssColor("var(--chart-2)");
  const peak = Math.max(3600, ...props.bars.map((b) => Math.max(b.avg ?? 0, b.lastYear ?? 0)));
  const ax = durAxis(peak);
  return {
    grid: { left: 30, right: 4, top: 6, bottom: 18, containLabel: false },
    xAxis: {
      type: "category",
      data: props.bars.map((b) => b.label),
      axisTick: { show: false },
      axisLine: { show: false },
      axisLabel: { color: t.muted, fontSize: TICK_FS, interval: 0, hideOverlap: true },
    },
    yAxis: {
      ...ax,
      min: 0,
      axisLine: { show: false },
      axisTick: { show: false },
      splitLine: { show: true, lineStyle: { color: t.grid, width: 1, type: GRID_DASH } },
      axisLabel: { ...ax.axisLabel, color: t.muted, fontSize: TICK_FS, margin: 6 },
    },
    series: [
      {
        id: "avg",
        type: "bar",
        barWidth: "58%",
        data: props.bars.map((b) => ({
          value: b.avg,
          itemStyle: {
            color: b.hi ? c1 : alpha(c2, 0.85),
            borderRadius: [corner(3), corner(3), 0, 0],
            ...(b.partial ? { borderColor: t.avg, borderWidth: 1, borderType: [3, 2] } : {}),
          },
        })),
        emphasis: { disabled: true },
        animationDuration: ANIM.enter,
        animationEasing: ANIM.easing,
        z: 2,
      },
      {
        id: "ly",
        type: "scatter",
        symbol: "rect",
        symbolSize: [12, 2],
        silent: true,
        itemStyle: { color: alpha(t.fg, 0.55) },
        data: props.bars.map((b) => b.lastYear),
        z: 3,
        animation: false,
      },
    ],
  };
});
</script>

<template>
  <Chart :option="option" :height="height" :callout="callout" axis-click :empty="!bars.some((b) => (b.avg ?? 0) > 0)" @axisclick="(i: number) => emit('pick', i)" />
</template>
