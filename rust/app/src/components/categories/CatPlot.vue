<script setup lang="ts">
// One SVG drawing of the Categories cards: flat shapes (appdetail/geo `Sh`, fills may be url(#tai-cat-hatch)), icons
// laid over it (app / site icons through AppIcon, category emoji / 未分类 through CatIcon) and invisible hit shapes
// that carry the tooltip, the click and the context menu of what is under them.
import { hideTip, showTip } from "../../lib/charts";
import { corner } from "../../lib/corners";
import AppIcon from "../AppIcon.vue";
import type { Sh } from "../appdetail/geo";
import CatIcon from "./CatIcon.vue";

export interface PlotIcon {
  key: string;
  x: number;
  y: number;
  size: number;
  /** "cat" = category emoji (`catId` 0 = 未分类 circle); "app" / "site" = AppIcon (sites round). */
  kind: "cat" | "app" | "site";
  file: string;
  name: string;
  catId?: number;
  color?: string;
  op?: number;
}
export type PlotHit = ({ t: "r"; x: number; y: number; w: number; h: number } | { t: "p"; d: string }) & {
  key: string;
  tip?: () => string;
  click?: (ev: MouseEvent) => void;
  menu?: (ev: MouseEvent) => void;
};

defineProps<{ w: number; h: number; shapes: Sh[]; icons?: PlotIcon[]; hits?: PlotHit[] }>();
const emit = defineEmits<{ hover: [key: string | null] }>();
const st = (s: Sh) => ({ fill: s.fill, stroke: s.stroke, strokeWidth: s.sw, opacity: s.op, strokeDasharray: s.dash });
function enter(ev: MouseEvent, hit: PlotHit) {
  emit("hover", hit.key);
  const t = hit.tip?.();
  if (t) showTip(ev, t);
  else hideTip();
}
function move(ev: MouseEvent, hit: PlotHit) {
  const t = hit.tip?.();
  if (t) showTip(ev, t);
}
function leave() {
  emit("hover", null);
  hideTip();
}
function onMenu(ev: MouseEvent, hit: PlotHit) {
  if (!hit.menu) return;
  ev.preventDefault();
  hideTip();
  hit.menu(ev);
}
</script>

<template>
  <div class="cplot" :style="{ width: w + 'px', height: h + 'px' }">
    <svg :width="w" :height="h">
      <template v-for="(s, i) in shapes" :key="i">
        <rect v-if="s.t === 'r'" :x="s.x" :y="s.y" :width="Math.max(0, s.w)" :height="Math.max(0, s.h)" :rx="corner(s.rx ?? 0)" :class="s.cls" :style="st(s)" />
        <line v-else-if="s.t === 'l'" :x1="s.x1" :y1="s.y1" :x2="s.x2" :y2="s.y2" :class="s.cls" :style="st(s)" :stroke-linecap="s.cap" />
        <circle v-else-if="s.t === 'c'" :cx="s.cx" :cy="s.cy" :r="s.r" :class="s.cls" :style="st(s)" />
        <path v-else-if="s.t === 'p'" :d="s.d" :class="s.cls" :style="st(s)" :stroke-linecap="s.cap" :stroke-linejoin="s.join" fill-rule="evenodd" />
        <text v-else-if="s.t === 'x'" :x="s.x" :y="s.y" :text-anchor="s.a" :class="s.cls" :style="{ ...st(s), fontWeight: s.fw }">{{ s.s }}</text>
        <text v-else-if="s.t === 'ts'" :x="s.x" :y="s.y" :text-anchor="s.a" :class="s.cls" :style="st(s)">
          <tspan v-for="(p, j) in s.parts" :key="j" :class="p.cls" :dx="p.dx" :style="{ fill: p.fill }">{{ p.s }}</tspan>
        </text>
      </template>
    </svg>
    <template v-for="ic in icons ?? []" :key="ic.key">
      <CatIcon
        v-if="ic.kind === 'cat'"
        class="ic"
        :style="{ left: ic.x + 'px', top: ic.y + 'px' }"
        :id="ic.catId ?? 0"
        :icon-file="ic.file"
        :color="ic.color"
        :size="ic.size"
        :op="ic.op"
      />
      <AppIcon
        v-else
        class="ic"
        :style="{ left: ic.x + 'px', top: ic.y + 'px', opacity: ic.op }"
        :file="ic.file"
        :name="ic.name"
        :size="ic.size"
        :radius="ic.kind === 'site' ? Math.ceil(ic.size / 2) : ic.size >= 16 ? 4 : 3"
        outline
      />
    </template>
    <svg v-if="hits?.length" class="hits" :width="w" :height="h">
      <template v-for="hit in hits" :key="hit.key">
        <rect
          v-if="hit.t === 'r'"
          :x="hit.x"
          :y="hit.y"
          :width="Math.max(0, hit.w)"
          :height="Math.max(0, hit.h)"
          :class="{ clk: !!hit.click }"
          @mouseenter="enter($event, hit)"
          @mousemove="move($event, hit)"
          @mouseleave="leave"
          @click="hit.click?.($event)"
          @contextmenu="onMenu($event, hit)"
        />
        <path
          v-else
          :d="hit.d"
          :class="{ clk: !!hit.click }"
          @mouseenter="enter($event, hit)"
          @mousemove="move($event, hit)"
          @mouseleave="leave"
          @click="hit.click?.($event)"
          @contextmenu="onMenu($event, hit)"
        />
      </template>
    </svg>
  </div>
</template>

<style scoped>
.cplot {
  position: relative;
}
svg {
  display: block;
  overflow: visible;
}
.hits {
  position: absolute;
  left: 0;
  top: 0;
}
.hits rect,
.hits path {
  fill: transparent;
  stroke: none;
}
.hits .clk {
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
  fill: var(--foreground);
  font-weight: 600;
}
.ax.m {
  fill: var(--muted-foreground);
}
.ph {
  font-size: 10px;
  fill: var(--muted-foreground);
}
.ph.i {
  fill: var(--muted-foreground);
}
.val {
  font-size: 10.5px;
  fill: var(--foreground);
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}
.val.m {
  fill: var(--muted-foreground);
  font-weight: 500;
}
.hn {
  font-size: 11.5px;
  fill: var(--foreground);
  font-weight: 600;
}
.hv {
  font-size: 11px;
  font-variant-numeric: tabular-nums;
}
.hv .b {
  fill: var(--foreground);
  font-weight: 600;
}
.hv .m {
  fill: var(--muted-foreground);
}
.bn {
  font-size: 11px;
  fill: var(--foreground);
}
.bv {
  font-size: 10.5px;
  fill: var(--muted-foreground);
  font-variant-numeric: tabular-nums;
}
.lgn {
  font-size: 10.5px;
  fill: var(--muted-foreground);
}
.nm {
  font-size: 12px;
  fill: var(--foreground);
  font-weight: 600;
}
.lg {
  font-size: 10.5px;
  fill: var(--muted-foreground);
}
.bl {
  font-size: 11px;
  font-weight: 600;
  fill: var(--foreground);
}
.bl.m {
  fill: var(--muted-foreground);
  font-weight: 500;
}
.halo2 {
  paint-order: stroke;
  stroke: color-mix(in oklab, var(--card) 70%, transparent);
  stroke-width: 3px;
  stroke-linejoin: round;
}
.hm {
  font-size: 10.5px;
  font-weight: 500;
  fill: var(--foreground);
}
.hh {
  font-size: 10px;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}
.dz {
  font-size: 10px;
  fill: var(--subtle-foreground);
}
.hgrid {
  stroke: var(--border-soft);
  stroke-width: 1;
}
.axl {
  stroke: var(--border);
  stroke-width: 1;
}
.zl {
  stroke: var(--border);
  stroke-width: 1;
}
.mk {
  stroke: var(--foreground);
  stroke-width: 1;
  opacity: 0.55;
}
.mk2 {
  stroke: var(--foreground);
  stroke-width: 1;
  stroke-dasharray: 2 3;
  opacity: 0.6;
}
.cov {
  fill: var(--cat-cov);
}
.seg1 {
  fill: transparent;
  stroke: var(--muted-foreground);
  stroke-width: 1;
}
.seg1.on {
  fill: color-mix(in oklab, var(--primary) 30%, transparent);
  stroke: var(--primary);
  stroke-width: 1.4;
}
.e0 {
  fill: color-mix(in oklab, var(--foreground) 3%, var(--card));
}
html.dark .e0 {
  fill: color-mix(in oklab, var(--foreground) 5%, var(--card));
}
</style>
