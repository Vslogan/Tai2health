<script setup lang="ts">
// 时间花在哪几类 (design 16 §4, mock cat_rd2/combo p1.mekko). Columns = categories used in the period (≥ 2.5 % each;
// smaller ones fold into `其余 N 类`; 未分类 always last), width ∝ time, 3 px apart, ≥ 44 px. Each column stacks its
// top 6 members + 其余 as blocks (height ∝ time, < 22 px fold into 其余, no label-less slivers). Fill = category colour
// at 22 % (dark 30 %), 未分类 = hatch + dashed outline. Click a block → its detail page; a column head → members page.
// 数据太少 (non-day period < 1 h): a 92 px column of this period on the left, the last 30 days on the right
// (`fallback`), plus a warning chip when recording stopped ≥ 2 days ago.
import { computed, ref } from "vue";
import { t, tn } from "../../i18n";
import { catWords, nRows, recordsStopped, takenText, type CatMember, type CatPage, type CatRow, type CatalogKind } from "../../lib/categories";
import { tip, tipRow, tipTitle } from "../../lib/charts";
import type { Sel } from "../../lib/time";
import type { Sh } from "../appdetail/geo";
import CatCard from "./CatCard.vue";
import CatPlot, { type PlotHit, type PlotIcon } from "./CatPlot.vue";
import { HATCH, catCol, clip, dark, dur, md, mix, tipNote, tw } from "./draw";

export interface MekkoFallback {
  rows: CatRow[];
  total: number;
  /** recorded days in the 30 days */
  days: number;
}
const props = defineProps<{ kind: CatalogKind; sel: Sel; page: CatPage | null; fallback: MekkoFallback | null; low: boolean }>();
const emit = defineEmits<{ openCat: [id: number]; openItem: [id: number] }>();

const W = computed(() => catWords(props.sel));
const total = computed(() => props.page?.period ?? 0);

/** the kind's last record "yyyy-MM-dd HH" (warning chip) */
const lastRec = computed(() => {
  let m = "";
  for (const i of props.page?.items ?? []) if (i.lastUsed > m) m = i.lastUsed;
  return m;
});
const warn = computed(() => {
  const l = props.page?.timeline.last || lastRec.value.slice(0, 10);
  if (!props.low || !l || !recordsStopped(l)) return "";
  const when = lastRec.value.slice(0, 10) === l ? t("clock.dateHour", { date: md(l), h: +lastRec.value.slice(11, 13) }) : md(l);
  return t(`cats.stopped.${props.kind}`, { when });
});

interface Src {
  row: CatRow;
  t: number;
  top: CatMember[];
  rest: number;
  nrest: number;
}
function srcOf(rows: CatRow[], useTotal = false): Src[] {
  return rows
    .filter((r) => r.period > 0 || (useTotal && r.total > 0))
    .map((r) => {
      const ms = r.rows.filter((m) => m.period > 0);
      const top = ms.slice(0, 6);
      const rest = ms.slice(6);
      return { row: r, t: r.period, top, rest: rest.reduce((s, m) => s + m.period, 0), nrest: rest.length };
    });
}
interface Col {
  kind: "c" | "s";
  src?: Src;
  srcs?: Src[];
  t: number;
}
function mcols(src: Src[], tot: number, pw: number): { cols: Col[]; ws: number[] } {
  let big = src.filter((c) => c.t / tot >= 0.025 || c.row.id === 0);
  let small = src.filter((c) => !big.includes(c));
  if (small.length === 1) {
    big = [small[0], ...big];
    small = [];
  }
  big.sort((a, b) => (a.row.id === 0 ? 1 : 0) - (b.row.id === 0 ? 1 : 0) || b.t - a.t);
  const cols: Col[] = big.filter((c) => c.row.id !== 0).map((c) => ({ kind: "c", src: c, t: c.t }));
  if (small.length) cols.push({ kind: "s", srcs: small, t: small.reduce((s, c) => s + c.t, 0) });
  cols.push(...big.filter((c) => c.row.id === 0).map((c) => ({ kind: "c" as const, src: c, t: c.t })));
  const GAPC = 3;
  const avail = pw - GAPC * (cols.length - 1);
  const MINW = 44;
  let ws = cols.map((c) => (avail * c.t) / tot);
  const deficit = ws.reduce((s, x) => s + Math.max(0, MINW - x), 0);
  if (deficit) {
    const bigw = ws.filter((x) => x > MINW).reduce((s, x) => s + x, 0) || 1;
    ws = ws.map((x) => (x <= MINW ? MINW : x - (deficit * x) / bigw));
  }
  return { cols, ws };
}

interface Out {
  S: Sh[];
  I: PlotIcon[];
  H: PlotHit[];
  legend: CatRow[];
}
const fillOf = (r: CatRow) => (r.id === 0 ? HATCH : mix(catCol(r.info.color), dark.value ? 30 : 22));
function blockRect(o: Out, x: number, y: number, w: number, h: number, r: CatRow) {
  o.S.push({
    t: "r", x: x + 0.5, y: y + 0.5, w: w - 1, h: Math.max(1, h - 2.5), rx: 3, fill: fillOf(r),
    ...(r.id === 0 ? { stroke: "var(--chart-uncategorized)", dash: "3 2", sw: 1 } : {}),
  });
}
/** What of an app is counted under websites or in other categories. */
function taken(m: CatMember): string {
  const s = takenText(m.items);
  return s && tipNote(s, "color:var(--muted-foreground)");
}
const shortH = (sec: number) => `${Math.round(sec / 3600)}h`;

function mdraw(o: Out, cols: Col[], ws: number[], x0: number, y0: number, bh: number, tot: number, showPct = true) {
  let x = x0;
  cols.forEach((c, ci) => {
    const cw = ws[ci];
    const narrow = cw < 56;
    if (c.kind === "c" && c.src) {
      const { row, t: tC, top, rest: rest0, nrest: nrest0 } = c.src;
      const cid = row.id;
      /** `more`: how many items a block without `m` stands for. */
      type Blk = { m: CatMember | null; t: number; name: string; disp?: number; more?: number };
      const blocks: Blk[] = top.map((m) => ({ m, t: m.period, name: m.short }));
      if (rest0 > 0) blocks.push({ m: null, t: rest0, name: "", disp: undefined });
      const out: Blk[] = [];
      let rest = 0;
      let nrest = 0;
      for (const b of blocks) {
        if (((bh * b.t) / tC < 22 || !b.m) && out.length) {
          rest += b.t;
          nrest += b.m ? 1 : nrest0;
        } else out.push(b);
      }
      if (rest && (bh * rest) / tC < 20 && out.length) {
        if (out.length >= 2) {
          const l = out.pop()!;
          nrest++;
          rest += l.t;
        } else {
          out[0] = { ...out[0], disp: out[0].t, t: out[0].t + rest };
          rest = 0;
        }
      }
      if (rest) out.push({ m: null, t: rest, name: tn("cats.otherItems", nrest), more: nrest });
      const pct = (100 * tC) / tot;
      // column head
      o.I.push({ key: `h${ci}-${x0}`, x, y: y0 - 32, size: 14, kind: "cat", file: row.info.iconFile, name: row.info.name, catId: cid, color: row.info.color });
      if (!narrow) o.S.push({ t: "x", x: x + 18, y: y0 - 21, s: clip(row.info.name, cw - 14, 11.5), cls: "hn" });
      else o.legend.push(row);
      // a narrow column has no room for hours and minutes: the next one starts right after it
      const head = tC >= 3600 && tw(dur(tC), 11.5) * 1.1 > cw ? shortH(tC) : dur(tC);
      o.S.push({ t: "ts", x, y: y0 - 5, cls: "hv", parts: [{ s: head, cls: "b" }, ...(!narrow && cw >= 80 && showPct ? [{ s: `${Math.round(pct)}%`, cls: "m", dx: 4 }] : [])] });
      o.H.push({
        t: "r", key: `ch${ci}-${x0}`, x, y: y0 - 34, w: cw, h: 32,
        tip: () => tip(tipTitle(`${row.info.name} · ${dur(tC)}`), tipNote(t("cats.tip.members"))),
        click: () => emit("openCat", cid),
      });
      let yy = y0;
      for (const b of out) {
        const bhh = (bh * b.t) / tC;
        blockRect(o, x, yy, cw, bhh, row);
        const tv0 = dur(b.disp ?? b.t);
        if (bhh >= 20) {
          let ix = x + 6;
          if (b.m) {
            o.I.push({ key: `b${ci}-${b.m.key}-${x0}`, x: ix, y: yy + 5, size: 14, kind: b.m.kind, file: b.m.iconFile, name: b.m.name });
            ix += 18;
          }
          const room = cw - (ix - x) - 6;
          const lab = b.name;
          const nmw = tw(lab, 11);
          let tv = tv0;
          if (narrow) {
            if (tw(tv, 10.5) * 1.15 > cw - 9 && b.t >= 60) tv = shortH(b.disp ?? b.t);
            if (!b.m && lab) o.S.push({ t: "x", x: x + 6, y: yy + 16, s: `+${b.more}`, cls: "bv" });
            if (bhh >= 36) o.S.push({ t: "x", x: x + 6, y: b.m ? yy + 34 : yy + 31, s: tv, cls: "bv" });
          } else if (bhh >= 36 && room >= 40 && nmw <= room) {
            o.S.push({ t: "x", x: ix, y: yy + 16, s: lab, cls: "bn" });
            o.S.push({ t: "x", x: x + 6, y: yy + 32, s: tv, cls: "bv" });
          } else if (bhh >= 36 && room >= 40 && !b.m) {
            o.S.push({ t: "x", x: ix, y: yy + 16, s: `+${b.more}`, cls: "bn" });
            o.S.push({ t: "x", x: x + 6, y: yy + 32, s: tv, cls: "bv" });
          } else if (b.m && bhh >= 50 && nmw > room && lab) {
            // name does not fit beside the icon: icon / name / time on three lines
            o.S.push({ t: "x", x: x + 6, y: yy + 30, s: clip(lab, cw - 12, 11), cls: "bn" });
            o.S.push({ t: "x", x: x + 6, y: yy + 45, s: tw(tv, 10.5) > cw - 9 && b.t >= 60 ? shortH(b.disp ?? b.t) : tv, cls: "bv" });
          } else if (room >= nmw + tw(tv, 10.5) + 8) {
            o.S.push({ t: "x", x: ix, y: yy + 16, s: lab, cls: "bn" });
            o.S.push({ t: "x", x: x + cw - 6, y: yy + 16, s: tv, cls: "bv", a: "end" });
          } else if (room >= tw(tv, 10.5)) o.S.push({ t: "x", x: ix, y: yy + 16, s: tv, cls: "bv" });
          else if (bhh >= 36) o.S.push({ t: "x", x: x + 6, y: yy + 34, s: tw(tv, 10.5) > cw - 9 && b.t >= 60 ? shortH(b.disp ?? b.t) : tv, cls: "bv" });
        }
        const m = b.m;
        const restNames = !m ? c.src.row.rows.filter((r) => r.period > 0 && !out.some((q) => q.m === r)).slice(0, 6) : [];
        o.H.push({
          t: "r", key: `bk${ci}-${yy.toFixed(1)}-${x0}`, x, y: yy, w: cw, h: Math.max(1, bhh - 2),
          tip: () =>
            m
              ? tip(tipRow(null, m.name, dur(m.period), { icon: m.iconFile, kind: m.kind, strong: true }), m.ids.length > 1 ? tipNote(tn("cat.hint.versions", m.ids.length), "color:var(--muted-foreground)") : "", taken(m), tipNote(`${row.info.name} · ${t("cats.tip.details")}`, "margin-top:3px"))
              : tip(tipTitle(`${row.info.name} · ${b.name} · ${tv0}`), ...restNames.map((r) => tipRow(null, r.short, dur(r.period), { icon: r.iconFile, kind: r.kind }))),
          click: m ? () => emit("openItem", m.ids[0]) : () => emit("openCat", cid),
        });
        yy += bhh;
      }
    } else if (c.srcs) {
      o.S.push({ t: "x", x, y: y0 - 21, s: cw >= 60 ? tn("cats.otherCats", c.srcs.length) : t("cats.others"), cls: "hn" });
      o.S.push({ t: "ts", x, y: y0 - 5, cls: "hv", parts: [{ s: dur(c.t), cls: "b" }] });
      let yy = y0;
      const n = c.srcs.length;
      const mn = Math.min(22, bh / n);
      let raw = c.srcs.map((s) => Math.max(mn, (bh * s.t) / c.t));
      const over = raw.reduce((s, v) => s + v, 0) - bh;
      if (over > 0) {
        const big = raw.filter((r) => r > mn).reduce((s, r) => s + r - mn, 0) || 1;
        raw = raw.map((r) => (r > mn ? r - (over * (r - mn)) / big : r));
      }
      c.srcs.forEach((s, k) => {
        const bhh = raw[k];
        blockRect(o, x, yy, cw, bhh, s.row);
        if (bhh >= 20) o.I.push({ key: `sx${k}-${x0}`, x: x + 6, y: yy + 4, size: 13, kind: "cat", file: s.row.info.iconFile, name: s.row.info.name, catId: s.row.id, color: s.row.info.color });
        if (cw >= 60 && bhh >= 20) o.S.push({ t: "x", x: x + 24, y: yy + 14, s: s.row.info.name, cls: "bn" });
        let tv = dur(s.t);
        if (tw(tv, 10.5) * 1.15 > cw - 9 && s.t >= 60) tv = shortH(s.t);
        if (bhh >= 36) o.S.push({ t: "x", x: x + 6, y: yy + 31, s: tv, cls: "bv" });
        if (cw < 60) o.legend.push(s.row);
        o.H.push({
          t: "r", key: `sb${k}-${x0}`, x, y: yy, w: cw, h: Math.max(1, bhh - 2),
          tip: () => tip(tipTitle(`${s.row.info.name} · ${dur(s.t)}`), ...s.top.slice(0, 3).map((m) => tipRow(null, m.short, dur(m.period), { icon: m.iconFile, kind: m.kind }))),
          click: () => emit("openCat", s.row.id),
        });
        yy += bhh;
      });
    }
    x += cw + 3;
  });
}
function mlegend(o: Out, x: number, y: number, maxw: number) {
  const seen: CatRow[] = [];
  for (const r of o.legend) if (!seen.some((q) => q.id === r.id)) seen.push(r);
  for (const r of seen) {
    const wd = 18 + tw(r.info.name, 10.5) + 12;
    if (x + wd > maxw) break;
    o.I.push({ key: `lg${r.id}-${x}`, x, y: y - 10, size: 12, kind: "cat", file: r.info.iconFile, name: r.info.name, catId: r.id, color: r.info.color });
    o.S.push({ t: "x", x: x + 15, y, s: r.info.name, cls: "lgn" });
    x += wd;
  }
}

/** §4 foot: the biggest category's lead member, plus one "全是 X" / "X 用了 N 个应用" of another. `frame` puts it into a
 *  longer sentence. */
function insideFoot(rows: CatRow[], pw: number, frame = (text: string) => text): string {
  const big = rows.filter((r) => r.id !== 0 && r.period > 0 && r.rows.some((m) => m.period > 0)).sort((a, b) => b.period - a.period);
  const parts: string[] = [];
  const usedOf = (r: CatRow) => r.rows.filter((m) => m.period > 0);
  const nused = (r: CatRow) => usedOf(r).length;
  if (big.length) {
    const c = big[0];
    const m = c.rows.filter((x) => x.period > 0)[0];
    if (nused(c) === 1 || m.period / c.period > 0.97) parts.push(t("cats.mekko.only", { cat: c.info.name, name: m.short }));
    else parts.push(t("cats.mekko.lead", { cat: c.info.name, name: m.short, p: Math.round((100 * m.period) / c.period) }));
  }
  const one = big.slice(1).find((c) => nused(c) === 1 || c.rows.filter((x) => x.period > 0)[0].period / c.period > 0.97);
  if (one) parts.push(t("cats.mekko.only", { cat: one.info.name, name: one.rows.filter((x) => x.period > 0)[0].short }));
  else if (big.length > 1) {
    const c = big.slice(1).reduce((a, b) => (nused(b) > nused(a) ? b : a));
    parts.push(t("cats.mekko.used", { cat: c.info.name, items: nRows(props.kind, usedOf(c)) }));
  }
  const text = () => frame(parts.join(t("common.semiSep")));
  while (parts.length && tw(text(), 11.5) > pw) parts.pop();
  return parts.length ? text() : frame(t(`cats.mekko.none.${props.kind}`, { period: W.value.within }));
}

function layout(pw: number, ph: number): Out & { foot: string } {
  const o: Out = { S: [], I: [], H: [], legend: [] };
  const page = props.page;
  if (!page) return { ...o, foot: "" };
  if (!props.low || !props.fallback) {
    const tot = total.value;
    if (tot <= 0) {
      o.S.push({ t: "x", x: pw / 2, y: ph / 2, s: t("cats.noRecords", { period: W.value.within }), a: "middle", cls: "ph" });
      return { ...o, foot: t("cats.noRecordsYet", { period: W.value.within }) };
    }
    const src = srcOf(page.rows);
    const { cols, ws } = mcols(src, tot, pw);
    const hasNarrow = ws.some((x, i) => x < 56 || (cols[i].kind === "s" && x < 60));
    const LG = hasNarrow ? 18 : 0;
    mdraw(o, cols, ws, 0, 34, ph - 34 - 2 - LG, tot);
    if (o.legend.length) mlegend(o, 0, ph - 3, pw);
    return { ...o, foot: insideFoot(page.rows, pw + 24) };
  }
  // ---- 数据太少: this period (one block per category) | last 30 days
  const fb = props.fallback;
  const LW = 92;
  const HT = 50;
  const bh = ph - HT - 2;
  o.S.push({ t: "x", x: 0, y: 10, s: W.value.pw, cls: "ph" });
  o.S.push({ t: "ts", x: 0, y: HT - 21, cls: "hv", parts: [{ s: dur(total.value), cls: "b" }] });
  const cur = page.rows.filter((r) => r.period > 0).sort((a, b) => (a.id === 0 ? 1 : 0) - (b.id === 0 ? 1 : 0) || b.period - a.period);
  const tot = total.value || 1;
  const mn = 22;
  let raw = cur.map((r) => Math.max(mn, (bh * r.period) / tot));
  const over = raw.reduce((s, v) => s + v, 0) - bh;
  if (over > 0) {
    const b = raw.filter((r) => r > mn).reduce((s, r) => s + r - mn, 0) || 1;
    raw = raw.map((r) => (r > mn ? r - (over * (r - mn)) / b : r));
  }
  let yy = HT;
  cur.forEach((r, k) => {
    const bhh = raw[k];
    blockRect(o, 0, yy, LW, bhh, r);
    o.I.push({ key: `lc${r.id}`, x: 6, y: yy + 4, size: 13, kind: "cat", file: r.info.iconFile, name: r.info.name, catId: r.id, color: r.info.color });
    o.S.push({ t: "x", x: 23, y: yy + 14, s: r.info.name, cls: "bn" });
    if (bhh >= 36) o.S.push({ t: "x", x: 6, y: yy + 31, s: dur(r.period), cls: "bv" });
    else o.S.push({ t: "x", x: LW - 6, y: yy + 14, s: dur(r.period), cls: "bv", a: "end" });
    o.H.push({ t: "r", key: `lh${r.id}`, x: 0, y: yy, w: LW, h: bhh - 2, tip: () => tip(tipTitle(`${r.info.name} · ${dur(r.period)}`)), click: () => emit("openCat", r.id) });
    yy += bhh;
  });
  o.S.push({ t: "l", x1: LW + 8, x2: LW + 8, y1: 2, y2: ph - 2, cls: "zl" });
  const x0 = LW + 16;
  const src30 = srcOf(fb.rows).sort((a, b) => b.t - a.t);
  o.S.push({ t: "x", x: x0, y: 10, s: tn("cats.mekko.last30", fb.days, { dur: dur(fb.total) }), cls: "ph" });
  if (fb.total > 0) {
    const { cols, ws } = mcols(src30, fb.total, pw - x0);
    const LG = ws.some((x) => x < 56) ? 18 : 0;
    mdraw(o, cols, ws, x0, HT, bh - LG, fb.total);
    if (o.legend.length) mlegend(o, x0, ph - 3, pw);
  }
  const low = (text: string) => t("cats.mekko.low", { period: W.value.within, dur: dur(total.value), text });
  return { ...o, foot: insideFoot(fb.rows, pw + 24, low) };
}
const size = ref({ w: 0, h: 0 });
const L = computed(() => {
  void dark.value;
  return layout(size.value.w, size.value.h);
});
const desc = computed(() => t(props.low && props.fallback ? "cats.mekko.desc.low" : "cats.mekko.desc", { period: W.value.within, dur: dur(total.value) }));
</script>

<template>
  <CatCard :title="t('cats.mekko.title')" :desc="desc" @size="(w, h) => (size = { w, h })">
    <template v-if="warn" #tools><span class="warn">⚠ {{ warn }}</span></template>
    <template #default="{ w, h }">
      <CatPlot :w="w" :h="h" :shapes="L.S" :icons="L.I" :hits="L.H" />
    </template>
    <template #foot>
      <span class="fl" :title="L.foot">{{ L.foot }}</span>
    </template>
  </CatCard>
</template>
<style scoped>
.warn {
  font-size: 11px;
  color: var(--warning);
  background: var(--warning-soft);
  border-radius: 5px;
  padding: 2px 8px;
  white-space: nowrap;
  max-width: 300px;
  overflow: hidden;
  text-overflow: ellipsis;
}
</style>
