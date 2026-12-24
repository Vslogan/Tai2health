<script setup lang="ts">
// c card 几点在用 (vA charts_a.py spans()): one row per day on a 6 → 6 axis; hours with >= 5 min (sites 3 min) merge
// into one rounded bar labelled "15–1 点", lighter hours are dots. Day view: the day (tall row) + the 6 days it was used
// most in the 30 before (dimmed); week: the 7 days (a live short week is padded with the days before, dimmed, under a
// dashed divider); month / custom: one thin row per day, weekends shaded, empty runs read "2 天没开"; year: one row per
// month, shade = how much. Footer: usual start / stop.
import { computed } from "vue";
import { t, tn } from "../../i18n";
import { dateText } from "../../i18n/fmt";
import type { DetailGantt, GanttRow } from "../../lib/api";
import { showTip, tip, tipRow, tipSub, tipTitle } from "../../lib/charts";
import { dur, hourWord, md, isPeriodWindow, periodWithin, rollingDays } from "../../lib/detail";
import { isLiveRange, parseYmd, rangeOf, today, ymd, type Sel } from "../../lib/time";
import DCard from "./DCard.vue";
import Plot from "./Plot.vue";
import { dark, mix, narrow, say, tw, type Drill, type FootPart, type Sh } from "./geo";

const props = defineProps<{ sel: Sel; color: string; gantt: DetailGantt; unit: "hour" | "day" | "month"; busy?: boolean }>();
const emit = defineEmits<{ drill: [d: Drill] }>();

/** minutes an hour counts from */
const MIN = 5;
const THR = MIN * 60;
const mode = computed<"day" | "week" | "month" | "year">(() => {
  if (props.unit === "hour") return "day";
  if (props.unit === "month") return "year";
  return props.gantt.rows.length <= 7 ? "week" : "month";
});
const yearView = computed(() => mode.value === "year");
const pend = computed(() => ymd(today()));

interface Row {
  r: GanttRow;
  label: string;
  big: boolean;
  dim: boolean;
  wkend: boolean;
  y: number;
  rh: number;
}
interface L {
  shapes: Sh[];
  rows: Row[];
  plotX: number;
  plotW: number;
}
const AXH = 16;

function rowLabel(r: GanttRow): string {
  if (mode.value === "year") return dateText("date.mSp", r.key);
  if (mode.value === "month") return String(parseYmd(r.key).getDate());
  return dateText("date.wdMd", r.key);
}

function layout(w: number, h: number): L {
  const m = mode.value;
  const src = props.gantt.rows;
  const rows: Row[] = src.map((r, i) => {
    const big = m === "day" ? i === 0 : m === "week" ? !r.reference && r.key === pend.value && props.sel.period !== "custom" : false;
    const wkend = m === "month" && [0, 6].includes(parseYmd(r.key).getDay());
    return { r, label: rowLabel(r), big, dim: r.reference, wkend, y: 0, rh: 0 };
  });
  const n = rows.length;
  const LBL = m === "month" ? 22 : Math.max(64, ...rows.map((r) => tw(r.label, 12) + 4));
  const RT = 46;
  const plotX = LBL;
  const plotW = w - LBL - RT;
  const hasDiv = m === "week" && rows.some((r) => r.dim);
  const units = n + (rows.some((r) => r.big) ? 0.7 : 0);
  const u = (h - AXH - 4 - (hasDiv ? 6 : 0)) / Math.max(1, units);
  const xh = (i: number) => plotX + (plotW * i) / 24;
  const S: Sh[] = [];
  const AXL: Record<number, string> = { 0: t("clock.h", { h: 6 }), 6: t("clock.h", { h: 12 }), 12: t("clock.h", { h: 18 }), 18: t("detail.axis.nextH"), 24: t("clock.h", { h: 6 }) };
  const every = Object.values(AXL).reduce((a, s) => a + tw(s, 10) + 5, 0) > plotW ? 12 : 6;
  for (let i = 0; i <= 24; i += 3) {
    const x = xh(i);
    S.push({ t: "l", x1: x, x2: x, y1: 0, y2: h - AXH, cls: i % 6 === 0 ? "vgrid" : "vgrid2" });
    if (i % every === 0) S.push({ t: "x", x, y: h - 3, s: AXL[i], a: i === 0 ? "start" : i === 24 ? "end" : "middle", cls: "ax" });
  }
  const vmax = yearView.value ? Math.max(1, ...rows.flatMap((r) => r.r.hours)) : 3600;
  const thr = yearView.value ? 30 : THR;
  const C = props.color;
  // dense month: totals only for the 3 biggest days, so the right column does not turn into a smear
  const top3 = new Set<string>();
  const picked: number[] = [];
  for (const i of rows.map((_, k) => k).sort((a, b) => rows[b].r.total - rows[a].r.total)) {
    if (picked.length >= 3 || !rows[i].r.total) break;
    if (picked.some((k) => Math.abs(k - i) < 2)) continue; // neighbours' labels would overlap
    picked.push(i);
    top3.add(rows[i].r.key);
  }
  let y = 2;
  let prevDim: boolean | null = null;
  rows.forEach((row, ri) => {
    const { r, big, dim, wkend } = row;
    if (hasDiv && prevDim && !dim) {
      S.push({ t: "l", x1: 0, x2: w, y1: y + 2, y2: y + 2, cls: "divl" });
      y += 6;
    }
    prevDim = dim;
    const rh = u * (big ? 1.7 : 1);
    row.y = y;
    row.rh = rh;
    const yc = y + rh / 2;
    const bh = Math.min(rh * (big ? 0.58 : 0.62), big ? 22 : 16);
    if (wkend) S.push({ t: "r", x: 0, y, w, h: rh, cls: "wkend" });
    if (m === "month" && !r.total) {
      S.push({ t: "l", x1: plotX, x2: plotX + plotW, y1: yc, y2: yc, cls: "divl" });
      if (ri === 0 || rows[ri - 1].r.total) {
        let k = ri;
        while (k + 1 < n && !rows[k + 1].r.total) k++;
        const nk = k - ri + 1;
        const fut = r.key > pend.value;
        if (rh * nk >= 10)
          S.push({ t: "x", x: plotX + plotW / 2, y: y + (rh * nk) / 2 + 3.5, s: fut ? t("cat.dash.fut") : nk === 1 ? t("detail.unused") : tn("detail.spans.idle", nk), a: "middle", cls: "ph halo" });
      }
    } else S.push({ t: "l", x1: plotX, x2: plotX + plotW, y1: yc, y2: yc, cls: "track" });
    // a 31-row month leaves ~7px per row: label only 1/5/10/… then (the tooltip names every day)
    const dn = m === "month" ? Number(r.key.slice(8, 10)) : 0;
    if (m === "month") {
      if (u >= 9.5 || dn === 1 || dn % 5 === 0) S.push({ t: "x", x: LBL - 6, y: yc + 3.5, s: row.label, a: "end", cls: "ax" + (wkend ? " b" : "") });
    } else S.push({ t: "x", x: 0, y: yc + 4, s: row.label, cls: dim ? "ph" : "nm" + (big ? " b" : "") });
    const op = dim ? 0.55 : 1;
    const vals = r.hours;
    for (let i = 0; i < 24; ) {
      const v = vals[i];
      if (v >= thr) {
        let j = i;
        while (j + 1 < 24 && vals[j + 1] >= thr) j++;
        const seg = vals.slice(i, j + 1);
        const f = seg.reduce((a, b) => a + b, 0) / seg.length / vmax;
        const o = 34 + 66 * Math.sqrt(Math.min(1, f));
        const x0 = xh(i) + 1;
        const x1 = xh(j + 1) - 1;
        S.push({ t: "r", x: x0, y: yc - bh / 2, w: x1 - x0, h: bh, rx: Math.min(bh / 2, 5), fill: mix(C, o), op });
        const a = (6 + i) % 24;
        const b = (6 + j + 1) % 24 || 24;
        const txt = j > i ? t("detail.hoursShort", { a, b }) : t("clock.h", { h: a });
        if (x1 - x0 >= tw(txt, 10.5) + 10 && bh >= 11) S.push({ t: "x", x: (x0 + x1) / 2, y: yc + 3.8, s: txt, a: "middle", cls: "inl" + (o >= 70 && !dark.value ? " dk" : "") });
        i = j + 1;
        continue;
      }
      if (v > 0) S.push({ t: "c", cx: xh(i + 0.5), cy: yc, r: u >= 9 ? 2.2 : 1.6, fill: mix(C, 60), op });
      i++;
    }
    if ((u >= 9 || big) && r.total) S.push({ t: "x", x: w, y: yc + 4, s: dur(r.total), a: "end", cls: dim ? "ph" : "val" });
    else if (m === "month" && r.total && (u >= 9.5 || top3.has(r.key))) S.push({ t: "x", x: w, y: yc + 3.5, s: dur(r.total), a: "end", cls: "ax" });
    y += rh;
  });
  return { shapes: S, rows, plotX, plotW };
}

const title = computed(() => {
  const { period, anchor, end } = props.sel;
  switch (mode.value) {
    case "day":
      return t("detail.spans.title.day.app", { period: periodWithin(props.sel) });
    case "week":
      if (period !== "week") return t("detail.spans.title.days.app");
      return t(isLiveRange(rangeOf(period, anchor, end)) ? "detail.spans.title.thisWeek.app" : "detail.spans.title.thatWeek.app");
    case "month":
      return period === "month" ? t("detail.spans.title.month.app", { period: periodWithin(props.sel) }) : t("detail.spans.title.days.app");
    default:
      return t("detail.spans.title.months.app");
  }
});
const desc = computed(() => {
  if (yearView.value) return t("detail.spans.desc.year.app");
  if (narrow.value) return t("detail.spans.desc.short", { m: MIN });
  const base = t("detail.spans.desc.app", { m: MIN });
  return mode.value === "day" ? `${base} · ${t("detail.spans.busy.app")}` : base;
});
const foot = computed<FootPart[]>(() => {
  const g = props.gantt;
  const out: FootPart[] = [];
  const within = periodWithin(props.sel);
  const usual = g.usualStart != null && g.usualEnd != null ? { a: hourWord(g.usualStart), b: hourWord(g.usualEnd) } : null;
  if (yearView.value) {
    out.push(tn("detail.spans.months.app", g.rows.filter((r) => r.total > 0).length, { period: within }));
    if (usual) out.push(" · ", ...say(t("detail.spans.usualYear", usual)));
    return out;
  }
  const n = isPeriodWindow(props.sel, g.from, g.to) ? 0 : rollingDays(g.from, g.to);
  if (usual) out.push(...say(t("detail.spans.usual", { ...usual, period: n ? tn("period.in.lastDays", n) : within })));
  if (mode.value === "day" && g.rows[0]) {
    const hh = g.rows[0].hours;
    let idx = hh.map((v, i) => (v >= THR ? i : -1)).filter((i) => i >= 0);
    if (!idx.length) idx = hh.map((v, i) => (v > 0 ? i : -1)).filter((i) => i >= 0);
    if (idx.length) {
      if (out.length) out.push(" · ");
      out.push(t("detail.spans.theDay", { date: md(g.rows[0].key), a: hourWord(idx[0] + 6), b: hourWord(idx[idx.length - 1] + 7) }));
    }
  }
  if (!out.length) out.push(t("detail.noFullHour.app", { period: within, m: MIN }));
  return out;
});

function rowAt(L: L, y: number): Row | null {
  return L.rows.find((r) => y >= r.y && y < r.y + r.rh) ?? null;
}
function onMove(L: L, x: number, y: number, ev: MouseEvent) {
  const row = rowAt(L, y);
  if (!row) return;
  const i = Math.floor(((x - L.plotX) / L.plotW) * 24);
  const r = row.r;
  const head = dateText(yearView.value ? "date.ymSp" : "date.mdNumW", r.key);
  const parts: (string | false)[] = [tipTitle(head), tipRow(null, t("apps.col.ever"), r.total ? dur(r.total) : t("detail.notUsed.app"), { strong: true })];
  if (i >= 0 && i < 24) {
    const hh = (6 + i) % 24;
    parts.push(tipRow(props.color, `${hh}:00–${hh + 1}:00`, r.hours[i] ? dur(r.hours[i]) : "0"));
  }
  if (row.dim && mode.value === "day") parts.push(tipSub(t("detail.spans.busyDay.app")));
  if (!yearView.value && r.key <= pend.value) parts.push(tipSub(t("detail.click.day")));
  else if (yearView.value) parts.push(tipSub(t("detail.click.month")));
  showTip(ev, tip(...parts));
}
function onTap(L: L, _x: number, y: number) {
  const row = rowAt(L, y);
  if (!row) return;
  if (yearView.value) emit("drill", { period: "month", date: row.r.key + "-01" });
  else if (row.r.key <= pend.value) emit("drill", { period: "day", date: row.r.key });
}
</script>

<template>
  <DCard :desc="desc" :foot="foot" :busy="busy">
    <template #title><span>{{ title }}</span></template>
    <template #default="{ w, h }">
      <template v-for="L in [layout(w, h)]" :key="'l'">
        <Plot :w="w" :h="h" :shapes="L.shapes" pointer @move="(x, y, ev) => onMove(L, x, y, ev)" @tap="(x, y) => onTap(L, x, y)" />
      </template>
    </template>
  </DCard>
</template>
