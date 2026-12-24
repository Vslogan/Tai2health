<script setup lang="ts">
/**
 * CalendarHeatmap: GitHub-style contribution calendar (12-dense-varied §4 "calendar heatmap"): the last `weeks` weeks
 * ending at `end` (Monday-first columns), square rounded cells sized to FILL the container (width and height), month
 * labels on top, 一/三/五 row labels, less → more legend. 5-level quantile ramp from the neutral cell to the FULL colour
 * (`--heat-*` for var(--primary), `--heat-web-*` for var(--web), else color-mix) — live CSS vars, re-themes on
 * `tai:palette` for free. Days after `end` are blank; `end` (today) gets a foreground outline.
 *
 * Props:
 *   data?: { date: string; value: number }[]   date "yyyy-MM-dd" (time suffix ignored)
 *   buckets?: Bucket[]                          alternative input ({ time, seconds }, e.g. api.appSeries("day", …))
 *   end?: string                                last day "yyyy-MM-dd" (default today)
 *   weeks?: number                              columns (default 53 = one year incl. the current week)
 *   color?: string                              default var(--primary)
 *   format?: (v: number) => string              tooltip value (default dur)
 *   legend?: boolean                            "少 ▢▢▢▢▢ 多" (default true)
 *   dayLabels?: boolean                         一 / 三 / 五 row labels (default true)
 *   maxCell?: number                            px cap for a cell (default 16)
 *   gap?: number                                px (default 2)
 *   height?: number | string                    default "100%"
 *   emptyText?: string
 * Slots: footer-left  text left of the legend (e.g. "共 312 天有记录")
 * Emits: hover({ date, value, event } | null)   pick({ date, value, event })
 */
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { t } from "../../i18n";
import { dateText, weekdays } from "../../i18n/fmt";
import type { Bucket } from "../../lib/api";
import { addDays, dur, parseYmd, today, weekStart, ymd } from "../../lib/time";
import { dateTitle, hideTip, quantileLevels, showTip, tip, tipRow, tipTitle } from "../../lib/charts";

export interface CalendarDatum {
  date: string;
  value: number;
}
export interface CalendarEvent {
  date: string;
  value: number;
  event: MouseEvent;
}

const props = withDefaults(
  defineProps<{
    data?: CalendarDatum[];
    buckets?: Bucket[];
    end?: string;
    weeks?: number;
    color?: string;
    format?: (v: number) => string;
    legend?: boolean;
    dayLabels?: boolean;
    maxCell?: number;
    gap?: number;
    height?: number | string;
    emptyText?: string;
  }>(),
  { weeks: 53, color: "var(--primary)", legend: true, dayLabels: true, maxCell: 16, gap: 2, height: "100%" },
);
const emit = defineEmits<{ hover: [e: CalendarEvent | null]; pick: [e: CalendarEvent] }>();

const box = ref<HTMLDivElement>();
const W = ref(0);
const H = ref(0);
let ro: ResizeObserver | undefined;
onMounted(() => {
  ro = new ResizeObserver(() => {
    W.value = box.value?.clientWidth ?? 0;
    H.value = box.value?.clientHeight ?? 0;
  });
  if (box.value) {
    ro.observe(box.value);
    W.value = box.value.clientWidth;
    H.value = box.value.clientHeight;
  }
});
onBeforeUnmount(() => ro?.disconnect());

const values = computed(() => {
  const m = new Map<string, number>();
  for (const d of props.data ?? []) m.set(d.date.slice(0, 10), (m.get(d.date.slice(0, 10)) ?? 0) + Math.max(0, Number(d.value) || 0));
  for (const b of props.buckets ?? []) m.set(b.time.slice(0, 10), (m.get(b.time.slice(0, 10)) ?? 0) + Math.max(0, b.seconds || 0));
  return m;
});
const endDate = computed(() => (props.end ? parseYmd(props.end) : today()));
const endStr = computed(() => ymd(endDate.value));
const nW = computed(() => Math.max(1, props.weeks));
const start = computed(() => addDays(weekStart(endDate.value), -(nW.value - 1) * 7));
/** columns[w][d] = { date, value, future } */
const columns = computed(() => {
  const out: { date: string; value: number; future: boolean }[][] = [];
  let d = start.value;
  for (let w = 0; w < nW.value; w++) {
    const col = [];
    for (let k = 0; k < 7; k++) {
      const s = ymd(d);
      col.push({ date: s, value: values.value.get(s) ?? 0, future: s > endStr.value });
      d = addDays(d, 1);
    }
    out.push(col);
  }
  return out;
});
const level = computed(() => quantileLevels(columns.value.flat().filter((c) => !c.future).map((c) => c.value)));
const empty = computed(() => !columns.value.some((c) => c.some((x) => x.value > 0)));
const total = computed(() => columns.value.flat().reduce((a, c) => a + c.value, 0));
const activeDays = computed(() => columns.value.flat().filter((c) => c.value > 0).length);

// month labels: first column whose first day is in a new month
const months = computed(() => {
  const out: { w: number; text: string }[] = [];
  let last = -1;
  columns.value.forEach((col, w) => {
    const m = parseYmd(col[0].date).getMonth();
    if (m !== last) {
      if (w > 0 || parseYmd(col[0].date).getDate() <= 7) out.push({ w, text: dateText("date.m", col[0].date) });
      last = m;
    }
  });
  // drop a label that would collide with the next one (< 3 columns apart)
  return out.filter((x, i) => i === out.length - 1 || out[i + 1].w - x.w >= 3);
});

const LABEL_W = computed(() => (props.dayLabels ? 16 : 0));
const TOP = 13;
const BOTTOM = computed(() => (props.legend || false ? 15 : 0));
const cell = computed(() => {
  const g = props.gap;
  const byW = (W.value - LABEL_W.value + g) / nW.value - g;
  const byH = (H.value - TOP - BOTTOM.value + g) / 7 - g;
  return Math.max(4, Math.min(props.maxCell, Math.floor(Math.min(byW, byH) * 10) / 10));
});
const gridW = computed(() => nW.value * (cell.value + props.gap) - props.gap);

const PCT = [0, 28, 52, 76, 100];
function rampVar(k: number): string {
  const c = props.color.replace(/\s+/g, "");
  if (c === "var(--primary)" || c === "var(--palette-primary)") return `var(--heat-${k})`;
  if (c === "var(--web)") return `var(--heat-web-${k})`;
  if (k === 0) return "var(--heat-0)";
  return k === 4 ? props.color : `color-mix(in oklab, ${props.color} ${PCT[k]}%, var(--heat-0))`;
}
const ramp = computed(() => [0, 1, 2, 3, 4].map(rampVar));
const fmt = (v: number) => (props.format ? props.format(v) : dur(v));

const hov = ref<string | null>(null);
function onMove(ev: MouseEvent, c: { date: string; value: number; future: boolean }) {
  if (c.future) return onLeave();
  if (hov.value !== c.date) {
    hov.value = c.date;
    emit("hover", { date: c.date, value: c.value, event: ev });
  }
  showTip(ev, tip(tipTitle(dateTitle(c.date)), tipRow(ramp.value[Math.max(1, level.value(c.value))], t("common.duration"), c.value > 0 ? fmt(c.value) : t("chart.noneDay"))));
}
function onLeave() {
  if (hov.value != null) emit("hover", null);
  hov.value = null;
  hideTip();
}
defineExpose({ total, activeDays });
</script>

<template>
  <div class="ch" :style="{ height: typeof height === 'number' ? height + 'px' : height }">
    <div ref="box" class="ch-box">
      <div class="ch-in" :style="{ width: gridW + LABEL_W + 'px', '--c': cell + 'px', '--g': gap + 'px', '--lw': LABEL_W + 'px' }">
        <div class="ch-months">
          <span v-for="m in months" :key="m.w" :style="{ left: LABEL_W + m.w * (cell + gap) + 'px' }">{{ m.text }}</span>
        </div>
        <div class="ch-body" @mouseleave="onLeave">
          <div v-if="dayLabels" class="ch-days">
            <span v-for="(d, i) in weekdays('narrow')" :key="i">{{ i % 2 || i > 4 ? "" : d }}</span>
          </div>
          <div class="ch-grid" :class="{ empty }">
            <div v-for="(col, w) in columns" :key="w" class="ch-col">
              <span
                v-for="c in col"
                :key="c.date"
                class="ch-c"
                :class="{ fut: c.future, today: c.date === endStr, on: hov === c.date }"
                :style="c.future ? undefined : { background: ramp[level(c.value)] }"
                @mousemove="onMove($event, c)"
                @click="!c.future && emit('pick', { date: c.date, value: c.value, event: $event })"
              />
            </div>
          </div>
        </div>
      </div>
      <div v-if="empty" class="ch-empty">{{ emptyText ?? t('chart.noneYear') }}</div>
    </div>
    <div v-if="legend" class="ch-lg" :style="{ width: gridW + LABEL_W + 'px' }">
      <span class="ch-lg-l"><slot name="footer-left" /></span>
      <span>{{ t('chart.less') }}</span>
      <i v-for="k in 5" :key="k" :style="{ background: ramp[k - 1] }" />
      <span>{{ t('chart.more') }}</span>
    </div>
  </div>
</template>

<style scoped>
.ch {
  display: flex;
  flex-direction: column;
  align-items: center;
  width: 100%;
  min-width: 0;
  min-height: 0;
}
.ch-box {
  position: relative;
  flex: 1;
  width: 100%;
  min-height: 0;
  display: flex;
  justify-content: center;
  overflow: hidden;
}
.ch-in {
  flex: none;
}
.ch-months {
  position: relative;
  height: 13px;
}
.ch-months span {
  position: absolute;
  top: 0;
  font-size: var(--fs-tick, 10px);
  line-height: 11px;
  color: var(--muted-foreground);
  white-space: nowrap;
}
.ch-body {
  display: flex;
}
.ch-days {
  width: var(--lw);
  flex: none;
  display: grid;
  grid-template-rows: repeat(7, var(--c));
  row-gap: var(--g);
}
.ch-days span {
  font-size: 9.5px;
  line-height: var(--c);
  color: var(--muted-foreground);
}
.ch-grid {
  display: flex;
  gap: var(--g);
}
.ch-col {
  display: grid;
  grid-template-rows: repeat(7, var(--c));
  row-gap: var(--g);
}
.ch-c {
  width: var(--c);
  height: var(--c);
  border-radius: min(3px, calc(var(--c) * 0.22));
  cursor: pointer;
  transition: background-color 200ms;
}
.ch-c.fut {
  background: transparent;
  cursor: default;
}
.ch-c.today {
  box-shadow: inset 0 0 0 1.25px var(--foreground);
}
.ch-c.on {
  box-shadow: inset 0 0 0 1.5px var(--foreground);
}
.ch-grid.empty .ch-c:not(.fut) {
  opacity: 0.6;
}
.ch-empty {
  position: absolute;
  inset: 0;
  display: grid;
  place-items: center;
  font-size: var(--fs-sm);
  color: var(--muted-foreground);
  pointer-events: none;
}
.ch-lg {
  flex: none;
  height: 15px;
  max-width: 100%;
  display: flex;
  align-items: flex-end;
  gap: 3px;
  font-size: var(--fs-tick, 10px);
  line-height: 12px;
  color: var(--muted-foreground);
}
.ch-lg-l {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.ch-lg i {
  width: 9px;
  height: 9px;
  border-radius: 2px;
  margin-bottom: 1px;
}
</style>
