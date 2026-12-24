<script setup lang="ts">
// 每个网页一共看了多久 (mock vA urlbins / flow): the period's URLs by their total time — 不到 1 分钟 · 1–5 · 5–20 ·
// 20 分钟以上 — as two 100 % rows joined by light ribbons: 网址数 (how many URLs) on top, 时间 (how much time) below,
// so "few long pages take most of the time" reads at a glance. A thin row above = the same split of the reference
// URLs (前 90 天 / 以前). Shade = bin (light → full colour). Hover a block = that bin's numbers.
import { computed } from "vue";
import { t, tn } from "../../i18n";
import { html } from "../../i18n/core";
import type { UrlBins } from "../../lib/api";
import { hideTip, showTip, tip, tipRow, tipTitle } from "../../lib/charts";
import { corner } from "../../lib/corners";
import { dur, rollingDays, urlBins } from "../../lib/detail";
import { state } from "../../lib/store";
import DCard from "./DCard.vue";
import { lead, mix, tw } from "./draw";

const props = defineProps<{ u: UrlBins; /** the period inside a sentence */ ps: string; color: string; busy?: boolean }>();

/** what the thin row shows: the 90 days before, or everything before when that is too little */
const before = computed(() => (props.u.refFrom && props.u.refTo && rollingDays(props.u.refFrom, props.u.refTo) === 90 ? "90" : "all"));
const refw = computed(() => t(`detail.urls.ref.${before.value}`));
const count = (n: number) => t("detail.count", { n });
const binNames = computed(urlBins);
const cp = computed(() => props.u.bins.map((b) => b.count));
const tp = computed(() => props.u.bins.map((b) => b.secs));
const cr = computed(() => props.u.bins.map((b) => b.refCount));
const sum = (a: number[]) => a.reduce((x, y) => x + y, 0);

const SHADE = [22, 44, 70, 100];
const fillOf = (i: number) => (SHADE[i] >= 100 ? props.color : mix(props.color, SHADE[i] + (state.dark ? 6 : 0)));

function geo(pw: number, ph: number) {
  const n = 4;
  const LBL = Math.max(44, tw(refw.value, 10) + 5, tw(t("detail.urls.row"), 11.5) + 5);
  const plotW = pw - LBL;
  const LEG = 18;
  const thinY = 2;
  const y0 = 14;
  const avail = ph - y0 - LEG - 4;
  const RH = Math.min(30, Math.max(20, avail * 0.26));
  const RB = avail - 2 * RH;
  const y1 = y0;
  const y2 = y1 + RH + RB;
  const xs = (vals: number[]) => {
    const t = sum(vals) || 1;
    let x = LBL;
    return vals.map((v) => {
      const w = (plotW * v) / t;
      const r: [number, number] = [x, x + w];
      x += w;
      return r;
    });
  };
  const XT = xs(cp.value);
  const XB = xs(tp.value);
  const XR = xs(cr.value);
  const G = 1.5;
  const nc = sum(cp.value) || 1;
  const nt = sum(tp.value) || 1;
  const dark = state.dark;
  const ribbons: { d: string; op: number }[] = [];
  for (let i = 0; i < n; i++) {
    if (!cp.value[i] && !tp.value[i]) continue;
    const a0 = XT[i][0] + G / 2;
    const a1 = Math.max(a0 + 0.5, XT[i][1] - G / 2);
    const b0 = XB[i][0] + G / 2;
    const b1 = Math.max(b0 + 0.5, XB[i][1] - G / 2);
    const ya = y1 + RH;
    const yb = y2;
    const ym = (ya + yb) / 2;
    const p = SHADE[i] / 100;
    ribbons.push({
      d: `M${a0},${ya} C${a0},${ym} ${b0},${ym} ${b0},${yb} L${b1},${yb} C${b1},${ym} ${a1},${ym} ${a1},${ya} Z`,
      op: dark ? 0.1 + 0.14 * p : 0.07 + 0.11 * p,
    });
  }
  const block = (X: [number, number][], y: number, labs: (i: number) => string[], vals: number[]) =>
    X.map((x, i) => {
      const x0 = x[0] + G / 2;
      const x1 = x[1] - G / 2;
      const txt = vals[i] ? labs(i).find((t) => x1 - x0 >= tw(t, 10.5) + 8) ?? "" : "";
      return { i, x0, w: Math.max(1.2, x1 - x0), y, show: vals[i] > 0, fill: fillOf(i), txt, dk: SHADE[i] >= 70 && !dark };
    });
  const top = block(XT, y1, (i) => [`${count(cp.value[i])} · ${Math.round((100 * cp.value[i]) / nc)}%`, count(cp.value[i]), `${cp.value[i]}`], cp.value);
  const bot = block(XB, y2, (i) => [`${Math.round((100 * tp.value[i]) / nt)}% · ${dur(tp.value[i])}`, `${Math.round((100 * tp.value[i]) / nt)}%`], tp.value);
  const thin = XR.map((x, i) => ({ i, x0: x[0] + G / 2, w: Math.max(1, x[1] - x[0] - G), show: cr.value[i] > 0, fill: fillOf(i) }));
  // note in the ribbon area: the long bins that take most of the time
  let note: { x: number; y: number; lines: string[] } | null = null;
  const mt = Math.max(...tp.value);
  if (mt > 0 && (mt === tp.value[2] || mt === tp.value[3])) {
    const i = tp.value[3] >= mt ? 3 : 2;
    let lines = [tn("detail.urls.note", cp.value[i], { bin: binNames.value[i] }), t("detail.urls.noteTime", { p: Math.round((100 * mt) / nt) })];
    if (RB < 46) lines = RB >= 26 ? lines.slice(0, 1) : [];
    let xm = ((XT[i][0] + XT[i][1]) / 2 + (XB[i][0] + XB[i][1]) / 2) / 2;
    xm = Math.min(Math.max(xm, LBL + 70), LBL + plotW - 70);
    if (lines.length) note = { x: xm, y: (y1 + RH + y2) / 2, lines };
  }
  const step = plotW / n;
  const lw = binNames.value.map((nm) => 13 + tw(nm, 10.5));
  const pack = lw.some((v) => v + 4 > step);
  const gap = Math.min(12, Math.max(4, (pw - sum(lw)) / (n - 1)));
  const legend = binNames.value.map((nm, i) => ({ x: pack ? sum(lw.slice(0, i)) + gap * i : LBL + step * i, nm, fill: fillOf(i) }));
  return { LBL, RH, y1, y2, thinY, ribbons, top, bot, thin, note, legend, ph };
}

const desc = computed(() => t(`detail.urls.desc.${before.value}`, { period: lead(props.ps) }));
const foot = computed(() => {
  const c = cp.value;
  const s = tp.value;
  const n = sum(c);
  if (!n) return t("detail.pages.none", { period: props.ps });
  const long = c[2] + c[3];
  const all = long ? tn("detail.urls.footLong", n, { period: props.ps, m: long, p: Math.round((100 * (s[2] + s[3])) / (sum(s) || 1)) }) : tn("detail.urls.foot", n, { period: props.ps });
  const short = t(`detail.urls.short.${before.value}`, { p: Math.round((100 * c[0]) / n), q: Math.round((100 * cr.value[0]) / (sum(cr.value) || 1)) });
  return html(`${all} · ${short}`);
});

function hover(e: MouseEvent, i: number) {
  const b = props.u.bins[i];
  const nc = sum(cp.value) || 1;
  const nt = sum(tp.value) || 1;
  const nr = sum(cr.value) || 1;
  showTip(
    e,
    tip(
      tipTitle(binNames.value[i]),
      tipRow(fillOf(i), t("detail.urls.urls"), `${count(b.count)} · ${Math.round((100 * b.count) / nc)}%`, { strong: true }),
      tipRow(null, t("detail.runs.time"), `${dur(b.secs)} · ${Math.round((100 * b.secs) / nt)}%`),
      tipRow(null, refw.value, `${count(b.refCount)} · ${Math.round((100 * b.refCount) / nr)}%`, { muted: true }),
    ),
  );
}
</script>

<template>
  <DCard :title="t('detail.urls.title')" :desc="desc" :foot="foot" :busy="busy">
    <template #default="{ w, h }">
      <div v-if="!sum(cp)" class="dc-empty">{{ t("detail.pages.none", { period: ps }) }}</div>
      <svg v-else :width="w" :height="h">
        <template v-for="G in [geo(w, h)]" :key="'g'">
          <path v-for="r in G.ribbons" :key="r.d" :d="r.d" :fill="color" :opacity="r.op" />
          <template v-if="G.note">
            <text
              v-for="(ln, j) in G.note.lines"
              :key="j"
              :class="[j === 0 ? 'pk b' : 'ph', 'halo']"
              :x="G.note.x"
              :y="G.note.y - 7 * (G.note.lines.length - 1) + 14 * j + 4"
              text-anchor="middle"
            >{{ ln }}</text>
          </template>
          <text class="ph" x="0" :y="G.thinY + 8">{{ refw }}</text>
          <template v-for="b in G.thin" :key="'t' + b.i">
            <rect v-if="b.show" :x="b.x0" :y="G.thinY + 2" :width="b.w" height="6" :rx="corner(2)" :fill="b.fill" opacity=".55" />
          </template>
          <text class="nm b" x="0" :y="G.y1 + G.RH / 2 + 4">{{ t("detail.urls.row") }}</text>
          <text class="nm b" x="0" :y="G.y2 + G.RH / 2 + 4">{{ t("detail.runs.time") }}</text>
          <template v-for="row in [G.top, G.bot]" :key="row[0].y">
            <g v-for="b in row" :key="b.i">
              <template v-if="b.show">
                <rect :x="b.x0" :y="b.y" :width="b.w" :height="G.RH" :rx="corner(3)" :fill="b.fill" @mousemove="hover($event, b.i)" @mouseleave="hideTip" />
                <text v-if="b.txt" :class="['inl', { dk: b.dk }]" :x="b.x0 + b.w / 2" :y="b.y + G.RH / 2 + 4" text-anchor="middle">{{ b.txt }}</text>
              </template>
            </g>
          </template>
          <g v-for="l in G.legend" :key="l.nm">
            <rect :x="l.x" :y="h - 13" width="9" height="9" :rx="corner(2)" :fill="l.fill" />
            <text class="ax b" :x="l.x + 13" :y="h - 4">{{ l.nm }}</text>
          </g>
        </template>
      </svg>
    </template>
  </DCard>
</template>
