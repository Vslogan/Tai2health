<script setup lang="ts">
// Visit-duration histogram (09 §3 shadcn bar chart): single-colour 4px-rounded bars (`color`, default primary), left
// dashed-grid axis, the mode bucket labelled in muted text, shadcn tooltip card on hover/selection, others dimmed.
import { computed } from "vue";
import { t as tx, tn } from "../../i18n";
import Chart from "../Chart.vue";
import type { DurationBucket } from "../../lib/insights";
import {
  appleBar, appleValueAxis, bucketText, compactNum, durAxis, durShort, pct, resolveColor, tokens, type CalloutFn,
} from "../../lib/charts";
import { dur } from "../../lib/time";

const props = withDefaults(
  defineProps<{
    buckets: DurationBucket[];
    metric?: "count" | "seconds";
    height?: number;
    emptyText?: string;
    selected?: number | null;
    /** Bar colour (default var(--primary); var(--web) for web data). */
    color?: string;
  }>(),
  { metric: "count", height: 170, selected: null },
);
const emit = defineEmits<{ pick: [index: number] }>();

const empty = computed(() => !props.buckets.some((b) => b.count > 0 || b.seconds > 0));

const col = computed(() => {
  const t = tokens();
  return props.color ? (props.color.startsWith("var(") ? resolveColor(props.color) : props.color) : t.primary;
});
const option = computed(() => {
  const t = tokens();
  const bs = props.buckets;
  const isCount = props.metric === "count";
  const vals = bs.map((b) => (isCount ? b.count : b.seconds));
  const max = Math.max(0, ...vals);
  const mode = vals.indexOf(max);
  const color = col.value;
  const fmt = isCount ? compactNum : durShort;
  return {
    grid: { left: 2, right: 4, top: 16, bottom: 2 },
    xAxis: { type: "category", data: bs.map(bucketText), axisLabel: { interval: bs.length > 8 ? "auto" : 0 } },
    yAxis: appleValueAxis(isCount ? { type: "value", minInterval: 1, splitNumber: 3, axisLabel: { formatter: compactNum } } : durAxis(max)),
    series: [
      {
        ...appleBar({ radius: bs.length <= 12 ? 6 : 4 }),
        id: "hist",
        barCategoryGap: "20%",
        barMaxWidth: 64,
        label: { show: true, position: "top", fontSize: 12, color: t.muted, formatter: (p: any) => (p.dataIndex === mode && p.value > 0 ? fmt(p.value) : "") },
        data: vals.map((v, i) => ({
          value: v,
          itemStyle: { color },
          ...(i === mode && max > 0 ? { label: { color: t.fg, fontWeight: 500 } } : {}),
        })),
      },
    ],
  };
});

const callout = computed<CalloutFn>(() => {
  const bs = props.buckets;
  const totalCount = bs.reduce((s, b) => s + b.count, 0);
  const totalSec = bs.reduce((s, b) => s + b.seconds, 0);
  return (i) => {
    const b = bs[i];
    if (!b) return null;
    const label = (p: number) => tx("chart.binShare", { bin: bucketText(b), p });
    return props.metric === "count"
      ? { value: tn("common.nTimes", b.count, { n: compactNum(b.count) }), color: col.value, label: label(pct(b.count, totalCount)) }
      : { value: dur(b.seconds, true), color: col.value, label: label(pct(b.seconds, totalSec)) };
  };
});

</script>

<template>
  <Chart :option="option" :height="height" :empty="empty" :empty-text="emptyText ?? tx('chart.noVisits')" :callout="callout" :selected="selected" axis-click @axisclick="(i: number) => emit('pick', i)" />
</template>
