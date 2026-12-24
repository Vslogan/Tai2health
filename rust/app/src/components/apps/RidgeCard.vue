<script setup lang="ts">
// 一天里几点用 (design 14 §3, mock fgen.py ridge()): one ridge per top item (smoothed 24-hour profile, seconds per
// recorded day), names in a 92 px left gutter, `平均/天 · 这天` values in a right gutter. Peak = dot + `17 点`, drawn
// after every ridge so no fill covers them. 0–6 shaded `夜里`. Window §7.4: 日/周/自定义 ≤ 31 天 → 30 / 90 recorded days
// ending at the period end (yesterday while live); 月/年/长自定义 → the period, one value column.
import { computed, ref } from "vue";
import { useRouter } from "vue-router";
import AppIcon from "../AppIcon.vue";
import Segmented from "../ui/Segmented.vue";
import ChartShell from "./ChartShell.vue";
import { t as tx, tn } from "../../i18n";
import { api, type CatalogKind } from "../../lib/api";
import { chartWindow, durShort } from "../../lib/catalog";
import { hideTip, showTip, tip, tipIconTitle, tipRow, tipSub } from "../../lib/charts";
import { itemColor } from "../../lib/iconColor";
import { state } from "../../lib/store";
import type { Sel } from "../../lib/time";
import { fitText, openItem, periodFacts, usageOf, useChartData, windowIn, windowWord, type Item } from "./chartData";

const props = withDefaults(
  defineProps<{
    kind: CatalogKind;
    /** The page's period (day / week / month / year / custom + anchor / end). */
    sel: Sel;
    /** ⋯ 显示后台程序 / 显示本机地址: hidden items take part when on. */
    showBackground?: boolean;
  }>(),
  { showBackground: false },
);
const router = useRouter();

const days = ref<number>(30);
/** ridges that fit the card (set by layout; the footer speaks only about drawn rows) */
const drawn = ref(7);
const pf = computed(() => periodFacts(props.sel));
const win = computed(() => chartWindow(props.sel, days.value, true));
const showCur = computed(() => !pf.value.long);

interface Ridge { item: Item; hours: number[]; avg: number; cur: number }
interface Data { rows: Ridge[]; days: number }

const { data, loading } = useChartData<Data>(
  () => [props.kind, win.value.start, win.value.end, pf.value.start, pf.value.end, props.showBackground].join("|"),
  async () => {
    const w = win.value;
    const [top, cur] = await Promise.all([
      usageOf(props.kind, w.start, w.end, props.showBackground),
      showCur.value && pf.value.days > 0 ? usageOf(props.kind, pf.value.start, pf.value.end, props.showBackground) : Promise.resolve([]),
    ]);
    const head = top.slice(0, 7);
    if (!head.length) return { rows: [], days: 0 };
    const prof = await api.hourProfiles(props.kind, head.map((u) => u.item.id), w.start, w.end);
    const byId = new Map(prof.rows.map((r) => [r.id, r]));
    const curBy = new Map(cur.map((u) => [u.item.id, u.seconds]));
    const nd = Math.max(1, prof.days);
    const perDay = Math.max(1, pf.value.days);
    return {
      days: prof.days,
      rows: head.map((u) => {
        const r = byId.get(u.item.id);
        return { item: u.item, hours: r?.hours ?? new Array(24).fill(0), avg: (r?.total ?? u.seconds) / nd, cur: (curBy.get(u.item.id) ?? 0) / perDay };
      }),
    };
  },
  () => pf.value.live,
);

const winWord = computed(() => windowWord(pf.value, days.value));
const winIn = computed(() => windowIn(pf.value, days.value));
const curHead = computed(() => {
  const p = props.sel.period;
  if (p === "day") return pf.value.word;
  if (p === "week") return tx(pf.value.live ? "apps.ridge.head.thisWeek" : "apps.ridge.head.thatWeek");
  return tx(pf.value.days > 1 ? "apps.ridge.head.span" : "period.name.thatDay");
});
const desc = computed(() => tx("apps.ridge.desc", { period: winIn.value }));

const GL = 92;
const AXH = 16;
type Part = "morning" | "afternoon" | "evening" | "night";
const part = (pk: number): Part => (pk >= 6 && pk < 12 ? "morning" : pk >= 12 && pk < 18 ? "afternoon" : pk >= 18 && pk < 23 ? "evening" : "night");

function layout(pw: number, ph: number) {
  const rows = data.value?.rows ?? [];
  const GR = showCur.value ? 112 : 64;
  const plotW = Math.max(40, pw - GL - GR);
  const RH = Math.min(36, (ph - AXH) * 0.22);
  const nfit = Math.max(4, Math.min(7, Math.floor((ph - AXH - RH - 14) / 26) + 1));
  const rid = rows.slice(0, nfit);
  if (drawn.value !== rid.length) queueMicrotask(() => (drawn.value = rid.length));
  const n = rid.length;
  const spc = (ph - AXH - RH - 14) / Math.max(1, n - 1);
  const xh = (h: number) => GL + (plotW * h) / 24;
  const sms = rid.map((r) => r.hours.map((_, k) => (r.hours[(k + 23) % 24] + 2 * r.hours[k] + r.hours[(k + 1) % 24]) / 4));
  const pmax = Math.max(1e-9, ...rid.flatMap((r) => r.hours));
  const dark = state.dark;
  const ridges = rid.map((r, i) => {
    const base = RH + 12 + i * spc;
    const c = itemColor(r.item.iconFile, r.item.cat, i, r.item.name);
    const sm = sms[i];
    const pts = sm.map((v, k) => [xh(k + 0.5), base - (RH * v) / pmax] as const);
    let d = `M${xh(0).toFixed(1)},${base.toFixed(1)} L${xh(0).toFixed(1)},${pts[0][1].toFixed(1)} `;
    pts.forEach(([x, y], k) => {
      if (k === 0) d += `L${x.toFixed(1)},${y.toFixed(1)} `;
      else {
        const [x0, y0] = pts[k - 1];
        const mx = (x0 + x) / 2;
        d += `C${mx.toFixed(1)},${y0.toFixed(1)} ${mx.toFixed(1)},${y.toFixed(1)} ${x.toFixed(1)},${y.toFixed(1)} `;
      }
    });
    d += `L${xh(24).toFixed(1)},${pts[23][1].toFixed(1)} L${xh(24).toFixed(1)},${base.toFixed(1)} Z`;
    let pk = 0;
    for (let k = 1; k < 24; k++) if (sm[k] > sm[pk]) pk = k;
    const [px, py] = pts[pk];
    const lx = px < GL + plotW - 30 ? px + 5 : px - 5;
    return {
      r,
      i,
      base,
      c,
      d,
      fill: `color-mix(in oklab, ${c} ${dark ? 42 : 34}%, var(--card))`,
      pk,
      px,
      py,
      lx,
      anchor: lx > px ? "start" : "end",
      name: fitText(r.item.short, GL - 24, 11),
      avg: durShort(r.avg),
      // like in the list: 没用 only when there is nothing at all, `<1m` for a few seconds
      cur: r.cur > 0 ? durShort(r.cur) : tx("apps.notUsed"),
      curOn: r.cur >= 60,
    };
  });
  const ticks: { x: number; t: string; end: boolean }[] = [];
  for (let h = 0; h <= 24; h += plotW > 300 ? 3 : 6) ticks.push({ x: xh(h), t: h < 24 ? String(h) : tx("clock.h", { h }), end: h === 24 });
  return { ridges, ticks, plotW, xh, RH, spc, GR };
}

const foot = computed(() => {
  const rows = data.value?.rows ?? [];
  if (!rows.length) return "";
  // footer speaks about the rows drawn at the default height (6–7); the peaks are computed like the ridges
  const groups = new Map<Part, string[]>();
  for (const r of rows.slice(0, drawn.value)) {
    const sm = r.hours.map((_, k) => (r.hours[(k + 23) % 24] + 2 * r.hours[k] + r.hours[(k + 1) % 24]) / 4);
    let pk = 0;
    for (let k = 1; k < 24; k++) if (sm[k] > sm[pk]) pk = k;
    const p = part(pk);
    groups.set(p, [...(groups.get(p) ?? []), r.item.short]);
  }
  return [...groups.entries()]
    .sort((a, b) => b[1].length - a[1].length)
    .slice(0, 3)
    .map(([k, v]) => tx(`apps.ridge.part.${k}`, { names: v.slice(0, 2).join(tx("common.listSep")) }))
    .join(tx("common.semiSep"));
});

const emptyText = computed(() => tx(`apps.chart.none.${props.kind}`, { period: winIn.value }));

function rowAt(y: number, RH: number, spc: number, n: number): number {
  if (n <= 1) return 0;
  const i = Math.ceil((y - RH - 12) / spc);
  return Math.max(0, Math.min(n - 1, i));
}
function onMove(ev: MouseEvent, L: ReturnType<typeof layout>) {
  const box = (ev.currentTarget as SVGElement).getBoundingClientRect();
  const x = ev.clientX - box.left;
  const y = ev.clientY - box.top;
  if (x < GL || x > GL + L.plotW || !L.ridges.length) return hideTip();
  const g = L.ridges[rowAt(y, L.RH, L.spc, L.ridges.length)];
  const h = Math.max(0, Math.min(23, Math.floor(((x - GL) / L.plotW) * 24)));
  showTip(
    ev,
    tip(
      tipIconTitle(g.r.item.name, g.r.item.iconFile, props.kind),
      tipRow(g.c, tx("apps.ridge.tip.hour", { h }), durShort(g.r.hours[h]), { strong: true }),
      tipRow(null, tx("apps.ridge.tip.day"), durShort(g.r.avg), { muted: true }),
      tipSub(tx("apps.ridge.tip.window", { period: winWord.value })),
    ),
  );
}
const open = (it: Item) => openItem(router, it.kind, it.id, props.sel);
function onClick(ev: MouseEvent, L: ReturnType<typeof layout>) {
  const box = (ev.currentTarget as SVGElement).getBoundingClientRect();
  const x = ev.clientX - box.left;
  if (x < GL || x > GL + L.plotW || !L.ridges.length) return;
  open(L.ridges[rowAt(ev.clientY - box.top, L.RH, L.spc, L.ridges.length)].r.item);
}
</script>

<template>
  <ChartShell :title="tx('apps.ridge.title')" :desc="desc" :foot="foot" :busy="loading">
    <template v-if="!pf.long" #right>
      <Segmented v-model="days" size="sm" :options="[30, 90].map((n) => ({ value: n, label: tn('common.nDays', n) }))" />
    </template>
    <template #default="{ w, h }">
      <div v-if="data && !data.rows.length" class="empty">{{ emptyText }}</div>
      <template v-else-if="data">
        <template v-for="L in [layout(w, h)]" :key="'l'">
          <svg class="rd" :width="w" :height="h" @mousemove="onMove($event, L)" @mouseleave="hideTip" @click="onClick($event, L)">
            <rect :x="L.xh(0)" y="0" :width="L.xh(6) - L.xh(0)" :height="h - AXH" class="night" />
            <template v-for="t in L.ticks" :key="t.x">
              <line :x1="t.x" :x2="t.x" y1="0" :y2="h - AXH" class="vgrid" />
              <text class="ax" :x="t.x" :y="h - 4" :text-anchor="t.end ? 'end' : 'middle'">{{ t.t }}</text>
            </template>
            <text class="ax" :x="L.xh(3)" y="10" text-anchor="middle">{{ tx("apps.ridge.night") }}</text>
            <template v-if="showCur">
              <text class="ax" :x="w - 52" y="2" text-anchor="end">{{ tx("apps.ridge.avg") }}</text>
              <text class="ax" :x="w" y="2" text-anchor="end">{{ curHead }}</text>
            </template>
            <g v-for="g in L.ridges" :key="g.r.item.id">
              <path :d="g.d" :fill="g.fill" :stroke="g.c" stroke-width="1.4" stroke-linejoin="round" />
              <circle :cx="g.px" :cy="g.py" r="2.6" :fill="g.c" stroke="var(--card)" stroke-width="1" />
              <text class="nm" x="21" :y="g.base - 4">{{ g.name }}</text>
              <template v-if="showCur">
                <text class="rv b" :x="w - 52" :y="g.base - 4" text-anchor="end">{{ g.avg }}</text>
                <text class="rv" :class="g.curOn ? 'n' : 'm'" :x="w" :y="g.base - 4" text-anchor="end">{{ g.cur }}</text>
              </template>
              <text v-else class="rv" :x="w" :y="g.base - 4" text-anchor="end"><tspan class="b">{{ g.avg }}</tspan><tspan class="m">{{ tx("apps.ridge.perDay") }}</tspan></text>
            </g>
            <text v-for="g in L.ridges" :key="'p' + g.r.item.id" class="pk halo" :x="g.lx" :y="g.py - 3" :text-anchor="g.anchor">{{ tx("clock.h", { h: g.pk }) }}</text>
          </svg>
          <button
            v-for="g in L.ridges"
            :key="'i' + g.r.item.id"
            type="button"
            class="hit"
            :style="{ left: '0px', top: g.base - 17 + 'px', width: GL - 4 + 'px' }"
            :title="g.r.item.name"
            @click="open(g.r.item)"
          >
            <AppIcon :file="g.r.item.iconFile" :name="g.r.item.name" :size="14" :radius="kind === 'site' ? 7 : 3" />
          </button>
        </template>
      </template>
    </template>
  </ChartShell>
</template>

<style scoped>
.rd {
  display: block;
  overflow: visible;
  cursor: pointer;
}
.empty {
  height: 100%;
  display: grid;
  place-items: center;
  font-size: 12px;
  color: var(--muted-foreground);
}
.hit {
  position: absolute;
  height: 18px;
  display: flex;
  align-items: center;
  padding-left: 2px;
  border-radius: 4px;
  cursor: pointer;
}
.hit:hover {
  background: var(--hover);
}
.night {
  fill: var(--muted);
  opacity: 0.6;
}
.vgrid {
  stroke: var(--border-soft);
  stroke-width: 1;
}
text {
  font-family: var(--font);
}
.ax {
  font-size: 10px;
  fill: var(--subtle-foreground);
}
.nm {
  font-size: 11px;
  fill: var(--foreground);
  pointer-events: none;
}
.rv {
  font-size: 11px;
  font-variant-numeric: tabular-nums;
}
.rv.b,
.rv .b {
  fill: var(--foreground);
  font-weight: 600;
}
.rv.m,
.rv .m {
  fill: var(--muted-foreground);
  font-size: 10.5px;
}
.rv.n {
  fill: var(--foreground);
}
.pk {
  font-size: 9.5px;
  fill: var(--muted-foreground);
  pointer-events: none;
}
.halo {
  paint-order: stroke;
  stroke: var(--card);
  stroke-width: 3px;
  stroke-linejoin: round;
}
</style>
