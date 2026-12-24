<script setup lang="ts">
// 热力图 card (owner 2026-12-19 "缺了热力图，需要补上"), two views behind a 日历 | 时段 switch (remembered):
//   日历: ONE year (week columns × 周一–周日), year tabs to switch (newest 5 with data; follows the period's year);
//         shade = the item's own quartiles over all history (lib/detail levels); the period is outlined.
//   时段: weeks (columns, `heat`: 26 back from the period end, or the period's weeks) × hour of day (rows, 6 → 次日 5);
//         equal shades next to each other in a row merge into ONE block (rounded outer corners only).
import { computed, ref, watch } from "vue";
import { t, tn } from "../../i18n";
import { dateRange, dateText, weekdays } from "../../i18n/fmt";
import type { DetailFacts, HeatWeek } from "../../lib/api";
import { showTip, tip, tipRow, tipSub, tipTitle } from "../../lib/charts";
import { dur, levels, md, weekday, ymdShort } from "../../lib/detail";
import { parseYmd, rangeOf, today, ymd, type Sel } from "../../lib/time";
import Segmented from "../ui/Segmented.vue";
import DCard from "./DCard.vue";
import Plot from "./Plot.vue";
import { dark, mergedBlocks, mix, narrow, plusDays, say, tw, type Drill, type FootPart, type Sh } from "./geo";

const props = defineProps<{
  sel: Sel;
  color: string;
  day0: string;
  daily: number[];
  heat: HeatWeek[];
  facts: DetailFacts;
  busy?: boolean;
}>();
const emit = defineEmits<{ drill: [d: Drill] }>();

const KEY = "tai.detail.heatMode";
const mode = ref<"cal" | "hour">(localStorage.getItem(KEY) === "hour" ? "hour" : "cal");
watch(mode, (m) => localStorage.setItem(KEY, m));
const LV = [0, 24, 46, 70, 100];
const fillOf = (lv: number) => (lv >= 4 ? props.color : mix(props.color, LV[lv] + (dark.value ? 8 : 0)));
const period = computed(() => {
  const r = rangeOf(props.sel.period, props.sel.anchor, props.sel.end);
  return { a: ymd(r.start), b: ymd(r.end) };
});

// ------------------------------------------------------------------ 日历 (one year at a time, owner 2026-12-19:
// "默认只显示一个热力图…点击tab切换年份"): 53 week columns × 周一–周日 of the chosen year, like the other calendars.
interface CalCell {
  d: string;
  v: number;
  x: number;
  y: number;
}
interface CalL {
  shapes: Sh[];
  cells: CalCell[];
  cs: number;
}
const weekIdx = (d: Date) => (d.getDay() + 6) % 7;
/** value of a day (0 outside the recorded series) */
function dayVal(d: string): number {
  if (!props.day0) return 0;
  const i = Math.round((parseYmd(d).getTime() - parseYmd(props.day0).getTime()) / 86400000);
  return i >= 0 && i < props.daily.length ? props.daily[i] : 0;
}
/** years with at least one used day, newest last */
const years = computed(() => {
  const ys = new Set<number>();
  if (props.day0) props.daily.forEach((v, i) => v > 0 && ys.add(parseYmd(plusDays(props.day0, i)).getFullYear()));
  const pe = parseYmd(period.value.b).getFullYear();
  if (!ys.size) ys.add(Math.min(pe, today().getFullYear()));
  return [...ys].sort((a, b) => a - b);
});
/** the period's year (when it has data) — follows the period; the tab can pick another */
const periodYear = computed(() => {
  const y = Math.min(parseYmd(period.value.b).getFullYear(), today().getFullYear());
  return years.value.includes(y) ? y : years.value[years.value.length - 1];
});
const year = ref<number>(periodYear.value);
watch(periodYear, (y) => (year.value = y));
watch(years, (ys) => {
  if (!ys.includes(year.value)) year.value = periodYear.value;
});
const yearDays = computed(() => {
  const y = year.value;
  const out: { d: string; v: number }[] = [];
  const td = ymd(today());
  for (let d = `${y}-01-01`; d <= `${y}-12-31`; d = plusDays(d, 1)) out.push({ d, v: d > td ? -1 : dayVal(d) });
  return out;
});
function calLayout(w: number, h: number): CalL {
  const S: Sh[] = [];
  const cells: CalCell[] = [];
  const days = yearDays.value;
  if (!days.length) return { shapes: S, cells, cs: 0 };
  const off = weekIdx(parseYmd(days[0].d));
  const weeks = Math.ceil((days.length + off) / 7);
  const LBL = 18;
  const HEADH = 15;
  const cs = Math.max(6, Math.min(26, Math.floor(Math.min((w - LBL) / weeks, (h - HEADH) / 7) * 10) / 10));
  const ox = Math.max(0, (w - LBL - weeks * cs) / 2);
  const oy = Math.max(0, (h - HEADH - 7 * cs) / 2);
  const gap = cs >= 10 ? 2 : cs >= 7 ? 1.5 : 1;
  // shades: quartiles of this item's used days over all history (same scale for every year)
  const lv = levels(props.daily);
  const p = period.value;
  let box: { x0: number; x1: number; y0: number; y1: number } | null = null;
  days.forEach(({ d, v }, i) => {
    const k = i + off;
    const col = Math.floor(k / 7);
    const row = k % 7;
    const x = LBL + ox + col * cs;
    const y = oy + HEADH + row * cs;
    if (v >= 0) {
      const l = lv(v);
      S.push({ t: "r", x: x + gap / 2, y: y + gap / 2, w: cs - gap, h: cs - gap, rx: Math.min(2.5, cs / 4), ...(l ? { fill: fillOf(l) } : { cls: "cell0" }) });
      cells.push({ d, v, x, y });
    }
    if (d >= p.a && d <= p.b) {
      if (box) {
        box.x0 = Math.min(box.x0, x);
        box.x1 = Math.max(box.x1, x + cs);
        box.y0 = Math.min(box.y0, y);
        box.y1 = Math.max(box.y1, y + cs);
      } else box = { x0: x, x1: x + cs, y0: y, y1: y + cs };
    }
    const dd = parseYmd(d);
    if (dd.getDate() === 1) {
      const lx = row === 0 ? x : x + cs; // month starts mid-week → label at its first full column
      S.push({ t: "x", x: lx, y: oy + 10, s: dateText("date.m", dd), cls: "ax" });
    }
  });
  weekdays("narrow").forEach((s, r) => {
    if (r % 2 === 0) S.push({ t: "x", x: ox, y: oy + HEADH + cs * (r + 0.5) + 3.5, s, cls: "ax" });
  });
  if (box) {
    const b = box as { x0: number; x1: number; y0: number; y1: number };
    S.push({ t: "r", x: b.x0 - 0.5, y: b.y0 - 0.5, w: b.x1 - b.x0 + 1, h: b.y1 - b.y0 + 1, rx: 2.5, cls: "hl" });
  }
  return { shapes: S, cells, cs };
}

// ------------------------------------------------------------------ 时段
interface HourL {
  shapes: Sh[];
  GL: number;
  cw: number;
  rh: number;
  top: number;
}
function hourLayout(w: number, h: number): HourL {
  const S: Sh[] = [];
  const W = props.heat;
  const GL = 34;
  const AXH = 14;
  const top = 2;
  const n = Math.max(1, W.length);
  const cw = (w - GL) / n;
  const rh = (h - AXH - top) / 24;
  const lv = levels(W.flatMap((x) => x.hours));
  const p = period.value;
  const pad = rh >= 8 ? 1 : 0.6;
  S.push({ t: "r", x: GL, y: top, w: n * cw, h: 24 * rh, rx: 3, cls: "cell0" });
  const grid: number[][] = [];
  for (let r = 0; r < 24; r++) {
    const hh = (r + 6) % 24;
    const y = top + r * rh;
    if (hh % 6 === 0) S.push({ t: "x", x: GL - 5, y: y + rh / 2 + 3.5, s: hh === 0 ? t("detail.axis.next") : t("clock.h", { h: hh }), a: "end", cls: "ax" });
    grid.push(W.map((x) => lv(x.hours[hh])));
  }
  // equal shades touching left/right AND up/down form one block (one fill, square inner corners, round outer ones);
  // empty hours show the one quiet background
  for (const b of mergedBlocks(grid, GL, top, cw, rh, pad / 2 + 0.25, Math.min(2.5, rh / 3, cw / 3)))
    S.push({ t: "p", d: b.d, fill: fillOf(b.level) });
  // period weeks outlined
  const on = W.map((x, i) => (plusDays(x.start, 6) >= p.a && x.start <= p.b ? i : -1)).filter((i) => i >= 0);
  if (on.length && on.length < W.length) {
    const x0 = GL + on[0] * cw;
    S.push({ t: "r", x: x0 - 0.5, y: top - 1, w: on.length * cw + 1, h: 24 * rh + 2, rx: 3, cls: "hl" });
  }
  // x labels: first week of each month
  let lastM = -1;
  let lastX = -1e9;
  W.forEach((x, i) => {
    const m = Number(x.start.slice(5, 7));
    const d = Number(x.start.slice(8, 10));
    const xx = GL + i * cw;
    const s = dateText(m === 1 || i === 0 ? "date.ymNum" : "date.m", x.start);
    if (m !== lastM && (d <= 7 || i === 0) && xx >= lastX + 4) {
      S.push({ t: "x", x: xx, y: h - 2, s, cls: m === 1 ? "ax b" : "ax" });
      lastX = xx + tw(s, 10);
    }
    lastM = m;
  });
  return { shapes: S, GL, cw, rh, top };
}

// ------------------------------------------------------------------ words
const calFoot = computed<FootPart[]>(() => {
  const f = props.facts;
  if (!f.first) return [t("detail.never.app")];
  const ds = yearDays.value.filter((x) => x.v >= 0);
  const used = ds.filter((x) => x.v > 0);
  const tot = used.reduce((a, x) => a + x.v, 0);
  let run = 0;
  let best = 0;
  for (const x of ds) {
    run = x.v > 0 ? run + 1 : 0;
    best = Math.max(best, run);
  }
  const top = used.reduce((m, x) => (x.v > m.v ? x : m), { d: "", v: 0 });
  const out: FootPart[] = say(tn("detail.cal.foot.app", used.length, { y: year.value, dur: dur(tot) }));
  if (best > 1) out.push(t("common.clauseSep") + t("detail.cal.streak", { days: tn("common.nDays", best) }));
  if (top.v && !narrow.value) out.push(` · ${t("detail.cal.most", { date: md(top.d), dur: dur(top.v) })}`);
  if (years.value.length > 1 && !narrow.value) out.push(` · ${t("detail.cal.all.app", { m: f.span, n: f.days })}`);
  return out;
});
const hourFoot = computed<FootPart[]>(() => {
  const W = props.heat;
  if (!W.length) return [];
  const prof = new Array(24).fill(0) as number[];
  for (const x of W) x.hours.forEach((v, i) => (prof[i] += v));
  const tot = prof.reduce((a, b) => a + b, 0);
  if (!tot) return [tn("detail.hour.none.app", W.length)];
  const w3 = (h: number) => prof[h] + prof[(h + 1) % 24] + prof[(h + 2) % 24];
  let bh = 0;
  for (let h = 1; h < 24; h++) if (w3(h) > w3(bh)) bh = h;
  let bw = 0;
  let bi = 0;
  W.forEach((x, i) => x.hours.forEach((v, j) => v > W[bw].hours[bi] && ((bw = i), (bi = j))));
  const used = W.filter((x) => x.hours.some((v) => v > 0)).length;
  const out = say(tn("detail.hour.foot.app", W.length, { m: used, a: bh, b: (bh + 3) % 24 || 24, p: Math.round((100 * w3(bh)) / tot) }));
  if (!narrow.value) out.push(` · ${t("detail.hour.most", { date: md(W[bw].start), h: bi, dur: dur(W[bw].hours[bi]) })}`);
  return out;
});
const desc = computed(() => {
  const period = periodWord.value;
  if (narrow.value) return t(mode.value === "cal" ? "detail.cal.desc.short" : "detail.hour.desc.short", { period });
  return t(mode.value === "cal" ? "detail.cal.desc.app" : "detail.hour.desc.app", { period });
});
const periodWord = computed(() => (props.sel.period === "day" ? md(period.value.a) : t(props.sel.period === "week" ? "detail.heat.week" : "detail.heat.span")));
const title = computed(() => (mode.value === "cal" ? t("detail.cal.title.app", { y: year.value }) : t("detail.hour.title.app", { n: props.heat.length })));
const yearOpts = computed(() => years.value.slice(-(narrow.value ? 3 : 5)).map((y) => ({ value: y, label: String(y) })));

// ------------------------------------------------------------------ pointer
function calAt(L: CalL, x: number, y: number) {
  return L.cells.find((c) => x >= c.x && x < c.x + L.cs && y >= c.y && y < c.y + L.cs) ?? null;
}
function onCalMove(L: CalL, x: number, y: number, ev: MouseEvent) {
  const c = calAt(L, x, y);
  if (!c) return;
  showTip(ev, tip(tipTitle(t("detail.tip.day", { date: ymdShort(c.d), wd: weekday(c.d) })), tipRow(c.v ? props.color : null, t("detail.used.app"), c.v ? dur(c.v) : t("detail.notUsed.app"), { strong: true }), tipSub(t("detail.click.day"))));
}
function onCalTap(L: CalL, x: number, y: number) {
  const c = calAt(L, x, y);
  if (c) emit("drill", { period: "day", date: c.d });
}
function hourAt(L: HourL, x: number, y: number) {
  const i = Math.floor((x - L.GL) / L.cw);
  const r = Math.floor((y - L.top) / L.rh);
  if (i < 0 || i >= props.heat.length || r < 0 || r >= 24) return null;
  return { wk: props.heat[i], hh: (r + 6) % 24 };
}
function onHourMove(L: HourL, x: number, y: number, ev: MouseEvent) {
  const c = hourAt(L, x, y);
  if (!c) return;
  const v = c.wk.hours[c.hh];
  showTip(
    ev,
    tip(
      tipTitle(`${t("period.weekRange", { range: dateRange(c.wk.start, plusDays(c.wk.start, 6), "days") })} · ${c.hh}:00–${c.hh + 1}:00`),
      tipRow(v ? props.color : null, t("detail.hour.tip.cell"), v ? dur(v) : t("detail.notUsed.app"), { strong: true }),
      v > 0 && tipRow(null, t("apps.ridge.tip.day"), dur(v / 7), { muted: true }),
      tipRow(null, t("detail.hour.tip.week"), dur(c.wk.hours.reduce((a, b) => a + b, 0)), { muted: true }),
      tipSub(t("detail.click.week")),
    ),
  );
}
function onHourTap(L: HourL, x: number, y: number) {
  const c = hourAt(L, x, y);
  if (c) emit("drill", { period: "week", date: c.wk.start });
}
</script>

<template>
  <DCard :desc="desc" :foot="mode === 'cal' ? calFoot : hourFoot" :busy="busy">
    <template #title><span>{{ title }}</span></template>
    <template #tools>
      <Segmented v-if="mode === 'cal' && yearOpts.length > 1" v-model="year" size="sm" :options="yearOpts" />
      <Segmented
        v-model="mode"
        size="sm"
        :options="[
          { value: 'cal', label: t('detail.heat.cal') },
          { value: 'hour', label: t('detail.heat.hour') },
        ]"
      />
    </template>
    <template #default="{ w, h }">
      <template v-if="mode === 'cal'">
        <template v-for="L in [calLayout(w, h)]" :key="'c'">
          <Plot :w="w" :h="h" :shapes="L.shapes" pointer @move="(x, y, ev) => onCalMove(L, x, y, ev)" @tap="(x, y) => onCalTap(L, x, y)" />
        </template>
      </template>
      <template v-else>
        <template v-for="L in [hourLayout(w, h)]" :key="'h'">
          <Plot :w="w" :h="h" :shapes="L.shapes" pointer @move="(x, y, ev) => onHourMove(L, x, y, ev)" @tap="(x, y) => onHourTap(L, x, y)" />
        </template>
      </template>
    </template>
  </DCard>
</template>
