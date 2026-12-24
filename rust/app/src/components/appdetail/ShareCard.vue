<script setup lang="ts">
// i card for non-browsers 占电脑时间 (vA charts_r2.py share_card): its share of all app time per week (12 Monday weeks
// ending in the period's week) or per month (year view); dashed line = median of the used weeks (平时), dot size = its
// time that week, the period's points full colour on a shaded band; weeks without use sit hollow on the baseline.
import { computed } from "vue";
import { t, tn } from "../../i18n";
import { dateRange, dateText } from "../../i18n/fmt";
import type { SharePoint } from "../../lib/api";
import { showTip, tip, tipRow, tipSub, tipTitle } from "../../lib/charts";
import { dur, md, periodShort } from "../../lib/detail";
import type { Sel } from "../../lib/time";
import DCard from "./DCard.vue";
import Plot from "./Plot.vue";
import { dark, median, mix, narrow, tw, type Drill, type FootPart, type Sh } from "./geo";

const props = defineProps<{ sel: Sel; color: string; share: SharePoint[]; /** points are months (trend unit "month") */ monthly: boolean; busy?: boolean }>();
const emit = defineEmits<{ drill: [d: Drill] }>();

const monthly = computed(() => props.monthly);
const unit = computed(() => (monthly.value ? "month" : "week"));
const sh = computed(() => props.share.map((p) => (p.all ? (100 * p.secs) / p.all : 0)));
/** 平时 = the used points BEFORE the period (USUAL_NOTE); none before (e.g. year view) → no 平时 line */
const med = computed(() => {
  const pool = sh.value.filter((x, i) => x > 0 && !props.share[i].inPeriod);
  return pool.length ? median(pool) : null;
});
const cur = computed(() => {
  const on = props.share.filter((p) => p.inPeriod);
  const a = on.reduce((s, p) => s + p.all, 0);
  return a ? (100 * on.reduce((s, p) => s + p.secs, 0)) / a : 0;
});

interface L {
  shapes: Sh[];
  xi: (i: number) => number;
  slot: number;
  GL: number;
}
function layout(w: number, h: number): L {
  const S: Sh[] = [];
  const pts = props.share;
  const n = pts.length;
  const mx = Math.max(5, ...sh.value);
  const stp = [1, 2, 5, 10, 20, 25].find((x) => mx / x <= 4) ?? 25;
  const ymax = Math.ceil(mx / stp) * stp;
  const GL = 32;
  const AXH = 16;
  const RT = 8;
  const top = 14;
  const bot = h - AXH;
  const plotW = w - GL - RT;
  const xi = (i: number) => GL + (plotW * (i + 0.5)) / Math.max(1, n);
  const yv = (v: number) => bot - ((bot - top) * v) / ymax;
  for (let k = 0; k <= Math.round(ymax / stp); k++) {
    const v = k * stp;
    const y = yv(v);
    S.push({ t: "l", x1: GL, x2: GL + plotW, y1: y, y2: y, cls: v === 0 ? "axl" : "hgrid" });
    S.push({ t: "x", x: GL - 5, y: y + 3.5, s: `${v}%`, a: "end", cls: "ax" });
  }
  const on = pts.map((p, i) => (p.inPeriod ? i : -1)).filter((i) => i >= 0);
  if (on.length && on.length < n) {
    const xa = GL + (plotW * on[0]) / n;
    const xb = GL + (plotW * (on[on.length - 1] + 1)) / n;
    S.push({ t: "r", x: xa + 2, y: top - 8, w: xb - xa - 4, h: bot - top + 8, rx: 4, cls: "band" });
  }
  if (med.value != null) {
    const ym = yv(med.value);
    S.push({ t: "l", x1: GL, x2: GL + plotW, y1: ym, y2: ym, cls: "ref" });
    // its name goes where neither the line nor a dot is; without such a place the chip in the header is enough
    const s = t("detail.usualPct", { p: Math.round(med.value) });
    const nw = tw(s, 10);
    const slot = plotW / Math.max(1, n);
    const free = (x: number, y: number) => {
      for (let q = x - 6; q <= x + nw + 6; q += 3) {
        const f = Math.min(n - 1, Math.max(0, (q - GL) / slot - 0.5));
        const i = Math.min(n - 1, Math.floor(f));
        const j = Math.min(n - 1, i + 1);
        const line = yv(sh.value[i] + (sh.value[j] - sh.value[i]) * (f - i));
        if (line > y - 17 && line < y + 8) return false;
      }
      return true;
    };
    const at = [ym - 4, ym + 12].flatMap((y) => pts.map((_, i) => ({ x: GL + 4 + slot * i, y }))).find((p) => p.x + nw < GL + plotW && p.y < bot - 2 && free(p.x, p.y));
    if (at) S.push({ t: "x", ...at, s, cls: "ph halo" });
  }
  if (n) S.push({ t: "p", d: "M" + pts.map((_, i) => `${xi(i).toFixed(1)},${yv(sh.value[i]).toFixed(1)}`).join(" L"), fill: "none", stroke: mix(props.color, 60), sw: 1.6, join: "round" });
  const hmax = Math.max(1, ...pts.map((p) => p.secs));
  const rad = (i: number) => 2.6 + 3.4 * Math.sqrt(pts[i].secs / hmax);
  pts.forEach((p, i) => {
    const x = xi(i);
    const y = yv(sh.value[i]);
    if (sh.value[i] <= 0) {
      S.push({ t: "c", cx: x, cy: y, r: 2.6, fill: "var(--card)", stroke: "var(--subtle-foreground)", sw: 1 });
      return;
    }
    if (p.inPeriod) {
      S.push({ t: "c", cx: x, cy: y, r: rad(i) + 0.8, fill: props.color, stroke: "var(--card)", sw: 1.5 });
      S.push({ t: "x", x, y: y - rad(i) - 6, s: `${Math.round(sh.value[i])}%`, a: "middle", cls: "val halo" });
    } else S.push({ t: "c", cx: x, cy: y, r: rad(i), fill: mix(props.color, dark.value ? 62 : 55) });
  });
  const oth = pts.map((p, i) => (!p.inPeriod && sh.value[i] > 0 ? i : -1)).filter((i) => i >= 0);
  if (oth.length) {
    const i = oth.reduce((a, b) => (sh.value[b] > sh.value[a] ? b : a));
    S.push({ t: "x", x: xi(i), y: yv(sh.value[i]) - rad(i) - 5, s: `${Math.round(sh.value[i])}%`, a: "middle", cls: "ph halo" });
  }
  // every second one and the period; those of the period first where they would lie on each other
  const labs = pts.map((p, i) => ({ i, b: p.inPeriod, s: monthly.value ? dateText("date.m", p.from) : md(p.from) }));
  const put: { x: number; w: number }[] = [];
  for (const l of n <= 12 ? [...labs.filter((l) => l.b).reverse(), ...labs.filter((l) => !l.b && l.i % 2 === (n - 1) % 2)] : []) {
    const at = { x: xi(l.i), w: tw(l.s, 10) };
    if (put.some((o) => Math.abs(o.x - at.x) < (o.w + at.w) / 2 + 2)) continue;
    put.push(at);
    S.push({ t: "x", x: at.x, y: bot + 12, s: l.s, a: "middle", cls: "ax" + (l.b ? " b" : "") });
  }
  return { shapes: S, xi, slot: plotW / Math.max(1, n), GL };
}

const foot = computed<FootPart[]>(() => {
  const v = sh.value;
  if (!v.length) return [];
  const k = Math.min(4, v.length);
  const a4 = v.slice(0, k).reduce((a, b) => a + b, 0) / k;
  const b4 = v.slice(-k).reduce((a, b) => a + b, 0) / k;
  let trend = t(b4 > a4 * 1.4 + 1 ? "detail.share.up" : b4 < a4 / 1.4 - 1 ? "detail.share.down" : "detail.share.steady");
  let zero = v.filter((x) => x <= 0).length;
  if (zero >= 3 && a4 <= 0.5) {
    trend = t(`detail.share.back.${unit.value}`, { n: zero });
    zero = 0;
  }
  const out: FootPart[] = [tn(`detail.share.foot.${unit.value}`, k, { p: Math.round(b4), q: Math.round(a4) }) + " · ", { b: trend }];
  if (zero) out.push(` · ${tn(`detail.share.off.${unit.value}`, zero)}`);
  return out;
});
const desc = computed(() => (narrow.value ? t(`detail.share.short.${unit.value}`) : t(`detail.share.desc.${unit.value}`, { period: periodShort(props.sel) })));

function idxAt(L: L, x: number) {
  const i = Math.floor((x - L.GL) / L.slot);
  return i >= 0 && i < props.share.length ? i : -1;
}
function onMove(L: L, x: number, _y: number, ev: MouseEvent) {
  const i = idxAt(L, x);
  if (i < 0) return;
  const p = props.share[i];
  showTip(
    ev,
    tip(
      tipTitle(monthly.value ? dateText("date.ymSp", p.from) : t("period.weekRange", { range: dateRange(p.from, p.to, "days") })),
      tipRow(props.color, t("detail.share.title"), `${Math.round(sh.value[i])}%`, { strong: true }),
      tipRow(null, t("detail.share.it"), dur(p.secs)),
      tipRow(null, t("detail.share.all"), dur(p.all), { muted: true }),
      tipSub(t(`detail.click.${unit.value}`)),
    ),
  );
}
function onTap(L: L, x: number) {
  const i = idxAt(L, x);
  if (i < 0) return;
  emit("drill", { period: monthly.value ? "month" : "week", date: props.share[i].from });
}
</script>

<template>
  <DCard :desc="desc" :foot="foot" :busy="busy">
    <template #title>
      <span>{{ t("detail.share.title") }}</span>
      <span class="hero">{{ Math.round(cur) }}%</span>
      <span v-if="med != null && !(narrow && $slots.tools)" class="chip" :class="{ up: cur > med * 1.3 }">{{ t("detail.usualPct", { p: Math.round(med) }) }}</span>
    </template>
    <template v-if="$slots.tools" #tools><slot name="tools" /></template>
    <template #default="{ w, h }">
      <template v-for="L in [layout(w, h)]" :key="'l'">
        <Plot :w="w" :h="h" :shapes="L.shapes" pointer @move="(x, y, ev) => onMove(L, x, y, ev)" @tap="(x) => onTap(L, x)" />
      </template>
    </template>
  </DCard>
</template>
