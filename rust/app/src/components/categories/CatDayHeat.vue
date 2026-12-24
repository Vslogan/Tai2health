<script setup lang="ts">
// 每天用得最多的是哪类 (design 16 §7; mocks cat_rd2/cands/r5_dayheat_months/chart.py + _r5h/dayheat.py). ONE year at a
// time (Segmented year tabs, newest 5 / narrow 3) + a `含未分类` switch (localStorage tai.cat.heat.unc). 12 month rows
// (always the same row height) × 31 day columns; one cell per day = that day's top category. Same-category neighbours
// merge into ONE block (lib/mergeRegions: gaps filled, only outer corners round, one tint + a 1 px outline — the
// overview HeatCard icon-mode look); the emoji (+ name + hours when they fit) sits on the block's best rectangle.
// Days without a record = the quietest cells; before the first record / after today / (sites) after the last record =
// dashed merged areas with one sentence. Row end = the month's average per recorded day; legend = the 4 categories that
// led the most days. Click a day → the 明细 page on that day; click a block's emoji → members page.
import { computed, ref, watch } from "vue";
import { t as tx, tn } from "../../i18n";
import { dateRange, dateText } from "../../i18n/fmt";
import T from "../../i18n/T";
import { api, type CategoryYear } from "../../lib/api";
import {
  catInfos,
  dashedText,
  defaultHeatYear,
  heatDays,
  heatWithUnc,
  heatYears,
  ledDays,
  monthAverages,
  setHeatWithUnc,
  type CatalogKind,
  type HeatDay,
} from "../../lib/categories";
import { fail, state } from "../../lib/store";
import { tip, tipTitle } from "../../lib/charts";
import { corner } from "../../lib/corners";
import { today, ymd, type Sel } from "../../lib/time";
import { components, cover, regionPath, type CellRect, type GridCell } from "../../lib/mergeRegions";
import type { Sh } from "../appdetail/geo";
import { Segmented, Switch } from "../ui";
import CatCard from "./CatCard.vue";
import CatPlot, { type PlotHit, type PlotIcon } from "./CatPlot.vue";
import { blockStyle, blockText, dark, md, tipNote, tw, type FootText } from "./draw";

const props = defineProps<{ kind: CatalogKind; sel: Sel; tick?: number }>();
const emit = defineEmits<{ openCat: [id: number]; openDay: [day: string] }>();

const withUnc = ref(heatWithUnc());
watch(withUnc, (v) => setHeatWithUnc(v));
const data = ref<CategoryYear | null>(null);
const busy = ref(false);
const year = ref<number>(0);
const pinned = ref(false);
const years = computed(() => (data.value ? heatYears(data.value, narrowCard.value ? 3 : 5) : []));
let seq = 0;
async function load(y: number) {
  const my = ++seq;
  busy.value = true;
  try {
    const d = await api.categoryYear(props.kind, y, ymd(today()));
    if (my !== seq) return;
    data.value = d;
    year.value = d.year;
  } catch (e) {
    if (my === seq) fail(e);
  } finally {
    if (my === seq) busy.value = false;
  }
}
/** follow the period's year unless a tab was picked; on kind / period change the tab follows the period again */
const periodYear = computed(() => {
  const ys = data.value?.years ?? [];
  return defaultHeatYear(props.sel, ys.length ? ys : [today().getFullYear()]);
});
watch(
  () => [props.kind, props.sel] as const,
  async () => {
    pinned.value = false;
    const want = defaultHeatYear(props.sel, data.value?.years?.length ? data.value.years : [today().getFullYear()]);
    await load(want);
    // the first answer tells which years have data: re-target when the period's year has none
    const fix = periodYear.value;
    if (data.value && fix !== data.value.year) await load(fix);
  },
  { immediate: true },
);
watch(
  () => props.tick,
  () => data.value && load(year.value),
);
function pick(y: number) {
  pinned.value = true;
  if (y !== year.value) void load(y);
}
const yearOpts = computed(() => years.value.map((y) => ({ value: y, label: String(y) })));
const yearModel = computed({ get: () => year.value, set: (v: number) => pick(v) });

const infos = computed(() => new Map(catInfos(props.kind).map((c) => [c.id, c])));
const catName = (id: number) => infos.value.get(id)?.name ?? tx("cat.uncategorized");
const days = computed<HeatDay[]>(() => (data.value ? heatDays(data.value, withUnc.value, props.kind) : []));
const led = computed(() => ledDays(days.value));
const size = ref({ w: 0, h: 0 });
const narrowCard = computed(() => size.value.w > 0 && size.value.w < 400);

interface Out {
  S: Sh[];
  I: PlotIcon[];
  H: PlotHit[];
  marks: Sh[];
}
const daysIn = (y: number, m: number) => new Date(y, m + 1, 0).getDate();

function layout(bw: number, bh: number): Out {
  const o: Out = { S: [], I: [], H: [], marks: [] };
  const Y = data.value;
  if (!Y || bw <= 0 || bh <= 0) return o;
  const y = Y.year;
  const small = bw < 400;
  const site = props.kind === "site";
  const LW = 26;
  const TOT = small ? 30 : 34;
  const GX = LW + 6;
  const TICK_H = 14;
  const LEG_H = 18;
  const gap = 2;
  const gridW = bw - GX - 6 - TOT;
  const cw = gridW / 31;
  const pitch = (bh - TICK_H - LEG_H - 2 + gap) / 12;
  const rh = Math.max(8, Math.min(34, Math.floor(pitch) - gap));
  const ys: number[] = [];
  for (let r = 0; r < 12; r++) ys.push(Math.round(r * pitch), Math.round(r * pitch + rh));
  const xs: number[] = [];
  for (let c = 0; c < 31; c++) xs.push(Math.round(GX + c * cw + 1), Math.round(GX + (c + 1) * cw - 1));
  const gridH = ys[ys.length - 1];
  const all = days.value;
  const byDay = new Map(all.map((d) => [d.day, d]));
  const pos = (d: string): GridCell => [+d.slice(5, 7) - 1, +d.slice(8, 10) - 1];
  const R = (rc: CellRect) => ({ x0: xs[2 * rc.c0], x1: xs[2 * (rc.c0 + rc.cols) - 1], y0: ys[2 * rc.r0], y1: ys[2 * (rc.r0 + rc.rows) - 1] });
  const rad = Math.max(1.5, Math.min(3, (xs[1] - xs[0]) / 2));
  // quiet empty cells (no record)
  for (const d of all) {
    if (d.state !== "none") continue;
    const [r, c] = pos(d.day);
    o.S.push({ t: "r", x: xs[2 * c], y: ys[2 * r], w: xs[2 * c + 1] - xs[2 * c], h: ys[2 * r + 1] - ys[2 * r], rx: rad, cls: "e0" });
  }
  // dashed areas (pre / gap / fut), phantom days (2/30 …) included when the area covers the month end
  for (const st of ["pre", "gap", "fut"] as const) {
    const ds = all.filter((d) => d.state === st);
    if (!ds.length) continue;
    const cells: GridCell[] = ds.map((d) => pos(d.day));
    for (let m = 0; m < 12; m++) {
      const n = daysIn(y, m);
      const lastD = byDay.get(`${y}-${String(m + 1).padStart(2, "0")}-${String(n).padStart(2, "0")}`);
      if (lastD?.state === st) for (let c = n; c < 31; c++) cells.push([m, c]);
    }
    const texts = [dashedText(st, all, Y, false), dashedText(st, all, Y, true)];
    let lab: Sh | null = null;
    for (const rc of cover(cells, 3)) {
      const b = R(rc);
      for (const t of texts) {
        if (t && tw(t, 10) + 10 <= b.x1 - b.x0 && b.y1 - b.y0 >= 12) {
          lab = { t: "x", x: (b.x0 + b.x1) / 2, y: (b.y0 + b.y1) / 2 + 3.5, s: t, a: "middle", cls: "dz" };
          break;
        }
      }
      if (lab) break;
    }
    if (!lab) continue; // a sliver without room for words is not drawn
    const d = regionPath(cells, xs, ys, corner(3));
    o.S.push({ t: "p", d, fill: "none", stroke: "var(--border)", sw: 1, dash: "3 2" });
    o.S.push(lab);
    o.H.push({ t: "p", key: `dz-${st}`, d, tip: () => tipTitle(texts[0]) });
  }
  // regions
  const grid = new Map<number, number>();
  const dayAt = new Map<number, HeatDay>();
  for (const d of all) {
    if (d.state !== "cat") continue;
    const [r, c] = pos(d.day);
    grid.set(r * 1024 + c, d.cat);
    dayAt.set(r * 1024 + c, d);
  }
  const top4 = new Set(led.value.slice(0, 4).map((x) => x.cat));
  const regs = components(grid).map((g) => {
    const ds = g.cells.map(([r, c]) => dayAt.get(r * 1024 + c)!).sort((a, b) => (a.day < b.day ? -1 : 1));
    return { k: g.key, cells: g.cells, days: ds, sec: ds.reduce((s, d) => s + d.secs, 0), rects: cover(g.cells) };
  });
  const biggest = new Map<number, number>();
  regs.forEach((g, i) => {
    const b = biggest.get(g.k);
    if (b === undefined || g.cells.length > regs[b].cells.length) biggest.set(g.k, i);
  });
  const icons = new Map<number, [number, number][]>();
  const order = regs.map((_, i) => i).sort((a, b) => regs[b].cells.length - regs[a].cells.length);
  for (const i of order) {
    const g = regs[i];
    const info = infos.value.get(g.k);
    const name = catName(g.k);
    const color = info?.color ?? "var(--chart-uncategorized)";
    const faint = site && g.cells.length === 1 && !top4.has(g.k);
    const stl = blockStyle(g.k, color, faint);
    const d = regionPath(g.cells, xs, ys, corner(4));
    o.S.push({ t: "p", d, fill: stl.fill, stroke: stl.stroke, sw: 1 });
    const when = g.days.length === 1 ? md(g.days[0].day) : dateRange(g.days[0].day, g.days[g.days.length - 1].day, "spaced", y);
    o.H.push({
      t: "p", key: `rg${i}`, d,
      tip: () => tip(tipTitle(`${name} · ${when} · ${tn("common.nDays", g.days.length)} · ${hoursH(g.sec)}`), tipNote(tx("cats.heat.tip"))),
      click: (ev) => {
        const day = dayFromPoint(ev, xs, ys, y);
        if (day) emit("openDay", day);
      },
    });
    const main = g.rects[0];
    const area = main.rows * main.cols;
    if (area < (site ? 3 : 2) || (biggest.get(g.k) !== i && area < 4)) continue;
    const tc = blockText(g.k, color);
    const tt = hoursH(g.sec);
    const geo = (rc: CellRect) => {
      let { x0: x, x1, y0, y1 } = R(rc);
      const w = x1 - x;
      if (rc.cols === 1 && rc.rows > 1) {
        const mid = rc.r0 + Math.floor((rc.rows - 1) / 2);
        y0 = ys[2 * mid];
        y1 = ys[2 * mid + 1];
      }
      const sz = Math.round(Math.max(10, Math.min(20, y1 - y0 - 4, w - 4)));
      if (sz > w + 0.5 || sz > y1 - y0 + 0.5) return null;
      const single = rc.cols === 1 || w < sz + 10;
      const ix = single ? x + (w - sz) / 2 : x + 4;
      return { x, w, y0, y1, sz, ix };
    };
    const fits = (rc: CellRect) => {
      const q = geo(rc);
      if (!q || rc.rows * rc.cols < 3 || q.y1 - q.y0 < 12) return 0;
      const room = q.w - (q.ix - q.x) - q.sz - 6;
      const nw = tw(name, 10.5);
      if (nw + 4 > room) return 0;
      return room - nw - 6 >= Math.max(38, tw(tt, 10)) ? 2 : 1;
    };
    const here = icons.get(g.k) ?? [];
    icons.set(g.k, here);
    const place = (rc: CellRect, lv: number) => {
      const q = geo(rc);
      if (!q) return false;
      const iy = (q.y0 + q.y1) / 2 - q.sz / 2;
      if (!lv && here.some(([hx, hy]) => Math.abs(q.ix - hx) < 90 && Math.abs(iy - hy) < 3 * rh)) return false;
      here.push([q.ix, iy]);
      o.I.push({ key: `ic${i}-${rc.r0}-${rc.c0}`, x: q.ix, y: iy, size: q.sz, kind: "cat", file: info?.iconFile ?? "", name, catId: g.k, color });
      o.H.push({ t: "r", key: `ich${i}-${rc.r0}-${rc.c0}`, x: q.ix, y: iy, w: q.sz, h: q.sz, tip: () => tipTitle(`${name} · ${tx("cats.tip.members")}`), click: () => emit("openCat", g.k) });
      if (lv) {
        const ty = (q.y0 + q.y1) / 2 + 3.7;
        o.marks.push({ t: "ts", x: q.ix + q.sz + 4, y: ty, parts: [{ s: name, cls: "hm" }, ...(lv === 2 ? [{ s: tt, cls: "hh", dx: 4, fill: tc }] : [])] });
      }
      return true;
    };
    const cands = g.rects.filter((rc) => rc.rows * rc.cols >= 3);
    const lv2 = cands.find((rc) => fits(rc) === 2);
    const lv1 = cands.find((rc) => fits(rc) === 1);
    const used = lv2 ?? lv1 ?? main;
    const lv = lv2 ? 2 : lv1 ? 1 : 0;
    if (lv === 0 && site && !(main.rows >= 2 && main.cols >= 3)) continue;
    if (!place(used, lv)) continue;
    if (rh >= 14) {
      let n = 0;
      for (const rc of g.rects) {
        if (rc === used || n >= 2) continue;
        if (rc.rows >= 3 && rc.cols >= 4 && place(rc, 0)) n++;
      }
    }
  }
  // per-day hits for empty cells (tooltip "没有记录")
  for (const d of all) {
    if (d.state !== "none") continue;
    const [r, c] = pos(d.day);
    o.H.push({ t: "r", key: `n${d.day}`, x: xs[2 * c], y: ys[2 * r], w: xs[2 * c + 1] - xs[2 * c], h: ys[2 * r + 1] - ys[2 * r], tip: () => tipTitle(tx("cats.heat.none", { date: md(d.day) })) });
  }
  // month labels + averages
  const t = today();
  const avg = monthAverages(all);
  for (let m = 0; m < 12; m++) {
    const cur = y === t.getFullYear() && m === t.getMonth();
    const cy = (ys[2 * m] + ys[2 * m + 1]) / 2 + 3.5;
    o.S.push({ t: "x", x: LW, y: cy, s: dateText("date.m", new Date(y, m, 1)), a: "end", cls: cur ? "ax b" : "ax m" });
    const a = avg[m];
    if (a !== null) o.S.push({ t: "x", x: GX + gridW + 6, y: cy, s: a >= 3600 ? hoursH(a) : `${Math.round(a / 60)}m`, cls: cur ? "ax b" : "ax m" });
  }
  const ty = gridH + TICK_H - 2;
  for (const dd of [1, 10, 20, 31]) o.S.push({ t: "x", x: (xs[2 * dd - 2] + xs[2 * dd - 1]) / 2, y: ty, s: String(dd), a: "middle", cls: "ax m" });
  o.S.push({ t: "x", x: GX + gridW + 6, y: ty, s: tx("cats.heat.dayAxis"), cls: "ax m" });
  // legend: emoji · name · N 天
  let lx = 0;
  const ly = bh - LEG_H;
  for (const e of led.value.slice(0, 4)) {
    const info = infos.value.get(e.cat);
    const nm = catName(e.cat);
    const tt = tn("common.nDays", e.days);
    const w = 14 + 4 + tw(nm, 11) + 4 + tw(tt, 11);
    if (lx + w > bw && lx > 0) break;
    o.I.push({ key: `lg${e.cat}`, x: lx, y: ly + 2, size: 14, kind: "cat", file: info?.iconFile ?? "", name: nm, catId: e.cat, color: info?.color });
    o.S.push({ t: "ts", x: lx + 18, y: ly + 13, parts: [{ s: nm, cls: "hm" }, { s: tt, dx: 4, cls: "lgn" }] });
    lx += w + 12;
  }
  o.S.push(...o.marks);
  return o;
}
function dayFromPoint(ev: MouseEvent, xs: number[], ys: number[], y: number): string | null {
  const svg = (ev.currentTarget as Element).closest("svg");
  if (!svg) return null;
  const b = svg.getBoundingClientRect();
  const px = ev.clientX - b.left;
  const py = ev.clientY - b.top;
  let c = -1;
  let r = -1;
  for (let i = 0; i < 31; i++) if (px >= xs[2 * i] - 2 && px <= xs[2 * i + 1] + 2) c = i;
  for (let i = 0; i < 12; i++) if (py >= ys[2 * i] - 2 && py <= ys[2 * i + 1] + 2) r = i;
  if (c < 0 || r < 0 || c + 1 > daysIn(y, r)) return null;
  return `${y}-${String(r + 1).padStart(2, "0")}-${String(c + 1).padStart(2, "0")}`;
}
const hoursH = (sec: number) => {
  const h = sec / 3600;
  if (h <= 0) return "0";
  return h >= 9.95 ? `${Math.round(h)}h` : `${h.toFixed(1)}h`;
};
const L = computed(() => {
  void dark.value;
  void state.categories;
  return layout(size.value.w, size.value.h);
});
const lastDay = computed(() => data.value?.last ?? "");
const desc = computed(() => {
  if (narrowCard.value) return tx("cats.heat.descShort");
  if (props.kind === "site" && lastDay.value && +lastDay.value.slice(0, 4) === year.value) return tx("cats.heat.desc.site", { date: md(lastDay.value) });
  return tx("cats.heat.desc");
});
const foot = computed((): FootText => {
  const y = year.value;
  const k = led.value[0];
  if (!k) return { k: "cats.heat.noneYear", p: { y } };
  const rec = days.value.filter((d) => d.state === "cat").length;
  const when = y === today().getFullYear() ? tx("period.in.thisYear") : tx("period.in.year", { y });
  return { k: "cats.heat.foot", n: k.days, p: { year: when, cat: catName(k.cat) }, grey: tn("cats.heat.recorded", rec) };
});
</script>

<template>
  <CatCard :title="tx(narrowCard ? 'cats.heat.titleShort' : 'cats.heat.title')" :desc="desc" :busy="busy" @size="(w, h) => (size = { w, h })">
    <template #tools>
      <Segmented v-if="yearOpts.length > 1" v-model="yearModel" :options="yearOpts" size="sm" :class="{ tight: narrowCard }" />
      <label class="unc"><Switch v-model="withUnc" size="sm" />{{ tx("cats.heat.withUnc") }}</label>
    </template>
    <template #default="{ w, h }">
      <CatPlot :w="w" :h="h" :shapes="L.S" :icons="L.I" :hits="L.H" />
    </template>
    <template #foot>
      <span class="fl"><T :k="foot.k" :n="foot.n" :p="foot.p" /><span v-if="foot.grey" class="mu2">{{ foot.grey }}</span></span>
    </template>
  </CatCard>
</template>

<style scoped>
.unc {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 11px;
  color: var(--muted-foreground);
  white-space: nowrap;
  cursor: pointer;
}
.tight :deep(.it) {
  padding: 0 6px;
}
</style>
