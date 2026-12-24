<script setup lang="ts">
// 近 13 个月，各类占多少 (design 16 §5, mock cat_rd2/combo p2.trend). 100 % stacked area, straight segments, 13 months
// ending at the period's end month (fixed: not tied to the period length). Layers bottom-up: categories with ≥ 5 %
// (most first, colour at 74 %) → `其余 N 类` (ink 34 %) → 未分类 on top (solid light grey + a 7 px hatched strip along its
// lower edge + a 1 px line). Layer names at their thickest month; the right end says `12 月 / 42%` (= classified share).
// Markers above (≤ 3 rows, never overlapping): new big uncategorised items (icon + `Codex 3/5`, a line down to the
// 未分类 edge + dot) and the stopped category (dashed full-height line + `AI 类 6/14 后没再用`).
import { computed, ref } from "vue";
import { t as tx, tn } from "../../i18n";
import { dateText } from "../../i18n/fmt";
import {
  catInfos,
  catNameWord,
  knownCats,
  shareLayers,
  trendFoot,
  trendMarks,
  trendWindow,
  type CatPage,
  type CatalogKind,
  type ShareMonth,
} from "../../lib/categories";
import { shortName } from "../../lib/catalog";
import { tip, tipRow, tipTitle } from "../../lib/charts";
import { parseYmd, type Sel } from "../../lib/time";
import type { Sh } from "../appdetail/geo";
import CatCard from "./CatCard.vue";
import CatPlot, { type PlotHit, type PlotIcon } from "./CatPlot.vue";
import { HATCH, INK, catCol, dark, dur, md, mix, tipNote, tw } from "./draw";

const props = defineProps<{ kind: CatalogKind; sel: Sel; months: ShareMonth[] | null; page: CatPage | null }>();
const emit = defineEmits<{ openCat: [id: number]; openItem: [id: number] }>();

const infos = computed(() => new Map(catInfos(props.kind).map((c) => [c.id, c])));
const catName = (id: number) => infos.value.get(id)?.name ?? tx("cat.uncategorized");
const win = computed(() => trendWindow(props.sel));

const UNC_FILL = "var(--cat-unc-fill)";
const UNC_EDGE = "var(--chart-uncategorized)";

interface Out {
  S: Sh[];
  I: PlotIcon[];
  H: PlotHit[];
  foot: string;
}
function layout(pw: number, ph: number): Out {
  const o: Out = { S: [], I: [], H: [], foot: "" };
  const M = props.months;
  if (!M || M.length < 2 || pw <= 0) return o;
  const n = M.length;
  const known = knownCats(props.kind);
  const { keys, rest } = shareLayers(M);
  const order: (number | "rest")[] = [...keys, "rest", 0];
  const layerName = (k: number | "rest") => (k === "rest" ? tn("cats.otherCats", rest.length) : catName(k));
  const share = M.map((m) => {
    const t = m.total || 1;
    const row = new Map<number | "rest", number>();
    for (const k of keys) row.set(k, (m.by.get(k) ?? 0) / t);
    row.set("rest", rest.reduce((s, k) => s + (m.by.get(k) ?? 0), 0) / t);
    row.set(0, m.total ? (m.by.get(0) ?? 0) / t : 0);
    return row;
  });
  const GL = 30;
  const GR = 48;
  const AXB = 18;
  const plotW = pw - GL - GR;
  const xm = (i: number) => GL + (plotW * i) / (n - 1);
  const m0 = parseYmd(M[0].month + "-01");
  const xd = (day: string) => {
    const d = parseYmd(day);
    const i = (d.getFullYear() - m0.getFullYear()) * 12 + d.getMonth() - m0.getMonth();
    const dim = new Date(d.getFullYear(), d.getMonth() + 1, 0).getDate();
    const f = i + (d.getDate() - 0.5) / dim - 0.5;
    return { x: GL + (plotW * Math.max(0, Math.min(n - 1, f))) / (n - 1), f };
  };
  // ---- markers
  const tl = props.page?.timeline;
  const take = plotW > 520 ? 3 : 2;
  const mk = tl ? trendMarks(props.kind, tl, win.value, take) : { items: [], stop: null };
  /** `short`: all it says when there is no room for `lab`. */
  interface Lab { x: number; f: number; w: number; lab: string; short: string; kind: "new" | "stop"; id: number; icon: string; name: string; lx?: number; r?: number }
  const labs: Lab[] = [];
  for (const it of mk.items) {
    const { x, f } = xd(it.first);
    const nm = shortName(it.name);
    const lab = `${nm.length > 14 ? nm.slice(0, 13) + "…" : nm} ${md(it.first)}`;
    const icon = props.page?.items.find((q) => q.id === it.ids[0])?.iconFile ?? "";
    labs.push({ x, f, w: tw(lab, 10) + 18, lab, short: md(it.first), kind: "new", id: it.ids[0], icon, name: it.name });
  }
  if (mk.stop && known.has(mk.stop.id)) {
    const { x, f } = xd(mk.stop.last);
    const lab = tx("cats.trend.stopped", { name: catNameWord(catName(mk.stop.id)), date: md(mk.stop.last) });
    labs.push({ x, f, w: tw(lab, 10) + 6, lab, short: lab, kind: "stop", id: mk.stop.id, icon: "", name: catName(mk.stop.id) });
  }
  const placed: Lab[] = [];
  const ok = (lx: number, w: number, r: number, x: number) => {
    for (const P of placed) {
      if (P.r === r && !(lx + w + 6 < P.lx! || lx > P.lx! + P.w + 6)) return false;
      if (P.r! < r && lx - 3 <= P.x && P.x <= lx + w + 3) return false;
      if (r < P.r! && P.lx! - 3 <= x && x <= P.lx! + P.w + 3) return false;
    }
    return true;
  };
  const place = (L: Lab) => {
    const cands = L.kind === "new" ? [L.x - 6, L.x - L.w + 6] : [L.x + 4, L.x - L.w - 4];
    if (L.kind === "new") for (const P of placed) for (const c of [P.x + 4, P.x - L.w - 4]) if (c >= L.x - L.w + 6 && c <= L.x - 6) cands.push(c);
    for (let r = 0; r < 3; r++)
      for (const c0 of cands) {
        const lx = Math.min(Math.max(c0, GL - 8), GL + plotW + GR - L.w);
        if (ok(lx, L.w, r, L.x)) {
          L.lx = lx;
          L.r = r;
          placed.push(L);
          return true;
        }
      }
    return false;
  };
  for (const L of [...labs].sort((a, b) => (a.kind !== "stop" ? 1 : 0) - (b.kind !== "stop" ? 1 : 0) || a.x - b.x)) {
    if (place(L) || L.kind !== "new") continue;
    L.lab = L.short;
    L.w = tw(L.lab, 10) + 18;
    place(L);
  }
  const NR = 1 + Math.max(0, ...placed.map((P) => P.r!));
  const TOPM = 8 + 15 * NR;
  const plotH = ph - AXB - TOPM;
  const yv = (f: number) => TOPM + plotH * (1 - f);
  // ---- layers
  let cum = Array(n).fill(0) as number[];
  const bands = new Map<number | "rest", { lo: number[]; hi: number[] }>();
  for (const k of order) {
    const lo = cum.slice();
    const hi = cum.map((c, i) => c + (share[i].get(k) ?? 0));
    if (Math.max(...hi.map((h, i) => h - lo[i])) > 0) {
      const pts = [...hi.map((h, i) => [xm(i), yv(h)]), ...lo.map((l, i) => [xm(i), yv(l)]).reverse()];
      const d = "M" + pts.map(([x, y]) => `${x.toFixed(1)},${y.toFixed(1)}`).join(" L") + " Z";
      const fill = k === 0 ? UNC_FILL : k === "rest" ? mix(INK, 34) : mix(catCol(infos.value.get(k)?.color ?? INK), 74);
      o.S.push({ t: "p", d, fill, stroke: "var(--card)", sw: 1.5, join: "round" });
      o.H.push({
        t: "p", key: `L${k}`, d,
        tip: () => tip(tipTitle(layerName(k)), ...M.slice(-4).map((m, j) => tipRow(null, dateText("date.mSp", m.month), `${Math.round(100 * (share[n - 4 + j]?.get(k) ?? 0))}% · ${dur((k === "rest" ? rest.reduce((s, q) => s + (m.by.get(q) ?? 0), 0) : (m.by.get(k as number) ?? 0)))}`))),
        click: typeof k === "number" ? () => emit("openCat", k) : undefined,
      });
    }
    bands.set(k, { lo, hi });
    cum = hi;
  }
  const lo0 = bands.get(0)!.lo;
  // 未分类: a hatched strip along its lower edge + the edge line
  const strip = [...lo0.map((l, i) => [xm(i), yv(l) - 1]), ...lo0.map((l, i) => [xm(i), Math.max(TOPM, yv(l) - 7)]).reverse()];
  o.S.push({ t: "p", d: "M" + strip.map(([x, y]) => `${x.toFixed(1)},${y.toFixed(1)}`).join(" L") + " Z", fill: HATCH });
  o.S.push({ t: "p", d: "M" + lo0.map((l, i) => `${xm(i).toFixed(1)},${yv(l).toFixed(1)}`).join(" L"), fill: "none", stroke: UNC_EDGE, sw: 1 });
  for (const f of [0, 0.5, 1]) o.S.push({ t: "x", x: GL - 5, y: yv(f) + 3.5, s: `${Math.round(f * 100)}%`, a: "end", cls: "ax" });
  const stepm = plotW / n > 34 ? 1 : 2;
  M.forEach((m, i) => {
    const mm = +m.month.slice(5);
    if ((n - 1 - i) % stepm !== 0) return;
    o.S.push({ t: "x", x: xm(i), y: ph - 4, s: dateText(mm !== 1 ? "date.m" : "date.yShort", m.month), a: "middle", cls: i === n - 1 ? "ax b" : "ax" });
  });
  // layer names at the thickest month, or at the next one where no other name is; the thickest layers first
  const named: { x: number; y: number; w: number }[] = [];
  const thick = (k: number | "rest", i: number) => bands.get(k)!.hi[i] - bands.get(k)!.lo[i];
  const inner = M.map((_, i) => i).slice(1, Math.max(2, n - 1));
  const top = new Map(order.map((k) => [k, Math.max(...inner.map((i) => thick(k, i)))]));
  for (const k of [...order].sort((a, b) => top.get(b)! - top.get(a)!)) {
    const b = bands.get(k)!;
    const name = layerName(k);
    const nw = tw(name, 11);
    if (nw >= (0.9 * plotW) / 3) continue;
    for (const i of [...inner].sort((p, q) => thick(k, q) - thick(k, p) || p - q)) {
      if (thick(k, i) * plotH < 15) break;
      const at = { x: Math.min(Math.max(xm(i), GL + nw / 2 + 2), GL + plotW - nw / 2 - 2), y: yv((b.lo[i] + b.hi[i]) / 2) + 4, w: nw };
      if (named.some((q) => Math.abs(q.y - at.y) < 13 && Math.abs(q.x - at.x) < (q.w + nw) / 2 + 4)) continue;
      named.push(at);
      o.S.push({ t: "x", x: at.x, y: at.y, s: name, a: "middle", cls: k === 0 ? "bl m" : "bl halo2" });
      break;
    }
  }
  // right end: classified share of the last month
  const yl = yv(lo0[n - 1]);
  o.S.push({ t: "l", x1: GL + plotW, x2: GL + plotW + 5, y1: yl, y2: yl, stroke: "var(--foreground)", sw: 1 });
  o.S.push({ t: "x", x: GL + plotW + 8, y: yl - 2, s: dateText("date.mSp", M[n - 1].month), cls: "ph" });
  o.S.push({ t: "x", x: GL + plotW + 8, y: yl + 11, s: `${Math.round(lo0[n - 1] * 100)}%`, cls: "val" });
  // markers
  for (const L of placed) {
    const ly = 4 + 15 * L.r!;
    const i0 = Math.max(0, Math.min(n - 1, Math.floor(L.f)));
    const i1 = Math.min(n - 1, i0 + 1);
    const t = Math.min(1, Math.max(0, L.f - i0));
    if (L.kind === "new") {
      const yb = yv(lo0[i0] * (1 - t) + lo0[i1] * t);
      o.S.push({ t: "l", x1: L.x, x2: L.x, y1: ly + 13, y2: yb, cls: "mk" });
      o.S.push({ t: "c", cx: L.x, cy: yb, r: 2.6, fill: "var(--foreground)", stroke: "var(--card)", sw: 1 });
      o.I.push({ key: `m${L.id}`, x: L.lx!, y: ly, size: 13, kind: props.kind, file: L.icon, name: L.name });
      o.S.push({ t: "x", x: L.lx! + 16, y: ly + 10, s: L.lab, cls: "ph" });
      o.H.push({ t: "r", key: `mh${L.id}`, x: L.lx!, y: ly, w: L.w, h: 14, tip: () => tip(tipTitle(tx("cats.trend.since", { name: L.name })), tipNote(tx("cats.trend.unc"), "color:var(--muted-foreground)")), click: () => emit("openItem", L.id) });
    } else {
      o.S.push({ t: "l", x1: L.x, x2: L.x, y1: ly + 13, y2: TOPM + plotH, cls: "mk2" });
      o.S.push({ t: "x", x: L.lx!, y: ly + 10, s: L.lab, cls: "ph i" });
      o.H.push({ t: "r", key: `sh${L.id}`, x: L.lx!, y: ly, w: L.w, h: 14, tip: () => tipTitle(L.lab), click: () => emit("openCat", L.id) });
    }
  }
  // foot
  const tf = trendFoot(M, keys, catName);
  const full = tx("cats.trend.foot", { text: tf.lead, a: tf.covered[0], b: tf.covered[1] });
  o.foot = tw(full, 11.5) <= pw ? full : tf.lead;
  return o;
}
const size = ref({ w: 0, h: 0 });
const L = computed(() => {
  void dark.value;
  return layout(size.value.w, size.value.h);
});
const desc = computed(() => tx(props.sel.period === "year" || props.sel.period === "custom" ? "cats.trend.desc.fixed" : "cats.trend.desc"));
</script>

<template>
  <CatCard :title="tx('cats.trend.title')" :desc="desc" @size="(w, h) => (size = { w, h })">
    <template #default="{ w, h }">
      <CatPlot :w="w" :h="h" :shapes="L.S" :icons="L.I" :hits="L.H" />
    </template>
    <template #foot><span class="fl" :title="L.foot">{{ L.foot }}</span></template>
  </CatCard>
</template>
