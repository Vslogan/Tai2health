<script setup lang="ts">
// 零碎程序有多少 / 零碎网站有多少 (design 14 §5, mock fgen.py swarm()): one bare 14 px icon per item on a log time axis
// (apps 0.1m … max × 1.35, sites from 1m), beeswarm-stacked, three zones: 零碎 < 10m (soft grey panel) · 一般 10m–5h ·
// 大头 ≥ 5h (dashed separators). Items used in the period are solid, others 40 % (dark 50 %). The small zone folds into
// one line (`收起这 N 个`, remembered in localStorage `apps.swarmFold`); it auto-folds when its icons would need more than
// 3 rows of the zone's width (or > 70 items) unless the user chose otherwise. Sites under 1 minute are not drawn. Window §7.4: 日/周/短自定义 → 30 days; 月/年/长自定义 → the period.
import { computed, ref } from "vue";
import { useRouter } from "vue-router";
import AppIcon from "../AppIcon.vue";
import ChartShell from "./ChartShell.vue";
import { t as tx, tn } from "../../i18n";
import { type CatalogKind } from "../../lib/api";
import { chartWindow, durShort, LS_KEYS } from "../../lib/catalog";
import { hideTip, showTip, textPx, tip, tipIconTitle, tipRow } from "../../lib/charts";
import { corner } from "../../lib/corners";
import { state } from "../../lib/store";
import type { Sel } from "../../lib/time";
import { openItem, periodFacts, usageOf, useChartData, windowIn, windowWord, type Item } from "./chartData";

const props = withDefaults(
  defineProps<{
    kind: CatalogKind;
    sel: Sel;
    /** ⋯ 显示后台程序 / 显示本机地址: background apps / local sites are drawn too. */
    showBackground?: boolean;
  }>(),
  { showBackground: false },
);
const router = useRouter();

const pf = computed(() => periodFacts(props.sel));
const win = computed(() => chartWindow(props.sel, 30));
const winWord = computed(() => windowWord(pf.value, 30));
const winIn = computed(() => windowIn(pf.value, 30));

interface Dot { item: Item; m: number; sec: number; per: number }
interface Data { all: Dot[]; hidden: number }

const { data, loading } = useChartData<Data>(
  () => [props.kind, win.value.start, win.value.end, pf.value.start, pf.value.end, props.showBackground].join("|"),
  async () => {
    const [w, p] = await Promise.all([
      usageOf(props.kind, win.value.start, win.value.end, props.showBackground),
      pf.value.long || pf.value.days <= 0 ? Promise.resolve(null) : usageOf(props.kind, pf.value.start, pf.value.end, props.showBackground),
    ]);
    const per = new Map((p ?? []).map((u) => [u.item.id, u.seconds]));
    const dots = w.map((u) => ({ item: u.item, m: u.seconds / 60, sec: u.seconds, per: p ? (per.get(u.item.id) ?? 0) : u.seconds }));
    const min = props.kind === "site" ? 1 : 0;
    const all = dots.filter((d) => d.m >= min);
    return { all, hidden: dots.length - all.length };
  },
  () => pf.value.live,
);

// ---- fold state: per kind "fold" | "open"; absent = automatic (more than 3 rows' worth, or > 70 small items, folds)
function readFold(): Record<string, string> {
  try {
    const v = JSON.parse(localStorage.getItem(LS_KEYS.swarmFold) ?? "null");
    return v && typeof v === "object" ? v : {};
  } catch {
    return {};
  }
}
const foldPref = ref<Record<string, string>>(readFold());
const CUT: [number, number] = [10, 300];
const small = computed(() => (data.value?.all ?? []).filter((d) => d.m < CUT[0]));
const shell = ref<{ w: number; h: number } | null>(null);
/** px width of the 零碎 zone at the current card width (same scale as layout()). */
const smallZoneW = computed(() => {
  const pw = shell.value?.w ?? 0;
  if (pw <= 0) return 0;
  const { xl } = scale(pw);
  return xl(CUT[0]) - xl(props.kind === "site" ? 1 : 0.1);
});
const folded = computed(() => {
  const v = foldPref.value[props.kind];
  if (v === "fold") return true;
  if (v === "open") return false;
  const n = small.value.length;
  return n > 70 || (smallZoneW.value > 0 && n * (IS + 1.5) > smallZoneW.value * 3);
});
function toggleFold() {
  foldPref.value = { ...foldPref.value, [props.kind]: folded.value ? "open" : "fold" };
  try {
    localStorage.setItem(LS_KEYS.swarmFold, JSON.stringify(foldPref.value));
  } catch {
    /* not remembered */
  }
}

const zoneOf = (m: number) => (m < CUT[0] ? 0 : m < CUT[1] ? 1 : 2);
const zones = computed(() => {
  const z: Dot[][] = [[], [], []];
  for (const d of data.value?.all ?? []) z[zoneOf(d.m)].push(d);
  return z;
});
const sumSec = (ds: Dot[]) => ds.reduce((a, d) => a + d.sec, 0);
const usedN = computed(() => (data.value?.all ?? []).filter((d) => d.per > 0).length);

const desc = computed(() => {
  const all = tn(`apps.swarm.desc.${props.kind}`, data.value?.all.length ?? 0, { period: winIn.value });
  return pf.value.long ? all : `${all} · ${tx("apps.swarm.solid", { period: pf.value.within, n: usedN.value })}`;
});
const foot = computed(() => {
  const d = data.value;
  if (!d || !d.all.length) return "";
  const z = zones.value;
  const tot = Math.max(1, sumSec(d.all));
  const share = Math.round((100 * sumSec(z[2])) / tot);
  const big = z[2].length ? tn(`apps.swarm.big.${props.kind}`, z[2].length, { p: share }) : tx(`apps.swarm.noBig.${props.kind}`);
  const small = z[0].length ? tn(props.kind === "app" ? "apps.swarm.smallWhy" : "apps.swarm.small", z[0].length, { dur: durShort(sumSec(z[0])) }) : "";
  const s = [big, small].filter(Boolean).join(tx("common.semiSep"));
  return d.hidden ? `${s} · ${tn("apps.swarm.tiny", d.hidden)}` : s;
});

const LAB = ["apps.swarm.zone.small", "apps.swarm.zone.mid", "apps.swarm.zone.big"] as const;
const IS = 14;
const ST = 15.5;
const AXH = 16;
const TOPZ = 30;
const GLx = 8;

function scale(pw: number) {
  const all = data.value?.all ?? [];
  const L0 = props.kind === "site" ? 1 : 0.1;
  const L1 = Math.max(CUT[1] * 1.2, ...all.map((d) => d.m)) * 1.35;
  const plotW = pw - GLx - 8;
  const lg = (m: number) => Math.log10(Math.max(m, L0));
  const xl = (m: number) => GLx + (plotW * (lg(m) - lg(L0))) / (lg(L1) - lg(L0));
  return { all, L0, L1, plotW, xl };
}
/** The head of a zone: its name, the number and the time; what does not fit is left out. */
function zoneHead(k: number, list: Dot[], room: number) {
  const full = tx(LAB[k]);
  // a narrow zone keeps only the first word: "Large" of "Large · over 5h"
  const name = textPx(full, "400 10.5px") <= room ? full : full.split(" · ")[0];
  const n = tn(`apps.nItems.${props.kind}`, list.length);
  const sum = tx("apps.swarm.sum", { dur: durShort(sumSec(list)) });
  const toN = textPx(name, "400 10.5px") + 8 + textPx(n, "600 11px");
  return { name, n: toN <= room ? n : "", sum: toN + 4 + textPx(sum, "400 10.5px") <= room ? sum : "" };
}
function layout(pw: number, ph: number) {
  const { all, L0, L1, plotW, xl } = scale(pw);
  const base = ph - AXH - 3;
  const mid = (TOPZ + base) / 2;
  const zs = [
    [L0, CUT[0]],
    [CUT[0], CUT[1]],
    [CUT[1], L1],
  ].map(([a, b], k) => ({ k, xa: xl(a), xb: xl(b), list: zones.value[k], head: zoneHead(k, zones.value[k], xl(b) - xl(a) - (k === 0 ? 4 : 8)) }));
  const draw = folded.value ? all.filter((d) => d.m >= CUT[0]) : all;
  const maxlvl = Math.max(0, Math.floor((base - TOPZ - IS) / 2 / ST));
  const lvls = [0];
  for (let k = 1; k <= maxlvl; k++) lvls.push(-k, k);
  const dxs = [0];
  for (let k = 1; k < 12; k++) dxs.push(-4 * k, 4 * k);
  const placed: { x: number; l: number }[] = [];
  const icons: { d: Dot; x: number; y: number }[] = [];
  for (const d of [...draw].sort((a, b) => b.m - a.m)) {
    const x = xl(d.m);
    let best: { x: number; l: number } | null = null;
    for (const dx of dxs) {
      const xx = x + dx;
      if (xx - IS / 2 < GLx - 4 || xx + IS / 2 > pw) continue;
      for (const l of lvls)
        if (!placed.some((p) => Math.abs(p.x - xx) < IS + 1.5 && p.l === l)) {
          best = { x: xx, l };
          break;
        }
      if (best) break;
    }
    if (!best) best = { x, l: lvls[lvls.length - 1] };
    placed.push(best);
    icons.push({ d, x: best.x - IS / 2, y: mid - IS / 2 + best.l * ST });
  }
  const ticks = (
    [
      [1, "1m"],
      [10, "10m"],
      [60, "1h"],
      [300, "5h"],
      [600, "10h"],
      [3000, "50h"],
      [30000, "500h"],
    ] as [number, string][]
  )
    .filter(([m]) => m >= L0 && m <= L1)
    .map(([m, t]) => ({ x: xl(m), t }));
  return { zs, icons, ticks, base, mid, plotW };
}

const faded = computed(() => (state.dark ? 0.5 : 0.4));
function dotTip(ev: MouseEvent, d: Dot) {
  const rows = [tipIconTitle(d.item.name, d.item.iconFile, props.kind), tipRow(null, winWord.value, durShort(d.sec), { strong: true })];
  if (!pf.value.long) rows.push(tipRow(null, pf.value.word, d.per > 0 ? durShort(d.per) : tx("apps.notUsed"), { muted: d.per <= 0 }));
  showTip(ev, tip(...rows));
}
const open = (it: Item) => openItem(router, it.kind, it.id, props.sel);
</script>

<template>
  <ChartShell ref="shell" :title="tx(`apps.swarm.title.${kind}`)" :desc="desc" :foot="foot" :busy="loading">
    <template v-if="small.length" #right>
      <button type="button" class="chipb" @click="toggleFold">{{ tx(folded ? "apps.swarm.unfold" : "apps.swarm.fold", { n: small.length }) }}</button>
    </template>
    <template #default="{ w, h }">
      <div v-if="data && !data.all.length" class="empty">{{ tx(`apps.chart.none.${kind}`, { period: winIn }) }}</div>
      <template v-else-if="data">
        <template v-for="L in [layout(w, h)]" :key="'l'">
          <svg class="sw" :width="w" :height="h">
            <template v-for="z in L.zs" :key="z.k">
              <rect v-if="z.k === 0" :x="z.xa - 6" :y="TOPZ - 6" :width="z.xb - z.xa + 6" :height="L.base - TOPZ + 6" :rx="corner(5)" class="zone" />
              <line v-else :x1="z.xa" :x2="z.xa" y1="0" :y2="L.base" class="zl" />
              <text class="rv" :x="z.xa + (z.k === 0 ? 0 : 6)" y="11">
                <tspan class="m">{{ z.head.name }}</tspan>
                <tspan v-if="z.head.n" dx="8" class="b">{{ z.head.n }}</tspan>
                <tspan v-if="z.head.sum" dx="4" class="m">{{ z.head.sum }}</tspan>
              </text>
            </template>
            <template v-for="t in L.ticks" :key="t.t">
              <line :x1="t.x" :x2="t.x" :y1="L.base" :y2="L.base + 4" class="axl" />
              <text class="ax" :x="t.x" :y="h - 3" text-anchor="middle">{{ t.t }}</text>
            </template>
            <line :x1="GLx - 6" :x2="GLx + L.plotW" :y1="L.base" :y2="L.base" class="axl" />
          </svg>
          <button
            v-if="folded"
            type="button"
            class="fold"
            :style="{ left: L.zs[0].xa - 6 + 'px', top: TOPZ - 6 + 'px', width: L.zs[0].xb - L.zs[0].xa + 6 + 'px', height: L.base - TOPZ + 6 + 'px' }"
            @click="toggleFold"
          >
            <span><b>{{ tn(`apps.nItems.${kind}`, small.length) }}</b><span class="m">{{ tx("apps.swarm.sumFold", { dur: durShort(sumSec(small)) }) }}</span></span>
            <span class="m">{{ tx("apps.swarm.folded") }}</span>
          </button>
          <button
            v-for="ic in L.icons"
            :key="ic.d.item.id"
            type="button"
            class="ic"
            :style="{ left: ic.x + 'px', top: ic.y + 'px', opacity: ic.d.per > 0 ? 1 : faded }"
            @mousemove="dotTip($event, ic.d)"
            @mouseleave="hideTip"
            @click="open(ic.d.item)"
          >
            <AppIcon :file="ic.d.item.iconFile" :name="ic.d.item.name" :size="IS" :radius="kind === 'site' ? 7 : 3" />
          </button>
        </template>
      </template>
    </template>
  </ChartShell>
</template>

<style scoped>
.sw {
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
.zone {
  fill: var(--muted);
  opacity: 0.6;
}
.zl {
  stroke: var(--border);
  stroke-dasharray: 2 3;
}
.axl {
  stroke: var(--border);
  stroke-width: 1;
}
text {
  font-family: var(--font);
}
.ax {
  font-size: 10px;
  fill: var(--subtle-foreground);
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
.ic {
  position: absolute;
  width: 14px;
  height: 14px;
  display: block;
  padding: 0;
  cursor: pointer;
  border-radius: 3px;
  transition: transform 100ms;
}
.ic:hover {
  transform: scale(1.25);
  z-index: 1;
  opacity: 1 !important;
}
.ic :deep(.ai) {
  display: block;
}
.fold {
  position: absolute;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 4px;
  font-size: 11px;
  color: var(--foreground);
  border-radius: 5px;
  cursor: pointer;
}
.fold b {
  font-weight: 600;
  margin-right: 5px;
}
.fold .m {
  color: var(--muted-foreground);
  font-size: 10.5px;
}
.fold:hover .m:last-child {
  color: var(--foreground);
}
.chipb {
  font-size: 11px;
  height: 22px;
  padding: 0 8px;
  border-radius: 6px;
  box-shadow: inset 0 0 0 1px var(--border);
  display: inline-flex;
  align-items: center;
  white-space: nowrap;
  color: var(--foreground);
  background: var(--card);
}
.chipb:hover {
  background: var(--hover);
}
</style>
