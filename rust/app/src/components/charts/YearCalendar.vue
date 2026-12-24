<script setup lang="ts">
// Year heat calendar (09 §3 shadcn heatmap): rounded cells, 5-level quantile heat ramp (default `--heat-*` from the
// palette primary; "stand" = web ramp; any CSS colour → derived ramp), today outlined in the foreground, blank future,
// streak summary + scale.
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { t as tx, tn } from "../../i18n";
import { dateText, wd } from "../../i18n/fmt";
import Chart from "../Chart.vue";
import type { Bucket } from "../../lib/api";
import { dateTitle, heatPieces, heatRamp, pieceColor, rampFrom, tip, tipRow, tipSub, tipTitle, todayYmd, tokens, type ChartEvent, type HeatRampName } from "../../lib/charts";
import { dur } from "../../lib/time";
import { corner } from "../../lib/corners";

const props = withDefaults(
  defineProps<{
    buckets: Bucket[];
    year: number;
    height?: number;
    emptyText?: string;
    /** "move" (sage, default) / "stand" (mist, web) / any CSS colour → derived 5-level ramp. */
    ramp?: HeatRampName | string;
  }>(),
  { height: 128, ramp: "move" },
);
const emit = defineEmits<{ pick: [p: { date: string; seconds: number }] }>();

const wrap = ref<HTMLDivElement>();
const width = ref(0);
let ro: ResizeObserver | undefined;
onMounted(() => {
  ro = new ResizeObserver(() => (width.value = wrap.value?.clientWidth ?? 0));
  if (wrap.value) {
    ro.observe(wrap.value);
    width.value = wrap.value.clientWidth;
  }
});
onBeforeUnmount(() => ro?.disconnect());

// cell size: fill the width, bounded by the height (7 rows + month labels). Give it ~170px height in a full-width
// card and the grid spans the card instead of leaving the right half empty.
const cell = computed(() =>
  Math.max(10, Math.min(Math.floor((width.value - 30) / 53), Math.floor((props.height - 18 - 17) / 7), 18)),
);
const minW = computed(() => 26 + 53 * cell.value + 4);

const tdy = computed(() => todayYmd());
const days = computed(() =>
  props.buckets
    .map((b) => ({ date: b.time.slice(0, 10), seconds: b.seconds }))
    .filter((d) => d.date.startsWith(String(props.year)) && d.date <= tdy.value),
);
const empty = computed(() => !days.value.some((d) => d.seconds > 0));
const summary = computed(() => {
  let n = 0;
  let run = 0;
  let best = 0;
  for (const d of [...days.value].sort((a, b) => (a.date < b.date ? -1 : 1))) {
    if (d.seconds > 0) {
      n++;
      run++;
      best = Math.max(best, run);
    } else run = 0;
  }
  return tn("chart.yearSum", n, { run: tn("common.nDays", best) });
});

const rampColors = computed(() => {
  void tokens();
  const r = props.ramp;
  return r === "move" || r === "stand" || r === "exercise" ? heatRamp(r) : rampFrom(r);
});
const option = computed(() => {
  const t = tokens();
  const c = cell.value;
  const pieces = heatPieces(days.value.map((d) => d.seconds), rampColors.value);
  const isThisYear = props.year === new Date().getFullYear();
  return {
    calendar: {
      range: String(props.year),
      orient: "horizontal",
      cellSize: [c, c],
      left: 26,
      top: 16,
      splitLine: { show: false },
      dayLabel: { firstDay: 1, nameMap: [0, 1, 2, 3, 4, 5, 6].map((i) => (i % 2 ? wd(i, "narrow") : "")), margin: 4, color: t.muted, fontSize: 11 },
      monthLabel: {
        nameMap: Array.from({ length: 12 }, (_, i) => dateText("date.m", new Date(props.year, i, 1))),
        margin: 4,
        position: "start",
        color: t.muted,
        fontSize: 11,
      },
      yearLabel: { show: false },
      itemStyle: { color: "transparent", borderColor: t.card, borderWidth: 2 },
    },
    visualMap: { type: "piecewise", show: false, seriesIndex: 0, dimension: 1, pieces },
    tooltip: {
      trigger: "item",
      formatter: (p: any) => {
        if (p.seriesIndex !== 0) return "";
        const [d, s] = p.value as [string, number];
        return tip(tipTitle(dateTitle(d)), s > 0 ? tipRow(pieceColor(pieces, s), tx("common.duration"), dur(s)) : tipSub(tx("chart.noneDay")));
      },
    },
    series: [
      {
        id: "heat",
        type: "heatmap",
        coordinateSystem: "calendar",
        data: days.value.map((d) => [d.date, d.seconds]),
        itemStyle: { borderRadius: corner(Math.min(3, Math.round(c / 4))), borderColor: t.card, borderWidth: c >= 12 ? 2 : 1.5 },
        emphasis: { itemStyle: { borderColor: t.fg, borderWidth: 1 } },
        animationDuration: 300,
      },
      ...(isThisYear
        ? [
            {
              id: "today",
              type: "scatter",
              coordinateSystem: "calendar",
              data: [[tdy.value, 1]],
              symbol: "rect",
              symbolSize: c - 2,
              itemStyle: { color: "transparent", borderColor: t.fg, borderWidth: 1.25 },
              silent: true,
              z: 3,
              tooltip: { show: false },
            },
          ]
        : []),
    ],
  };
});

function onClick(e: ChartEvent) {
  if (e.seriesIndex !== 0) return;
  const [date, seconds] = e.value as [string, number];
  emit("pick", { date, seconds });
}
</script>

<template>
  <div class="yc" :style="{ height: height + 'px' }">
    <div class="legend">
      <span class="sum">{{ empty ? (emptyText ?? tx('chart.noneYear')) : summary }}</span>
      <span class="scale">
        {{ tx('chart.less') }}
        <i v-for="(c, i) in rampColors" :key="i" :style="{ background: c }" />
        {{ tx('chart.more') }}
      </span>
    </div>
    <div ref="wrap" class="scroll">
      <div :style="{ minWidth: minW + 'px', height: height - 18 + 'px' }">
        <Chart :option="option" :height="height - 18" @click="onClick" />
      </div>
    </div>
  </div>
</template>

<style scoped>
.yc {
  display: flex;
  flex-direction: column;
  width: 100%;
  min-width: 0;
}
.legend {
  height: 18px;
  flex: none;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-size: 11px;
  color: var(--muted-foreground);
}
.sum {
  font-size: 11.5px;
  color: var(--muted-foreground);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.scale {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  white-space: nowrap;
}
.scale i {
  width: 10px;
  height: 10px;
  border-radius: 2.5px;
  display: inline-block;
}
.scale i:first-of-type {
  margin-left: 3px;
}
.scale i:last-of-type {
  margin-right: 3px;
}
.scroll {
  flex: 1;
  overflow-x: auto;
  overflow-y: hidden;
  min-width: 0;
}
</style>
