<script setup lang="ts">
// Generic ECharts wrapper (spec: design/11-shadcn-bento.md — the single shadcn chart theme: flat fills, dashed
// horizontal grid, no axis lines, muted 11px ticks, shadcn card tooltip, square legend, 300ms, no glow / gradients).
// Tree-shaken modules (bar / line / pie / radar / heatmap+calendar / scatter / custom only — the exotic series types were
// removed with their components), theme from CSS tokens (lib/charts chartTheme), lazy init (hidden tabs), coalesced
// resize, merge-vs-replace updates (morph, not re-mount), typed events.
// Live re-theme: `themeTick` (dark toggle, accent, random palette `tai:palette`) → setTheme(chartTheme()) + setOption
// again with the freshly recomputed option, in place (no re-mount, no reload).
// Selection: pass `callout` (index → content) on a category-x chart and hovering / `selected` draws a vertical rule +
// shadcn tooltip card (ChartCallout) and dims all other bars (lib/charts applySelection).
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import * as echarts from "echarts/core";
import type { EChartsCoreOption, ECharts } from "echarts/core";
import { BarChart, LineChart, PieChart, ScatterChart, HeatmapChart, RadarChart, CustomChart } from "echarts/charts";
import {
  GridComponent, RadarComponent, CalendarComponent, VisualMapComponent, MarkLineComponent, MarkAreaComponent,
  MarkPointComponent, TooltipComponent, LegendComponent, AriaComponent,
} from "echarts/components";
import { LabelLayout } from "echarts/features";
import { CanvasRenderer } from "echarts/renderers";
import { lang, t } from "../i18n";
import { applySelection, categoryPixel, chartLocale, chartTheme, themeTick, type CalloutFn, type ChartEvent } from "../lib/charts";
import Icon from "./Icon.vue";
import ChartCallout from "./charts/ChartCallout.vue";

echarts.use([
  BarChart, LineChart, PieChart, ScatterChart, HeatmapChart, RadarChart, CustomChart, GridComponent, RadarComponent,
  CalendarComponent, VisualMapComponent, MarkLineComponent, MarkAreaComponent, MarkPointComponent, TooltipComponent,
  LegendComponent, AriaComponent, LabelLayout, CanvasRenderer,
]);

const props = withDefaults(
  defineProps<{
    option: EChartsCoreOption;
    height?: number | string;
    autoresize?: boolean;
    empty?: boolean;
    emptyText?: string;
    axisClick?: boolean;
    /** Selection callout for category-x charts: index → { value, label?, rows? } (null = none).
     *  Replaces the ECharts tooltip; hover shows it, `selected` pins it. */
    callout?: CalloutFn;
    /** Pinned selection (category index): callout + dim others. Hover temporarily overrides it. */
    selected?: number | null;
    /** Extra px added to grid.top so the bubble floats above the bars (default 0 = bubble overlays the plot top). */
    calloutSpace?: number;
  }>(),
  { height: 200, autoresize: true, empty: false, axisClick: false, selected: null, calloutSpace: 0 },
);

const emit = defineEmits<{
  click: [e: ChartEvent];
  contextmenu: [e: ChartEvent];
  hover: [e: ChartEvent | null];
  axisclick: [index: number];
  /** Hovered category index (callout charts only); null on leave. */
  axishover: [index: number | null];
}>();

const root = ref<HTMLDivElement>();
const el = ref<HTMLDivElement>();
let chart: ECharts | undefined;
let ro: ResizeObserver | undefined;
let raf = 0;

defineExpose({ instance: () => chart as ECharts | undefined });

const reduced = typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
let lastSig = "";
function signature(o: any): string {
  const s = ([] as any[]).concat(o.series ?? []);
  return (
    Object.keys(o).sort().join(",") +
    "|" +
    s.map((x) => `${x.type}:${x.id ?? x.name ?? ""}:${x.coordinateSystem ?? ""}:${x.stack ?? ""}:${!!x.markLine}${!!x.markArea}`).join(";")
  );
}
const hoverIdx = ref<number | null>(null);
/** Clicked index: its callout stays closed until the pointer moves to another one, or it would sit behind what the click
 *  opened (a popover). */
let clickedIdx: number | null = null;
const activeIdx = computed(() => (props.callout ? (hoverIdx.value ?? (props.selected != null && props.selected >= 0 ? props.selected : null)) : null));
const calloutPos = ref<{ x: number; top: number; bottom: number } | null>(null);
const width = ref(0);
const calloutContent = computed(() => (props.callout && activeIdx.value != null ? props.callout(activeIdx.value) : null));

function decorate(o: any): any {
  if (!props.callout) return o;
  let out = { ...o, tooltip: { ...(o.tooltip ?? {}), show: false } };
  if (props.calloutSpace && out.grid && !Array.isArray(out.grid))
    out.grid = { ...out.grid, top: (Number(out.grid.top) || 0) + props.calloutSpace };
  out = applySelection(out, activeIdx.value, true);
  return out;
}
function placeCallout() {
  const i = activeIdx.value;
  if (!chart || i == null) {
    calloutPos.value = null;
    return;
  }
  calloutPos.value = categoryPixel(chart, i);
  width.value = root.value?.clientWidth ?? 0;
}

function apply(force = false) {
  if (!chart || props.empty) return;
  const o = decorate({ aria: { enabled: true, decal: { show: false } }, animation: !reduced, ...(props.option as object) });
  const sig = signature(o);
  chart.setOption(o, { notMerge: force || sig !== lastSig, lazyUpdate: true });
  lastSig = sig;
}

const toEvt = (p: any): ChartEvent => ({
  componentType: p.componentType,
  seriesType: p.seriesType,
  seriesIndex: p.seriesIndex ?? -1,
  seriesId: p.seriesId,
  dataIndex: p.dataIndex ?? -1,
  name: p.name ?? "",
  data: p.data,
  value: p.value,
  event: p.event?.event,
});

function tryInit() {
  const e = el.value;
  if (chart || !e || props.empty || e.clientWidth <= 0 || e.clientHeight <= 0) return;
  chart = echarts.init(e, chartTheme(), { renderer: "canvas", locale: chartLocale() });
  const c = chart;
  c.on("click", (p) => emit("click", toEvt(p)));
  c.on("contextmenu", (p: any) => {
    p.event?.event?.preventDefault();
    emit("contextmenu", toEvt(p));
  });
  c.on("mouseover", (p) => emit("hover", toEvt(p)));
  c.on("mouseout", () => emit("hover", null));
  c.on("globalout", () => emit("hover", null));
  c.on("finished", placeCallout);
  const pick = (ev: { offsetX: number; offsetY: number }): number | null => {
    const pt = [ev.offsetX, ev.offsetY];
    if (!c.containPixel({ gridIndex: 0 }, pt)) return null;
    const [x] = c.convertFromPixel({ gridIndex: 0 }, pt) as number[];
    return Number.isFinite(x) ? Math.round(x) : null;
  };
  c.getZr().on("mousemove", (ev) => {
    if (!props.callout) return;
    const i = pick(ev);
    if (i != null && i === clickedIdx) return;
    clickedIdx = null;
    if (i !== hoverIdx.value) {
      hoverIdx.value = i;
      emit("axishover", i);
    }
  });
  c.getZr().on("globalout", () => {
    clickedIdx = null;
    if (props.callout && hoverIdx.value != null) {
      hoverIdx.value = null;
      emit("axishover", null);
    }
  });
  if (props.axisClick)
    c.getZr().on("click", (ev) => {
      const pt = [ev.offsetX, ev.offsetY];
      if (!c.containPixel({ gridIndex: 0 }, pt)) return;
      const [x] = c.convertFromPixel({ gridIndex: 0 }, pt) as number[];
      if (!Number.isFinite(x)) return;
      clickedIdx = Math.round(x);
      if (hoverIdx.value != null) {
        hoverIdx.value = null;
        emit("axishover", null);
      }
      emit("axisclick", clickedIdx);
    });
  lastSig = "";
  apply(true);
}

function onResize() {
  if (raf) return;
  raf = requestAnimationFrame(() => {
    raf = 0;
    const e = el.value;
    if (!e || e.clientWidth <= 0 || e.clientHeight <= 0) return;
    if (!chart) tryInit();
    else chart.resize();
  });
}

onMounted(() => {
  tryInit();
  ro = new ResizeObserver(() => {
    if (props.autoresize || !chart) onResize();
  });
  if (root.value) ro.observe(root.value);
});

onBeforeUnmount(() => {
  ro?.disconnect();
  if (raf) cancelAnimationFrame(raf);
  chart?.dispose();
  chart = undefined;
});

// post-flush: the parent has re-rendered by then, so props.option already carries the new palette colours
watch(
  themeTick,
  () => {
    if (!chart) return;
    chart.setTheme(chartTheme());
    apply(true);
    requestAnimationFrame(placeCallout);
  },
  { flush: "post" },
);
// ECharts takes its language only when it is created
watch(
  lang,
  () => {
    if (!chart) return;
    chart.dispose();
    chart = undefined;
    lastSig = "";
    tryInit();
  },
  { flush: "post" },
);
watch(
  () => props.option,
  () => apply(),
);
watch(activeIdx, () => {
  apply();
  requestAnimationFrame(placeCallout);
});
watch(
  () => props.empty,
  (v, old) => {
    if (!v && old)
      nextTick(() => {
        if (chart) {
          chart.resize();
          apply(true);
        } else tryInit();
      });
  },
);
</script>

<template>
  <div ref="root" class="chart" :style="{ height: typeof height === 'number' ? height + 'px' : height }" @contextmenu.prevent>
    <div v-show="!empty" ref="el" class="chart-canvas" />
    <ChartCallout
      v-if="callout && !empty && calloutPos && calloutContent"
      :x="calloutPos.x"
      :top="calloutPos.top"
      :bottom="calloutPos.bottom"
      :width="width"
      :content="calloutContent"
    />
    <div v-if="empty" class="chart-empty">
      <Icon v-if="(typeof height === 'number' ? height : 200) >= 72" name="chart" :size="16" class="ce-ic" />
      <span>{{ emptyText ?? t('common.noRecords') }}</span>
    </div>
  </div>
</template>

<style scoped>
.chart {
  position: relative;
  width: 100%;
  min-width: 0;
}
.chart-canvas {
  position: absolute;
  inset: 0;
}
.chart-empty {
  height: 100%;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 6px;
  padding: 0 8px;
  font-size: var(--fs-base);
  line-height: var(--lh-snug);
  text-align: center;
  color: var(--muted-foreground);
}
.ce-ic {
  color: var(--subtle-foreground);
}
</style>
