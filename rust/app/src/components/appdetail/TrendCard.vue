<script setup lang="ts">
// t card (vA gen.py trend()): bars of the period (hour / day / month) with the grey 平时 range behind each bar; a bar
// above its range is drawn in the full item colour, the rest lighter. Hour view folds ≥ 3 idle hours into one quiet
// slot ("6–12 点 没开 · 平时 8m") and puts the top other app (or site, for browsers) of each hour under its bar.
// Title = period total + the 平时 / previous-period chip; rank top-right.
import { computed } from "vue";
import { t as tx, tn } from "../../i18n";
import T from "../../i18n/T";
import { dateText } from "../../i18n/fmt";
import { type App, type DetailPeriod, type DetailTrend, type LaneCell, type WebSite } from "../../lib/api";
import { displayName, siteName } from "../../lib/actions";
import { showTip, tip, tipIconTitle, tipRow, tipSub, tipTitle } from "../../lib/charts";
import { compareText, dur, md, rankText, splitHour, trendDesc } from "../../lib/detail";
import { parseYmd, today, ymd, type Sel } from "../../lib/time";
import DCard from "./DCard.vue";
import Plot from "./Plot.vue";
import { dark, mix, psp, say, step, tlab, tw, type Drill, type FootPart, type IconAt, type Sh } from "./geo";

const props = defineProps<{
  sel: Sel;
  color: string;
  trend: DetailTrend;
  period: DetailPeriod;
  lanes: (LaneCell | null)[];
  laneKind: "app" | "site";
  apps: App[];
  sites: WebSite[];
  /** Note + button when the page moved to the last used period on open. */
  jump?: string | null;
  jumpBack?: string;
  busy?: boolean;
}>();
const emit = defineEmits<{ drill: [d: Drill]; back: [] }>();

const HOUR = computed(() => props.trend.unit === "hour");
const appBy = computed(() => new Map(props.apps.map((a) => [a.id, a])));
const siteBy = computed(() => new Map(props.sites.map((s) => [s.id, s])));

function laneItem(c: LaneCell | null | undefined): { name: string; file: string; round: boolean } | null {
  if (!c) return null;
  if (props.laneKind === "site") {
    const s = siteBy.value.get(c.id);
    return s ? { name: siteName(s), file: s.iconFile, round: true } : null;
  }
  const a = appBy.value.get(c.id);
  return a ? { name: displayName(a), file: a.iconFile, round: false } : null;
}

const cmp = computed(() => compareText(props.period, props.sel, "app"));
const rank = computed(() => rankText(props.period, "app"));
const desc = computed(() => trendDesc(props.trend, "app") + (HOUR.value ? ` · ${tx(`detail.trend.icons.${props.laneKind}`)}` : ""));

type Slot = { k: "b" | "z" | "f"; a: number; b: number; x: number; w: number };
interface L {
  shapes: Sh[];
  icons: IconAt[];
  slots: Slot[];
}
/** Axis max + how many bars sit above / below their 平时 range (geometry-free: the footer needs it). */
const stats = computed(() => {
  const t = props.trend;
  // axis = the bars (x 1.15); a 平时 band far above them is clipped at the top edge (labelled "平时 1m ↑") instead of
  // squashing the real bars into the bottom 15 %
  let mv = 0;
  let mb = 0;
  t.values.forEach((v, i) => {
    mv = Math.max(mv, v ?? 0);
    const b = t.band[i];
    if (b && v != null) mb = Math.max(mb, b.hi);
  });
  const mx = Math.max(10, mv > 0 && mb > mv * 1.6 ? mv * 1.15 : Math.max(mv, mb));
  const stp = step(mx);
  const ymax = Math.ceil(mx / stp) * stp;
  const tol = Math.min(30, ymax * 0.03);
  let above = 0;
  let below = 0;
  let used = 0;
  const hi: boolean[] = [];
  t.values.forEach((v, i) => {
    const b = t.band[i];
    const up = (v ?? 0) > 0 && (!b || (v ?? 0) > b.hi + tol);
    hi.push(up);
    if ((v ?? 0) > 0) {
      used++;
      if (up) above++;
      if (b && (v ?? 0) < b.lo - tol) below++;
    }
  });
  return { stp, ymax, above, below, used, hi, anyBand: t.band.some((b) => b && b.hi > 0), bandMax: mb };
});
const GLY = 32;
const AXH = 16;

function layout(w: number, h: number): L {
  const t = props.trend;
  const vals = t.values;
  const band = t.band;
  const n = vals.length;
  const hour = HOUR.value;
  const STRIP = hour ? 22 : 0;
  const top = 16;
  const bot = h - AXH - STRIP;
  const plotW = w - GLY - 2;
  const { stp, ymax } = stats.value;
  const yv = (v: number) => bot - ((bot - top) * Math.min(v, ymax)) / ymax;
  // slots: hour view folds idle runs (>= 3); future days shrink to a tick
  const slots: Slot[] = [];
  for (let i = 0; i < n; ) {
    if (hour && !vals[i]) {
      let j = i;
      while (j + 1 < n && !vals[j + 1]) j++;
      if (j - i + 1 >= 3) {
        slots.push({ k: "z", a: i, b: j, x: 0, w: 0 });
        i = j + 1;
        continue;
      }
    }
    slots.push({ k: vals[i] == null ? "f" : "b", a: i, b: i, x: 0, w: 0 });
    i++;
  }
  const WU = { b: 1, z: 1.7, f: 0.45 };
  const bw = plotW / Math.max(0.01, slots.reduce((s, x) => s + WU[x.k], 0));
  let x = GLY;
  for (const s of slots) {
    s.x = x;
    s.w = bw * WU[s.k];
    x += s.w;
  }
  const S: Sh[] = [];
  for (let k = 0; k <= Math.round(ymax / stp); k++) {
    const v = k * stp;
    const y = yv(v);
    S.push({ t: "l", x1: GLY, x2: GLY + plotW, y1: y, y2: y, cls: v === 0 ? "axl" : "hgrid" });
    S.push({ t: "x", x: GLY - 5, y: y + 3.5, s: tlab(v), a: "end", cls: "ax" });
  }
  const C = props.color;
  const showV = n <= 12 || (hour && bw >= 26);
  let clipX = -1;
  let futDone = false;
  slots.forEach((sl, si) => {
    const { x: x0, w: ww } = sl;
    if (sl.k === "z") {
      const fut = vals.slice(sl.a, sl.b + 1).every((v) => v == null);
      S.push({ t: "l", x1: x0 + 4, x2: x0 + ww - 4, y1: bot - 0.5, y2: bot - 0.5, cls: "idle" });
      const ha = splitHour(t.keys[sl.a]).hour;
      const hb = (splitHour(t.keys[sl.b]).hour + 1) % 24;
      let um = 0;
      for (let j = sl.a; j <= sl.b; j++) um += band[j]?.mid ?? 0;
      const lines = [tx("detail.hoursShort", { a: ha, b: hb || 24 }), tx(fut ? "cat.dash.fut" : "detail.unused")];
      if (um >= 300 && !fut) lines.push(tx("detail.usualDur", { dur: dur(um) }));
      if (ww >= 30)
        lines.forEach((ln, li) =>
          S.push({ t: "x", x: x0 + ww / 2, y: bot - 8 - (lines.length - 1 - li) * 13, s: ln, a: "middle", cls: li === 0 ? "ax b" : "ax" }),
        );
      return;
    }
    if (sl.k === "f") {
      S.push({ t: "r", x: x0 + ww * 0.2, y: bot - 2, w: ww * 0.6, h: 2, rx: 1, cls: "futk" });
      if (!futDone) {
        const nf = slots.slice(si).filter((q) => q.k === "f").length;
        if (ww * nf >= 34 && !hour) S.push({ t: "x", x: x0 + (ww * nf) / 2, y: bot + 12, s: tx("cat.dash.fut"), a: "middle", cls: "ax" });
        futDone = true;
      }
      return;
    }
    const v = vals[sl.a] ?? 0;
    const bd = band[sl.a];
    if (bd && bd.hi > 0) {
      if (bd.hi > ymax && clipX < 0) clipX = x0;
      let y1 = yv(bd.hi);
      const y0 = yv(bd.lo);
      if (y0 - y1 < 3) y1 = y0 - 3;
      if (n > 12) {
        const bw_ = ww * 0.44 + 4;
        S.push({ t: "r", x: x0 + (ww - bw_) / 2, y: y1, w: bw_, h: y0 - y1, rx: 2, cls: "refb", op: 0.6 });
      } else S.push({ t: "r", x: x0 + ww * 0.1, y: y1, w: ww * 0.8, h: y0 - y1, rx: Math.min(4, ww * 0.12), cls: "refb" });
    }
    if (v > 0) {
      const hi = stats.value.hi[sl.a];
      const iw = ww * (n > 7 ? 0.44 : 0.36);
      const hh = Math.max(2, bot - yv(v));
      S.push({ t: "r", x: x0 + (ww - iw) / 2, y: bot - hh, w: iw, h: hh, rx: Math.min(3, iw / 4), fill: hi ? C : mix(C, dark.value ? 64 : 52) });
      if (showV) S.push({ t: "x", x: x0 + ww / 2, y: bot - hh - 4, s: dur(v), a: "middle", cls: "val halo" });
    }
  });
  if (clipX >= 0) {
    const lbl = `${tx("detail.usualDur", { dur: dur(stats.value.bandMax) })} ↑`;
    S.push({ t: "x", x: GLY + plotW, y: top - 5, s: lbl, a: "end", cls: "ph halo" });
  }
  // icon strip (hour view): who else was on in each hour; equal neighbours joined by a faint line
  const icons: IconAt[] = [];
  if (hour) {
    const ys = bot + AXH + 3;
    const isz = bw >= 22 ? 16 : 14;
    let prev: { id: number; x: number } | null = null;
    for (const sl of slots) {
      if (sl.k !== "b") {
        prev = null;
        continue;
      }
      const c = props.lanes[sl.a];
      const it = laneItem(c);
      if (c && it && (vals[sl.a] ?? 0) > 0) {
        const cx = sl.x + sl.w / 2;
        if (prev && prev.id === c.id)
          S.push({ t: "l", x1: prev.x, x2: cx - isz / 2 - 2, y1: ys + isz / 2, y2: ys + isz / 2, stroke: C, sw: 2, op: 0.4 });
        icons.push({ key: `l${sl.a}`, x: cx - isz / 2, y: ys, size: isz, file: it.file, name: it.name, round: it.round });
        prev = { id: c.id, x: cx + isz / 2 + 2 };
      } else prev = null;
    }
  }
  // x labels
  const td = ymd(today());
  const soFar = tx("detail.trend.soFar", { h: new Date().getHours() });
  for (const sl of slots) {
    if (sl.k !== "b") continue;
    const cx = sl.x + sl.w / 2;
    if (hour) {
      const { day, hour: hh } = splitHour(t.keys[sl.a]);
      if (bw >= 22 || hh % 3 === 0)
        S.push({ t: "x", x: cx, y: bot + 12, s: hh === 0 && day !== t.keys[0].slice(0, 10) ? tx("clock.axisNext") : String(hh), a: "middle", cls: "ax" });
    } else if (t.unit === "day") {
      const k = t.keys[sl.a];
      const d = parseYmd(k);
      const forms = (["date.wdMd", "date.rowDay", "date.rowDayTiny"] as const).map((f) => dateText(f, d));
      if (n <= 7)
        S.push({
          t: "x",
          x: cx,
          y: bot + 12,
          s: k !== td ? (forms.find((f) => tw(f, 10) <= bw) ?? forms[2]) : tw(soFar, 10) > bw * 1.3 ? tx("date.today") : soFar,
          a: "middle",
          cls: k === td ? "ax b" : "ax",
        });
      else if (k === td) S.push({ t: "x", x: cx, y: bot + 12, s: tx("date.today"), a: "middle", cls: "ax b" });
      else if ([1, 5, 10, 15, 20, 25, 30].includes(d.getDate()) && Math.abs(d.getTime() - today().getTime()) > 2.5 * 86400000)
        S.push({ t: "x", x: cx, y: bot + 12, s: n > 31 ? md(d) : String(d.getDate()), a: "middle", cls: "ax" });
    } else S.push({ t: "x", x: cx, y: bot + 12, s: dateText("date.m", t.keys[sl.a]), a: "middle", cls: "ax" });
  }
  return { shapes: S, icons, slots };
}

// ------------------------------------------------------------------ text
const foot = computed<FootPart[]>(() => {
  const { unit, keys, values } = props.trend;
  const { used, above, below, anyBand } = stats.value;
  const out: FootPart[] = [];
  if (used && anyBand) {
    out.push(...say(tn(`detail.trend.above.${unit}.app`, used, { m: above })));
    if (below) out.push(tx("common.clauseSep") + tx(`detail.trend.below.${unit}`, { n: below }));
  } else if (used) out.push(tn(`detail.trend.used.${unit}.app`, used));
  let bi = -1;
  values.forEach((v, i) => {
    if ((v ?? 0) > 0 && (bi < 0 || (v ?? 0) > (values[bi] ?? 0))) bi = i;
  });
  if (bi >= 0) {
    const k = keys[bi];
    const most = dur(values[bi] ?? 0);
    if (out.length) out.push(" · ");
    if (unit === "hour") out.push(tx("detail.trend.most.hour", { h: splitHour(k).hour, dur: most }));
    else if (unit === "day") out.push(tx("detail.trend.most.day", { date: dateText("date.mdNumW", k), dur: most }));
    else out.push(tx("detail.trend.most.month", { month: dateText("date.mSp", k), dur: most }));
  }
  if (!out.length) out.push(tx("detail.notUsedIn.app", { period: psp(props.sel) }));
  return out;
});

// ------------------------------------------------------------------ pointer
function slotAt(L: L, x: number): Slot | null {
  return L.slots.find((s) => x >= s.x && x < s.x + s.w) ?? null;
}
function keyTitle(i: number): string {
  const t = props.trend;
  const k = t.keys[i];
  if (t.unit === "hour") {
    const { day, hour } = splitHour(k);
    return tx("detail.tip.hours", { date: md(day), a: hour, b: hour + 1 });
  }
  return dateText(t.unit === "day" ? "date.mdNumW" : "date.ymSp", k);
}
function onMove(L: L, x: number, _y: number, ev: MouseEvent) {
  const s = slotAt(L, x);
  if (!s) return;
  const t = props.trend;
  if (s.k === "z") {
    const ha = splitHour(t.keys[s.a]).hour;
    const hb = (splitHour(t.keys[s.b]).hour + 1) % 24;
    let um = 0;
    for (let j = s.a; j <= s.b; j++) um += t.band[j]?.mid ?? 0;
    return showTip(ev, tip(tipTitle(tx("clock.hours", { a: ha, b: hb || 24 })), tipRow(null, tx("detail.notUsed.app"), ""), um > 0 && tipRow(null, tx("detail.usual"), dur(um), { muted: true })));
  }
  if (s.k === "f") return showTip(ev, tip(tipTitle(keyTitle(s.a)), tipSub(tx("cat.dash.fut"))));
  const v = t.values[s.a] ?? 0;
  const b = t.band[s.a];
  const it = laneItem(props.lanes[s.a]);
  showTip(
    ev,
    tip(
      tipTitle(keyTitle(s.a)),
      tipRow(props.color, tx("detail.used.app"), v > 0 ? dur(v) : "0", { strong: true }),
      tipRow(null, tx("detail.usual"), b ? tx("detail.usualRange", { dur: dur(b.mid), a: dur(b.lo), b: dur(b.hi) }) : tx("detail.tooFew"), { muted: true }),
      !!it && tipIconTitle(tx(`detail.trend.lane.${props.laneKind}`, { name: it.name }), it.file, props.laneKind),
      t.unit !== "hour" && tipSub(tx(`detail.click.${t.unit}`)),
    ),
  );
}
function onTap(L: L, x: number) {
  const s = slotAt(L, x);
  if (!s || s.k !== "b") return;
  const t = props.trend;
  if (t.unit === "day") emit("drill", { period: "day", date: t.keys[s.a] });
  else if (t.unit === "month") emit("drill", { period: "month", date: t.keys[s.a] + "-01" });
}
</script>

<template>
    <DCard :desc="desc" :foot="foot" :busy="busy">
      <template #title>
        <template v-if="period.total > 0">
          <span>{{ tx("detail.trend.title.app", { period: psp(sel) }) }}</span>
          <span class="hero">{{ dur(period.total) }}</span>
        </template>
        <span v-else>{{ tx("detail.notUsedIn.app", { period: psp(sel) }) }}</span>
        <span v-if="cmp.text" class="chip" :class="{ up: cmp.tone === 'up' }">{{ cmp.text }}</span>
      </template>
      <template v-if="rank" #tools>
        <div class="rk">
          <T k="detail.trend.rank.app" :p="{ n: period.rank ?? 0, total: period.ranked }" /><br /><span>{{ rank.share }}</span>
        </div>
      </template>
      <template #default="{ w, h }">
        <template v-for="L in [layout(w, h)]" :key="'l'">
          <Plot
            :w="w"
            :h="h"
            :shapes="L.shapes"
            :icons="L.icons"
            :pointer="trend.unit !== 'hour'"
            @move="(x, y, ev) => onMove(L, x, y, ev)"
            @tap="(x) => onTap(L, x)"
          />
        </template>
      </template>
      <template #footRight>
        <span v-if="jump" class="jump">{{ jump }}<button type="button" @click="emit('back')">{{ jumpBack }}</button></span>
      </template>
    </DCard>
</template>

<style scoped>
.rk {
  text-align: right;
  font-size: 11px;
  line-height: 15px;
  white-space: nowrap;
  color: var(--muted-foreground);
}
.rk :deep(b) {
  color: var(--foreground);
  font-weight: 600;
  font-size: 12px;
}
.jump {
  flex: none;
  font-size: 11px;
  height: 20px;
  display: inline-flex;
  align-items: center;
  gap: 8px;
  padding: 0 4px 0 9px;
  border-radius: 6px;
  background: var(--muted);
  color: var(--muted-foreground);
  white-space: nowrap;
}
.jump button {
  font-size: 11px;
  font-weight: 500;
  color: var(--foreground);
  background: var(--card);
  border-radius: 4px;
  padding: 1px 7px;
  box-shadow: 0 0 0 1px var(--border);
}
.jump button:hover {
  background: var(--hover);
}
</style>
