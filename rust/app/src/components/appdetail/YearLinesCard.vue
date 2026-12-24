<script setup lang="ts">
// h card (vA charts_r2.py cumline): each calendar year's running total from Jan 1, overlaid — this year thick in the
// item colour with a light fill, last year grey, older years lighter; the period is a thicker stretch on this year's
// line with "+4h 3m"; stops of >= 45 days inside this year read "停了 116 天". Title compares with last year at the
// same date. End labels are pushed apart.
import { computed } from "vue";
import { t } from "../../i18n";
import { dateText } from "../../i18n/fmt";
import type { DetailFacts, DetailStop } from "../../lib/api";
import { monthStep, showTip, tip, tipRow, tipTitle } from "../../lib/charts";
import { dur, md, periodShort, yearlyCumulative, ymdShort } from "../../lib/detail";
import { parseYmd, rangeOf, today, ymd, type Sel } from "../../lib/time";
import DCard from "./DCard.vue";
import Plot from "./Plot.vue";
import { dark, doyOf, narrow, step, tlab, tw, type Drill, type FootPart, type Sh } from "./geo";

const props = defineProps<{
  sel: Sel;
  color: string;
  day0: string;
  daily: number[];
  stops: DetailStop[];
  facts: DetailFacts;
  /** min(period end, today) */
  pend: string;
  busy?: boolean;
}>();
const emit = defineEmits<{ drill: [d: Drill] }>();

const curves = computed(() => yearlyCumulative(props.day0, props.daily));
/** Year shown thick = year of the period end. */
const Y = computed(() => Number(props.pend.slice(0, 4)));
const endD = computed(() => today());
const at = (pts: [number, number][] | undefined, doy: number) => {
  let v = 0;
  for (const [a, x] of pts ?? []) {
    if (a <= doy) v = x;
    else break;
  }
  return v;
};
/** The comparison date: today when this year is the current year, else Dec 31 of Y. */
const doyNow = computed(() => (Y.value === endD.value.getFullYear() ? doyOf(endD.value) : doyOf(new Date(Y.value, 11, 31))));
const nowV = computed(() => at(curves.value.get(Y.value), doyNow.value));
const endLabel = computed(() => md(Y.value === endD.value.getFullYear() ? endD.value : new Date(Y.value, 11, 31)));

const chip = computed(() => {
  const ref = t(narrow.value ? "detail.year.last" : "period.prev.lastYearNow");
  const py = curves.value.get(Y.value - 1);
  if (py && py[py.length - 1][0] >= doyNow.value - 1 && at(py, doyNow.value) > 0) {
    const pv = at(py, doyNow.value);
    const d = nowV.value - pv;
    if (Math.abs(d) <= 0.08 * Math.max(pv, 1)) return { text: t("cmp.same", { ref }), up: false };
    return { text: t(d > 0 ? "cmp.more" : "cmp.less", { ref, dur: dur(Math.abs(d)) }), up: d > 0 };
  }
  if (py) return { text: t("detail.year.notYet.app"), up: false };
  return { text: t("detail.year.new.app"), up: false };
});

interface L {
  shapes: Sh[];
  xd: (doy: number) => number;
  GLh: number;
  plotW: number;
}
function layout(w: number, h: number): L {
  const S: Sh[] = [];
  const yrs = [...curves.value.keys()].sort((a, b) => a - b).filter((y) => y <= Y.value);
  const mx = Math.max(60, ...yrs.map((y) => {
    const p = curves.value.get(y)!;
    return p[p.length - 1][1];
  }));
  const stp = step(mx);
  let ymax = Math.ceil(mx / stp) * stp;
  if (ymax - mx < ymax * 0.08) ymax += stp;
  const GLh = 44;
  const AXH = 16;
  const RT = narrow.value ? 96 : 112;
  const plotW = w - GLh - RT;
  const top = 10;
  const bot = h - AXH;
  const xd = (doy: number) => GLh + (plotW * doy) / 366;
  const yv = (v: number) => bot - ((bot - top) * v) / ymax;
  for (let k = 0; k <= Math.round(ymax / stp); k++) {
    const v = k * stp;
    const y = yv(v);
    S.push({ t: "l", x1: GLh, x2: GLh + plotW, y1: y, y2: y, cls: v === 0 ? "axl" : "hgrid" });
    S.push({ t: "x", x: GLh - 5, y: y + 3.5, s: tlab(v), a: "end", cls: "ax" });
  }
  const names = Array.from({ length: 12 }, (_, i) => dateText("date.m", new Date(2025, i, 1)));
  const every = monthStep(names, plotW, w > 520 ? 1 : 2);
  for (let m = 1; m <= 12; m++) {
    const x = xd(doyOf(new Date(2025, m - 1, 1)) - 1);
    if (m > 1) S.push({ t: "l", x1: x, x2: x, y1: top, y2: bot, cls: "vgrid2" });
    if ((m - 1) % every === 0) S.push({ t: "x", x: x + plotW / 24, y: bot + 13, s: names[m - 1], a: "middle", cls: "ax" });
  }
  const C = props.color;
  const first = props.day0 ? Number(props.day0.slice(0, 4)) : Y.value;
  const labels: { y: number; yy: number; v: number; cur: boolean }[] = [];
  for (const yy of yrs) {
    const raw = curves.value.get(yy)!;
    const pts: [number, number][] = raw[0][0] > 1 ? [[raw[0][0] - 1, 0], ...raw] : raw;
    const cur = yy === Y.value;
    const stp2 = Math.max(1, Math.floor(pts.length / 360));
    const pp = pts.filter((_, i) => i % stp2 === 0);
    if (pp[pp.length - 1] !== pts[pts.length - 1]) pp.push(pts[pts.length - 1]);
    const d = "M" + pp.map(([a, v]) => `${xd(a).toFixed(1)},${yv(v).toFixed(1)}`).join(" L");
    if (cur) {
      S.push({ t: "p", d: `${d} L${xd(pp[pp.length - 1][0]).toFixed(1)},${bot} L${xd(pp[0][0]).toFixed(1)},${bot} Z`, fill: C, op: dark.value ? 0.13 : 0.08 });
      S.push({ t: "p", d, fill: "none", stroke: C, sw: 2.4, join: "round" });
    } else {
      const old = Y.value - yy;
      S.push({ t: "p", d, fill: "none", stroke: old === 1 ? "var(--subtle-foreground)" : "color-mix(in oklab, var(--muted-foreground) 40%, var(--card))", sw: old === 1 ? 1.5 : 1.3, join: "round" });
    }
    if (yy === first && raw[0][0] > 3) S.push({ t: "c", cx: xd(raw[0][0] - 1), cy: bot, r: 3, fill: "var(--card)", stroke: cur ? C : "var(--subtle-foreground)", sw: 1.5 });
    labels.push({ y: yv(pts[pts.length - 1][1]), yy, v: pts[pts.length - 1][1], cur });
  }
  labels.sort((a, b) => a.y - b.y);
  for (let i = 1; i < labels.length; i++) if (labels[i].y - labels[i - 1].y < 13) labels[i].y = labels[i - 1].y + 13;
  for (const l of labels)
    S.push({
      t: "ts",
      x: GLh + plotW + 6,
      y: Math.min(bot, l.y) + 4,
      cls: "rv",
      parts: [
        { s: String(l.yy), cls: l.cur ? "b" : "m", fill: l.cur ? C : undefined },
        { s: dur(l.v, l.v >= 36000), cls: l.cur ? "b" : "m", dx: 5 },
      ],
    });
  // this period on this year's line
  const yc = curves.value.get(Y.value);
  /** boxes of the labels drawn so far (a stop label never sits on the period label) */
  const boxes: { x0: number; x1: number; y0: number; y1: number }[] = [];
  const hits = (b: { x0: number; x1: number; y0: number; y1: number }) => boxes.some((o) => b.x0 < o.x1 + 4 && b.x1 > o.x0 - 4 && b.y0 < o.y1 + 2 && b.y1 > o.y0 - 2);
  const r = rangeOf(props.sel.period, props.sel.anchor, props.sel.end);
  const pa = r.start.getFullYear() < Y.value ? new Date(Y.value, 0, 1) : r.start;
  const pbs = props.pend;
  if (yc && ymd(pa) <= pbs) {
    const pb = parseYmd(pbs);
    const da = doyOf(pa) - 1;
    const db = doyOf(pb);
    const seg = yc.filter(([a]) => a >= da && a <= db);
    if (seg.length >= 2) S.push({ t: "p", d: "M" + seg.map(([a, v]) => `${xd(a).toFixed(1)},${yv(v).toFixed(1)}`).join(" L"), fill: "none", stroke: C, sw: 5, cap: "round" });
    const x = xd(db);
    const y = yv(at(yc, db));
    S.push({ t: "c", cx: x, cy: y, r: 3.8, fill: C, stroke: "var(--card)", sw: 1.5 });
    const add = at(yc, db) - at(yc, da);
    const right = x > GLh + plotW * 0.7;
    if (props.sel.period !== "year") {
      const full = `${periodShort(props.sel)} +${dur(add)}`;
      const s = tw(full, 10.5) <= (right ? x - GLh : GLh + plotW - x) - 9 ? full : `+${dur(add)}`;
      const lx = x + (right ? -9 : 9);
      const ly = y + (right ? 16 : -7);
      const lw = tw(s, 10.5);
      boxes.push({ x0: right ? lx - lw : lx, x1: right ? lx : lx + lw, y0: ly - 10, y1: ly + 3 });
      S.push({ t: "x", x: lx, y: ly, s, a: right ? "end" : "start", cls: "pk b halo" });
    }
  }
  // stops inside this year
  if (yc)
    for (const st of props.stops) {
      const y0 = new Date(Y.value, 0, 1);
      const ga = new Date(Math.max(parseYmd(st.from).getTime(), y0.getTime()));
      const gbRaw = parseYmd(st.to);
      const gb = gbRaw > endD.value ? endD.value : gbRaw;
      if (gb < y0) continue;
      const xa = xd(doyOf(ga));
      const xb = xd(doyOf(gb) - 1);
      if (xb - xa < 30) continue;
      const v = at(yc, doyOf(ga));
      const y = yv(v);
      // under the flat stretch when there is room, else above it; skipped when it would sit on another label or be
      // wider than the stretch (the tooltip / footer still say it)
      const s = t(st.ongoing ? "detail.gapNow" : "apps.life.gap", { n: st.days - 1 });
      const sw_ = tw(s, 10);
      if (sw_ > xb - xa + 8) continue;
      const cx = (xa + xb) / 2;
      const spots = bot - y >= 20 ? [y + 15, y - 7] : [y - 7];
      const ly = spots.find((yy) => !hits({ x0: cx - sw_ / 2, x1: cx + sw_ / 2, y0: yy - 10, y1: yy + 3 }));
      if (ly == null) continue;
      boxes.push({ x0: cx - sw_ / 2, x1: cx + sw_ / 2, y0: ly - 10, y1: ly + 3 });
      S.push({ t: "x", x: cx, y: ly, s, a: "middle", cls: "ph halo" });
    }
  return { shapes: S, xd, GLh, plotW };
}

const foot = computed<FootPart[]>(() => {
  const f = props.facts;
  if (!f.first) return [t("detail.never.app")];
  const yrs = curves.value.size;
  const out: string[] = [t("detail.year.first.app", { date: ymdShort(f.first.slice(0, 10)) })];
  if (yrs > 1) out.push(t("detail.year.total", { n: yrs, dur: dur(f.total) }));
  if (props.stops.length) {
    const g = props.stops.reduce((a, b) => (b.days > a.days ? b : a));
    out.push(t(g.ongoing ? "detail.year.gapNow" : "detail.year.gap", { date: ymdShort(g.from), n: g.days - 1 }));
  }
  const stopNow = props.stops.some((g) => g.ongoing);
  if (!narrow.value && !stopNow && f.last30 < 60 && f.prev30 < 60) out.push(t("detail.year.hardly.app"));
  return [out.join(t("common.factSep"))];
});

function onMove(L: L, x: number, _y: number, ev: MouseEvent) {
  const doy = Math.round(((x - L.GLh) / L.plotW) * 366);
  if (doy < 1 || doy > 366) return;
  const d = new Date(2025, 0, doy);
  const rows = [...curves.value.keys()]
    .sort((a, b) => b - a)
    .filter((y) => y <= Y.value)
    .map((y) => {
      const p = curves.value.get(y);
      const last = p?.[p.length - 1][0] ?? 0;
      return tipRow(y === Y.value ? props.color : null, t("date.ySp", { y }), doy <= last || y < Y.value ? dur(at(p, doy)) : "—", { strong: y === Y.value, muted: y !== Y.value });
    });
  showTip(ev, tip(tipTitle(t("detail.year.tip", { date: md(d) })), ...rows));
}
function onTap(L: L, x: number) {
  const doy = Math.round(((x - L.GLh) / L.plotW) * 366);
  if (doy < 1 || doy > 366) return;
  const d = new Date(Y.value, 0, doy);
  if (d > today()) return;
  emit("drill", { period: "month", date: ymd(new Date(d.getFullYear(), d.getMonth(), 1)) });
}
</script>

<template>
  <DCard :desc="t(narrow ? 'detail.year.desc.short' : 'detail.year.desc.app', { y: Y })" :foot="foot" :busy="busy">
    <template #title>
      <span>{{ narrow ? t("detail.year.title.short", { y: Y, dur: dur(nowV) }) : t("detail.year.title.app", { y: Y, date: endLabel, dur: dur(nowV) }) }}</span>
      <span class="chip" :class="{ up: chip.up }">{{ chip.text }}</span>
    </template>
    <template #default="{ w, h }">
      <template v-for="L in [layout(w, h)]" :key="'l'">
        <Plot :w="w" :h="h" :shapes="L.shapes" pointer @move="(x, y, ev) => onMove(L, x, y, ev)" @tap="(x) => onTap(L, x)" />
      </template>
    </template>
  </DCard>
</template>
