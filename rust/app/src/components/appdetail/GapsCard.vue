<script setup lang="ts">
// 少用应用 f card 隔几天用一次 (vA charts_r2.py intervals): every gap between two used days as one thin line on a log
// day axis (第二天 · 2–3 天 · 4–7 天 · 8–30 天 · 一个月以上 zones with counts), the period's gaps in ink; a dashed arm
// marks "现在已经 88 天没用" when it has been idle for 2+ days.
import { computed } from "vue";
import { t, tn } from "../../i18n";
import { showTip, tip, tipRow, tipSub, tipTitle } from "../../lib/charts";
import { periodShort, ymdShort } from "../../lib/detail";
import { rangeOf, today, ymd, type Sel } from "../../lib/time";
import DCard from "./DCard.vue";
import Plot from "./Plot.vue";
import { daysBetween, dark, plusDays, rng, say, tw, type FootPart, type Sh } from "./geo";

const props = defineProps<{ sel: Sel; color: string; day0: string; daily: number[]; busy?: boolean }>();
/** [id of the name, from, to] in days */
const BN: [1 | 2 | 3 | 4 | 5, number, number][] = [
  [1, 1, 1],
  [2, 2, 3],
  [3, 4, 7],
  [4, 8, 30],
  [5, 31, 99999],
];
const zone = (id: (typeof BN)[number][0]) => t(`detail.gaps.zone.${id}`);
/** [day of the second use, gap in days] */
const iv = computed<[string, number][]>(() => {
  const used: string[] = [];
  props.daily.forEach((v, i) => v > 0 && used.push(plusDays(props.day0, i)));
  const out: [string, number][] = [];
  for (let i = 1; i < used.length; i++) out.push([used[i], daysBetween(used[i - 1], used[i])]);
  return out;
});
const lastUsed = computed(() => {
  for (let i = props.daily.length - 1; i >= 0; i--) if (props.daily[i] > 0) return plusDays(props.day0, i);
  return null;
});
const curGap = computed(() => (lastUsed.value ? daysBetween(lastUsed.value, ymd(today())) : 0));
const per = computed(() => {
  const r = rangeOf(props.sel.period, props.sel.anchor, props.sel.end);
  return { a: ymd(r.start), b: ymd(r.end) };
});
const bins = computed(() => {
  const ca = [0, 0, 0, 0, 0];
  for (const [, n] of iv.value) ca[BN.findIndex(([, a, b]) => n >= a && n <= b)]++;
  return ca;
});

interface L {
  shapes: Sh[];
  xl: (d: number) => number;
  GL: number;
  plotW: number;
  xmax: number;
}
function layout(w: number, h: number): L {
  const S: Sh[] = [];
  const maxGap = Math.max(30, curGap.value, ...iv.value.map(([, n]) => n));
  const xmax = maxGap * 1.25;
  const GL = 6;
  const RT = 10;
  const plotW = w - GL - RT;
  const lo = Math.log(0.55);
  const xl = (d: number) => GL + (plotW * (Math.log(d) - lo)) / (Math.log(xmax) - lo);
  const top = 22;
  const AXH = 16;
  const bot = h - AXH - 34;
  const nn = Math.max(1, iv.value.length);
  BN.forEach(([id, a, b], i) => {
    const x0 = xl(a - 0.5);
    if (x0 >= GL + plotW) return;
    const x1 = Math.min(xl(Math.min(b + 0.5, xmax)), GL + plotW);
    if (i) S.push({ t: "l", x1: x0, x2: x0, y1: top - 16, y2: bot + 4, cls: "vgrid2" });
    if (tw(zone(id), 10) <= x1 - x0 + 8) S.push({ t: "x", x: (x0 + x1) / 2, y: top - 6, s: zone(id), a: "middle", cls: "ax b" });
    const c = bins.value[i];
    if (c) {
      // full label when the zone is wide enough, else just the count
      const count = tn("common.nTimes", c);
      const full = `${count} · ${Math.round((100 * c) / nn)}%`;
      const s = tw(full, 10.5) <= x1 - x0 - 4 ? full : tw(count, 10.5) <= x1 - x0 - 2 ? count : "";
      if (s) S.push({ t: "x", x: (x0 + x1) / 2, y: bot + 16, s, a: "middle", cls: "val" });
    }
  });
  const rnd = rng(7);
  const inP = (d: string) => d >= per.value.a && d <= per.value.b;
  const jit = iv.value.map(() => rnd());
  iv.value.forEach(([d, n], i) => {
    if (inP(d)) return;
    const x = xl(n + (jit[i] - 0.5) * 0.9);
    S.push({ t: "l", x1: x, x2: x, y1: top + 4, y2: bot, stroke: props.color, sw: 1, op: dark.value ? 0.38 : 0.28 });
  });
  iv.value.forEach(([d, n], i) => {
    if (!inP(d)) return;
    const x = xl(n + (jit[i] - 0.5) * 0.6);
    S.push({ t: "l", x1: x, x2: x, y1: top, y2: bot, stroke: "var(--foreground)", sw: 1.6 });
  });
  S.push({ t: "l", x1: GL, x2: GL + plotW, y1: bot, y2: bot, cls: "axl" });
  if (curGap.value >= 2) {
    const xa = xl(curGap.value);
    const ya = bot + 26;
    S.push({ t: "l", x1: GL, x2: xa, y1: ya, y2: ya, stroke: props.color, sw: 1.4, dash: "4 3" });
    S.push({ t: "l", x1: xa, x2: xa, y1: top, y2: ya, stroke: props.color, sw: 1.4, dash: "4 3" });
    S.push({ t: "c", cx: xa, cy: ya, r: 3.5, fill: props.color });
    S.push({ t: "x", x: xa - 8, y: ya - 5, s: t("detail.gaps.now.app", { n: curGap.value }), a: "end", cls: "pk b halo", fill: props.color });
  }
  for (const d of [1, 2, 3, 7, 14, 30, 90, 180, 365]) if (d < xmax / 1.1) S.push({ t: "x", x: xl(d), y: h - 3, s: d < 365 ? t("detail.gaps.tick", { n: d }) : t("detail.gaps.tickYear"), a: "middle", cls: "ax" });
  return { shapes: S, xl, GL, plotW, xmax };
}

const foot = computed<FootPart[]>(() => {
  const n = iv.value.length;
  if (!n) return [t("detail.gaps.once.app")];
  const mx = Math.max(...iv.value.map(([, x]) => x));
  const out: FootPart[] = [];
  if (curGap.value >= 2) out.push(...say(t(curGap.value > mx ? "detail.gaps.idleMax.app" : "detail.gaps.idle.app", { n: curGap.value })), " · ");
  out.push(tn("detail.gaps.foot.app", n, { m: bins.value[0], days: tn("common.nDays", mx - 1) }));
  return out;
});

function onMove(L: L, x: number, _y: number, ev: MouseEvent) {
  const lo = Math.log(0.55);
  const d = Math.exp(((x - L.GL) / L.plotW) * (Math.log(L.xmax) - lo) + lo);
  const i = BN.findIndex(([, a, b]) => d >= a - 0.5 && d < b + 0.5);
  if (i < 0) return;
  const inZone = iv.value.filter(([, n]) => n >= BN[i][1] && n <= BN[i][2]);
  const pz = inZone.filter(([dd]) => dd >= per.value.a && dd <= per.value.b).length;
  const last = inZone[inZone.length - 1];
  showTip(
    ev,
    tip(
      tipTitle(t("detail.gaps.tip.app", { gap: zone(BN[i][0]) })),
      tipRow(props.color, t("detail.allRecords"), tn("common.nTimes", inZone.length), { strong: true }),
      tipRow(null, periodShort(props.sel), pz ? tn("common.nTimes", pz) : t("detail.none"), { muted: true }),
      !!last && tipSub(tn("detail.gaps.last", last[1], { date: ymdShort(last[0]) })),
    ),
  );
}
</script>

<template>
  <DCard :desc="t('detail.gaps.desc.app', { period: periodShort(sel) })" :foot="foot" :busy="busy">
    <template #title><span>{{ t("detail.gaps.title.app") }}</span></template>
    <template #default="{ w, h }">
      <template v-for="L in [layout(w, h)]" :key="'l'">
        <Plot :w="w" :h="h" :shapes="L.shapes" @move="(x, y, ev) => onMove(L, x, y, ev)" />
      </template>
    </template>
  </DCard>
</template>
