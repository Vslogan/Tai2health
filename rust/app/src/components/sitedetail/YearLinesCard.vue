<script setup lang="ts">
// 「2026 年到 12/14 一共看了 191h」 (mock vA cumline, charts_r2 H6): every year as a cumulative line from 1 月 1 日 on
// the same Jan→Dec axis — the period's year thick in the site colour with a light fill, last year grey, older years
// lighter; year totals at the line ends (pushed apart). The selected period is a thick segment with a dot and
// 「12/13 +2h 15m」; long stops in the current year read 「停了 N 天」. Chip = vs the same date last year.
// Hover = every year's total up to that day.
import { computed } from "vue";
import { t } from "../../i18n";
import { dateText } from "../../i18n/fmt";
import type { DetailFacts, DetailStop } from "../../lib/api";
import { hideTip, monthStep, showTip, tip, tipRow, tipTitle } from "../../lib/charts";
import { dur, md, periodShort, ymdShort, yearlyCumulative } from "../../lib/detail";
import { state } from "../../lib/store";
import { addDays, parseYmd, rangeOf, ymd, type Sel } from "../../lib/time";
import DCard from "./DCard.vue";
import { durTicks, tw } from "./draw";

const props = defineProps<{ day0: string; daily: number[]; stops: DetailStop[]; facts: DetailFacts; sel: Sel; color: string; busy?: boolean }>();

const endd = computed(() => (props.day0 ? ymd(addDays(parseYmd(props.day0), props.daily.length - 1)) : ""));
const range = computed(() => rangeOf(props.sel.period, props.sel.anchor, props.sel.end));
const Y = computed(() => {
  const pe = range.value.end;
  const e = endd.value ? parseYmd(endd.value) : pe;
  return (pe < e ? pe : e).getFullYear();
});
const curves = computed(() => yearlyCumulative(props.day0, props.daily));
const years = computed(() => [...curves.value.keys()].sort((a, b) => a - b).filter((y) => y <= Y.value));
const doyOf = (d: Date) => Math.round((d.getTime() - new Date(d.getFullYear(), 0, 1).getTime()) / 86400000) + 1;
function at(pts: [number, number][] | undefined, doy: number) {
  let v = 0;
  for (const [a, x] of pts ?? []) {
    if (a <= doy) v = x;
    else break;
  }
  return v;
}
const PS = computed(() => periodShort(props.sel));

const nowDoy = computed(() => {
  if (!endd.value) return 0;
  const e = parseYmd(endd.value);
  return e.getFullYear() === Y.value ? doyOf(e) : 366;
});
const nowv = computed(() => at(curves.value.get(Y.value), nowDoy.value));
const title = computed(() => {
  const p = { y: Y.value, dur: dur(nowv.value) };
  if (!endd.value || parseYmd(endd.value).getFullYear() !== Y.value) return t("detail.year.title.past.site", p);
  return t("detail.year.title.site", { ...p, date: md(endd.value) });
});
const chip = computed(() => {
  const ref = t("period.prev.lastYearNow");
  const py = curves.value.get(Y.value - 1);
  if (py && py[py.length - 1][0] >= nowDoy.value - 1 && at(py, nowDoy.value) > 0) {
    const pv = at(py, nowDoy.value);
    const d = nowv.value - pv;
    if (Math.abs(d) <= 0.08 * Math.max(pv, 1)) return { text: t("cmp.same", { ref }), up: false };
    return { text: t(d > 0 ? "cmp.more" : "cmp.less", { ref, dur: dur(Math.abs(d)) }), up: d > 0 };
  }
  return { text: t(py ? "detail.year.notYet.site" : "detail.year.new.site"), up: false };
});

function geo(pw: number, ph: number) {
  const C = curves.value;
  const mx = Math.max(60, ...years.value.map((y) => C.get(y)!.at(-1)![1]));
  const ax0 = durTicks(mx);
  let ymax = ax0.ymax;
  const step = ax0.list[1]?.v ?? ymax;
  if (ymax - mx < ymax * 0.08) ymax += step;
  const ticks = durTicks(ymax).list.filter((t) => t.v <= ymax);
  const GL = 44;
  const RT = pw > 420 ? 92 : 76;
  const plotW = pw - GL - RT;
  const top = 10;
  const bot = ph - 16;
  const xd = (doy: number) => GL + (plotW * doy) / 366;
  const yv = (v: number) => bot - ((bot - top) * v) / ymax;
  const dark = state.dark;
  const names = Array.from({ length: 12 }, (_, i) => dateText("date.m", new Date(2025, i, 1)));
  const every = monthStep(names, plotW, pw > 520 ? 1 : 2);
  const months = names.map((lab, i) => {
    const doy = Math.round((new Date(2025, i, 1).getTime() - new Date(2025, 0, 1).getTime()) / 86400000);
    return { x: xd(doy), lab, show: i % every === 0, mid: xd(doy) + plotW / 24 };
  });
  const first = props.day0 ? parseYmd(props.day0) : null;
  const lines = years.value.map((y) => {
    let pts = C.get(y)!;
    // a year that starts later begins at 0 on its first day
    if (pts[0][0] > 1) pts = [[pts[0][0] - 1, 0], ...pts];
    const stp = Math.max(1, Math.floor(pts.length / 360));
    const pp = pts.filter((_, i) => i % stp === 0);
    if (pp[pp.length - 1] !== pts[pts.length - 1]) pp.push(pts[pts.length - 1]);
    const d = "M" + pp.map(([a, v]) => `${xd(a).toFixed(1)},${yv(v).toFixed(1)}`).join(" L");
    const cur = y === Y.value;
    const old = Y.value - y;
    return {
      y,
      d,
      area: cur ? `${d} L${xd(pp[pp.length - 1][0]).toFixed(1)},${bot} L${xd(pp[0][0]).toFixed(1)},${bot} Z` : "",
      cur,
      stroke: cur ? props.color : old === 1 ? "var(--subtle-foreground)" : "var(--sd-bar-q)",
      sw: cur ? 2.4 : old === 1 ? 1.5 : 1.3,
      end: pts[pts.length - 1][1],
      ey: yv(pts[pts.length - 1][1]),
      startDot: first && y === first.getFullYear() && pts[0][0] > 3 ? xd(pts[0][0]) : null,
    };
  });
  // end labels pushed apart
  const labels = lines.map((l) => ({ y: l.ey, yr: l.y, v: l.end, cur: l.cur })).sort((a, b) => a.y - b.y);
  for (let i = 1; i < labels.length; i++) if (labels[i].y - labels[i - 1].y < 13) labels[i].y = labels[i - 1].y + 13;
  // the period on the current-year line
  let seg: { d: string; x: number; y: number; label: string; right: boolean } | null = null;
  const yc = C.get(Y.value);
  const r = range.value;
  const e = endd.value ? parseYmd(endd.value) : r.end;
  const pa = r.start < new Date(Y.value, 0, 1) ? new Date(Y.value, 0, 1) : r.start;
  const pb = r.end < e ? r.end : e;
  if (yc && pa <= pb && pb.getFullYear() === Y.value) {
    const da = doyOf(pa) - 1;
    const db = doyOf(pb);
    const pts = yc.filter(([a]) => a >= da && a <= db);
    const x = xd(db);
    const y = yv(at(yc, db));
    const add = `+${dur(at(yc, db) - at(yc, da))}`;
    const right = x > GL + plotW * 0.7;
    const full = `${PS.value} ${add}`;
    seg = {
      d: pts.length >= 2 ? "M" + pts.map(([a, v]) => `${xd(a).toFixed(1)},${yv(v).toFixed(1)}`).join(" L") : "",
      x,
      y,
      label: props.sel.period === "year" ? "" : tw(full, 10.5) <= (right ? x - GL : GL + plotW - x) - 9 ? full : add,
      right,
    };
  }
  // stops inside the current year
  const stops: { x: number; y: number; text: string }[] = [];
  if (yc) {
    const y0 = new Date(Y.value, 0, 1);
    for (const s of props.stops) {
      let ga = parseYmd(s.from);
      const gb0 = parseYmd(s.to);
      const gb = endd.value && gb0 > parseYmd(endd.value) ? parseYmd(endd.value) : gb0;
      if (gb < y0) continue;
      if (ga < y0) ga = y0;
      const xa = xd(doyOf(ga));
      const xb = xd(doyOf(gb) - 1);
      if (xb - xa < 30) continue;
      const v = at(yc, doyOf(ga));
      const yy = yv(v);
      stops.push({ x: (xa + xb) / 2, y: bot - yy < 26 ? yy - 7 : yy + 15, text: t(s.ongoing ? "detail.gapNow" : "apps.life.gap", { n: s.days - 1 }) });
    }
  }
  return { GL, RT, plotW, top, bot, xd, yv, ticks, months, lines, labels, seg, stops, fillOp: dark ? 0.13 : 0.08 };
}

const foot = computed(() => {
  const f = props.facts;
  if (!f.first) return "";
  const out = [t("detail.year.first.site", { date: ymdShort(f.first.slice(0, 10)) })];
  if (years.value.length > 1) out.push(t("detail.year.total", { n: years.value.length, dur: dur(f.total) }));
  if (props.stops.length) {
    const g = props.stops.reduce((a, b) => (b.days > a.days ? b : a));
    out.push(t(g.ongoing ? "detail.year.gapNow" : "detail.year.gap", { date: ymdShort(g.from), n: g.days - 1 }));
  }
  if ((f.last30 || f.prev30) && f.last30 < 60 && f.prev30 < 60) out.push(t("detail.year.hardly.site"));
  return out.join(t("common.factSep"));
});

function hover(e: MouseEvent, G: ReturnType<typeof geo>) {
  const svg = (e.currentTarget as SVGElement).ownerSVGElement;
  if (!svg) return;
  const rc = svg.getBoundingClientRect();
  const x = e.clientX - rc.left;
  const doy = Math.max(1, Math.min(366, Math.round(((x - G.GL) / G.plotW) * 366)));
  const day = new Date(Y.value, 0, doy);
  const rows = [...years.value].reverse().map((y) => {
    const pts = curves.value.get(y)!;
    const last = pts[pts.length - 1][0];
    return tipRow(y === Y.value ? props.color : "var(--subtle-foreground)", t("date.ySp", { y }), doy > last && y === Y.value ? "—" : dur(at(pts, doy)), { strong: y === Y.value });
  });
  showTip(e, tip(tipTitle(t("detail.year.tip.site", { date: md(day) })), ...rows));
}
</script>

<template>
  <DCard :desc="t('detail.year.desc.site', { y: Y })" :foot="foot" :busy="busy">
    <template #title>
      <span>{{ title }}</span>
      <span class="chip" :class="{ up: chip.up }">{{ chip.text }}</span>
    </template>
    <template #default="{ w, h }">
      <div v-if="!years.length" class="dc-empty">{{ t("detail.never.site") }}</div>
      <svg v-else :width="w" :height="h">
        <template v-for="G in [geo(w, h)]" :key="'g'">
          <template v-for="k in G.ticks" :key="k.v">
            <line :x1="G.GL" :x2="G.GL + G.plotW" :y1="G.yv(k.v)" :y2="G.yv(k.v)" :class="k.v === 0 ? 'axl' : 'hgrid'" />
            <text class="ax" :x="G.GL - 5" :y="G.yv(k.v) + 3.5" text-anchor="end">{{ k.label }}</text>
          </template>
          <template v-for="(m, i) in G.months" :key="m.lab">
            <line v-if="i > 0" :x1="m.x" :x2="m.x" :y1="G.top" :y2="G.bot" class="vgrid2" />
            <text v-if="m.show" class="ax" :x="m.mid" :y="G.bot + 13" text-anchor="middle">{{ m.lab }}</text>
          </template>
          <template v-for="l in G.lines" :key="l.y">
            <path v-if="l.area" :d="l.area" :fill="color" :opacity="G.fillOp" />
            <path :d="l.d" fill="none" :stroke="l.stroke" :stroke-width="l.sw" stroke-linejoin="round" />
            <circle v-if="l.startDot != null" :cx="l.startDot" :cy="G.bot" r="3" fill="var(--card)" :stroke="l.cur ? color : 'var(--subtle-foreground)'" stroke-width="1.5" />
          </template>
          <text v-for="lb in G.labels" :key="lb.yr" class="rv" :x="G.GL + G.plotW + 6" :y="Math.min(G.bot, lb.y) + 4">
            <tspan :class="lb.cur ? 'b' : 'm'" :style="lb.cur ? { fill: color } : undefined">{{ lb.yr }}</tspan>
            <tspan :class="lb.cur ? 'b' : 'm'" dx="5">{{ dur(lb.v, lb.v >= 36000) }}</tspan>
          </text>
          <template v-if="G.seg">
            <path v-if="G.seg.d" :d="G.seg.d" fill="none" :stroke="color" stroke-width="5" stroke-linecap="round" />
            <circle :cx="G.seg.x" :cy="G.seg.y" r="3.8" :fill="color" stroke="var(--card)" stroke-width="1.5" />
            <text
              v-if="G.seg.label"
              class="pk b halo"
              :x="G.seg.x + (G.seg.right ? -9 : 9)"
              :y="G.seg.y + (G.seg.right ? 16 : -7)"
              :text-anchor="G.seg.right ? 'end' : 'start'"
            >{{ G.seg.label }}</text>
          </template>
          <text v-for="s in G.stops" :key="s.x" class="ph halo" :x="s.x" :y="s.y" text-anchor="middle">{{ s.text }}</text>
          <rect class="hit" :x="G.GL" y="0" :width="G.plotW" :height="h" @mousemove="hover($event, G)" @mouseleave="hideTip" />
        </template>
      </svg>
    </template>
  </DCard>
</template>

