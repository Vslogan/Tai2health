<script setup lang="ts">
// 分类大事记 (design 16 §6, owner "直接做19"; mock cat_rd2/cands/s6_events_timeline/chart.py). A vertical timeline of
// detected events (lib/categories detectEvents / selectEvents), newest on top: date column (the year only where it
// changes) · a thin axis with a node in the category colour (filled = something started, ring = something stopped) ·
// ONE mark (category emoji, or the item's icon) + headline + one muted context line · on the right a mini month-bar
// strip of that category / item from the first record on, the event's month solid. Not tied to the page period.
// Click: a category event → members page; an item event → its detail page on that month.
import { computed, ref } from "vue";
import { t } from "../../i18n";
import { dateText } from "../../i18n/fmt";
import T from "../../i18n/T";
import { catInfos, catNameWord, detectEvents, eventRows, eventsFoot, selectEvents, type CatEvent, type CatPage, type CatalogKind } from "../../lib/categories";
import { shortName } from "../../lib/catalog";
import { tip, tipSub, tipTitle } from "../../lib/charts";
import type { Sh } from "../appdetail/geo";
import CatCard from "./CatCard.vue";
import CatPlot, { type PlotHit, type PlotIcon } from "./CatPlot.vue";
import { catCol, clip, dark, hf, md, mix, tipNote, type FootText } from "./draw";

const props = defineProps<{ kind: CatalogKind; page: CatPage | null }>();
const emit = defineEmits<{ openCat: [id: number]; openItem: [p: { id: number; month: string }] }>();

const infos = computed(() => new Map(catInfos(props.kind).map((c) => [c.id, c])));
const catName = (id: number) => infos.value.get(id)?.name ?? t("cat.uncategorized");
const nameOf = (id: number) => props.page?.items.find((i) => i.id === id)?.name ?? "";
const iconOf = (id: number) => props.page?.items.find((i) => i.id === id)?.iconFile ?? "";
const tl = computed(() => props.page?.timeline ?? null);
const events = computed<CatEvent[]>(() => (tl.value ? detectEvents(props.kind, tl.value, catName, nameOf) : []));

const monthAt = (month0: string, i: number) => {
  const d = new Date(+month0.slice(0, 4), +month0.slice(5, 7) - 1 + i, 1);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}`;
};
const monthIdx = (month0: string, m: string) => (+m.slice(0, 4) - +month0.slice(0, 4)) * 12 + (+m.slice(5, 7) - +month0.slice(5, 7));

interface Out {
  S: Sh[];
  I: PlotIcon[];
  H: PlotHit[];
}
function layout(bw: number, bh: number): Out {
  const o: Out = { S: [], I: [], H: [] };
  const line = tl.value;
  if (!line?.first || bw <= 0) return o;
  const AXIS_H = 14;
  const small = bw < 400;
  const evs = selectEvents(events.value, eventRows(bh));
  const n = evs.length;
  if (!n) {
    o.S.push({ t: "x", x: bw / 2, y: bh / 2, s: t("cats.events.none"), a: "middle", cls: "ph" });
    return o;
  }
  // few events stay together at the top
  const RH = Math.min(84, (bh - AXIS_H) / n);
  const first = line.first.slice(0, 7);
  const last = line.last.slice(0, 7);
  const nm = Math.max(1, monthIdx(first, last) + 1);
  const MS = Array.from({ length: nm }, (_, i) => monthAt(first, i));
  const DX = 34;
  const AX = 44;
  const TX = 56;
  const MW = small ? 64 : Math.min(220, Math.max(104, Math.round(bw * 0.24)));
  const MX = bw - MW;
  const bwid = MW / MS.length;
  o.S.push({ t: "l", x1: AX, x2: AX, y1: RH / 2, y2: (n - 0.5) * RH, stroke: "var(--border)", sw: 1.5 });
  let yshown = "";
  evs.forEach((e, i) => {
    const top = i * RH;
    const cy = top + RH / 2;
    if (i) o.S.push({ t: "l", x1: TX, x2: bw, y1: top, y2: top, cls: "hgrid" });
    const y = e.date.slice(0, 4);
    const dl = e.kind.startsWith("cat") ? md(e.date) : dateText("date.mSp", e.month);
    if (y !== yshown) {
      o.S.push({ t: "x", x: DX, y: cy - 2, s: y, a: "end", cls: "ax b" });
      o.S.push({ t: "x", x: DX, y: cy + 10, s: dl, a: "end", cls: "val m" });
      yshown = y;
    } else o.S.push({ t: "x", x: DX, y: cy + 4, s: dl, a: "end", cls: "val m" });
    const info = infos.value.get(e.cat);
    const col = e.cat === 0 ? "var(--chart-uncategorized)" : catCol(info?.color ?? "var(--chart-uncategorized)");
    const stop = e.kind === "cat_last" || e.kind === "item_peak";
    if (stop) o.S.push({ t: "c", cx: AX, cy, r: 4, fill: "var(--card)", stroke: col, sw: 2 });
    else o.S.push({ t: "c", cx: AX, cy, r: 4.5, fill: col, stroke: "var(--card)", sw: 2 });
    // mark + headline + context
    const ty = cy - 3;
    if (e.kind.startsWith("cat")) o.I.push({ key: `e${i}`, x: TX, y: ty - 11, size: 14, kind: "cat", file: info?.iconFile ?? "", name: info?.name ?? "", catId: e.cat, color: info?.color });
    else if (e.item) o.I.push({ key: `e${i}`, x: TX, y: ty - 11, size: 14, kind: props.kind, file: iconOf(e.item.ids[0]), name: e.item.name });
    const twid = MX - TX - 10;
    o.S.push({ t: "x", x: TX + 19, y: ty, s: clip(e.head, twid - 19, 12), cls: "nm" });
    o.S.push({ t: "x", x: TX, y: cy + 12, s: clip(e.ctx, twid, 10.5), cls: "lg" });
    // month strip
    const ser = e.series;
    const mx = Math.max(1, ...ser);
    const by = cy + 13;
    // from cy + 13 up: more than 40 px would leave the row
    const hh = Math.min(40, RH - 14);
    MS.forEach((mo, j) => {
      const v = ser[monthIdx(line.month0, mo)] ?? 0;
      if (v <= 0) return;
      const h = Math.max(1.5, (v / mx) * hh);
      const on = mo === e.month;
      const x = MX + j * bwid;
      o.S.push({ t: "r", x, y: by - h, w: Math.max(1, bwid - 0.8), h, rx: 0.6, fill: on ? col : mix(col, dark.value ? 34 : 30) });
      o.H.push({ t: "r", key: `b${i}-${j}`, x, y: by - hh, w: bwid, h: hh, tip: () => tipTitle(`${dateText("date.ymPad", mo)} · ${hf(v)}`) });
    });
    o.S.push({ t: "l", x1: MX, x2: bw, y1: by, y2: by, stroke: "var(--border)", sw: 1 });
    // row hit (text part): full context in the tooltip
    const id = e.item ? e.item.ids[0] : e.cat;
    o.H.push({
      t: "r", key: `r${i}`, x: 0, y: top, w: MX - 4, h: RH,
      tip: () => tip(tipTitle(e.head), tipSub(e.ctx), tipNote(t(e.item ? "cats.events.tip" : "cats.tip.members"), "margin-top:4px")),
      click: () => (e.item ? emit("openItem", { id, month: e.month }) : emit("openCat", e.cat)),
    });
  });
  // year ticks under the strips
  const ay = n * RH + 10;
  MS.forEach((mo, j) => {
    if (mo.slice(5) === "01") o.S.push({ t: "x", x: MX + j * bwid, y: ay, s: small ? `'${mo.slice(2, 4)}` : mo.slice(0, 4), a: "middle", cls: "ax" });
  });
  return o;
}
const size = ref({ w: 0, h: 0 });
const L = computed(() => {
  void dark.value;
  return layout(size.value.w, size.value.h);
});
const foot = computed((): FootText | null => {
  const line = tl.value;
  if (!line?.first) return null;
  const f = eventsFoot(props.kind, events.value, line);
  if (!f.stop) return { k: "cats.events.allUsed", n: f.inUse, p: {}, grey: t("cats.events.earliest", { date: dateText("date.ymdNum", line.first) }) };
  const names = f.news.map((e) => shortName(e.item?.name ?? "")).join(t("common.listSep"));
  return { k: "cats.events.stopped", n: f.stop.ago, p: { name: catNameWord(catName(f.stop.cat)) }, grey: names && t("cats.events.newUnc", { names }) };
});
const desc = computed(() => {
  const f = tl.value?.first;
  return !f || (size.value.w && size.value.w < 400) ? t("cats.events.descShort") : t("cats.events.desc", { date: dateText("date.ymNum", f) });
});
</script>

<template>
  <CatCard :title="t('cats.events.title')" :desc="desc" @size="(w, h) => (size = { w, h })">
    <template #default="{ w, h }">
      <CatPlot :w="w" :h="h" :shapes="L.S" :icons="L.I" :hits="L.H" />
    </template>
    <template #foot>
      <span class="fl"><template v-if="foot"><T :k="foot.k" :n="foot.n" :p="foot.p" /><span v-if="foot.grey" class="mu2">{{ foot.grey }}</span></template></span>
    </template>
  </CatCard>
</template>
