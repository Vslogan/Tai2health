<script setup lang="ts">
// 成员页中下 · 两年里每月是谁在用 (design 16 §8.4, mock p3.py members_cards kcard): 24 monthly stacked columns, one layer
// per member row (its icon colour; black/white icons → --chart-ink), y step 20 / 30 / 50 h, the highest month labelled
// `99h`, x labels every 3 months (January = year). Legend = the top 6 members (icon 13 + short name). Foot: best month ·
// biggest member over the two years · last 3 full months vs the 3 before.
import { computed } from "vue";
import { t as tx, tn } from "../../i18n";
import { dateText } from "../../i18n/fmt";
import type { CatalogKind } from "../../lib/api";
import { monthStep } from "../../lib/categories";
import { itemColor } from "../../lib/iconColor";
import { showTip, tip, tipRow, tipTitle } from "../../lib/charts";
import { durShort } from "../../lib/catalog";
import DCard from "../appdetail/DCard.vue";
import Plot from "../appdetail/Plot.vue";
import { tw, type FootPart, type IconAt, type Sh } from "../appdetail/geo";

export interface StackRow { key: string; id: number; name: string; short: string; iconFile: string; months: number[] }

const props = defineProps<{
  /** "yyyy-MM" × 24, oldest first. */
  months: string[];
  rows: StackRow[];
  kind: CatalogKind;
  busy?: boolean;
}>();
const emit = defineEmits<{ month: [m: string] }>();

const mem = computed(() =>
  props.rows
    .map((r, i) => ({ ...r, sum: r.months.reduce((a, b) => a + b, 0), color: itemColor(r.iconFile, null, i, r.name) }))
    .filter((r) => r.sum >= 60)
    .sort((a, b) => b.sum - a.sum),
);
const tots = computed(() => props.months.map((_, i) => mem.value.reduce((s, r) => s + (r.months[i] ?? 0), 0)));
const peakI = computed(() => tots.value.reduce((b, v, i) => (v > tots.value[b] ? i : b), 0));
const ym = (m: string) => dateText("date.ymNum", m);
const hrs = (s: number) => `${Math.round(s / 3600)}h`;

interface L { shapes: Sh[]; icons: IconAt[]; GL: number; bw: number; LEGH: number }
function layout(w: number, h: number): L {
  const S: Sh[] = [];
  const I: IconAt[] = [];
  const n = props.months.length;
  const GL = 32;
  const AXH = 16;
  const LEGH = 25;
  const plotW = w - GL - 4;
  const plotH = h - AXH - LEGH;
  const ymax = Math.max(...tots.value, 1);
  const stp = monthStep(ymax);
  const ytop = Math.max(stp, Math.ceil(ymax / stp) * stp);
  const bw = plotW / Math.max(1, n);
  const yv = (v: number) => LEGH + plotH - (plotH * v) / ytop;
  for (let t = 0; t <= ytop + 1; t += stp) {
    S.push({ t: "l", x1: GL, x2: GL + plotW, y1: yv(t), y2: yv(t), cls: t ? "hgrid" : "axl" });
    S.push({ t: "x", x: GL - 5, y: yv(t) + 3.5, s: t ? `${Math.round(t / 3600)}h` : "0", a: "end", cls: "ax" });
  }
  const gap = bw >= 14 ? 2 : 1;
  for (let i = 0; i < n; i++) {
    let y0 = yv(0);
    const x = GL + i * bw + gap;
    for (const r of mem.value) {
      const v = r.months[i] ?? 0;
      if (v <= 0) continue;
      const hh = (plotH * v) / ytop;
      if (hh < 0.4) continue;
      S.push({ t: "r", x, y: y0 - hh, w: Math.max(1, bw - 2 * gap), h: hh, fill: r.color });
      y0 -= hh;
    }
    const m = props.months[i];
    if (i % 3 === 0 || i === n - 1) {
      const jan = m.endsWith("-01");
      S.push({ t: "x", x: GL + i * bw + bw / 2, y: h - 3, s: jan ? m.slice(0, 4) : dateText("date.m", m), a: "middle", cls: "ax" + (i === n - 1 ? " b" : "") });
    }
  }
  if (tots.value[peakI.value] > 0)
    S.push({ t: "x", x: GL + peakI.value * bw + bw / 2, y: yv(tots.value[peakI.value]) - 4, s: hrs(tots.value[peakI.value]), a: "middle", cls: "val halo" });
  // legend: top 6
  let lx = GL;
  for (const r of mem.value.slice(0, 6)) {
    const wd = 16 + tw(r.short, 10.5) + 12;
    if (lx + wd > w) break;
    I.push({ key: `lg${r.key}`, x: lx, y: 4, size: 13, file: r.iconFile, name: r.name, round: false });
    S.push({ t: "x", x: lx + 16, y: 14.5, s: r.short, cls: "lg" });
    lx += wd;
  }
  return { shapes: S, icons: I, GL, bw, LEGH };
}

function idx(L: L, x: number) {
  const i = Math.floor((x - L.GL) / L.bw);
  return i >= 0 && i < props.months.length ? i : -1;
}
function onMove(L: L, x: number, y: number, ev: MouseEvent) {
  const i = idx(L, x);
  if (i < 0 || y < L.LEGH - 4) return;
  const top = mem.value.filter((r) => (r.months[i] ?? 0) > 0).sort((a, b) => b.months[i] - a.months[i]);
  showTip(
    ev,
    tip(
      tipTitle(`${ym(props.months[i])} · ${durShort(tots.value[i])}`),
      ...top.slice(0, 6).map((r) => tipRow(null, r.short, durShort(r.months[i]), { icon: r.iconFile, iconName: r.name })),
      ...(top.length > 6 ? [tipRow(null, tn("cats.otherItems", top.length - 6), durShort(top.slice(6).reduce((s, r) => s + r.months[i], 0)), { muted: true })] : []),
    ),
  );
}
function onTap(L: L, x: number) {
  const i = idx(L, x);
  if (i >= 0) emit("month", props.months[i]);
}

const foot = computed<FootPart[]>(() => {
  const t = tots.value;
  const n = t.length;
  if (!mem.value.length) return [tx("members.months.none")];
  const out: FootPart[] = [tx("members.months.top", { month: ym(props.months[peakI.value]), dur: hrs(t[peakI.value]), name: mem.value[0].short, total: hrs(mem.value[0].sum) })];
  if (n >= 7) {
    const l3 = (t[n - 2] + t[n - 3] + t[n - 4]) / 3;
    const p3 = (t[n - 5] + t[n - 6] + t[n - 7]) / 3;
    out.push(` · ${tx(`members.months.${l3 > p3 * 1.1 ? "more" : l3 < p3 * 0.9 ? "less" : "same"}`, { dur: hrs(l3) })}`);
  }
  return out;
});
</script>

<template>
  <DCard :desc="tx(`members.months.desc.${kind}`)" :foot="foot" :busy="busy">
    <template #title><span>{{ tx("members.months.title") }}</span></template>
    <template #default="{ w, h }">
      <Plot
        :w="w"
        :h="h"
        :shapes="layout(w, h).shapes"
        :icons="layout(w, h).icons"
        pointer
        @move="(x, y, ev) => onMove(layout(w, h), x, y, ev)"
        @tap="(x) => onTap(layout(w, h), x)"
      />
    </template>
  </DCard>
</template>

<style scoped>
:deep(.lg) {
  font-size: 10.5px;
  fill: var(--muted-foreground);
}
</style>
