<script setup lang="ts">
// One chart drawing: an SVG of flat shapes (geo.ts `Sh`) plus bare app / site icons laid over it (AppIcon keeps the
// dark-mode icon treatment). Pointer events report positions inside the drawing; the card turns them into a tooltip.
import AppIcon from "../AppIcon.vue";
import { hideTip } from "../../lib/charts";
import { corner } from "../../lib/corners";
import type { IconAt, Sh } from "./geo";

defineProps<{ w: number; h: number; shapes: Sh[]; icons?: IconAt[]; pointer?: boolean }>();
const emit = defineEmits<{ move: [x: number, y: number, ev: MouseEvent]; tap: [x: number, y: number, ev: MouseEvent]; leave: [] }>();
function pos(ev: MouseEvent) {
  const b = (ev.currentTarget as Element).getBoundingClientRect();
  return [ev.clientX - b.left, ev.clientY - b.top] as const;
}
function onMove(ev: MouseEvent) {
  const [x, y] = pos(ev);
  emit("move", x, y, ev);
}
function onTap(ev: MouseEvent) {
  const [x, y] = pos(ev);
  emit("tap", x, y, ev);
}
function onLeave() {
  hideTip();
  emit("leave");
}
const st = (s: Sh) => ({
  fill: s.fill,
  stroke: s.stroke,
  strokeWidth: s.sw,
  opacity: s.op,
  strokeDasharray: s.dash,
});
</script>

<template>
  <div class="plot" :style="{ width: w + 'px', height: h + 'px' }" @mousemove="onMove" @mouseleave="onLeave" @click="onTap">
    <svg :width="w" :height="h" :class="{ ptr: pointer }">
      <template v-for="(s, i) in shapes" :key="i">
        <rect v-if="s.t === 'r'" :x="s.x" :y="s.y" :width="Math.max(0, s.w)" :height="Math.max(0, s.h)" :rx="corner(s.rx ?? 0)" :class="s.cls" :style="st(s)" />
        <line v-else-if="s.t === 'l'" :x1="s.x1" :y1="s.y1" :x2="s.x2" :y2="s.y2" :class="s.cls" :style="st(s)" :stroke-linecap="s.cap" />
        <circle v-else-if="s.t === 'c'" :cx="s.cx" :cy="s.cy" :r="s.r" :class="s.cls" :style="st(s)" />
        <path v-else-if="s.t === 'p'" :d="s.d" :class="s.cls" :style="st(s)" :stroke-linecap="s.cap" :stroke-linejoin="s.join" />
        <text v-else-if="s.t === 'x'" :x="s.x" :y="s.y" :text-anchor="s.a" :class="s.cls" :style="{ ...st(s), fontWeight: s.fw }">{{ s.s }}</text>
        <text v-else-if="s.t === 'ts'" :x="s.x" :y="s.y" :text-anchor="s.a" :class="s.cls" :style="st(s)">
          <tspan v-for="(p, j) in s.parts" :key="j" :class="p.cls" :dx="p.dx" :style="{ fill: p.fill }">{{ p.s }}</tspan>
        </text>
      </template>
    </svg>
    <AppIcon
      v-for="ic in icons ?? []"
      :key="ic.key"
      class="ic"
      :style="{ left: ic.x + 'px', top: ic.y + 'px', opacity: ic.op }"
      :file="ic.file"
      :name="ic.name"
      :size="ic.size"
      :radius="ic.round ? Math.ceil(ic.size / 2) : ic.size >= 16 ? 4 : 3"
    />
  </div>
</template>

<style scoped>
.plot {
  position: relative;
}
svg {
  display: block;
  overflow: visible;
}
svg.ptr {
  cursor: pointer;
}
.ic {
  position: absolute;
  pointer-events: none;
}
text {
  font-family: var(--font);
}
.ax {
  font-size: 10px;
  fill: var(--subtle-foreground);
}
.ax.b {
  fill: var(--muted-foreground);
  font-weight: 600;
}
.nm {
  font-size: 11.5px;
  fill: var(--foreground);
}
.nm.b {
  font-weight: 600;
}
.ph {
  font-size: 10px;
  fill: var(--muted-foreground);
}
.val {
  font-size: 10.5px;
  fill: var(--foreground);
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}
.inl {
  font-size: 10.5px;
  fill: var(--foreground);
  font-weight: 600;
  pointer-events: none;
}
.inl.dk {
  fill: #fff;
}
.rv {
  font-size: 11px;
  font-variant-numeric: tabular-nums;
}
.rv .b {
  fill: var(--foreground);
  font-weight: 600;
}
.rv .m {
  fill: var(--muted-foreground);
  font-size: 10.5px;
}
.pk {
  font-size: 10.5px;
  fill: var(--muted-foreground);
}
.pk.b {
  fill: var(--foreground);
  font-weight: 600;
}
.halo {
  paint-order: stroke;
  stroke: var(--card);
  stroke-width: 3px;
  stroke-linejoin: round;
}
.hgrid {
  stroke: var(--border-soft);
  stroke-width: 1;
}
.axl {
  stroke: var(--border);
  stroke-width: 1;
}
.vgrid {
  stroke: var(--border);
  stroke-width: 1;
}
.vgrid2,
.track {
  stroke: var(--border-soft);
  stroke-width: 1;
}
.divl {
  stroke: var(--border);
  stroke-width: 1;
  stroke-dasharray: 2 3;
}
.refb {
  /* the grey 平时 band: zinc-300 @ 55 % on white, zinc-600 @ 55 % on the dark card */
  fill: color-mix(in oklab, var(--muted-foreground) 22%, var(--card));
}
.idle {
  stroke: var(--border);
  stroke-width: 2;
  stroke-dasharray: 1 4;
  stroke-linecap: round;
}
.futk {
  fill: var(--border);
}
.ref {
  fill: none;
  stroke: var(--foreground);
  stroke-width: 1.2;
  stroke-dasharray: 3 2.5;
  opacity: 0.45;
}
.band {
  fill: var(--muted);
  opacity: 0.8;
}
.wkend {
  fill: var(--muted);
  opacity: 0.45;
}
.gapl {
  stroke: var(--subtle-foreground);
  stroke-width: 1.2;
  stroke-dasharray: 2 3;
}
.gapb {
  fill: var(--muted);
  stroke: var(--border);
  stroke-dasharray: 3 3;
}
.wout {
  fill: none;
  stroke: var(--border);
  stroke-width: 1;
}
.tick {
  fill: var(--foreground);
}
.marg {
  fill: color-mix(in oklab, var(--muted-foreground) 40%, var(--card));
}
.cell0 {
  fill: var(--muted);
  opacity: 0.7;
}
.hl {
  fill: none;
  stroke: var(--foreground);
  stroke-width: 1.2;
  opacity: 0.6;
}
.hover {
  fill: var(--foreground);
  opacity: 0.05;
}
</style>
