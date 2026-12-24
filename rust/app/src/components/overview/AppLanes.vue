<script lang="ts">
/** body height the lanes can use for `n` apps (at most 8 lanes of 36px + the time axis); the rest goes back to the list */
export const lanesNeed = (n: number) => Math.min(8, n) * 36 + 14;
</script>

<script setup lang="ts">
// Companion card body "什么时候用的" (design/13-header-insights.md §9.6, candidate 1): the top apps of the period as
// lanes (icon + name), each with a timeline of the slots the app was used in — 24 clock hours in the day view, the 7
// days in the week view. Used slots are joined into capsules in the app's icon colour; a slot's strength follows its
// minutes (quiet → full), so a run of heavy hours reads as one dark capsule. It answers *when* each app was used, which
// no other card shows (A's strip has only the leading app per hour; E has no apps). Lanes = as many as fit (2–6).
// No left accent edges, no icon plates (§9.3.1 / §9.3.3).
import { computed, ref } from "vue";
import { t as tx, tn } from "../../i18n";
import AppIcon from "../AppIcon.vue";
import { esc, hideTip, showTip, tip, tipIconTitle, tipRow, tipSub } from "../../lib/charts";
import { durShort } from "./fmt";
import { useSize } from "./useSize";

export interface Lane {
  id: number;
  name: string;
  icon: string;
  color: string;
  total: number;
  /** seconds per slot (24 hours or 7 days) */
  slots: number[];
}

const props = defineProps<{
  lanes: Lane[];
  /** axis labels; `at` in slot units 0..slots (0 = left edge, slots = right edge, k + 0.5 = slot centre) */
  ticks: { at: number; t: string }[];
  /** slot names for the tooltip ("上午 11 点" / "周二") */
  slotNames: string[];
  /** first slot that is still in the future (live), or slots.length */
  future: number;
  /** full value of one slot (3600 for an hour; a long day for the week view) */
  full: number;
}>();
const emit = defineEmits<{ select: [id: number] }>();

const ROW = 22;
const AXIS = 14;
const box = ref<HTMLElement>();
const { w, h } = useSize(box);
const n = computed(() => Math.max(1, Math.min(8, Math.floor((h.value - AXIS) / ROW))));
const shown = computed(() => props.lanes.slice(0, n.value));
const rowH = computed(() => Math.min(36, (h.value - AXIS) / Math.max(1, shown.value.length)));
/** name column = the longest shown name (12px; CJK ≈ 12, other ≈ 6.8) + icon, at most 44% of the card: names are
 *  never cut when they fit, and every lane shares one track start */
const nameW = computed(() => {
  const tw = (t: string) => [...t].reduce((a, c) => a + (/[\u3000-\u9fff\uff00-\uffef]/.test(c) ? 12 : 6.8), 0);
  const longest = Math.max(40, ...shown.value.map((l) => tw(l.name)));
  return Math.round(Math.min(w.value * 0.44, longest + 22));
});
/** tall lanes get a slightly thicker track (10 → 14px) so the timeline keeps its weight */
const trackH = computed(() => Math.round(Math.max(10, Math.min(14, 10 + (rowH.value - 28) / 5))));
/** narrow card: icon only (the name goes to the tooltip) */
const iconOnly = computed(() => w.value > 0 && w.value < 250);
const S = computed(() => Math.max(1, props.slotNames.length));

/** strength 0.28..1 by minutes in the slot; < 1m → nothing */
const alpha = (v: number) => (v < 60 ? 0 : 0.28 + 0.72 * Math.min(1, Math.sqrt(v / props.full)));
interface Seg { a: number; b: number; cells: number[] }
function segs(l: Lane): Seg[] {
  const out: Seg[] = [];
  let cur: Seg | null = null;
  l.slots.forEach((v, i) => {
    if (v >= 60 && i < props.future) {
      if (cur && cur.b === i) {
        cur.b = i + 1;
        cur.cells.push(v);
      } else {
        cur = { a: i, b: i + 1, cells: [v] };
        out.push(cur);
      }
    }
  });
  return out;
}
const pct = (i: number) => `${(i / S.value) * 100}%`;
/** a capsule's fill: one colour stop per slot (strength by minutes) */
function fill(color: string, s: Seg): string {
  if (s.cells.length === 1) return `color-mix(in oklab, ${color} ${Math.round(alpha(s.cells[0]) * 100)}%, transparent)`;
  const stops = s.cells.map((v, k) => {
    const c = `color-mix(in oklab, ${color} ${Math.round(alpha(v) * 100)}%, transparent)`;
    return `${c} ${(k / s.cells.length) * 100}% ${((k + 1) / s.cells.length) * 100}%`;
  });
  return `linear-gradient(90deg, ${stops.join(", ")})`;
}
function onTip(ev: MouseEvent, l: Lane) {
  const used = l.slots.map((v, i) => ({ v, i })).filter((x) => x.v >= 60).sort((a, b) => b.v - a.v);
  showTip(
    ev,
    tip(
      tipIconTitle(l.name, l.icon),
      tipRow(l.color, tx("apps.col.ever"), durShort(l.total), { strong: true }),
      ...used.slice(0, 4).map((x) => tipRow(null, esc(props.slotNames[x.i]), durShort(x.v), { muted: true })),
      used.length > 4 && tipSub(tn(props.full === 3600 ? "ov.when.rest.hour" : "ov.when.rest.day", used.length - 4)),
    ),
  );
}
</script>

<template>
  <div ref="box" class="al" @mouseleave="hideTip">
    <div
      v-for="l in shown"
      :key="l.id"
      class="al-r"
      :class="{ io: iconOnly }"
      :style="{ height: rowH + 'px', '--c': l.color, '--th': trackH + 'px', '--nw': nameW + 'px' }"
      @mousemove="onTip($event, l)"
      @click="emit('select', l.id)"
    >
      <span class="nmc">
        <AppIcon :file="l.icon || undefined" :name="l.name" :size="14" :radius="3" />
        <span v-if="!iconOnly" class="nm">{{ l.name }}</span>
      </span>
      <span class="trk">
        <i v-if="future < S" class="fut" :style="{ left: pct(future) }" />
        <i v-for="s in segs(l)" :key="s.a" class="sg" :style="{ left: pct(s.a), width: `calc(${pct(s.b - s.a)} - 1px)`, background: fill(l.color, s) }" />
      </span>
    </div>
    <div class="al-x" :class="{ io: iconOnly }" :style="{ '--nw': nameW + 'px' }">
      <span />
      <span class="ax">
        <span v-for="t in ticks" :key="t.at" class="tk" :class="{ l: t.at <= 0, r: t.at >= S }" :style="t.at >= S ? { right: 0 } : { left: pct(t.at) }">{{ t.t }}</span>
      </span>
    </div>
  </div>
</template>

<style scoped>
.al {
  position: relative;
  display: flex;
  flex-direction: column;
  justify-content: flex-start;
  flex: 1;
  width: 100%;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
}
.al-r,
.al-x {
  flex: none;
  display: grid;
  grid-template-columns: var(--nw, 30%) minmax(0, 1fr);
  align-items: center;
  column-gap: 8px;
  min-width: 0;
  padding: 0 2px;
  box-sizing: border-box;
}
.al-r.io,
.al-x.io {
  grid-template-columns: 16px minmax(0, 1fr);
}
.al-r {
  font-size: 12px;
  cursor: pointer;
  border-radius: 4px;
  transition: background-color 120ms;
}
.al-r:hover {
  background: color-mix(in oklab, var(--muted) 55%, transparent);
}
.nmc {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}
.nm {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--foreground);
}
.trk {
  position: relative;
  height: var(--th, 10px);
  border-radius: 3px;
  background: color-mix(in oklab, var(--muted) 70%, transparent);
}
.fut {
  position: absolute;
  top: 0;
  right: 0;
  bottom: 0;
  border-radius: 0 3px 3px 0;
  background: repeating-linear-gradient(135deg, transparent 0 3px, color-mix(in oklab, var(--border) 80%, transparent) 3px 4px);
}
.sg {
  position: absolute;
  top: 0;
  height: 100%;
  min-width: 3px;
  border-radius: 3px;
}
.al-x {
  height: 14px;
}
.ax {
  position: relative;
  height: 14px;
}
.tk {
  position: absolute;
  top: 2px;
  transform: translateX(-50%);
  font-size: 10px;
  line-height: 12px;
  color: var(--muted-foreground);
  white-space: nowrap;
}
.tk.l,
.tk.r {
  transform: none;
}
</style>
