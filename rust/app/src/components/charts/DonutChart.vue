<script setup lang="ts">
/**
 * DonutChart: shadcn "Pie Chart – Donut with Text" (11-shadcn-bento, ref `design/ref/shadcn-pie.jpg`; dense per 12 §3).
 * Flat segments with 1px card-coloured separators, bold foreground total in the hole (≤ 20px) with a muted caption,
 * optional 8px-square legend (bottom or right; right = dense list rows: square · name · value · %). `pie` turns it
 * into a plain pie. Hover dims the other slices; compact tooltip card.
 *
 * Props:
 *   data: DonutDatum[]               { key, label, value, color? }  (color default var(--chart-N) by position)
 *   centerValue?: string             numeral in the hole (default = formatted total); "" hides it
 *   centerLabel?: string             muted caption under it (e.g. "今天")
 *   legend?: "none" | "bottom" | "right"   default "none"
 *   legendValue?: "pct" | "value" | "both"   default "pct" (right legend "both" = value + % in two columns)
 *   legendMax?: number               legend rows (default all; the rest are still in the ring)
 *   pie?: boolean                    full pie (no hole, no centre text)
 *   thickness?: number               ring thickness as % of the radius (default 34)
 *   active?: string | number | null  highlighted slice key (others dim; shadcn "Donut Active" grows it)
 *   format?: (v: number) => string   default durShort
 *   size?: number                    px of the ring box (default: fit the container)
 *   height?: number | string         default "100%"
 *   emptyText?: string
 * Emits: select(key)   hover(key | null)
 */
import { computed, ref } from "vue";
import { t as tx } from "../../i18n";
import Chart from "../Chart.vue";
import { ANIM, DIM, alpha, cssColor, durShort, pct, tip, tipRow, tipTitle, tokens } from "../../lib/charts";

export interface DonutDatum {
  key: string | number;
  label: string;
  value: number;
  color?: string;
}

const props = withDefaults(
  defineProps<{
    data: DonutDatum[];
    centerValue?: string;
    centerLabel?: string;
    legend?: "none" | "bottom" | "right";
    legendValue?: "pct" | "value" | "both";
    legendMax?: number;
    pie?: boolean;
    thickness?: number;
    active?: string | number | null;
    format?: (v: number) => string;
    size?: number;
    height?: number | string;
    emptyText?: string;
  }>(),
  { legend: "none", legendValue: "pct", pie: false, thickness: 34, active: null, height: "100%" },
);
const emit = defineEmits<{ select: [key: string | number]; hover: [key: string | number | null] }>();

const fmt = (v: number) => (props.format ? props.format(v) : durShort(v));
const items = computed(() => {
  void tokens();
  return props.data
    .filter((d) => d.value > 0)
    .map((d, i) => {
      const css = d.color || `var(--chart-${(i % 8) + 1})`;
      return { ...d, css, color: cssColor(css) };
    });
});
const total = computed(() => items.value.reduce((a, d) => a + d.value, 0));
const empty = computed(() => !(total.value > 0));
const hov = ref<string | number | null>(null);
const act = computed(() => hov.value ?? props.active);
const cValue = computed(() => props.centerValue ?? (empty.value ? "—" : fmt(total.value)));

const option = computed(() => {
  const t = tokens();
  const inner = props.pie ? 0 : 100 - props.thickness;
  const data = empty.value
    ? [{ name: "", value: 1, key: "__e", itemStyle: { color: alpha(t.fg, 0.06) }, emphasis: { disabled: true } }]
    : items.value.map((d) => ({
        name: d.label,
        value: d.value,
        key: d.key,
        itemStyle: { color: d.color, opacity: act.value != null && act.value !== d.key ? DIM : 1 },
      }));
  return {
    tooltip: {
      show: !empty.value,
      trigger: "item",
      formatter: (p: any) => tip(tipTitle(p.name), tipRow(p.color, fmt(p.value), `${pct(p.value, total.value)}%`)),
    },
    series: [
      {
        id: "donut",
        type: "pie",
        radius: [`${inner}%`, "96%"],
        center: ["50%", "50%"],
        padAngle: 0,
        minAngle: 2,
        avoidLabelOverlap: false,
        silent: empty.value,
        itemStyle: { borderWidth: items.value.length > 1 ? 1 : 0, borderColor: t.card, borderRadius: 0 },
        label: { show: false },
        labelLine: { show: false },
        emphasis: { scale: true, scaleSize: 4, focus: "none" },
        animationDuration: ANIM.enter,
        animationDurationUpdate: ANIM.update,
        animationEasing: ANIM.easing,
        data,
      },
    ],
  };
});
const legendText = (d: { value: number }) => {
  const p = `${pct(d.value, total.value)}%`;
  return props.legendValue === "value" ? fmt(d.value) : props.legendValue === "both" ? `${fmt(d.value)} · ${p}` : p;
};
function onHover(e: { data?: unknown } | null) {
  const k = (e?.data as { key?: string | number } | undefined)?.key;
  hov.value = k == null || k === "__e" ? null : k;
  emit("hover", hov.value);
}
function onClick(e: { data?: unknown }) {
  const k = (e.data as { key?: string | number } | undefined)?.key;
  if (k != null && k !== "__e") emit("select", k);
}
const legendItems = computed(() => (props.legendMax ? items.value.slice(0, props.legendMax) : items.value));
const boxStyle = computed(() => (props.size ? { width: props.size + "px", height: props.size + "px", flex: "none" } : undefined));
</script>

<template>
  <div class="dn" :class="`lg-${legend}`" :style="{ height: typeof height === 'number' ? height + 'px' : height }">
    <div class="dn-box" :style="boxStyle">
      <Chart :option="option" height="100%" @hover="onHover" @click="onClick" />
      <div v-if="!pie && (cValue || centerLabel)" class="dn-c">
        <slot name="center">
          <b v-if="cValue" class="dn-v">{{ cValue }}</b>
          <span v-if="centerLabel" class="dn-l">{{ empty ? (emptyText ?? tx('common.noRecords')) : centerLabel }}</span>
        </slot>
      </div>
    </div>
    <div v-if="legend !== 'none' && !empty" class="dn-lg">
      <button
        v-for="d in legendItems"
        :key="d.key"
        type="button"
        class="dn-li"
        :class="{ off: act != null && act !== d.key }"
        @mouseenter="(hov = d.key), emit('hover', d.key)"
        @mouseleave="(hov = null), emit('hover', null)"
        @click="emit('select', d.key)"
      >
        <i :style="{ background: d.css }" /><span class="dn-n">{{ d.label }}</span>
        <template v-if="legend === 'right' && legendValue === 'both'"><em>{{ fmt(d.value) }}</em><b>{{ pct(d.value, total) }}%</b></template>
        <b v-else>{{ legendText(d) }}</b>
      </button>
    </div>
  </div>
</template>

<style scoped>
.dn {
  display: flex;
  flex-direction: column;
  align-items: stretch;
  gap: 8px;
  width: 100%;
  min-width: 0;
  min-height: 0;
}
.dn.lg-right {
  flex-direction: row;
  align-items: center;
}
.dn-box {
  position: relative;
  flex: 1;
  min-height: 0;
  min-width: 0;
  aspect-ratio: 1;
  max-width: 100%;
  margin: 0 auto;
}
.dn.lg-right .dn-box {
  flex: none;
  height: 100%;
  max-height: 100%;
  width: auto;
  margin: 0;
}
.dn-box > :deep(.chart) {
  position: absolute;
  inset: 0;
  height: 100% !important;
}
.dn-c {
  position: absolute;
  inset: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  pointer-events: none;
  text-align: center;
  container-type: size;
}
.dn-v {
  font-size: clamp(12px, 15cqmin, 20px);
  line-height: 1.1;
  font-weight: 700;
  letter-spacing: -0.02em;
  color: var(--foreground);
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
.dn-l {
  margin-top: 2px;
  max-width: 56cqmin;
  font-size: clamp(9.5px, 7cqmin, 11px);
  line-height: 1.2;
  color: var(--muted-foreground);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.dn-lg {
  flex: none;
  display: flex;
  flex-wrap: wrap;
  justify-content: center;
  gap: 2px 10px;
  min-width: 0;
}
.dn.lg-right .dn-lg {
  flex: 1;
  flex-direction: column;
  flex-wrap: nowrap;
  justify-content: center;
  gap: 0;
}
.dn-li {
  all: unset;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  min-width: 0;
  font-size: var(--fs-tick, 10px);
  line-height: 14px;
  color: var(--muted-foreground);
  cursor: pointer;
  transition: opacity 150ms;
}
.dn-li.off {
  opacity: 0.5;
}
.dn.lg-right .dn-li {
  display: flex;
  height: 20px;
  font-size: var(--fs-sm);
  gap: 6px;
}
.dn-li em {
  font-style: normal;
  color: var(--foreground);
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
.dn.lg-right .dn-li b {
  min-width: 30px;
  text-align: right;
}
.dn-li i {
  width: 8px;
  height: 8px;
  border-radius: 2px;
  flex: none;
}
.dn-n {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--foreground);
}
.dn.lg-right .dn-n {
  flex: 1;
}
.dn-li b {
  font-weight: 500;
  color: var(--muted-foreground);
  font-variant-numeric: tabular-nums;
}
</style>
