<script setup lang="ts">
// One month of day cells (Mon-first, 7 columns, 28px cells), shared by PeriodNav's day/week calendar and RangePicker.
// Selection look:
//   fill=true  : every day in [start, end] is solid (--btn-primary) — PeriodNav's day / week (whole row) look
//   fill=false : start / end solid, days between tinted 14%, hover preview tinted 8% — RangePicker
// Keyboard (roving tab stop on `focus`): ←/→ ±1 day, ↑/↓ ±7, PageUp/PageDown ±1 month (Shift: ±1 year), Home/End =
// week start/end, Enter/Space = pick. The grid only emits `update:focus`; the parent owns the date (so a two-month
// picker can move focus across grids) and sets `focusCell` to move DOM focus after keyboard moves.
import { computed, nextTick, ref, watch } from "vue";
import { weekdays } from "../../i18n/fmt";
import { addDays, MIN_DATE, today, weekStart, ymd } from "../../lib/time";

const props = withDefaults(
  defineProps<{
    /** any day of the month to show */
    month: Date;
    start?: Date | null;
    end?: Date | null;
    /** hovered / focused day while only the start is chosen (range preview to it) */
    preview?: Date | null;
    min?: Date;
    max?: Date;
    /** roving focus day (tabindex 0); null → the start, else today, else the 1st */
    focus?: Date | null;
    /** move DOM focus to the `focus` cell when it changes (set by the parent after keyboard navigation) */
    focusCell?: boolean;
    fill?: boolean;
    /** blank out days of neighbouring months (two-month pickers, so a day never shows twice) */
    hideOut?: boolean;
    /** week rows: square inner corners on a filled selection (PeriodNav week) */
    weekRows?: boolean;
  }>(),
  { start: null, end: null, preview: null, focus: null, focusCell: false, fill: false, hideOut: false, weekRows: false },
);
const emit = defineEmits<{ pick: [d: Date]; hover: [d: Date | null]; "update:focus": [d: Date] }>();

const lo = computed(() => props.min ?? MIN_DATE);
const hi = computed(() => props.max ?? today());
const first = computed(() => new Date(props.month.getFullYear(), props.month.getMonth(), 1));
const t = (d: Date | null | undefined) => (d ? d.getTime() : NaN);

/** [a, b] of the committed selection, ordered */
const sel = computed(() => {
  if (!props.start) return null;
  const a = props.start;
  const b = props.end ?? props.start;
  return a <= b ? [a, b] : [b, a];
});
/** preview span while only the start is set */
const pv = computed(() => {
  if (!props.start || props.end || !props.preview) return null;
  const a = props.start;
  const b = props.preview;
  return a <= b ? [a, b] : [b, a];
});
const roving = computed(() => {
  const f = props.focus ?? props.start ?? today();
  return ymd(f);
});

interface Cell { d: Date; key: string; n: number; out: boolean; dis: boolean; edge: boolean; first: boolean; last: boolean; inn: boolean; pv: boolean; today: boolean }
const rows = computed(() => {
  const s = weekStart(first.value);
  const tt = today().getTime();
  const out: { key: string; days: Cell[] }[] = [];
  for (let w = 0; w < 6; w++) {
    const days: Cell[] = [];
    for (let i = 0; i < 7; i++) {
      const d = addDays(s, w * 7 + i);
      const x = d.getTime();
      const sl = sel.value;
      const p = pv.value;
      const inSel = !!sl && x >= sl[0].getTime() && x <= sl[1].getTime();
      const isFirst = !!sl && x === sl[0].getTime();
      const isLast = !!sl && x === sl[1].getTime();
      days.push({
        d,
        key: ymd(d),
        n: d.getDate(),
        out: d.getMonth() !== first.value.getMonth(),
        dis: d > hi.value || d < lo.value,
        edge: props.fill ? inSel : isFirst || isLast,
        first: isFirst || (props.fill && inSel && i === 0),
        last: isLast || (props.fill && inSel && i === 6),
        inn: !props.fill && inSel && !isFirst && !isLast,
        pv: !!p && x >= p[0].getTime() && x <= p[1].getTime() && x !== t(props.start),
        today: x === tt,
      });
    }
    if (w === 5 && days[0].out) break;
    out.push({ key: ymd(days[0].d), days });
  }
  return out;
});

const root = ref<HTMLElement>();
watch(
  () => [props.focus?.getTime(), props.focusCell] as const,
  async ([, on]) => {
    if (!on || !props.focus) return;
    await nextTick();
    root.value?.querySelector<HTMLElement>(`[data-day="${ymd(props.focus)}"]`)?.focus();
  },
);

function clamp(d: Date): Date {
  return d < lo.value ? lo.value : d > hi.value ? hi.value : d;
}
function onKey(e: KeyboardEvent, c: Cell) {
  let n: Date | null = null;
  const d = c.d;
  switch (e.key) {
    case "ArrowLeft":
      n = addDays(d, -1);
      break;
    case "ArrowRight":
      n = addDays(d, 1);
      break;
    case "ArrowUp":
      n = addDays(d, -7);
      break;
    case "ArrowDown":
      n = addDays(d, 7);
      break;
    case "PageUp":
    case "PageDown": {
      const k = (e.key === "PageUp" ? -1 : 1) * (e.shiftKey ? 12 : 1);
      const m = new Date(d.getFullYear(), d.getMonth() + k, 1);
      const last = new Date(m.getFullYear(), m.getMonth() + 1, 0).getDate();
      n = new Date(m.getFullYear(), m.getMonth(), Math.min(d.getDate(), last));
      break;
    }
    case "Home":
      n = weekStart(d);
      break;
    case "End":
      n = addDays(weekStart(d), 6);
      break;
    case "Enter":
    case " ":
      e.preventDefault();
      e.stopPropagation();
      if (!c.dis) emit("pick", d);
      return;
    default:
      return;
  }
  e.preventDefault();
  e.stopPropagation();
  emit("update:focus", clamp(n));
}
</script>

<template>
  <div ref="root" class="ui-mg" :class="{ fill, wk: weekRows }" role="grid" @mouseleave="emit('hover', null)">
    <span v-for="(w, i) in weekdays('narrow')" :key="i" class="w" role="columnheader">{{ w }}</span>
    <template v-for="row in rows" :key="row.key">
      <template v-for="c in row.days" :key="c.key">
        <span v-if="hideOut && c.out" class="d blank" aria-hidden="true" />
        <button
          v-else
          type="button"
          role="gridcell"
          class="d tnum"
          :class="{ out: c.out, edge: c.edge, first: c.first, last: c.last, inn: c.inn, pv: c.pv, today: c.today }"
          :data-day="c.key"
          :tabindex="c.key === roving ? 0 : -1"
          :aria-selected="c.edge || c.inn"
          :aria-current="c.today ? 'date' : undefined"
          :disabled="c.dis"
          @click="emit('pick', c.d)"
          @mouseenter="!c.dis && emit('hover', c.d)"
          @focus="!c.dis && emit('hover', c.d)"
          @keydown="onKey($event, c)"
        >
          {{ c.n }}
        </button>
      </template>
    </template>
  </div>
</template>

<style scoped>
.ui-mg {
  width: 224px;
  display: grid;
  grid-template-columns: repeat(7, 1fr);
  row-gap: 2px;
  user-select: none;
}
.w {
  height: 22px;
  display: grid;
  place-items: center;
  font-size: var(--fs-sm);
  color: var(--muted-foreground);
}
.d {
  height: 28px;
  border-radius: var(--radius-md);
  font-size: var(--fs-base);
  color: var(--foreground);
  cursor: pointer;
}
.d.blank {
  cursor: default;
}
.d:hover:not(:disabled):not(.edge) {
  background: var(--hover-strong);
}
.d:focus-visible {
  outline: none;
  box-shadow: inset 0 0 0 2px var(--ring);
}
.d.out {
  color: var(--muted-foreground);
}
.d:disabled {
  color: var(--subtle-foreground);
  opacity: 0.5;
  cursor: default;
}
.d.today {
  box-shadow: inset 0 0 0 1px var(--border);
  font-weight: var(--fw-semibold);
}
.d.today:focus-visible {
  box-shadow: inset 0 0 0 2px var(--ring);
}
/* range: days between the ends, and the live preview — square inner corners so the span reads as one band */
.d.inn,
.d.pv {
  border-radius: 0;
  background: color-mix(in oklab, var(--btn-primary) 14%, transparent);
}
.d.pv:not(.inn) {
  background: color-mix(in oklab, var(--btn-primary) 8%, transparent);
}
.d.edge {
  background: var(--btn-primary);
  color: var(--btn-primary-foreground);
}
.ui-mg:not(.fill) .d.edge.first:not(.last) {
  border-radius: var(--radius-md) 0 0 var(--radius-md);
}
.ui-mg:not(.fill) .d.edge.last:not(.first) {
  border-radius: 0 var(--radius-md) var(--radius-md) 0;
}
.wk .d.edge {
  border-radius: 0;
}
.wk .d.edge.first {
  border-radius: var(--radius-md) 0 0 var(--radius-md);
}
.wk .d.edge.last {
  border-radius: 0 var(--radius-md) var(--radius-md) 0;
}
</style>
