<script setup lang="ts">
/**
 * BarChart: the shadcn bar chart family (11-shadcn-bento, ref `design/ref/shadcn-bar.jpg`), dense sizes (12 §3: 10px
 * ticks, 8px legend squares, 14–16px horizontal bars). Use sparingly (12 §4: ≤ 2 bar-type charts on the overview). Flat fills, rounded tops
 * (radius 4, 6 for big bars), dashed horizontal grid, no axis lines, muted 11px ticks, shadcn tooltip card with a muted
 * cursor band, square legend. Colours: series `color` (any CSS colour / var()) or var(--chart-N) by position, so a
 * palette re-roll re-themes live.
 *
 *   vertical   (default) ECharts: simple · multiple (several series side by side) · stacked (+ legend) · labelled
 *              (`labels="outside"` value above each bar) · active (`active` index gets the dashed outline) · negative
 *              (values < 0 hang below 0).
 *   horizontal HTML rows: simple (category ticks on the left) · custom label (`labels="inside"`: the category inside
 *              the bar, the value outside) · stacked / multiple · icons via the `#label` slot. Rows fill the height.
 *
 * Props:
 *   data: ChartRow[]                  one row per category, e.g. { hour: "14", app: 3600, web: 900 }
 *   index: string                     key of the category label in each row
 *   config: ChartSeries[]             { key, label, color?, icon?, kind? } per series (chartConfig); icon (IconRef) =
 *                                     the app / site the series is → its icon in the legend + tooltip rows
 *   layout?: "vertical" | "horizontal"   default vertical
 *   stacked?: boolean                 stack all series (default false = "multiple" when > 1 series)
 *   labels?: "none" | "outside" | "inside"   value labels (vertical: outside = above the bar; horizontal: inside = the
 *                                     category inside the bar + value outside, outside = value after the bar)
 *   active?: number | null            highlighted category (shadcn "Active": dashed outline, others unchanged)
 *   dimOthers?: boolean               with `active`: dim the other bars to 45% (selection look)
 *   radius?: number                   bar corner radius (default auto: 6 when ≤ 12 bars, 4 otherwise, 2 when > 40)
 *   grid?: boolean                    dashed horizontal grid (vertical only, default true)
 *   valueAxis?: boolean               value tick labels on the left (default false, like shadcn)
 *   unit?: "duration" | "count"       value scale + default formatter (seconds → h/m, or compact numbers)
 *   format?: (v: number) => string    tooltip / label formatter
 *   tickFormatter?: (label: string, i: number) => string   category tick text
 *   ticks?: "auto" | "hour" | number  category tick density (default auto; hour = 0/6/12/18; number = every n-th)
 *   titles?: string[]                 tooltip titles per category (default = the category label)
 *   legend?: boolean                  square legend below (default: stacked or > 1 series)
 *   future?: number                   index of "now": later categories render empty (no bar, no tooltip)
 *   avg?: number                      dashed 平均 line at this value (0 / omit = none)
 *   rowHeight?: number                horizontal only: max bar thickness in px (default 16)
 *   labelWidth?: string               horizontal + #label slot: label column width (default "34%")
 *   barSize?: number                  vertical only: max bar width in px (default 28)
 *   height?: number | string          default "100%"
 *   emptyText?: string
 * Slots (horizontal): label="{ row, index }"   the category label (e.g. <AppIcon> + name)
 *                     value="{ row, index, value }"   the value text
 * Emits: select(index)  click on a category      hover(index | null)
 */
import { computed, ref } from "vue";
import { t as tx } from "../../i18n";
import Chart from "../Chart.vue";
import {
  ANIM, DIM, TICK_FS, appleValueAxis, avgMarkLine, compactNum, cssColor, durAxis, durShort, hideTip, onColor, showTip, sparseInterval,
  echartsIcon, iconRadius, iconRefFile, iconRefKind, tip, tipRow, tipTitle, tokens, type ChartRow, type ChartSeries,
} from "../../lib/charts";
import AppIcon from "../AppIcon.vue";
import { corner } from "../../lib/corners";

const props = withDefaults(
  defineProps<{
    data: ChartRow[];
    index: string;
    config: ChartSeries[];
    layout?: "vertical" | "horizontal";
    stacked?: boolean;
    labels?: "none" | "outside" | "inside";
    active?: number | null;
    dimOthers?: boolean;
    radius?: number;
    grid?: boolean;
    valueAxis?: boolean;
    unit?: "duration" | "count";
    format?: (v: number) => string;
    tickFormatter?: (label: string, i: number) => string;
    ticks?: "auto" | "hour" | number;
    titles?: string[];
    legend?: boolean;
    future?: number;
    avg?: number;
    rowHeight?: number;
    /** horizontal + #label slot: width of the label column (default "34%"). */
    labelWidth?: string;
    barSize?: number;
    height?: number | string;
    emptyText?: string;
  }>(),
  {
    layout: "vertical",
    stacked: false,
    labels: "none",
    active: null,
    dimOthers: false,
    grid: true,
    valueAxis: false,
    unit: "duration",
    ticks: "auto",
    legend: undefined,
    rowHeight: 16,
    barSize: 28,
    height: "100%",
  },
);
const emit = defineEmits<{ select: [index: number]; hover: [index: number | null] }>();
defineSlots<{
  label?: (p: { row: ChartRow; index: number }) => any;
  value?: (p: { row: ChartRow; index: number; value: number }) => any;
}>();

const fmt0 = (v: number) => (props.format ? props.format(v) : props.unit === "count" ? compactNum(Math.round(v)) : durShort(v));
/** Signed formatter: negative values keep their sign ("−1h"), whatever the unit formatter does with negatives. */
const fmt = (v: number) => (v < 0 && !props.format ? `−${fmt0(-v)}` : fmt0(v));
const n = computed(() => props.data.length);
const isFuture = (i: number) => props.future != null && props.future >= 0 && i > props.future;
const cats = computed(() => props.data.map((r) => String(r[props.index] ?? "")));
const series = computed(() => {
  void tokens();
  return props.config.map((c, i) => {
    const css = c.color || `var(--chart-${(i % 8) + 1})`;
    return { ...c, css, color: cssColor(css), values: props.data.map((r) => Number(r[c.key]) || 0) };
  });
});
const totals = computed(() => cats.value.map((_, i) => series.value.reduce((a, s) => a + s.values[i], 0)));
const empty = computed(() => !series.value.some((s) => s.values.some((v) => v !== 0)));
const showLegend = computed(() => (props.legend ?? (props.stacked || series.value.length > 1)) && !empty.value);
const multiple = computed(() => !props.stacked && series.value.length > 1);
const r = computed(() => corner(props.radius ?? (n.value > 40 ? 2 : n.value <= 12 ? 6 : 4)));
const titleOf = (i: number) => props.titles?.[i] ?? cats.value[i];

function tipHtml(i: number): string {
  if (i < 0 || i >= n.value || isFuture(i)) return "";
  const rows = series.value.map((s) => tipRow(s.css, s.label, fmt(s.values[i]), { icon: s.icon, kind: s.kind }));
  const total = series.value.length > 1 && props.stacked ? tipRow(null, tx("common.total"), fmt(totals.value[i]), { strong: true }) : "";
  return tip(tipTitle(titleOf(i)), ...rows, total);
}

// ------------------------------------------------------------------ vertical (ECharts)
const option = computed(() => {
  const t = tokens();
  const ser = series.value;
  const hasNeg = ser.some((s) => s.values.some((v) => v < 0));
  const peak = props.stacked ? Math.max(0, ...totals.value) : Math.max(0, ...ser.flatMap((s) => s.values));
  const top = Math.max(peak, props.avg ?? 0);
  const axisBase: Record<string, unknown> =
    props.unit === "count" || hasNeg
      ? { type: "value", splitNumber: 3, axisLabel: { formatter: (v: number) => (props.unit === "count" ? compactNum(v) : durShort(Math.abs(v))) } }
      : durAxis(Math.max(60, top));
  const interval =
    typeof props.ticks === "number" ? props.ticks - 1 : sparseInterval(n.value, props.ticks === "hour" ? "hour" : "auto", 12);
  const act = props.active;
  const lastIdx = ser.length - 1;
  const out = ser.map((s, k) => {
    // stacked: only the top segment is rounded (shadcn), the bottom one gets the bottom corners when negative
    const rad = props.stacked ? (k === lastIdx ? [r.value, r.value, 0, 0] : 0) : [r.value, r.value, 0, 0];
    return {
      id: `b:${s.key}`,
      name: s.label,
      type: "bar",
      ...(props.stacked ? { stack: "total" } : {}),
      barMaxWidth: multiple.value ? Math.round(props.barSize / 2) : props.barSize,
      barGap: multiple.value ? "12%" : undefined,
      barCategoryGap: n.value > 40 ? "18%" : multiple.value ? "24%" : "20%",
      itemStyle: { color: s.color, borderRadius: rad },
      emphasis: { focus: "none", itemStyle: { opacity: 1 } },
      label:
        props.labels === "outside" && (!props.stacked || k === lastIdx)
          ? {
              show: true,
              position: "top",
              distance: 4,
              color: t.fg,
              fontSize: TICK_FS + 0.5,
              fontWeight: 500,
              formatter: (p: any) => (props.stacked ? fmt(totals.value[p.dataIndex]) : p.value ? fmt(p.value) : ""),
            }
          : undefined,
      data: s.values.map((v, i) => {
        if (isFuture(i)) return { value: 0, itemStyle: { opacity: 0 } };
        const neg = v < 0;
        const style: Record<string, unknown> = {};
        const extra: Record<string, unknown> = {};
        if (neg && !props.stacked) {
          style.borderRadius = [0, 0, r.value, r.value];
          if (props.labels === "outside") extra.label = { position: "bottom" };
        }
        if (act != null && act >= 0) {
          if (i === act) Object.assign(style, { borderColor: t.fg, borderWidth: 2, borderType: [4, 3], opacity: 0.85 });
          else if (props.dimOthers) style.opacity = DIM;
        }
        return Object.keys(style).length || extra.label ? { value: v, itemStyle: style, ...extra } : v;
      }),
      animationDuration: ANIM.enter,
      animationDurationUpdate: ANIM.update,
      animationEasing: ANIM.easing,
      ...(k === lastIdx && props.avg && props.avg > 0 ? { markLine: avgMarkLine(props.avg) } : {}),
    };
  });
  return {
    grid: {
      left: props.valueAxis ? 4 : 2,
      right: 4,
      top: props.labels === "outside" ? 16 : 6,
      bottom: (showLegend.value ? 22 : 2) + (hasNeg && props.labels === "outside" ? 14 : 0),
      outerBoundsMode: "same",
      outerBoundsContain: "axisLabel",
    },
    legend: showLegend.value
      ? {
          show: true, bottom: 0, icon: "roundRect", itemWidth: 8, itemHeight: 8, itemGap: 12, textStyle: { color: t.muted, fontSize: TICK_FS }, selectedMode: false,
          // app / site series: their icon (12px) instead of the colour square
          // (legend data items can't size themselves: the whole legend uses 12px marks then)
          ...(ser.some((s) => echartsIcon(s.icon))
            ? { itemWidth: 12, itemHeight: 12, data: ser.map((s) => ({ name: s.label, ...(echartsIcon(s.icon) ? { icon: echartsIcon(s.icon) } : {}) })) }
            : {}),
        }
      : { show: false },
    xAxis: {
      type: "category",
      data: cats.value,
      axisLine: { show: hasNeg, lineStyle: { color: t.border } },
      axisTick: { show: false },
      axisLabel: {
        color: t.muted,
        fontSize: TICK_FS,
        margin: 6,
        interval,
        hideOverlap: true,
        ...(props.tickFormatter ? { formatter: props.tickFormatter } : {}),
      },
    },
    yAxis: {
      ...appleValueAxis(axisBase, { show: props.valueAxis }),
      splitLine: { show: props.grid, lineStyle: { color: t.grid, width: 1, type: [3, 3] } },
    },
    tooltip: {
      show: true,
      trigger: "axis",
      axisPointer: { type: "shadow", shadowStyle: { color: t.cursor, opacity: 1 }, z: 0 },
      formatter: (ps: any) => tipHtml((Array.isArray(ps) ? ps[0] : ps)?.dataIndex ?? -1),
    },
    series: out,
  };
});

// ------------------------------------------------------------------ horizontal (HTML rows)
const hov = ref<number | null>(null);
const hMax = computed(() => Math.max(1, ...(props.stacked ? totals.value : series.value.flatMap((s) => s.values)).map((v) => Math.abs(v))));
const rows = computed(() =>
  cats.value.map((label, i) => ({
    i,
    label,
    row: props.data[i],
    total: totals.value[i],
    segs: series.value.map((s) => ({ key: s.key, css: s.css, v: s.values[i], w: (Math.max(0, s.values[i]) / hMax.value) * 100 })),
    // text drawn inside the bar: white / near-black, whichever reads better on the first segment
    ink: series.value[0] ? onColor(series.value[0].color) : "#fff",
  })),
);
function onRowMove(ev: MouseEvent, i: number) {
  if (hov.value !== i) {
    hov.value = i;
    emit("hover", i);
  }
  const h = tipHtml(i);
  if (h) showTip(ev, h);
}
function onRowLeave() {
  hov.value = null;
  emit("hover", null);
  hideTip();
}
const hStyle = computed(() => ({
  height: typeof props.height === "number" ? props.height + "px" : props.height,
  "--bh": props.rowHeight + "px",
  "--br": r.value + "px",
  "--lw": props.labelWidth ?? "34%",
}));
</script>

<template>
  <Chart
    v-if="layout === 'vertical'"
    :option="option"
    :height="height"
    :empty="empty"
    :empty-text="emptyText"
    axis-click
    @axisclick="(i: number) => !isFuture(i) && emit('select', i)"
    @hover="(e) => emit('hover', e ? e.dataIndex : null)"
  />
  <div v-else class="hb" :class="{ inside: labels === 'inside', slotted: !!$slots.label }" :style="hStyle">
    <div v-if="empty" class="hb-empty">{{ emptyText ?? tx('common.noRecords') }}</div>
    <template v-else>
      <div class="hb-rows" @mouseleave="onRowLeave">
        <div
          v-for="rw in rows"
          :key="rw.i"
          class="hb-row"
          :class="{ on: active === rw.i, off: (active != null && dimOthers && active !== rw.i) || (hov != null && hov !== rw.i) }"
          @mousemove="onRowMove($event, rw.i)"
          @click="emit('select', rw.i)"
        >
          <div v-if="labels !== 'inside'" class="hb-lab">
            <slot name="label" :row="rw.row" :index="rw.i">{{ tickFormatter ? tickFormatter(rw.label, rw.i) : rw.label }}</slot>
          </div>
          <div class="hb-track">
            <div class="hb-bars" :class="{ multi: multiple }">
              <template v-if="multiple">
                <span v-for="sg in rw.segs" :key="sg.key" class="hb-bar" :style="{ width: sg.w + '%', background: sg.css }" />
              </template>
              <span v-else class="hb-stack" :style="{ width: (Math.max(0, rw.total) / hMax) * 100 + '%' }">
                <span v-for="sg in rw.segs" :key="sg.key" class="hb-seg" :style="{ flexGrow: Math.max(0, sg.v), background: sg.css }" />
                <span v-if="labels === 'inside'" class="hb-in" :style="{ color: rw.ink }">
                  <slot name="label" :row="rw.row" :index="rw.i">{{ tickFormatter ? tickFormatter(rw.label, rw.i) : rw.label }}</slot>
                </span>
              </span>
              <span v-if="labels !== 'none'" class="hb-val">
                <slot name="value" :row="rw.row" :index="rw.i" :value="rw.total">{{ fmt(rw.total) }}</slot>
              </span>
            </div>
          </div>
        </div>
      </div>
      <div v-if="showLegend" class="dot-legend hb-lg">
        <span v-for="s in series" :key="s.key">
          <AppIcon
            v-if="s.icon !== undefined"
            :file="iconRefFile(s.icon) || undefined"
            :name="s.label"
            :size="12"
            :radius="iconRadius(12, iconRefKind(s.icon, s.kind))"
          />
          <i v-else :style="{ background: s.css }" />{{ s.label }}
        </span>
      </div>
    </template>
  </div>
</template>

<style scoped>
.hb {
  display: flex;
  flex-direction: column;
  width: 100%;
  min-width: 0;
  min-height: 0;
}
.hb-empty {
  flex: 1;
  display: grid;
  place-items: center;
  font-size: var(--fs-base);
  color: var(--muted-foreground);
}
.hb-rows {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  justify-content: space-evenly;
  gap: 3px;
}
.hb-row {
  flex: 1 1 0;
  min-height: 0;
  max-height: calc(var(--bh) + 10px);
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  cursor: pointer;
  transition: opacity 150ms;
}
.hb-row.off {
  opacity: var(--dim, 0.45);
}
.hb-lab {
  flex: none;
  width: 64px;
  font-size: var(--fs-sm);
  line-height: 14px;
  color: var(--muted-foreground);
  text-align: right;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.slotted .hb-lab {
  width: var(--lw);
  min-width: 0;
  text-align: left;
  color: var(--foreground);
  font-size: var(--fs-base);
  display: flex;
  align-items: center;
  gap: 5px;
}
.hb-track {
  flex: 1;
  min-width: 0;
  height: 100%;
  max-height: var(--bh);
  display: flex;
  align-items: center;
}
.hb-bars {
  flex: 1;
  min-width: 0;
  height: 100%;
  display: flex;
  align-items: center;
  gap: 8px;
}
.hb-bars.multi {
  flex-direction: column;
  align-items: stretch;
  gap: 2px;
}
.hb-bars.multi .hb-bar {
  flex: 1;
  min-height: 2px;
  border-radius: 0 var(--br) var(--br) 0;
}
.hb-stack {
  position: relative;
  height: 100%;
  min-width: 2px;
  display: flex;
  border-radius: 0 var(--br) var(--br) 0;
  overflow: hidden;
  transition: width 300ms cubic-bezier(0.33, 1, 0.68, 1);
}
.inside .hb-stack {
  border-radius: var(--br);
  overflow: visible;
}
.inside .hb-seg:first-child {
  border-top-left-radius: var(--br);
  border-bottom-left-radius: var(--br);
}
.inside .hb-seg:last-of-type {
  border-top-right-radius: var(--br);
  border-bottom-right-radius: var(--br);
}
.hb-seg {
  flex-basis: 0;
  min-width: 0;
  height: 100%;
}
.hb-row.on .hb-stack {
  outline: 2px dashed var(--foreground);
  outline-offset: 1px;
}
.hb-in {
  position: absolute;
  left: 8px;
  top: 0;
  bottom: 0;
  right: auto;
  max-width: calc(100% - 12px);
  display: flex;
  align-items: center;
  gap: 5px;
  font-size: var(--fs-sm);
  line-height: 1;
  color: #fff;
  white-space: nowrap;
  overflow: hidden;
  pointer-events: none;
}
.hb-val {
  flex: none;
  font-size: var(--fs-sm);
  line-height: 1;
  color: var(--foreground);
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
.hb-lg {
  flex: none;
  margin-top: 4px;
}
@media (prefers-reduced-motion: reduce) {
  .hb-stack {
    transition: none;
  }
}
</style>
