<script setup lang="ts">
// f card 一次连着用多久 (vA charts_r2.py runs_card + flow()): two 100 % rows — 段数 (how many runs of each length) and
// 时间 (how much time they hold) — joined by light ribbons, so "1 小时的段最多，只占 10% 的时间" reads at a glance.
// The period's own runs are ticks above the 段数 row. A run = consecutive clock hours with >= 5 min each.
import { computed } from "vue";
import { t, tn } from "../../i18n";
import type { DetailRuns } from "../../lib/api";
import { showTip, tip, tipRow, tipSub, tipTitle } from "../../lib/charts";
import { dur, md, periodShort, periodWithin, RUN_IDLE_HOURS, runBins, splitHour, windowIn, windowWord } from "../../lib/detail";
import type { Sel } from "../../lib/time";
import DCard from "./DCard.vue";
import Plot from "./Plot.vue";
import { dark, mix, narrow, pct, psp, say, tw, type FootPart, type Sh } from "./geo";

const props = defineProps<{ sel: Sel; color: string; runs: DetailRuns; firstDay: string; busy?: boolean }>();

const win = computed(() => windowWord(props.runs.from, props.runs.to, props.firstDay));
const binNames = computed(runBins);
const ca = computed(() => props.runs.bins.map((b) => b.count));
const ta = computed(() => props.runs.bins.map((b) => b.secs));
const cp = computed(() => props.runs.bins.map((b) => b.periodCount));
const nc = computed(() => ca.value.reduce((a, b) => a + b, 0));
const nt = computed(() => ta.value.reduce((a, b) => a + b, 0));
const argmax = (a: number[]) => a.reduce((bi, v, i) => (v > a[bi] ? i : bi), 0);
const bt = computed(() => argmax(ta.value));
const bc = computed(() => argmax(ca.value));
/** minutes an hour counts from */
const MIN = 5;

/** fill of bin i (lighter for short runs, full colour for 6 h+) */
const P5 = [20, 36, 54, 74, 100];
const binFill = (i: number) => (P5[i] >= 100 ? props.color : mix(props.color, P5[i] + (dark.value ? 6 : 0)));

interface L {
  shapes: Sh[];
  XT: [number, number][];
  XB: [number, number][];
  y1: number;
  y2: number;
  RH: number;
}
function layout(w: number, h: number): L {
  const n = 5;
  const LBL = narrow.value ? 38 : 44;
  const plotW = w - LBL;
  const S: Sh[] = [];
  const LEG = 18;
  let y = 2;
  const tickY = y;
  y += 19;
  const avail = h - y - LEG - 4;
  const RH = Math.min(30, Math.max(20, avail * 0.26));
  const RB = avail - 2 * RH;
  const y1 = y;
  const y2 = y1 + RH + RB;
  const xs = (vals: number[], tot: number) => {
    const out: [number, number][] = [];
    let x = LBL;
    for (const v of vals) {
      const w_ = tot > 0 ? (plotW * v) / tot : 0;
      out.push([x, x + w_]);
      x += w_;
    }
    return out;
  };
  const XT = xs(ca.value, nc.value);
  const XB = xs(ta.value, nt.value);
  const G = 1.5;
  // ribbons
  for (let i = 0; i < n; i++) {
    if (!ca.value[i] && !ta.value[i]) continue;
    const a0 = XT[i][0] + G / 2;
    const a1 = Math.max(a0 + 0.5, XT[i][1] - G / 2);
    const b0 = XB[i][0] + G / 2;
    const b1 = Math.max(b0 + 0.5, XB[i][1] - G / 2);
    const ya = y1 + RH;
    const yb = y2;
    const ym = (ya + yb) / 2;
    const p = P5[i] / 100;
    S.push({
      t: "p",
      d: `M${a0},${ya} C${a0},${ym} ${b0},${ym} ${b0},${yb} L${b1},${yb} C${b1},${ym} ${a1},${ym} ${a1},${ya} Z`,
      fill: props.color,
      op: dark.value ? 0.1 + 0.14 * p : 0.07 + 0.11 * p,
    });
  }
  // note between the rows: the bin holding the most time when it is not the most frequent one
  if (bt.value !== bc.value && nc.value && RB >= 26) {
    const i = bt.value;
    const lines = [t("detail.runs.note", { bin: binNames.value[i], p: pct(ca.value[i], nc.value) }), t("detail.runs.noteTime", { p: pct(ta.value[i], nt.value) })].slice(0, RB >= 46 ? 2 : 1);
    let xm = ((XT[i][0] + XT[i][1]) / 2 + (XB[i][0] + XB[i][1]) / 2) / 2;
    xm = Math.min(Math.max(xm, LBL + 70), LBL + plotW - 70);
    const ymid = (y1 + RH + y2) / 2;
    lines.forEach((ln, j) => S.push({ t: "x", x: xm, y: ymid - 7 * (lines.length - 1) + 14 * j + 4, s: ln, a: "middle", cls: (j === 0 ? "pk b" : "ph") + " halo" }));
  }
  const rows: [number, [number, number][], number[], (i: number) => string[], string][] = [
    [y1, XT, ca.value, (i) => [`${tn("detail.runs.n", ca.value[i])} · ${pct(ca.value[i], nc.value)}%`, `${pct(ca.value[i], nc.value)}%`], t("detail.runs.count")],
    [y2, XB, ta.value, (i) => [`${pct(ta.value[i], nt.value)}% · ${dur(ta.value[i], true)}`, `${pct(ta.value[i], nt.value)}%`], t("detail.runs.time")],
  ];
  for (const [yy, X, vals, labf, rn] of rows) {
    S.push({ t: "x", x: 0, y: yy + RH / 2 + 4, s: rn, cls: "nm b" });
    for (let i = 0; i < n; i++) {
      if (!vals[i]) continue;
      const x0 = X[i][0] + G / 2;
      const x1 = X[i][1] - G / 2;
      S.push({ t: "r", x: x0, y: yy, w: Math.max(1.2, x1 - x0), h: RH, rx: 3, fill: binFill(i) });
      for (const txt of labf(i)) {
        if (x1 - x0 >= tw(txt, 10.5) + 8) {
          S.push({ t: "x", x: (x0 + x1) / 2, y: yy + RH / 2 + 4, s: txt, a: "middle", cls: "inl" + (P5[i] >= 70 && !dark.value ? " dk" : "") });
          break;
        }
      }
    }
  }
  // the period's runs as ticks over the 段数 row
  const pw = periodShort(props.sel);
  const { period } = props.sel;
  S.push({ t: "x", x: 0, y: tickY + 11, s: tw(pw, 10.5) <= LBL - 2 ? pw : t(`detail.runs.tick.${period === "week" || period === "year" ? period : "span"}`), cls: "pk b" });
  for (let i = 0; i < n; i++) {
    const k = cp.value[i];
    if (!k) continue;
    let x0 = XT[i][0] + 3;
    let x1 = XT[i][1] - 3;
    if (x1 - x0 < 2) [x0, x1] = [XT[i][0], XT[i][0] + 2];
    // too many to tick (long periods): a thin bar = the period's share of that bin's runs
    if (k * 3 > x1 - x0) {
      const ww = Math.max(2, ((x1 - x0) * k) / Math.max(1, ca.value[i]));
      S.push({ t: "r", x: x0, y: tickY + 6, w: ww, h: 5, rx: 2, cls: "tick", op: 0.7 });
      if (ww >= 24) S.push({ t: "x", x: x0 + ww + 4, y: tickY + 11, s: t("detail.runs.nShort", { n: k }), cls: "ph" });
      continue;
    }
    const stp = k > 1 ? Math.min(5, (x1 - x0) / k) : 0;
    const xs0 = (x0 + x1) / 2 - (stp * (k - 1)) / 2;
    for (let j = 0; j < k; j++) S.push({ t: "r", x: xs0 + j * stp - 1, y: tickY + 3, w: 2, h: 11, rx: 1, cls: "tick" });
  }
  // legend
  const ly = h - 4;
  const lstep = plotW / n;
  const lw = binNames.value.map((nm) => 13 + tw(nm, 10.5));
  // names wider than their fifth: one after the other over the whole width
  const pack = lw.some((v) => v + 4 > lstep);
  const gap = Math.min(12, Math.max(4, (w - lw.reduce((a, b) => a + b, 0)) / (n - 1)));
  binNames.value.forEach((nm, i) => {
    const x = pack ? lw.slice(0, i).reduce((a, b) => a + b + gap, 0) : LBL + lstep * i;
    S.push({ t: "r", x, y: ly - 9, w: 9, h: 9, rx: 2, fill: binFill(i) });
    S.push({ t: "x", x: x + 13, y: ly, s: nm, cls: "ax b" });
  });
  return { shapes: S, XT, XB, y1, y2, RH };
}

const foot = computed<FootPart[]>(() => {
  const out: FootPart[] = [];
  if (!nc.value) return [t("detail.noFullHour.app", { period: windowIn(props.runs.from, props.runs.to, props.firstDay), m: MIN })];
  if (bt.value !== bc.value && !narrow.value)
    out.push(t("detail.runs.most", { bin: binNames.value[bc.value], p: pct(ca.value[bc.value], nc.value), q: pct(ta.value[bc.value], nt.value) }));
  const pr = props.runs.periodRuns;
  if (pr.length) {
    const lg = pr.reduce((a, b) => (b.hours > a.hours ? b : a));
    const { day, hour } = splitHour(lg.start);
    const e = (hour + lg.hours) % 24 || 24;
    if (out.length) out.push(" · ");
    const at = { period: psp(props.sel), a: hour, b: e };
    out.push(...say(props.sel.period === "day" ? tn("detail.runs.longestDay", lg.hours, at) : tn("detail.runs.longest", lg.hours, { ...at, date: md(day) })));
    if (lg.hours >= RUN_IDLE_HOURS && lg.secs / lg.hours >= 3000) out.push(t("detail.runs.idle"));
  } else {
    if (out.length) out.push(" · ");
    out.push(t("detail.noFullHour.app", { period: psp(props.sel), m: MIN }));
  }
  return out;
});
const desc = computed(() =>
  narrow.value
    ? t("detail.runs.desc.app.short", { window: win.value, m: MIN, period: periodShort(props.sel) })
    : t("detail.runs.desc.app", { window: win.value, m: MIN, period: periodWithin(props.sel) }),
);

function onMove(L: L, x: number, y: number, ev: MouseEvent) {
  const top = y < L.y1 + L.RH + (L.y2 - L.y1 - L.RH) / 2;
  const X = top ? L.XT : L.XB;
  const i = X.findIndex(([a, b]) => x >= a && x < b);
  if (i < 0) return;
  const b = props.runs.bins[i];
  showTip(
    ev,
    tip(
      tipTitle(t("detail.runs.tip.app", { bin: binNames.value[i] })),
      tipRow(binFill(i), t("detail.runs.count"), `${tn("detail.runs.n", b.count)} · ${pct(b.count, nc.value)}%`, { strong: top }),
      tipRow(null, t("detail.runs.time"), `${dur(b.secs)} · ${pct(b.secs, nt.value)}%`, { strong: !top }),
      tipRow(null, periodShort(props.sel), b.periodCount ? `${tn("detail.runs.n", b.periodCount)} · ${dur(b.periodSecs)}` : t("detail.none"), { muted: true }),
      tipSub(win.value),
    ),
  );
}
</script>

<template>
  <DCard :desc="desc" :foot="foot" :busy="busy">
    <template #title><span>{{ t("detail.runs.title.app") }}</span></template>
    <template #default="{ w, h }">
      <template v-for="L in [layout(w, h)]" :key="'l'">
        <Plot :w="w" :h="h" :shapes="L.shapes" @move="(x, y, ev) => onMove(L, x, y, ev)" />
      </template>
    </template>
  </DCard>
</template>
