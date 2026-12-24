<script setup lang="ts">
// ====================================================================================================================
// RangePicker — the 自定义 time-range picker body (design/13 §9.8.5 C). Put it inside a <Popover padding="md">.
//
//   <Popover v-model:open="open" padding="md" align="end">
//     <template #trigger="{ toggle }"><button @click="toggle">{{ rangeShort(r) }}</button></template>
//     <template #default="{ close }">
//       <RangePicker :start="r.start" :end="r.end" :allowed="['day','week','month','year','custom']"
//                    @apply="(sel) => { use(sel); close(); }" @cancel="close" />
//     </template>
//   </Popover>
//
// Props
//   start, end : Date | null   current range (pre-filled; the months shown end at `end`). null = nothing chosen yet.
//   allowed    : Period[]      periods the page offers. The result goes through normalize(s, e, allowed): an exact
//                              day / Mon–Sun week / calendar month / calendar year (or "1st..today" of the current
//                              week/month/year) comes back as that period, anything else as "custom".
//                              default ["day","week","month","year","custom"]. Pass ["custom"] to always get custom.
//   presets    : PresetKey[]   left column, default ["7d","30d","thisMonth","lastMonth","thisYear","lastYear"];
//                              add "all" for 全部 (Settings, Categories). A preset click applies at once.
//   allStart   : Date          first day of 全部 (default MIN_DATE = 2020-01-01; pass the first record day if known)
//   min / max  : Date          selectable bounds (default MIN_DATE .. today)
//   cancelable : boolean       show 取消 in the footer (default true)
//   single     : boolean       one month (presets stay a column) — for pickers opened from a card header, so the
//                              popup stays inside the card instead of covering its neighbours / its own title
// Emits
//   apply(sel: Sel)   { period, anchor, end } — custom: anchor = first day, end = last day; fixed: end = null
//   cancel()
//
// Interaction: first click = start (end cleared, hover/focus previews the span), second click = end (swapped if
// earlier) and applies; clicking the start again applies one day. No 确定 button. Keyboard: the grid has a roving
// focus day (focused on mount) — ←/→ ±1 day, ↑/↓ ±7, PageUp/PageDown ±1 month, Shift+PageUp/PageDown ±1 year,
// Home/End week start/end, Enter/Space click; Esc closes (Popover). Below 640px window width: one month, presets
// become a chip row above it.
// ====================================================================================================================
import { computed, onMounted, ref } from "vue";
import { t as tx, tn } from "../i18n";
import { dateText } from "../i18n/fmt";
import { MIN_DATE, addDays, normalize, periodLabel, sameDay, spanDays, today, type Period, type Sel } from "../lib/time";
import { useWindowWidth } from "./apps/useWindowWidth";
import { Button, IconButton } from "./ui";
import MonthGrid from "./ui/MonthGrid.vue";

export type PresetKey = "7d" | "30d" | "thisMonth" | "lastMonth" | "thisYear" | "lastYear" | "all";

const props = withDefaults(
  defineProps<{
    start?: Date | null;
    end?: Date | null;
    allowed?: Period[];
    presets?: PresetKey[];
    allStart?: Date;
    min?: Date;
    max?: Date;
    cancelable?: boolean;
    single?: boolean;
  }>(),
  {
    start: null,
    end: null,
    allowed: () => ["day", "week", "month", "year", "custom"],
    presets: () => ["7d", "30d", "thisMonth", "lastMonth", "thisYear", "lastYear"],
    allStart: () => MIN_DATE,
    cancelable: true,
  },
);
const emit = defineEmits<{ apply: [sel: Sel]; cancel: [] }>();

const lo = computed(() => props.min ?? MIN_DATE);
const hi = computed(() => props.max ?? today());
/** the incoming range clipped to [lo, hi]: a live 周/月/年 ends after today, which is not a selectable day */
const clip = (d: Date | null) => (d ? (d > hi.value ? hi.value : d < lo.value ? lo.value : d) : null);
const inStart = clip(props.start);
const inEnd = clip(props.end);
const width = useWindowWidth();
const narrow = computed(() => width.value < 640);
/** one month shown (narrow window or a card picker) */
const oneMonth = computed(() => narrow.value || props.single);

// ---- presets
function presetLabel(k: PresetKey): string {
  if (k === "all") return tx("period.all");
  return k === "7d" || k === "30d" ? tn("period.lastDays", parseInt(k)) : tx(`period.name.${k}`);
}
function presetRange(k: PresetKey): [Date, Date] {
  const t = hi.value;
  switch (k) {
    case "7d":
      return [addDays(t, -6), t];
    case "30d":
      return [addDays(t, -29), t];
    case "thisMonth":
      return [new Date(t.getFullYear(), t.getMonth(), 1), t];
    case "lastMonth":
      return [new Date(t.getFullYear(), t.getMonth() - 1, 1), new Date(t.getFullYear(), t.getMonth(), 0)];
    case "thisYear":
      return [new Date(t.getFullYear(), 0, 1), t];
    case "lastYear":
      return [new Date(t.getFullYear() - 1, 0, 1), new Date(t.getFullYear() - 1, 11, 31)];
    case "all":
      return [props.allStart, t];
  }
}
const presetList = computed(() =>
  props.presets.map((k) => {
    const [s, e] = presetRange(k);
    const a = s < lo.value ? lo.value : s;
    return { key: k, label: presetLabel(k), s: a, e, active: !!inStart && !!inEnd && sameDay(a, inStart) && sameDay(e, inEnd) };
  }),
);

// ---- draft selection
const dStart = ref<Date | null>(inStart);
const dEnd = ref<Date | null>(inStart ? inEnd ?? inStart : null);
/** true after the first click: waiting for the end */
const picking = ref(false);
const hover = ref<Date | null>(null);

function finish(s: Date, e: Date) {
  const [a, b] = s <= e ? [s, e] : [e, s];
  emit("apply", normalize(a, b, props.allowed));
}
function pick(d: Date) {
  if (d < lo.value || d > hi.value) return;
  if (!picking.value || !dStart.value) {
    dStart.value = d;
    dEnd.value = null;
    picking.value = true;
    focus.value = d;
    return;
  }
  dEnd.value = d;
  picking.value = false;
  finish(dStart.value, d);
}
function onHover(d: Date | null) {
  hover.value = d;
}

// ---- months shown (right month = month of the end; left = the month before)
const lastMonth = (d: Date) => new Date(d.getFullYear(), d.getMonth(), 1);
const initRight = lastMonth(inEnd ?? inStart ?? hi.value);
const right = ref(initRight);
const left = computed(() => new Date(right.value.getFullYear(), right.value.getMonth() - 1, 1));
const months = computed(() => (oneMonth.value ? [right.value] : [left.value, right.value]));
const firstShown = computed(() => months.value[0]);
const canPrev = computed(() => new Date(firstShown.value.getFullYear(), firstShown.value.getMonth(), 0) >= lo.value);
const canNext = computed(() => new Date(right.value.getFullYear(), right.value.getMonth() + 1, 1) <= hi.value);
function moveMonths(n: number) {
  right.value = new Date(right.value.getFullYear(), right.value.getMonth() + n, 1);
  // keep the roving tab stop inside the visible months
  const f = focus.value;
  if (f < firstShown.value || f > new Date(right.value.getFullYear(), right.value.getMonth() + 1, 0)) {
    const last = new Date(right.value.getFullYear(), right.value.getMonth() + 1, 0).getDate();
    const d = new Date(right.value.getFullYear(), right.value.getMonth(), Math.min(f.getDate(), last));
    focus.value = d > hi.value ? hi.value : d < lo.value ? lo.value : d;
  }
}
const title = (m: Date) => dateText("date.ym", m);

// ---- keyboard focus (roving, shared across both grids)
const focus = ref<Date>(inEnd ?? inStart ?? hi.value);
const kbd = ref(false);
function onFocusMove(d: Date) {
  focus.value = d;
  kbd.value = true;
  const m = lastMonth(d);
  if (m < firstShown.value) right.value = oneMonth.value ? m : new Date(m.getFullYear(), m.getMonth() + 1, 1);
  else if (m > right.value) right.value = m;
  if (picking.value) hover.value = d;
}
const root = ref<HTMLElement>();
onMounted(() => {
  // focus the roving day so the picker works from the keyboard straight away
  requestAnimationFrame(() => root.value?.querySelector<HTMLElement>('.ui-mg [tabindex="0"]')?.focus({ preventScroll: true }));
});

// ---- footer
const footer = computed(() => {
  const s = dStart.value;
  if (!s) return { text: tx("period.pickStart"), muted: true };
  const e = picking.value ? hover.value : dEnd.value;
  if (!e) return { text: tx("period.pickEnd", { a: periodLabel("custom", s, s) }), muted: true };
  const [a, b] = s <= e ? [s, e] : [e, s];
  return { text: tn("period.rangeDays", spanDays({ start: a, end: b }), { range: periodLabel("custom", a, b) }), muted: picking.value };
});
</script>

<template>
  <div ref="root" class="rp" :class="{ narrow }">
    <div v-if="presets.length" class="pre" role="group" :aria-label="tx('period.quick')">
      <Button
        v-for="p in presetList"
        :key="p.key"
        size="sm"
        variant="ghost"
        class="pre-b"
        :class="{ on: p.active }"
        @click="finish(p.s, p.e)"
        >{{ p.label }}</Button
      >
    </div>
    <div class="cal">
      <div class="hd">
        <IconButton icon="left" size="sm" :title="tx('ui.month.prev')" :disabled="!canPrev" @click="moveMonths(-1)" />
        <span v-for="m in months" :key="m.getTime()" class="t tnum">{{ title(m) }}</span>
        <IconButton icon="right" size="sm" :title="tx('ui.month.next')" :disabled="!canNext" @click="moveMonths(1)" />
      </div>
      <div class="grids">
        <MonthGrid
          v-for="m in months"
          :key="m.getTime()"
          :month="m"
          :start="dStart"
          :end="picking ? null : dEnd"
          :preview="picking ? hover : null"
          :min="lo"
          :max="hi"
          :focus="focus"
          :focus-cell="kbd"
          hide-out
          @pick="pick"
          @hover="onHover"
          @update:focus="onFocusMove"
        />
      </div>
      <div class="ft">
        <span class="sum tnum" :class="{ muted: footer.muted }" aria-live="polite">{{ footer.text }}</span>
        <Button v-if="cancelable" size="sm" variant="ghost" @click="emit('cancel')">{{ tx('common.cancel') }}</Button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.rp {
  display: flex;
  gap: 12px;
}
.pre {
  width: 88px;
  flex: none;
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding-right: 12px;
  border-right: 1px solid var(--border);
}
.pre-b {
  justify-content: flex-start;
}
.pre-b.on {
  background: var(--hover-strong);
  color: var(--foreground);
}
.cal {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.hd {
  display: flex;
  align-items: center;
  gap: 4px;
}
.hd .t {
  flex: 1;
  text-align: center;
  font-size: var(--fs-base);
  font-weight: var(--fw-semibold);
}
.grids {
  display: flex;
  gap: 16px;
}
.ft {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  min-height: var(--h-sm);
  padding-top: 6px;
  border-top: 1px solid var(--border);
}
.sum {
  font-size: var(--fs-sm);
  color: var(--foreground);
  white-space: nowrap;
}
.sum.muted {
  color: var(--muted-foreground);
}
/* narrow: one month, presets as a wrapping chip row above */
.rp.narrow {
  flex-direction: column;
  gap: 8px;
}
.rp.narrow .pre {
  width: 224px;
  flex-direction: row;
  flex-wrap: wrap;
  padding: 0 0 8px;
  border-right: 0;
  border-bottom: 1px solid var(--border);
}
</style>
