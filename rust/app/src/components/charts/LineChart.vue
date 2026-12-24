<script setup lang="ts">
/**
 * LineChart: shadcn "Line Chart" (11-shadcn-bento, dense per 12 §3). 2px monotone (or `linear`) lines, no fill,
 * optional dots, dashed comparison series (`config[i].dashed`, e.g. 上周 muted dashed vs 本周 solid --chart-1), dashed
 * horizontal grid, muted 10px ticks, compact tooltip card, 8px square legend (> 1 series). Thin wrapper over
 * AreaChart's line variant with the shadcn data shape. `area` adds the light flat fill under solid lines.
 *
 * Props:
 *   data: ChartRow[]; index: string; config: ChartSeries[]   ({ key, label, color?, dashed? })
 *   dots?: boolean            dots on every point (default false)
 *   linear?: boolean          straight segments (default false = monotone curve)
 *   unit?: "duration" | "count"; format?: (v) => string; tickFormatter?: (label, i) => string
 *   titles?: string[]; now?: number; selected?: number | null; legend?: boolean; yAxis?: boolean (default false)
 *   avg?: boolean | number; height?: number | string (default 200; "100%" fills); emptyText?: string
 *   area?: boolean            light fill under the (non-dashed) lines (default false)
 *   maxTicks?: number         max x labels (default 7)
 * Emits: pick(index)  hover(index | null)
 */
import AreaChart from "./AreaChart.vue";
import type { ChartRow, ChartSeries } from "../../lib/charts";

withDefaults(
  defineProps<{
    data: ChartRow[];
    index: string;
    config: ChartSeries[];
    dots?: boolean;
    linear?: boolean;
    unit?: "duration" | "count";
    format?: (v: number) => string;
    tickFormatter?: (label: string, i: number) => string;
    titles?: string[];
    now?: number;
    selected?: number | null;
    legend?: boolean;
    yAxis?: boolean;
    avg?: boolean | number;
    height?: number | string;
    emptyText?: string;
    area?: boolean;
    maxTicks?: number;
  }>(),
  { area: false, maxTicks: 7, dots: false, linear: false, unit: "duration", selected: null, legend: undefined, yAxis: false, avg: false, height: 200 },
);
const emit = defineEmits<{ pick: [index: number]; hover: [index: number | null] }>();
</script>

<template>
  <AreaChart
    :variant="area ? 'area' : 'line'"
    :data="data"
    :index="index"
    :config="config"
    :dots="dots"
    :smooth="!linear"
    :unit="unit"
    :format="format"
    :tick-formatter="tickFormatter"
    :titles="titles"
    :now="now"
    :selected="selected"
    :legend="legend"
    :y-axis="yAxis"
    :avg="avg"
    :height="height"
    :max-ticks="maxTicks"
    :empty-text="emptyText"
    @pick="(i: number) => emit('pick', i)"
    @hover="(i: number | null) => emit('hover', i)"
  />
</template>
