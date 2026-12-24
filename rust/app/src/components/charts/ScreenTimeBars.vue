<script setup lang="ts">
/**
 * ScreenTimeBars: shadcn bar chart (11-shadcn-bento: flat fills, muted hover cursor band, radius 6 for ≤ 12 bars) for hourly (24) or daily columns, either one colour (`values` shorthand,
 * primary by default) or stacked by category in the palette; stacked segments separated by a 1px gap, 4px rounded
 * top, dashed border-colour gridlines with muted 10.5px labels on the LEFT, sparse x labels (0/6/12/18 or 一…日),
 * dashed 平均 line, shadcn tooltip card + rule on hover / selection with the other columns dimmed, square legend
 * below. Pure HTML (colours are CSS expressions: palette re-rolls re-theme for free); fills its container
 * (height "100%" by default) and grows in over 350ms.
 *
 * Hour strip (overview 时段 tile): `<ScreenTimeBars unit="hour" :labels="hours" :values="secs" peak />`.
 *
 * Props:
 *   labels: string[]                 one per column (x labels; hours "0".."23", weekdays "一".."日", dates…)
 *   stacks?: { key: string|number; name: string; color: string; values: number[] }[]   bottom → top, seconds
 *   values?: number[]                single-series shorthand (used when `stacks` is omitted / empty)
 *   color?: string                   colour of the `values` series (default var(--primary); var(--web) for web)
 *   seriesName?: string              callout / legend name of the `values` series (default "使用")
 *   peak?: boolean | string          mark the busiest column: a small muted label above it ("高峰 14时" for hours,
 *                                    the column label otherwise; pass a string to override). Default false.
 *   avg?: number                     seconds; draws the dashed 平均 line (omit / 0 = none)
 *   selected?: number | null         pinned column (callout + dim others)
 *   unit: "hour" | "day"             hour → 0–60m scale when busy, labels 0/6/12/18; day → nice h scale
 *   height?: number | string         default "100%" (fill the tile)
 *   titles?: string[]                callout titles per column (default: "14:00–15:00" for hours, label for days)
 *   now?: number                     index of "now" (columns after it are future: drawn empty)
 *   legend?: boolean                 compact square legend under the axis (default false)
 *   avgLabel?: string                default "平均"
 *   yAxis?: boolean                  left-side value labels (default true; gridlines stay)
 *   format?: (sec: number) => string callout / legend value formatter (default durShort)
 *   emptyText?: string
 * Emits: select(index)  click on a column (re-click of the selected column also emits it)
 *        hover(index | null)
 */
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { t as tx } from "../../i18n";
import ChartCallout from "./ChartCallout.vue";
import { DIM, durShort, durTicks, hourRange, normalizeColor, tokens, type CalloutContent } from "../../lib/charts";
import { corner } from "../../lib/corners";

export interface ScreenTimeStack { key: string | number; name: string; color: string; values: number[] }

const props = withDefaults(
  defineProps<{
    labels: string[];
    stacks?: ScreenTimeStack[];
    values?: number[];
    color?: string;
    seriesName?: string;
    peak?: boolean | string;
    avg?: number;
    selected?: number | null;
    unit: "hour" | "day";
    height?: number | string;
    titles?: string[];
    now?: number;
    legend?: boolean;
    avgLabel?: string;
    yAxis?: boolean;
    format?: (sec: number) => string;
    emptyText?: string;
  }>(),
  { selected: null, color: "var(--primary)", peak: false, height: "100%", legend: false, yAxis: true },
);
const emit = defineEmits<{ select: [index: number]; hover: [index: number | null] }>();

const fmt = (v: number) => (props.format ? props.format(v) : durShort(v));
const n = computed(() => props.labels.length);
const stacks = computed(() => {
  const src: ScreenTimeStack[] =
    props.stacks && props.stacks.length
      ? props.stacks
      : props.values
        ? [{ key: "__v", name: props.seriesName ?? tx("chart.used"), color: props.color, values: props.values }]
        : [];
  void tokens();
  return src.map((s) => ({ ...s, color: s.color.startsWith("var(") ? s.color : normalizeColor(s.color) }));
});
const totals = computed(() =>
  Array.from({ length: n.value }, (_, i) => stacks.value.reduce((a, s) => a + Math.max(0, s.values[i] ?? 0), 0)),
);
const empty = computed(() => !totals.value.some((v) => v > 0));
const scale = computed(() => durTicks(Math.max(props.avg ?? 0, ...totals.value, 60), props.unit === "hour" ? "hour" : "auto"));
const pctY = (v: number) => (scale.value.max > 0 ? (v / scale.value.max) * 100 : 0);

const hover = ref<number | null>(null);
const active = computed(() => hover.value ?? (props.selected != null && props.selected >= 0 ? props.selected : null));
const future = (i: number) => props.now != null && props.now >= 0 && i > props.now;
const peakIdx = computed(() => {
  if (!props.peak || empty.value) return -1;
  return totals.value.reduce((bi, v, i, a) => (v > a[bi] ? i : bi), 0);
});
const peakText = computed(() => {
  const i = peakIdx.value;
  if (i < 0) return "";
  if (typeof props.peak === "string") return props.peak;
  return props.unit === "hour" ? tx("chart.peakHour", { h: Number(props.labels[i]) || i }) : props.labels[i];
});
/** Peak label anchor: % from the left (centre of the column) and from the bottom (top of the column). */
const peakPos = computed(() => {
  const i = peakIdx.value;
  if (i < 0 || !n.value) return null;
  const x = ((i + 0.5) / n.value) * 100;
  return { left: Math.max(6, Math.min(94, x)), bottom: pctY(totals.value[i]), align: x < 12 ? "start" : x > 88 ? "end" : "mid" };
});

const showLabel = (i: number) => {
  if (props.unit === "hour" || n.value === 24) return i % 6 === 0;
  if (n.value <= 8) return true;
  const step = Math.ceil(n.value / 7);
  return i % step === 0;
};

// quiet grow from the baseline on mount
const grown = ref(false);
onMounted(() => requestAnimationFrame(() => requestAnimationFrame(() => (grown.value = true))));

// callout geometry (px) from the plot element
const plot = ref<HTMLDivElement>();
const root = ref<HTMLDivElement>();
const geo = ref({ x: 0, top: 0, bottom: 0, width: 0 });
function measure(i: number | null) {
  const p = plot.value, r = root.value;
  if (i == null || !p || !r) return;
  const col = p.children[i] as HTMLElement | undefined;
  if (!col) return;
  const rb = r.getBoundingClientRect();
  const cb = col.getBoundingClientRect();
  const sb = (col.firstElementChild as HTMLElement | null)?.getBoundingClientRect();
  // rule: from under the bubble down to the top of the selected column
  geo.value = { x: cb.left - rb.left + cb.width / 2, top: 34, bottom: (sb ? sb.top : cb.bottom) - rb.top - 2, width: rb.width };
}
watch(active, (i) => nextTick(() => measure(i)));
let ro: ResizeObserver | undefined;
onMounted(() => {
  ro = new ResizeObserver(() => measure(active.value));
  if (root.value) ro.observe(root.value);
  if (active.value != null) nextTick(() => measure(active.value));
});
onBeforeUnmount(() => ro?.disconnect());
const content = computed<CalloutContent | null>(() => {
  const i = active.value;
  if (i == null || future(i)) return null;
  const title = props.titles?.[i] ?? (props.unit === "hour" ? hourRange(Number(props.labels[i]) || i) : props.labels[i]);
  const rows = stacks.value
    .map((s) => ({ color: s.color, name: s.name, v: Math.max(0, s.values[i] ?? 0) }))
    .filter((r) => r.v > 0)
    .sort((a, b) => b.v - a.v)
    .map((r) => ({ color: r.color, name: r.name, value: fmt(r.v) }));
  return {
    value: fmt(totals.value[i]),
    label: title,
    rows: rows.length > 1 ? rows : undefined,
    color: rows.length <= 1 ? (stacks.value[0]?.color ?? props.color) : undefined,
  };
});

function enter(i: number) {
  hover.value = i;
  emit("hover", i);
}
function leave() {
  hover.value = null;
  emit("hover", null);
}
const legendItems = computed(() =>
  stacks.value
    .map((s) => ({ ...s, total: s.values.reduce((a, v) => a + Math.max(0, v || 0), 0) }))
    .filter((s) => s.total > 0)
    .sort((a, b) => b.total - a.total)
    .slice(0, 6),
);
const h = computed(() => (typeof props.height === "number" ? props.height + "px" : props.height));
</script>

<template>
  <div ref="root" class="stb" :class="{ hasSel: active != null, grown, hasPeak: !!peakPos }" :style="{ height: h, '--dim': DIM, '--br': corner(n <= 12 ? 6 : n > 40 ? 2 : 4) + 'px' }">
    <div class="stb-body" :class="{ noaxis: !yAxis }">
      <!-- gridlines + right labels -->
      <div class="stb-grid" aria-hidden="true">
        <div v-for="t in scale.ticks" :key="t" class="stb-gl" :class="{ base: t === 0 }" :style="{ bottom: pctY(t) + '%' }">
          <span v-if="yAxis" class="stb-yl">{{ scale.fmt(t) }}</span>
        </div>
        <div v-if="avg && avg > 0 && !empty" class="stb-avg" :style="{ bottom: pctY(avg) + '%' }">
          <span>{{ avgLabel ?? tx('common.average') }}</span>
        </div>
      </div>
      <div
        ref="plot"
        class="stb-plot"
        :style="{ gap: n > 40 ? '1px' : n > 14 ? '3px' : '6px' }"
        role="list"
        @mouseleave="leave"
      >
        <div
          v-for="(lab, i) in labels"
          :key="i"
          class="stb-col"
          :class="{ on: active === i, future: future(i) }"
          role="listitem"
          tabindex="-1"
          :aria-label="`${titles?.[i] ?? lab} ${fmt(totals[i])}`"
          @mouseenter="enter(i)"
          @click="emit('select', i)"
        >
          <div class="stb-stack" :style="{ height: (grown ? pctY(totals[i]) : 0) + '%', transitionDelay: Math.min(i * 4, 100) + 'ms' }">
            <template v-for="s in stacks" :key="s.key">
              <span v-if="(s.values[i] ?? 0) > 0" class="stb-seg" :style="{ flexGrow: s.values[i], background: s.color }" />
            </template>
          </div>
        </div>
      </div>
      <div
        v-if="peakPos && active == null"
        class="stb-peak"
        :class="peakPos.align"
        :style="{ left: peakPos.left + '%', bottom: `calc(${peakPos.bottom}% + 3px)` }"
        aria-hidden="true"
      >{{ peakText }}</div>
      <div v-if="empty" class="stb-empty">{{ emptyText ?? tx('common.noRecords') }}</div>
    </div>
    <div class="stb-x" :class="{ noaxis: !yAxis }" aria-hidden="true">
      <div class="stb-xin" :style="{ gap: n > 40 ? '1px' : n > 14 ? '3px' : '6px' }">
        <span v-for="(lab, i) in labels" :key="i" :class="{ now: now === i }">{{ showLabel(i) ? lab : "" }}</span>
      </div>
    </div>
    <div v-if="legend && legendItems.length" class="stb-lg">
      <span v-for="s in legendItems" :key="s.key"><i :style="{ background: s.color }" />{{ s.name }}</span>
    </div>
    <ChartCallout
      v-if="content"
      :x="geo.x"
      :top="geo.top"
      :bottom="geo.bottom"
      :width="geo.width"
      :content="content"
    />
  </div>
</template>

<style scoped>
.stb {
  position: relative;
  display: flex;
  flex-direction: column;
  width: 100%;
  min-width: 0;
  min-height: 60px;
  padding-top: 4px;
}
.stb-body {
  position: relative;
  flex: 1;
  min-height: 0;
  margin-left: 32px;
}
.stb-body.noaxis {
  margin-left: 0;
}
.stb-grid {
  position: absolute;
  inset: 0;
  pointer-events: none;
}
.stb-gl {
  position: absolute;
  left: 0;
  right: 0;
  height: 0;
  border-top: 1px dashed var(--chart-grid, var(--border));
}
.stb-gl.base {
  border-top-color: transparent;
}
.stb-yl {
  position: absolute;
  right: calc(100% + 6px);
  top: -6px;
  font-size: 11px;
  line-height: 12px;
  color: var(--muted-foreground);
  white-space: nowrap;
  font-variant-numeric: tabular-nums;
}
.stb-avg {
  position: absolute;
  left: 0;
  right: 0;
  height: 0;
  border-top: 1px dashed var(--muted-foreground);
  opacity: 0.85;
  z-index: 2;
}
.stb-avg span {
  position: absolute;
  right: 0;
  bottom: 1px;
  font-size: 11px;
  line-height: 11px;
  font-weight: 500;
  color: var(--muted-foreground);
  background: color-mix(in oklab, var(--card) 85%, transparent);
  padding: 0 2px;
  border-radius: 3px;
}
.stb.hasPeak {
  padding-top: 14px;
}
.stb-peak {
  position: absolute;
  transform: translateX(-50%);
  font-size: 11px;
  line-height: 11px;
  color: var(--muted-foreground);
  white-space: nowrap;
  pointer-events: none;
  z-index: 2;
  font-variant-numeric: tabular-nums;
}
.stb-peak.start {
  transform: translateX(-12%);
}
.stb-peak.end {
  transform: translateX(-88%);
}
.stb-plot {
  position: absolute;
  inset: 0;
  display: flex;
  align-items: flex-end;
}
.stb-col {
  position: relative;
  flex: 1;
  min-width: 0;
  height: 100%;
  display: flex;
  align-items: flex-end;
  justify-content: center;
  cursor: pointer;
  outline: none;
  border-radius: 4px 4px 0 0;
  transition: opacity 150ms, background-color 120ms;
}
/* shadcn tooltip cursor: muted band behind the hovered column */
.stb-col.on:not(.future) {
  background: var(--chart-cursor, var(--muted));
}
.hasSel .stb-col:not(.on) {
  opacity: var(--dim, 0.45);
}
.stb-stack {
  width: 100%;
  max-width: 48px;
  display: flex;
  flex-direction: column-reverse;
  gap: 0;
  border-radius: var(--br, 4px) var(--br, 4px) 0 0;
  overflow: hidden;
  transition: height 300ms cubic-bezier(0.33, 1, 0.68, 1);
}
.stb-seg {
  flex-basis: 0;
  min-height: 1px;
  display: block;
  transition: background-color 200ms;
}
.stb-col.future .stb-stack {
  visibility: hidden;
}
.stb-empty {
  position: absolute;
  inset: 0;
  display: grid;
  place-items: center;
  font-size: var(--fs-sm);
  color: var(--muted-foreground);
}
.stb-x {
  flex: none;
  height: 16px;
  margin-left: 32px;
}
.stb-x.noaxis {
  margin-left: 0;
}
.stb-xin {
  display: flex;
  height: 100%;
  align-items: flex-end;
}
.stb-xin span {
  flex: 1;
  min-width: 0;
  font-size: 11px;
  line-height: 12px;
  color: var(--muted-foreground);
  white-space: nowrap;
  overflow: visible;
  font-variant-numeric: tabular-nums;
}
.stb-xin span.now {
  color: var(--foreground);
  font-weight: 500;
}
.stb-lg {
  flex: none;
  margin-top: 8px;
  display: flex;
  flex-wrap: wrap;
  justify-content: center;
  gap: 2px 16px;
  font-size: 12px;
  line-height: 16px;
  color: var(--muted-foreground);
}
.stb-lg span {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  white-space: nowrap;
}
.stb-lg i {
  width: 10px;
  height: 10px;
  border-radius: 2px;
  flex: none;
}
@media (prefers-reduced-motion: reduce) {
  .stb-stack {
    transition: none;
  }
}
</style>
