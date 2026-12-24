<script setup lang="ts">
/**
 * AreaChart: shadcn area / line chart (11-shadcn-bento; dense sizes per 12-dense-varied §3). One or more series over
 * category labels, 2px (1.5 when dense) monotone lines with a FLAT light fill (25%; stacked 35%; no gradient), optional
 * dots, optional dashed 平均 line, dashed horizontal grid, sparse muted 10px x labels, compact tooltip card + rule on
 * hover / selection, 8px square legend below (click toggles a series). Modes: simple · `stacked` · `percent` (100%
 * stacked expanded: each bucket's series shares, y 0–100%; tooltip shows share + value).
 *
 * Two input shapes:
 *   (a) shadcn-style   data: ChartRow[] + index: string + config: ChartSeries[] ({ key, label, color? })
 *   (b) legacy         labels: string[] + series: AreaSeries[]
 * ECharts via Chart.vue; colours come from the live palette (re-theme on dark toggle / `tai:palette`).
 *
 * Props:
 *   data?: ChartRow[]; index?: string; config?: ChartSeries[]   shape (a); wins over labels/series when given
 *   labels: string[]                    x labels (one per bucket)
 *   series: AreaSeries[]                { key?, name, values (one per label), color?, dashed?, area?, icon?, kind? }
 *                                       color: any CSS colour / var(); default palette by position
 *                                       icon (IconRef, also ChartSeries.icon): the series IS that app / site → the
 *                                       legend + callout rows show its 12px icon instead of the colour square
 *                                       ("" = letter avatar; kind "site" = round favicon)
 *   variant?: "area" | "line"           default "area" ("line" = no fill, shadcn line chart)
 *   stacked?: boolean                   stack the series (default false)
 *   percent?: boolean                   100% stacked (implies stacked; y axis 0–100%)
 *   maxTicks?: number                   max x labels (default 7; hour axes always 0/6/12/18)
 *   dots?: boolean                      dots on every point (default false; the hovered point always gets one)
 *   avg?: boolean | number              dashed 平均 line: true = mean over the non-future buckets of the stacked total
 *                                       (stacked) or of the first visible series; number = explicit value; false = none
 *   avgLabel?: string                   default "平均"
 *   unit?: "duration" | "count"         y-axis scale + default formatter (seconds → s/m/h, or compact numbers)
 *   format?: (v: number) => string      tooltip / legend formatter (default durShort / compactNum by unit)
 *   titles?: string[]                   tooltip titles per bucket (default = labels)
 *   now?: number                        index of "now": later buckets are drawn empty
 *   selected?: number | null            pinned bucket (tooltip card + dot)
 *   legend?: boolean                    square legend below (default: when there is more than one series)
 *   yAxis?: boolean                     left value labels (default true; gridlines stay)
 *   smooth?: boolean                    monotone curve (default true; false = straight segments)
 *   areaOpacity?: number                flat fill opacity (default 0.25, stacked 0.3)
 *   tickFormatter?: (label, i) => string   x tick text
 *   height?: number | string            default 200 (includes the legend); "100%" fills the parent (flex)
 *   emptyText?: string
 * Emits: pick(index)  click on a bucket
 *        hover(index | null)
 *        toggle({ key, hidden })   legend click
 */
import { computed, ref } from "vue";
import { t as tx } from "../../i18n";
import Chart from "../Chart.vue";
import {
  ANIM, appleValueAxis, areaFill, avgMarkLine, compactNum, durAxis, durShort, normalizeColor, resolveColor, sparseInterval,
  iconRadius, iconRefFile, iconRefKind, tokens, type CalloutFn, type CalloutRow, type ChartRow, type ChartSeries, type IconRef,
} from "../../lib/charts";
import AppIcon from "../AppIcon.vue";

export interface AreaSeries {
  key?: string | number;
  name: string;
  /** Values per label (NaN = gap, no point drawn; in shape (a) an explicit `null` cell becomes a gap). */
  values: number[];
  color?: string;
  /** Dashed line (e.g. previous period / comparison). */
  dashed?: boolean;
  /** Per-series fill override (default: on for variant "area"). */
  area?: boolean;
  /** The app / site this series is (IconRef; "" = letter avatar): legend + callout show its icon. */
  icon?: IconRef;
  kind?: "app" | "site";
}

const props = withDefaults(
  defineProps<{
    data?: ChartRow[];
    index?: string;
    config?: ChartSeries[];
    labels?: string[];
    series?: AreaSeries[];
    tickFormatter?: (label: string, i: number) => string;
    variant?: "area" | "line";
    stacked?: boolean;
    percent?: boolean;
    maxTicks?: number;
    dots?: boolean;
    avg?: boolean | number;
    avgLabel?: string;
    unit?: "duration" | "count";
    format?: (v: number) => string;
    titles?: string[];
    now?: number;
    selected?: number | null;
    legend?: boolean;
    yAxis?: boolean;
    smooth?: boolean;
    areaOpacity?: number;
    height?: number | string;
    emptyText?: string;
  }>(),
  {
    labels: () => [],
    series: () => [],
    variant: "area",
    stacked: false,
    percent: false,
    maxTicks: 7,
    dots: false,
    avg: false,
    unit: "duration",
    selected: null,
    legend: undefined,
    yAxis: true,
    smooth: true,
    height: 200,
  },
);
const emit = defineEmits<{
  pick: [index: number];
  hover: [index: number | null];
  toggle: [p: { key: string | number; hidden: boolean }];
}>();

const fmt = (v: number) => (props.format ? props.format(v) : props.unit === "count" ? compactNum(Math.round(v)) : durShort(v));
const keyOf = (s: AreaSeries, i: number) => s.key ?? `${i}:${s.name}`;
const hidden = ref(new Set<string | number>());
/** Shape (a) → (b). */
const labelsIn = computed<string[]>(() => (props.data && props.index ? props.data.map((r) => String(r[props.index!] ?? "")) : props.labels));
const seriesIn = computed<AreaSeries[]>(() =>
  props.data && props.config
    ? props.config.map((c, i) => ({
        key: c.key,
        name: c.label,
        color: c.color || `var(--chart-${(i % 8) + 1})`,
        dashed: c.dashed,
        icon: c.icon,
        kind: c.kind,
        // explicit null = gap (e.g. this week's days still to come); missing / undefined = 0
        values: props.data!.map((r) => (r[c.key] === null ? NaN : Number(r[c.key]) || 0)),
      }))
    : props.series,
);
const n = computed(() => labelsIn.value.length);
const future = (i: number) => props.now != null && props.now >= 0 && i > props.now;

const list = computed(() => {
  const t = tokens();
  return seriesIn.value.map((s, i) => {
    const c = s.color
      ? s.color.startsWith("var(") ? resolveColor(s.color) : normalizeColor(s.color)
      : t.palette[i % 8];
    // null / NaN = no value (gap in the line, e.g. days of this week still to come); treated as 0 in totals
    const gaps = Array.from({ length: n.value }, (_, k) => Number.isNaN(s.values[k]));
    const values = Array.from({ length: n.value }, (_, k) => Math.max(0, Number(s.values[k]) || 0));
    return { ...s, key: keyOf(s, i), color: c, values, gaps, total: values.reduce((a, b) => a + b, 0) };
  });
});
const visible = computed(() => list.value.filter((s) => !hidden.value.has(s.key)));
const empty = computed(() => !list.value.some((s) => s.total > 0));
const showLegend = computed(() => (props.legend ?? list.value.length > 1) && !empty.value);
const totals = computed(() =>
  Array.from({ length: n.value }, (_, i) => visible.value.reduce((a, s) => a + s.values[i], 0)),
);
const isStacked = computed(() => props.stacked || props.percent);
const share = (v: number, i: number) => (totals.value[i] > 0 ? (v / totals.value[i]) * 100 : 0);
const avgValue = computed(() => {
  if (typeof props.avg === "number") return props.avg;
  if (!props.avg) return 0;
  if (props.percent) return 0;
  const src = isStacked.value ? totals.value : (visible.value[0]?.values ?? []);
  const past = src.filter((_, i) => !future(i));
  return past.length ? past.reduce((a, b) => a + b, 0) / past.length : 0;
});

const option = computed(() => {
  const t = tokens();
  const vis = visible.value;
  const stacked = isStacked.value;
  const peak = stacked
    ? Math.max(0, ...totals.value)
    : Math.max(0, ...vis.flatMap((s) => s.values));
  const top = Math.max(peak, avgValue.value);
  const axisBase = props.percent
    ? { type: "value", min: 0, max: 100, interval: 50, axisLabel: { formatter: (v: number) => `${v}%` } }
    : props.unit === "count"
      ? { type: "value", minInterval: 1, splitNumber: 3, max: (v: { max: number }) => Math.max(1, v.max), axisLabel: { formatter: (v: number) => compactNum(v) } }
      : durAxis(Math.max(60, top));
  const fillTop = props.areaOpacity ?? (props.percent ? 0.55 : stacked ? 0.35 : 0.25);
  const lw = n.value > 40 ? 1.5 : 2;
  const series: any[] = vis.map((s, k) => {
    // dashed = comparison line (previous period): never filled unless the series asks for it
    const area = s.area ?? (props.variant === "area" && (!s.dashed || isStacked.value));
    return {
      id: `a:${String(s.key)}`,
      name: s.name,
      type: "line",
      ...(stacked ? { stack: "total" } : {}),
      smooth: props.smooth,
      smoothMonotone: "x",
      symbol: "circle",
      symbolSize: props.dots ? 6 : 5,
      showSymbol: props.dots,
      connectNulls: false,
      lineStyle: { width: lw, color: s.color, cap: "round", join: "round", ...(s.dashed ? { type: [4, 3] } : {}) },
      itemStyle: { color: s.color, borderColor: t.card, borderWidth: props.dots ? 1.5 : 1 },
      emphasis: { focus: "none", scale: 1.4 },
      ...(area
        ? { areaStyle: { opacity: 1, color: areaFill(s.color, s.dashed ? fillTop * 0.4 : fillTop) } }
        : {}),
      data: s.values.map((v, i) => (future(i) || s.gaps[i] ? null : props.percent ? +share(v, i).toFixed(2) : v)),
      z: 2 + (stacked ? 0 : vis.length - k),
      animationDuration: ANIM.enter,
      animationEasing: ANIM.easing,
      ...(k === vis.length - 1 && avgValue.value > 0 ? { markLine: avgMarkLine(avgValue.value, props.avgLabel ?? tx("common.average")) } : {}),
    };
  });
  return {
    grid: { left: props.yAxis ? 2 : 0, right: 6, top: 8, bottom: 2, outerBoundsMode: "same", outerBoundsContain: "axisLabel" },
    xAxis: {
      type: "category",
      boundaryGap: false,
      data: labelsIn.value,
      axisLabel: {
        interval: sparseInterval(n.value, n.value === 24 ? "hour" : "auto", props.maxTicks),
        ...(props.tickFormatter ? { formatter: props.tickFormatter } : {}),
      },
    },
    yAxis: appleValueAxis(axisBase, { show: props.yAxis }),
    series,
  };
});

const callout = computed<CalloutFn>(() => {
  const vis = visible.value;
  return (i) => {
    if (i < 0 || i >= n.value || future(i)) return null;
    const label = props.titles?.[i] ?? labelsIn.value[i];
    if (vis.length === 1)
      return vis[0].gaps[i] ? null : { value: fmt(vis[0].values[i]), label, color: vis[0].color, icon: vis[0].icon, iconKind: vis[0].kind };
    const row = (s: (typeof vis)[number], value: string): CalloutRow => ({ color: s.color, name: s.name, value, icon: s.icon, kind: s.kind });
    if (props.percent) {
      const rows = vis
        .filter((s) => s.values[i] > 0)
        .sort((a, b) => b.values[i] - a.values[i])
        .map((s) => row(s, `${Math.round(share(s.values[i], i))}% · ${fmt(s.values[i])}`));
      return { value: fmt(totals.value[i]), label, rows };
    }
    const rows = vis.filter((s) => !s.gaps[i]).map((s) => row(s, fmt(s.values[i])));
    return isStacked.value ? { value: fmt(totals.value[i]), label, rows: rows.slice().reverse() } : { value: label, rows };
  };
});

function toggle(key: string | number) {
  const s = new Set(hidden.value);
  const off = !s.has(key);
  if (off) {
    // never hide the last visible series
    if (visible.value.length <= 1) return;
    s.add(key);
  } else s.delete(key);
  hidden.value = s;
  emit("toggle", { key, hidden: off });
}
</script>

<template>
  <div class="ac" :style="{ height: typeof height === 'number' ? height + 'px' : height }">
    <Chart
      class="ac-plot"
      :option="option"
      height="100%"
      :empty="empty"
      :empty-text="emptyText"
      :callout="callout"
      :selected="selected"
      axis-click
      @axisclick="(i: number) => emit('pick', i)"
      @axishover="(i: number | null) => emit('hover', i)"
    />
    <div v-if="showLegend" class="ac-lg">
      <button
        v-for="s in list"
        :key="s.key"
        type="button"
        class="ac-li"
        :class="{ off: hidden.has(s.key) }"
        :title="hidden.has(s.key) ? tx('chart.clickShow') : tx('chart.clickHide')"
        @click="toggle(s.key)"
      >
        <AppIcon
          v-if="s.icon !== undefined && !s.dashed"
          :file="iconRefFile(s.icon) || undefined"
          :name="(typeof s.icon === 'object' && s.icon.name) || s.name"
          :size="12"
          :radius="iconRadius(12, iconRefKind(s.icon, s.kind))"
        />
        <i v-else :class="{ dash: s.dashed }" :style="{ background: s.dashed ? undefined : s.color, borderColor: s.color }" />{{ s.name }}
      </button>
    </div>
  </div>
</template>

<style scoped>
.ac {
  display: flex;
  flex-direction: column;
  width: 100%;
  min-width: 0;
  min-height: 0;
}
.ac > .ac-plot {
  flex: 1 1 0;
  min-height: 0;
}
.ac-lg {
  height: 16px;
  flex: none;
  display: flex;
  align-items: flex-end;
  justify-content: safe center;
  gap: 10px;
  overflow-x: auto;
  overflow-y: hidden;
  scrollbar-width: none;
}
.ac-lg::-webkit-scrollbar {
  display: none;
}
.ac-li {
  all: unset;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  flex: none;
  font-size: var(--fs-tick, 10px);
  line-height: 14px;
  color: var(--muted-foreground);
  cursor: pointer;
  white-space: nowrap;
  transition: opacity 120ms, color 120ms;
}
.ac-li:hover {
  color: var(--foreground);
}
.ac-li i {
  width: 8px;
  height: 8px;
  border-radius: 2px;
  flex: none;
  box-sizing: border-box;
}
.ac-li i.dash {
  background: transparent;
  border: 1.5px dashed;
}
.ac-li.off {
  opacity: 0.4;
  text-decoration: line-through;
}
.ac-li:focus-visible {
  outline: 2px solid var(--ring);
  outline-offset: 1px;
  border-radius: 3px;
}
</style>
