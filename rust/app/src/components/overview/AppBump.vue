<script setup lang="ts">
// N 应用走势 · 近 8 周 (design/13 §8.3 N): a rank (bump) chart. 8 windows, one lane per app that reached the top 5 in
// any window (≤ 7 lanes), y = rank 1…6 with a muted "6+" floor band, 2px lines in icon colours, point size ∝ that
// window's hours (quiet). Right end: icon · name · hours of the last window; left end: rank numbers. Hovering a lane
// brings it to full strength and fades the rest to 30%. Pure SVG + HTML labels (icons), so it re-themes via CSS vars.
import { computed, ref } from "vue";
import { t as tx } from "../../i18n";
import AppIcon from "../AppIcon.vue";
import { hideTip, showTip, tip, tipIconTitle, tipRow, tipSub } from "../../lib/charts";
import { corner } from "../../lib/corners";
import { durShort } from "./fmt";
import { useSize } from "./useSize";

export interface BumpLane {
  id: number;
  name: string;
  icon: string;
  color: string;
  /** rank per window (1-based; > 6 lands on the floor band; null = not used) */
  ranks: (number | null)[];
  /** seconds per window */
  secs: number[];
}
const props = defineProps<{
  lanes: BumpLane[];
  /** window labels for the tooltip ("12/8–12/14") */
  windows: string[];
  /** x tick labels */
  ticks: string[];
  /** last window still running (hollow last point, "进行中") */
  live?: boolean;
  emptyText?: string;
}>();
const emit = defineEmits<{ select: [id: number] }>();

const box = ref<HTMLElement>();
const { w: W, h: H } = useSize(box);
const LEFT = 18;
const RIGHT = computed(() => Math.min(156, Math.max(112, W.value * 0.28)));
const TOP = 7;
const BOTTOM = 16;
const ROWS = 7; // ranks 1..6 + floor
const n = computed(() => props.windows.length);
const x = (i: number) => LEFT + 6 + (i * (W.value - LEFT - RIGHT.value - 12)) / Math.max(1, n.value - 1);
const rowH = computed(() => (H.value - TOP - BOTTOM) / ROWS);
const yOf = (rank: number) => TOP + (Math.min(rank, 7) - 0.5) * rowH.value;
const peakSec = computed(() => Math.max(1, ...props.lanes.flatMap((l) => l.secs)));
const rad = (s: number) => 2 + 3 * Math.sqrt(s / peakSec.value);

const hov = ref<number | null>(null);
const paths = computed(() =>
  props.lanes.map((l) => {
    let d = "";
    let pen = false;
    l.ranks.forEach((r, i) => {
      if (r == null) {
        pen = false;
        return;
      }
      d += `${pen ? "L" : "M"}${x(i).toFixed(1)},${yOf(r).toFixed(1)}`;
      pen = true;
    });
    return d;
  }),
);
/** right-end labels: at the last rank, nudged apart so they never overlap */
const ends = computed(() => {
  const last = n.value - 1;
  const items = props.lanes
    .map((l, k) => ({ k, l, y: l.ranks[last] != null ? yOf(l.ranks[last]!) : null }))
    .filter((e): e is { k: number; l: BumpLane; y: number } => e.y != null)
    .sort((a, b) => a.y - b.y);
  const minGap = Math.min(16, rowH.value);
  for (let i = 1; i < items.length; i++) if (items[i].y - items[i - 1].y < minGap) items[i].y = items[i - 1].y + minGap;
  const over = items.length ? items[items.length - 1].y - (H.value - BOTTOM - 6) : 0;
  if (over > 0) for (const it of items) it.y -= over;
  return items;
});
/** lanes that left the chart before the last window: a 12px icon just after their last drawn point (no colour-only lane) */
const tails = computed(() => {
  const last = n.value - 1;
  const out: { k: number; l: BumpLane; i: number; x: number; y: number }[] = [];
  props.lanes.forEach((l, k) => {
    if (l.ranks[last] != null) return;
    let i = last;
    while (i >= 0 && l.ranks[i] == null) i--;
    if (i < 0) return;
    out.push({ k, l, i, x: x(i) + rad(l.secs[i] ?? 0) + 3, y: yOf(l.ranks[i]!) });
  });
  return out;
});
const opacity = (k: number) => (hov.value == null || hov.value === k ? 1 : 0.3);

function onPoint(ev: MouseEvent, l: BumpLane, i: number) {
  const r = l.ranks[i];
  showTip(
    ev,
    tip(
      tipIconTitle(l.name, l.icon),
      tipSub(`${props.windows[i]}${props.live && i === n.value - 1 ? ` · ${tx("ov.trend.now")}` : ""}`),
      tipRow(null, tx("ov.trend.rank"), r == null ? tx("ov.notUsed") : r > 6 ? tx("ov.trend.rank.below6") : tx("ov.trend.rank.n", { n: r })),
      tipRow(null, tx("common.duration"), durShort(l.secs[i] ?? 0)),
    ),
  );
}
function leave() {
  hov.value = null;
  hideTip();
}
</script>

<template>
  <div ref="box" class="bump" @mouseleave="leave">
    <svg v-if="W > 40 && H > 40 && lanes.length" :width="W" :height="H" class="svg">
      <!-- 6+ floor band -->
      <rect :x="LEFT" :y="TOP + 6 * rowH" :width="W - LEFT - RIGHT" :height="rowH" :rx="corner(3)" class="floor" />
      <text v-for="r in 6" :key="r" :x="LEFT - 6" :y="yOf(r) + 3.5" class="rk" text-anchor="end">{{ r }}</text>
      <text :x="LEFT - 4" :y="yOf(7) + 3.5" class="rk" text-anchor="end">6+</text>
      <text v-for="(t, i) in ticks" :key="'t' + i" :x="x(i)" :y="H - 3" class="tk" text-anchor="middle">{{ t }}</text>
      <g v-for="(l, k) in lanes" :key="l.id" :style="{ opacity: opacity(k), color: l.color }" class="lane" @mouseenter="hov = k" @click="emit('select', l.id)">
        <path :d="paths[k]" class="ln" />
        <path :d="paths[k]" class="hit" />
        <template v-for="(r, i) in l.ranks" :key="i">
          <circle
            v-if="r != null"
            :cx="x(i)"
            :cy="yOf(r)"
            :r="rad(l.secs[i] ?? 0)"
            :class="['pt', { hollow: live && i === n - 1 }]"
            @mousemove="onPoint($event, l, i)"
          />
        </template>
      </g>
    </svg>
    <span
      v-for="t in tails"
      :key="'x' + t.l.id"
      class="tail"
      :style="{ left: t.x + 'px', top: t.y - 6 + 'px', opacity: opacity(t.k) }"
      @mouseenter="hov = t.k"
      @mousemove="onPoint($event, t.l, t.i)"
      @click="emit('select', t.l.id)"
    >
      <AppIcon :file="t.l.icon || undefined" :name="t.l.name" :size="12" :radius="3" />
    </span>
    <div v-for="e in ends" :key="e.l.id" class="end" :style="{ top: e.y - 8 + 'px', left: W - RIGHT + 6 + 'px', width: RIGHT - 6 + 'px', opacity: opacity(e.k) }" @mouseenter="hov = e.k" @click="emit('select', e.l.id)">
      <AppIcon :file="e.l.icon || undefined" :name="e.l.name" :size="13" :radius="3" />
      <span class="en">{{ e.l.name }}</span>
      <span class="ev tnum">{{ durShort(e.l.secs[n - 1] ?? 0) }}</span>
    </div>
    <div v-if="!lanes.length" class="none">{{ emptyText ?? tx("ov.trend.none") }}</div>
  </div>
</template>

<style scoped>
.bump {
  position: relative;
  width: 100%;
  height: 100%;
  min-height: 0;
  overflow: hidden;
}
.svg {
  position: absolute;
  inset: 0;
  overflow: visible;
}
.floor {
  fill: color-mix(in oklab, var(--muted) 70%, transparent);
}
.rk,
.tk {
  font-size: 10px;
  fill: var(--muted-foreground);
  font-variant-numeric: tabular-nums;
}
.lane {
  cursor: pointer;
  transition: opacity 150ms;
}
.ln {
  fill: none;
  stroke: currentColor;
  stroke-width: 2;
  stroke-linejoin: round;
  stroke-linecap: round;
}
.hit {
  fill: none;
  stroke: transparent;
  stroke-width: 10;
}
.pt {
  fill: currentColor;
  stroke: var(--card);
  stroke-width: 1;
}
.pt.hollow {
  fill: var(--card);
  stroke: currentColor;
  stroke-width: 1.5;
}
.end {
  position: absolute;
  height: 16px;
  display: flex;
  align-items: center;
  gap: 4px;
  font-size: 11px;
  cursor: pointer;
  transition: opacity 150ms;
  white-space: nowrap;
}
.tail {
  position: absolute;
  width: 12px;
  height: 12px;
  display: grid;
  cursor: pointer;
  transition: opacity 150ms;
  border-radius: 3px;
  box-shadow: 0 0 0 1.5px var(--card);
}
.en {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  color: var(--foreground);
}
.ev {
  margin-left: auto;
  padding-left: 4px;
  color: var(--muted-foreground);
  font-size: 10px;
}
.none {
  position: absolute;
  inset: 0;
  display: grid;
  place-items: center;
  font-size: var(--fs-sm);
  color: var(--muted-foreground);
}
</style>
