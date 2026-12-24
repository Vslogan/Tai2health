<script setup lang="ts">
/**
 * RadialBar: shadcn radial chart (09 §3). One or several concentric arcs on muted tracks, each arc = a SHARE
 * (value / total, or value / max) — not a goal ring. Rounded caps, outermost = first item, centre value + caption.
 * Pure SVG; colours are CSS expressions (default var(--chart-N)), so a palette re-roll re-themes for free. Sizes itself
 * to the container (square, the smaller side) unless `size` is given.
 *
 * Props:
 *   items: RadialItem[]              { id, name, value, color? }  (first = outermost arc)
 *   total?: number                   denominator for every arc (default = sum of items → arcs show shares of the
 *                                    whole); pass `max` instead to scale against the largest item
 *   relative?: boolean               arcs relative to the largest item (largest = full sweep) instead of shares
 *   max?: number                     arcs to draw (default 4; the rest are ignored — fold them first)
 *   size?: number                    px (default: fit the container)
 *   thickness?: number               arc width in px at size 160 (default 10; scales with size)
 *   gap?: number                     px between arcs at size 160 (default 4)
 *   sweep?: number                   degrees of a full arc (default 360; 270 = open gauge look)
 *   centerValue?: string             centre numeral (default = share of the first item, e.g. "62%")
 *   centerLabel?: string             caption under the numeral (default = first item's name)
 *   legend?: boolean                 square legend with name + share to the right (default false)
 *   format?: (v: number) => string   legend / tooltip value formatter (default durShort)
 *   selected?: number | string | null  highlighted arc (others dim)
 *   emptyText?: string
 * Slots: center   replaces the centre text
 * Emits: select(id), hover(id | null)
 */
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { t } from "../../i18n";
import { dur } from "../../lib/time";
import { DIM, durShort, hideTip, normalizeColor, pct, showTip, tip, tipRow, tipTitle, tokens } from "../../lib/charts";

export interface RadialItem {
  id: number | string;
  name: string;
  value: number;
  color?: string;
}

const props = withDefaults(
  defineProps<{
    items: RadialItem[];
    total?: number;
    relative?: boolean;
    max?: number;
    size?: number;
    thickness?: number;
    gap?: number;
    sweep?: number;
    centerValue?: string;
    centerLabel?: string;
    legend?: boolean;
    format?: (v: number) => string;
    selected?: number | string | null;
    emptyText?: string;
  }>(),
  { relative: false, max: 4, thickness: 10, gap: 4, sweep: 360, legend: false, selected: null },
);
const emit = defineEmits<{ select: [id: number | string]; hover: [id: number | string | null] }>();

const fmt = (v: number) => (props.format ? props.format(v) : durShort(v));
const box = ref<HTMLDivElement>();
const fit = ref(120);
let ro: ResizeObserver | undefined;
onMounted(() => {
  ro = new ResizeObserver(() => {
    const e = box.value;
    if (!e) return;
    const s = Math.floor(Math.min(e.clientWidth || 9999, e.clientHeight || 9999));
    if (s > 0 && s < 9999) fit.value = s;
  });
  if (box.value) ro.observe(box.value);
});
onBeforeUnmount(() => ro?.disconnect());
const S = computed(() => props.size ?? fit.value);

const sum = computed(() => props.items.reduce((a, i) => a + Math.max(0, i.value), 0));
const denom = computed(() => props.total ?? sum.value);
const empty = computed(() => !(sum.value > 0));

const arcs = computed(() => {
  void tokens();
  const list = props.items.slice(0, Math.max(1, props.max));
  const peak = Math.max(1, ...list.map((i) => i.value));
  // 160-unit viewBox: 1 unit = 1px at size 160, so the arcs scale with the chart
  const n = list.length;
  const room = 80 - 22; // keep a centre hole of ≥ 22 units for the numeral
  const scale = Math.min(1, room / Math.max(1, n * props.thickness + (n - 1) * props.gap));
  const th = props.thickness * scale;
  const gp = props.gap * scale;
  const R0 = 80 - th / 2 - 1;
  return list.map((it, idx) => {
    const r = R0 - idx * (th + gp);
    const frac = Math.max(0, Math.min(1, props.relative ? it.value / peak : denom.value > 0 ? it.value / denom.value : 0));
    const color = it.color ? (it.color.startsWith("var(") ? it.color : normalizeColor(it.color)) : `var(--chart-${(idx % 8) + 1})`;
    return { key: String(it.id), id: it.id, name: it.name, value: it.value, r: Math.max(4, r), frac, color, th };
  });
});

const C = 80;
/** Arc path from the top (12 o'clock, or centred on the bottom gap for sweep < 360) clockwise by `deg`. */
function arcPath(r: number, deg: number): string {
  const start = props.sweep >= 360 ? 0 : 180 + (360 - props.sweep) / 2;
  const a0 = (start * Math.PI) / 180;
  const d = Math.max(0.001, Math.min(359.99, deg));
  const a1 = ((start + d) * Math.PI) / 180;
  const p = (a: number) => [C + r * Math.sin(a), C - r * Math.cos(a)].map((v) => +v.toFixed(3));
  const [x0, y0] = p(a0), [x1, y1] = p(a1);
  return `M${x0},${y0}A${r},${r} 0 ${d > 180 ? 1 : 0} 1 ${x1},${y1}`;
}

// grow on mount (400ms)
const grown = ref(false);
onMounted(() => requestAnimationFrame(() => requestAnimationFrame(() => (grown.value = true))));

const hov = ref<number | string | null>(null);
const act = computed(() => hov.value ?? props.selected);
const first = computed(() => arcs.value[0]);
const cValue = computed(() => props.centerValue ?? (empty.value ? "—" : first.value ? `${Math.round(first.value.frac * 100)}%` : "—"));
const cLabel = computed(() => props.centerLabel ?? (empty.value ? (props.emptyText ?? t("chart.none")) : first.value?.name ?? ""));

function onMove(ev: MouseEvent, a: (typeof arcs.value)[number]) {
  if (hov.value !== a.id) {
    hov.value = a.id;
    emit("hover", a.id);
  }
  showTip(ev, tip(tipTitle(a.name), tipRow(a.color, t(props.format ? "chart.value" : "common.duration"), props.format ? props.format(a.value) : dur(a.value)), tipRow(null, t("common.share"), `${pct(a.value, denom.value)}%`, { muted: true })));
}
function onLeave() {
  hov.value = null;
  emit("hover", null);
  hideTip();
}
</script>

<template>
  <div class="rb" :class="{ lg: legend }" :style="{ '--dim': DIM }">
    <div ref="box" class="rb-box" :style="size ? { width: size + 'px', height: size + 'px', flex: 'none' } : undefined">
      <div class="rb-in" :style="{ width: S + 'px', height: S + 'px', '--s': S + 'px' }">
        <svg viewBox="0 0 160 160" :width="S" :height="S" role="img" :aria-label="`${cLabel} ${cValue}`" @mouseleave="onLeave">
          <g v-for="a in arcs" :key="a.key" class="rb-a" :class="{ on: act === a.id, off: act != null && act !== a.id }">
            <path :d="arcPath(a.r, sweep)" class="rb-track" :stroke-width="a.th" fill="none" />
            <path
              v-if="a.frac > 0"
              :d="arcPath(a.r, sweep * a.frac)"
              class="rb-arc"
              :style="{ stroke: a.color, strokeDashoffset: grown ? 0 : 1, opacity: grown ? 1 : 0 }"
              stroke-dasharray="1 2"
              :stroke-width="a.th"
              fill="none"
              pathLength="1"
            />
            <path
              :d="arcPath(a.r, sweep)"
              class="rb-hit"
              :stroke-width="a.th + 2"
              fill="none"
              @mousemove="onMove($event, a)"
              @click="emit('select', a.id)"
            />
          </g>
        </svg>
        <div class="rb-c">
          <slot name="center">
            <b class="rb-v">{{ cValue }}</b>
            <span v-if="cLabel" class="rb-l">{{ cLabel }}</span>
          </slot>
        </div>
      </div>
    </div>
    <div v-if="legend && !empty" class="rb-lg">
      <button
        v-for="a in arcs"
        :key="a.key"
        type="button"
        class="rb-li"
        :class="{ off: act != null && act !== a.id }"
        @mouseenter="hov = a.id; emit('hover', a.id)"
        @mouseleave="hov = null; emit('hover', null)"
        @click="emit('select', a.id)"
      >
        <i :style="{ background: a.color }" /><span class="rb-n">{{ a.name }}</span><b>{{ pct(a.value, denom) }}%</b>
        <small>{{ fmt(a.value) }}</small>
      </button>
    </div>
  </div>
</template>

<style scoped>
.rb {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
}
.rb-box {
  flex: 1;
  min-width: 0;
  min-height: 0;
  height: 100%;
  display: grid;
  place-items: center;
}
.rb.lg .rb-box {
  flex: none;
  aspect-ratio: 1;
}
.rb-in {
  position: relative;
}
svg {
  display: block;
  overflow: visible;
}
.rb-track {
  stroke: var(--muted);
  stroke-linecap: round;
}
.rb-arc {
  stroke-linecap: round;
  transition: stroke-dashoffset 400ms cubic-bezier(0.33, 1, 0.68, 1), stroke 200ms, opacity 120ms;
}
.rb-hit {
  stroke: transparent;
  cursor: pointer;
}
.rb-a {
  transition: opacity 150ms;
}
.rb-a.off {
  opacity: var(--dim, 0.45);
}
.rb-c {
  position: absolute;
  inset: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  text-align: center;
  pointer-events: none;
}
.rb-v {
  font-size: max(12px, min(20px, calc(var(--s) * 0.15)));
  line-height: 1.05;
  font-weight: 700;
  letter-spacing: -0.02em;
  color: var(--foreground);
  font-variant-numeric: tabular-nums;
}
.rb-l {
  max-width: calc(var(--s) * 0.5);
  margin-top: 2px;
  font-size: max(9.5px, min(11px, calc(var(--s) * 0.07)));
  line-height: 1.2;
  color: var(--muted-foreground);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.rb-lg {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.rb-li {
  all: unset;
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  font-size: var(--fs-sm);
  line-height: 15px;
  color: var(--muted-foreground);
  cursor: pointer;
  transition: opacity 150ms;
}
.rb-li.off {
  opacity: 0.5;
}
.rb-li i {
  width: 8px;
  height: 8px;
  border-radius: 2px;
  flex: none;
}
.rb-n {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--foreground);
}
.rb-li b {
  font-weight: 600;
  color: var(--foreground);
  font-variant-numeric: tabular-nums;
}
.rb-li small {
  min-width: 40px;
  text-align: right;
  font-size: var(--fs-tick, 10px);
  font-variant-numeric: tabular-nums;
}
@media (prefers-reduced-motion: reduce) {
  .rb-arc {
    transition: none;
  }
}
</style>
