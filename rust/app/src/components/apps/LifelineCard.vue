<script setup lang="ts">
// 从哪天开始用的 (design 14 §6, mock fgen.py life()): one row per item: `2024/5 起` + icon at the first day, an 8 px bar
// from first to last use whose depth = hours in that month (√, min 26 %), gaps ≥ 45 days dotted (`停了 117 天` inside
// when > 52 px, else a small de-collided `停 47 天` above). Right block: name · 用过几天 · 一共. Rows = the period's top
// items (topped up with 30-day regulars so low-data days are never blank), a hairline, then 2–3 很久没用 rows (faded,
// `2025/8 后没再用`). Dashed end line at the period end (`12/14` / `现在`); 月/年 shade the period. X axis from the first
// recorded month, year ticks + half-year dotted lines.
import { computed, ref } from "vue";
import { useRouter } from "vue-router";
import AppIcon from "../AppIcon.vue";
import ChartShell from "./ChartShell.vue";
import { useWindowWidth } from "./useWindowWidth";
import { t, tn } from "../../i18n";
import { dateText } from "../../i18n/fmt";
import { api, type CatalogKind, type Lifeline } from "../../lib/api";
import { durShort, STALE_DAYS } from "../../lib/catalog";
import { hideTip, showTip, textPx, tip, tipIconTitle, tipRow } from "../../lib/charts";
import { corner } from "../../lib/corners";
import { itemColor } from "../../lib/iconColor";
import { addDays, parseYmd, rangeOf, today, ymd, type Sel } from "../../lib/time";
import { dayDiff, fitText, mdText, metaOf, openItem, periodFacts, textW, uid, usageOf, useChartData, type Item } from "./chartData";

const props = withDefaults(
  defineProps<{
    kind: CatalogKind;
    sel: Sel;
    /** ⋯ 显示后台程序 / 显示本机地址 (period top rows only; 很久没用 rows never include them). */
    showBackground?: boolean;
    /** The list's visible total (tab count) and its 很久没用 count, for the footer `601 个应用里 521 个已经两个月没打开`.
     *  Omitted → that clause is left out. */
    listTotal?: number;
    listStale?: number;
  }>(),
  { showBackground: false },
);
const router = useRouter();
const ww = useWindowWidth();

const pf = computed(() => periodFacts(props.sel));
const MAX_ROWS = 13;

interface Row { l: Lifeline; item: Item; stopped: boolean }
interface Data { month0: string; act: Row[]; stp: Row[] }

const { data, loading } = useChartData<Data>(
  () => [props.kind, pf.value.start, pf.value.end, props.showBackground].join("|"),
  async () => {
    const end = pf.value.end;
    const w30s = ymd(addDays(parseYmd(end), -29));
    const [per, w30, stopped] = await Promise.all([
      usageOf(props.kind, pf.value.start, end, props.showBackground),
      usageOf(props.kind, w30s, end, props.showBackground),
      api.stoppedItems(props.kind, end, 1800, 3),
    ]);
    const ids: number[] = per.filter((u) => u.seconds >= 60).slice(0, 12).map((u) => u.item.id);
    for (const u of w30) {
      if (ids.length >= 12) break;
      if (u.seconds >= 1800 && !ids.includes(u.item.id)) ids.push(u.item.id);
    }
    const life = ids.length ? await api.lifelines(props.kind, ids, end) : { month0: stopped.month0, rows: [] };
    const mk = (l: Lifeline): Row => ({ l, item: metaOf(props.kind, l.id, l.app, l.site), stopped: dayDiff(l.last, end) > STALE_DAYS });
    const act = life.rows.map((l) => mk(l));
    const actIds = new Set(act.map((r) => r.l.id));
    const stp = stopped.rows.filter((l) => !actIds.has(l.id)).map((l) => mk(l));
    return { month0: life.month0 || stopped.month0, act, stp };
  },
  () => pf.value.live,
);

const narrow = computed(() => ww.value < 1200);
const shell = ref<{ w: number; h: number } | null>(null);
/** the short form where the long one would run into the column heads on the right */
const desc = computed(() => {
  const full = t("apps.life.desc", { period: pf.value.within });
  const room = (shell.value?.w || Infinity) - RG;
  return narrow.value || textPx(full, "400 11px") > room ? t("apps.life.descShort", { period: pf.value.within }) : full;
});

const thisYear = () => today().getFullYear();
const ymText = (d: string | Date) => dateText("date.ymNum", d);
const ymw = (s: string) => (Number(s.slice(0, 4)) === thisYear() ? mdText(s) : ymText(s));

const LG = 78;
const RG = 196;
const AXH = 16;

function monthStart(m0: Date, k: number) {
  return new Date(m0.getFullYear(), m0.getMonth() + k, 1);
}

function layout(pw: number, ph: number) {
  const d = data.value!;
  const plotW = Math.max(60, pw - LG - RG);
  const m0 = d.month0 ? parseYmd(d.month0 + "-01") : parseYmd(pf.value.end);
  const endD = parseYmd(pf.value.end);
  const t0 = m0.getTime();
  const t1 = addDays(endD, 8).getTime();
  const xt = (x: Date) => LG + (plotW * (x.getTime() - t0)) / Math.max(1, t1 - t0);
  const nfit = Math.max(3, Math.min(MAX_ROWS, Math.floor((ph - AXH - 12 - 9) / 25)));
  const stp = d.stp.slice(0, nfit < 11 ? 2 : 3);
  const act = d.act.slice(0, Math.max(1, nfit - stp.length));
  const rows = [...act, ...stp];
  const nact = act.length;
  const nr = Math.max(1, rows.length);
  const rh = (ph - AXH - 12 - (stp.length ? 9 : 0)) / nr;

  const grid: { x: number; dotted: boolean; label?: string }[] = [];
  for (let y = m0.getFullYear(); y <= endD.getFullYear(); y++) {
    const first = y === m0.getFullYear();
    const x = xt(first ? m0 : new Date(y, 0, 1));
    grid.push({ x, dotted: false, label: first ? ymText(m0) : String(y) });
    if (!first) {
      const x2 = xt(new Date(y, 6, 1));
      if (x2 < LG + plotW - 30) grid.push({ x: x2, dotted: true });
    }
  }
  // drop year labels that would collide with the previous one
  let free = -1e9;
  for (const g of grid) {
    if (!g.label) continue;
    if (g.x < free) g.label = undefined;
    else free = g.x + textW(g.label, 10) + 6;
  }
  const xn = xt(endD);
  const r = rangeOf(props.sel.period, props.sel.anchor, props.sel.end);
  const shade = pf.value.long ? { x: xt(r.start), w: Math.max(1, xn - xt(r.start)) } : null;
  const endLabel = pf.value.live ? t("apps.life.now") : mdText(pf.value.end);
  const nameW = RG - 10 - 84;

  const out = rows.map((row, i) => {
    const l = row.l;
    const yc = 10 + rh * (i + 0.5) + (i >= nact ? 9 : 0);
    const c = itemColor(row.item.iconFile, row.item.cat, i, row.item.name);
    const f = parseYmd(l.first);
    const last = parseYmd(l.last);
    const segs: [Date, Date][] = [];
    let cur = f;
    for (const g of l.gaps) {
      segs.push([cur, parseYmd(g.from)]);
      cur = parseYmd(g.to);
    }
    segs.push([cur, last]);
    const mmax = Math.max(1, ...l.months);
    const fade = row.stopped ? 0.55 : 1;
    const months = l.months.map((v, k) => {
      const ms = monthStart(m0, k);
      const me = monthStart(m0, k + 1);
      const op = v > 0 ? 0.26 + 0.74 * Math.sqrt(v / mmax) : 0.16;
      return { k, x: xt(ms), w: xt(me) - xt(ms) + 0.4, op: op * fade };
    });
    const xi = xt(f) - 18;
    const stopText = row.stopped ? t("apps.life.stopped", { date: ymText(l.last) }) : "";
    const xe = xt(last) + 6;
    const stop = stopText && xe + textW(stopText, 10) < LG + plotW - 4 ? { x: xe, t: stopText } : null;
    // gap labels: at most the 2 longest gaps of a row; `停了 N 天` inside the gap when it fits with 6 px each side, else a
    // small `停 N 天` above the line. Labels on the same lane never overlap each other or the `… 后没再用` text.
    const inline: [number, number][] = stop ? [[stop.x - 4, stop.x + textW(stop.t, 10) + 4]] : [];
    const above: [number, number][] = [];
    const free = (lane: [number, number][], b: [number, number]) => lane.every((o) => b[1] < o[0] || b[0] > o[1]);
    const keep = new Set(
      l.gaps
        .map((g, k) => ({ k, d: g.days }))
        .sort((a, b) => b.d - a.d)
        .slice(0, 2)
        .map((g) => g.k),
    );
    const gaps = l.gaps.map((g) => ({ x0: xt(parseYmd(g.from)), x1: xt(parseYmd(g.to)), label: null as { x: number; y: number; t: string; sm: boolean } | null }));
    for (const k of [...keep].sort((a, b) => l.gaps[b].days - l.gaps[a].days)) {
      const g = gaps[k];
      const lx = (g.x0 + g.x1) / 2;
      const big = t("apps.life.gap", { n: l.gaps[k].days });
      const bw = textW(big, 10);
      const bb: [number, number] = [lx - bw / 2 - 3, lx + bw / 2 + 3];
      if (g.x1 - g.x0 > bw + 12 && free(inline, bb)) {
        inline.push(bb);
        g.label = { x: lx, y: yc + 3.5, t: big, sm: false };
        continue;
      }
      if (rh < 24) continue;
      const sm = t("apps.life.gapShort", { n: l.gaps[k].days });
      const sw = textW(sm, 9);
      const sb: [number, number] = [lx - sw / 2 - 3, lx + sw / 2 + 3];
      if (free(above, sb)) {
        above.push(sb);
        g.label = { x: lx, y: yc - 6, t: sm, sm: true };
      }
    }
    return {
      row,
      i,
      yc,
      c,
      clip: uid("lc"),
      segs: segs.map(([a, b]) => ({ x: xt(a), w: Math.max(xt(b), xt(a) + 6) - xt(a) })),
      months,
      gaps,
      xi,
      since: t("apps.life.since", { date: ymw(l.first) }),
      stop,
      name: fitText(row.item.short, nameW, 11),
      fade,
    };
  });
  return { plotW, grid, xn, shade, endLabel, rows: out, nact, sepY: stp.length ? 10 + rh * nact + 4 : null, rh, xt, m0 };
}

const foot = computed(() => {
  const d = data.value;
  if (!d) return "";
  const parts: string[] = [];
  if (props.listTotal != null && props.listStale != null) parts.push(t(`apps.life.stale.${props.kind}`, { all: props.listTotal, n: props.listStale }));
  const fresh = d.act.find((r) => dayDiff(r.l.first, pf.value.end) <= 30);
  if (fresh) parts.push(t("apps.life.fresh", { name: fresh.item.short, date: mdText(fresh.l.first) }));
  else if (d.act.length) {
    const old = d.act.reduce((m, r) => (r.l.first < m.l.first ? r : m), d.act[0]);
    const p = { name: old.item.short, from: ymw(old.l.first) };
    parts.push(pf.value.live ? t("apps.life.still", p) : t("apps.life.span", { ...p, to: mdText(pf.value.end) }));
  }
  return parts.join(" · ");
});

function rowTip(ev: MouseEvent, L: ReturnType<typeof layout>, g: ReturnType<typeof layout>["rows"][number]) {
  const box = (ev.currentTarget as SVGElement).ownerSVGElement!.getBoundingClientRect();
  const x = ev.clientX - box.left;
  const l = g.row.l;
  const rows = [tipIconTitle(g.row.item.name, g.row.item.iconFile, props.kind)];
  if (x >= LG && x <= LG + L.plotW) {
    const k = g.months.findIndex((m) => x >= m.x && x < m.x + m.w);
    if (k >= 0) {
      const ms = monthStart(L.m0, k);
      rows.push(tipRow(g.c, dateText("date.ymSp", ms), l.months[k] > 0 ? durShort(l.months[k]) : t("apps.notUsed"), { strong: true }));
    }
  }
  rows.push(tipRow(null, t("list.sort.first"), dateText("date.ymdPad", l.first), { muted: true }));
  rows.push(tipRow(null, t(g.row.stopped ? "apps.life.tip.last" : "apps.life.tip.recent"), dateText("date.ymdPad", l.last), { muted: true }));
  rows.push(tipRow(null, t("list.sort.nd"), tn("common.nDays", l.days), { muted: true }));
  showTip(ev, tip(...rows));
}
const open = (it: Item) => openItem(router, it.kind, it.id, props.sel);
</script>

<template>
  <ChartShell ref="shell" :title="t('apps.life.title')" :desc="desc" :foot="foot" :busy="loading">
    <template #default="{ w, h }">
      <div v-if="data && !data.act.length && !data.stp.length" class="empty">{{ t(`apps.life.none.${kind}`) }}</div>
      <template v-else-if="data">
        <template v-for="L in [layout(w, h)]" :key="'l'">
          <svg class="lf" :width="w" :height="h">
            <template v-for="(g, gi) in L.grid" :key="gi">
              <line :x1="g.x" :x2="g.x" y1="0" :y2="h - AXH" :class="g.dotted ? 'vgrid2' : 'vgrid'" />
              <text v-if="g.label" class="ax" :x="g.x + 2" :y="h - 4">{{ g.label }}</text>
            </template>
            <rect v-if="L.shade" :x="L.shade.x" y="0" :width="L.shade.w" :height="h - AXH" class="shade" />
            <line :x1="L.xn" :x2="L.xn" y1="0" :y2="h - AXH" class="now" />
            <text class="ax b" :x="L.xn" :y="h - 4" text-anchor="middle">{{ L.endLabel }}</text>
            <text class="ax" :x="LG + L.plotW + 10" y="3">{{ t(kind === "app" ? "common.app" : "common.site") }}</text>
            <text class="ax" :x="w - 2" y="3" text-anchor="end">{{ t("apps.life.cols") }}</text>
            <line v-if="L.sepY != null" x1="0" :x2="w" :y1="L.sepY" :y2="L.sepY" class="sep" />
            <g v-for="g in L.rows" :key="g.row.l.id" class="row" @click="open(g.row.item)">
              <rect class="hit" x="0" :y="g.yc - L.rh / 2" :width="w" :height="L.rh" @mousemove="rowTip($event, L, g)" @mouseleave="hideTip" />
              <clipPath :id="g.clip">
                <rect v-for="(s, si) in g.segs" :key="si" :x="s.x" :y="g.yc - 4" :width="s.w" height="8" :rx="corner(2)" />
              </clipPath>
              <g :clip-path="`url(#${g.clip})`" class="nohit">
                <rect v-for="m in g.months" :key="m.k" :x="m.x" :y="g.yc - 4" :width="m.w" height="8" :fill="g.c" :opacity="m.op" />
              </g>
              <template v-for="(gp, k) in g.gaps" :key="'g' + k">
                <line :x1="gp.x0 + 2" :x2="gp.x1 - 2" :y1="g.yc" :y2="g.yc" class="gap nohit" />
                <text v-if="gp.label" class="ph halo nohit" :class="{ sm: gp.label.sm }" :x="gp.label.x" :y="gp.label.y" text-anchor="middle">{{ gp.label.t }}</text>
              </template>
              <text class="ph nohit" :x="g.xi - 4" :y="g.yc + 4" text-anchor="end">{{ g.since }}</text>
              <text v-if="g.stop" class="ph nohit" :x="g.stop.x" :y="g.yc + 4">{{ g.stop.t }}</text>
              <text class="rv nohit" :x="LG + L.plotW + 10" :y="g.yc + 4"><tspan :class="g.row.stopped ? 'm' : 'n'">{{ g.name }}</tspan></text>
              <text class="rv nohit" :x="w - 2" :y="g.yc + 4" text-anchor="end">
                <tspan class="m">{{ tn("common.nDays", g.row.l.days) }}</tspan><tspan dx="8" class="b">{{ durShort(g.row.l.total) }}</tspan>
              </text>
            </g>
          </svg>
          <span
            v-for="g in L.rows"
            :key="'i' + g.row.l.id"
            class="ic"
            :style="{ left: g.xi + 'px', top: g.yc - 7 + 'px', opacity: g.fade }"
          >
            <AppIcon :file="g.row.item.iconFile" :name="g.row.item.name" :size="14" :radius="kind === 'site' ? 7 : 3" />
          </span>
        </template>
      </template>
    </template>
  </ChartShell>
</template>

<style scoped>
.lf {
  display: block;
  overflow: visible;
}
.empty {
  height: 100%;
  display: grid;
  place-items: center;
  font-size: 12px;
  color: var(--muted-foreground);
}
.row {
  cursor: pointer;
}
.hit {
  fill: transparent;
}
.row:hover .hit {
  fill: var(--hover);
}
.nohit {
  pointer-events: none;
}
.ic {
  position: absolute;
  width: 14px;
  height: 14px;
  pointer-events: none;
}
.ic :deep(.ai) {
  display: block;
}
.vgrid {
  stroke: var(--border-soft);
  stroke-width: 1;
}
.vgrid2 {
  stroke: var(--border-soft);
  stroke-width: 1;
  stroke-dasharray: 2 3;
}
.shade {
  fill: var(--muted);
  opacity: 0.6;
}
.now {
  stroke: var(--muted-foreground);
  stroke-width: 1;
  stroke-dasharray: 3 3;
}
.sep {
  stroke: var(--border);
  stroke-width: 1;
}
.gap {
  stroke: var(--subtle-foreground);
  stroke-width: 1;
  stroke-dasharray: 1.5 3;
}
text {
  font-family: var(--font);
}
.ax {
  font-size: 10px;
  fill: var(--subtle-foreground);
}
.ax.b {
  fill: var(--muted-foreground);
  font-weight: 600;
}
.ph {
  font-size: 10px;
  fill: var(--muted-foreground);
}
.ph.sm {
  font-size: 9px;
}
.halo {
  paint-order: stroke;
  stroke: var(--card);
  stroke-width: 3px;
  stroke-linejoin: round;
}
.rv {
  font-size: 11px;
  font-variant-numeric: tabular-nums;
}
.rv .b {
  fill: var(--foreground);
  font-weight: 600;
}
.rv .m {
  fill: var(--muted-foreground);
  font-size: 10.5px;
}
.rv .n {
  fill: var(--foreground);
}
</style>
