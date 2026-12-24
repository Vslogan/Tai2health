<script setup lang="ts">
// 成员页左下 · X几点用 + 成员的变化 (design 16 §8.2, mock p3.py members_cards hcard). 24-hour area: grey = every app /
// site, the category = its colour at 35 % + a 1.6 px line; values = seconds at that hour / recorded days. Two peaks of the
// category (>= 4 h apart) get a dot + `15 点 13m`. Under the chart: 成员的变化 (至多 6 rows, newest first). Foot =
// hour_foot (start hour · peak vs all · fades after), parts dropped from the front / back until it fits.
import { computed, ref } from "vue";
import { t, tn } from "../../i18n";
import type { CatalogKind, CategoryHours, MemberChange } from "../../lib/api";
import { hourFoot, hourPeaks } from "../../lib/categories";
import { durShort } from "../../lib/catalog";
import { showTip, tip, tipRow, tipTitle } from "../../lib/charts";
import ChangesList from "./ChangesList.vue";
import DCard from "../appdetail/DCard.vue";
import Plot from "../appdetail/Plot.vue";
import { tw, type FootPart, type Sh } from "../appdetail/geo";
import { useSize } from "../overview/useSize";
import { clockWord } from "./members";

const props = defineProps<{
  kind: CatalogKind;
  name: string;
  color: string;
  /** The period inside a sentence: 本周 / this week. */
  within: string;
  hours: CategoryHours | null;
  changes: MemberChange[];
  /** Display name + icon of a record id. */
  lookup: (id: number) => { name: string; iconFile: string };
  busy?: boolean;
}>();
const emit = defineEmits<{ open: [id: number] }>();

const allWord = computed(() => t(`members.hours.all.${props.kind}`));
const cat = computed(() => props.hours?.cat ?? Array(24).fill(0));
const all = computed(() => props.hours?.all ?? Array(24).fill(0));
const empty = computed(() => !cat.value.some((v) => v > 0));
const peaks = computed(() => hourPeaks(cat.value));
const ROW = 28;
const EVHEAD = 24;
/** 成员的变化 rows that fit under a chart of at least 120 px (至多 6). */
const evRows = (h: number) => Math.max(0, Math.min(6, props.changes.length, Math.floor((h - 120 - EVHEAD - 6) / ROW)));
const evHOf = (h: number) => (evRows(h) ? EVHEAD + 6 + ROW * evRows(h) : 0);

interface L { shapes: Sh[]; px: (k: number) => number; ch: number }
function layout(w: number, h: number): L {
  const S: Sh[] = [];
  const ch = Math.max(60, h - evHOf(h));
  const GL = 4;
  const AX = 16;
  const TOP = 21;
  const pw = w - GL * 2;
  const ph = ch - AX - TOP;
  const mx = Math.max(1, ...all.value, ...cat.value);
  const px = (k: number) => GL + (pw * k) / 23;
  const py = (v: number) => TOP + ph - (ph * v) / mx;
  const area = (vals: number[]) => {
    const pts = vals.map((v, k) => `${px(k).toFixed(1)},${py(v).toFixed(1)}`);
    return { a: `M${pts.join(" L")} L${px(23).toFixed(1)},${py(0).toFixed(1)} L${px(0).toFixed(1)},${py(0).toFixed(1)} Z`, l: `M${pts.join(" L")}` };
  };
  const A = area(all.value);
  const C = area(cat.value);
  S.push({ t: "p", d: A.a, cls: "allA" });
  S.push({ t: "p", d: A.l, cls: "allL" });
  if (!empty.value) {
    S.push({ t: "p", d: C.a, fill: props.color, op: 0.35 });
    S.push({ t: "p", d: C.l, fill: "none", stroke: props.color, sw: 1.6, join: "round" });
  }
  S.push({ t: "l", x1: GL, x2: GL + pw, y1: py(0), y2: py(0), cls: "axl" });
  for (const k of [0, 6, 12, 18, 23]) S.push({ t: "x", x: px(k), y: ch - 3, s: k === 23 ? t("clock.h", { h: k }) : String(k), a: k === 0 ? "start" : k === 23 ? "end" : "middle", cls: "ax" });
  const placed: { x0: number; x1: number; y: number }[] = [];
  for (const k of peaks.value) {
    const x = px(k);
    const y = py(cat.value[k]);
    S.push({ t: "c", cx: x, cy: y, r: 2.6, fill: props.color });
    const s = `${t("clock.h", { h: k })} ${durShort(cat.value[k])}`;
    const half = tw(s, 10.5) / 2;
    const cx = Math.min(w - half, Math.max(half, x));
    const ly = Math.max(10, y - 6);
    // the second peak's label is dropped when it would overlap the first
    if (placed.some((p) => cx - half < p.x1 + 4 && cx + half > p.x0 - 4 && Math.abs(ly - p.y) < 13)) continue;
    placed.push({ x0: cx - half, x1: cx + half, y: ly });
    S.push({ t: "x", x: cx, y: ly, s, a: "middle", cls: "val halo" });
  }
  // legend
  S.push({ t: "r", x: GL, y: 4, w: 9, h: 9, rx: 2, fill: props.color, op: 0.6 });
  S.push({ t: "x", x: GL + 13, y: 12.5, s: props.name, cls: "lg" });
  const lx = GL + 13 + tw(props.name, 10.5) + 14;
  S.push({ t: "r", x: lx, y: 4, w: 9, h: 9, rx: 2, cls: "allA" });
  S.push({ t: "x", x: lx + 13, y: 12.5, s: allWord.value, cls: "lg" });
  if (empty.value) S.push({ t: "x", x: w / 2, y: TOP + ph - 8, s: t("members.hours.none", { name: props.name, period: props.within }), a: "middle", cls: "ph halo" });
  return { shapes: S, px, ch };
}

function onMove(L: L, x: number, y: number, ev: MouseEvent) {
  if (y > L.ch) return;
  const k = Math.max(0, Math.min(23, Math.round(((x - 4) / Math.max(1, L.px(23) - 4)) * 23)));
  showTip(
    ev,
    tip(
      tipTitle(`${k}:00 – ${k + 1}:00`),
      tipRow(props.color, props.name, durShort(cat.value[k]), { strong: true }),
      tipRow(null, allWord.value, durShort(all.value[k]), { muted: true }),
    ),
  );
}

const box = ref<HTMLElement>();
const { w: boxW } = useSize(box);
const foot = computed(() => footOf(Math.max(120, boxW.value - 24)));
function footOf(w: number): FootPart[] {
  const f = hourFoot(cat.value, all.value);
  if (f.peak == null) return [t("members.hours.noneFoot", { period: props.within })];
  const d = f.allPeak == null ? 0 : f.peak - f.allPeak;
  const h = f.peak;
  const parts = [
    f.start != null ? t("members.hours.start", { clock: clockWord(f.start) }) : null,
    d ? tn(`members.hours.${d > 0 ? "later" : "earlier"}.${props.kind}`, Math.abs(d), { h }) : t(`members.hours.same.${props.kind}`, { h }),
    f.fade != null ? t("members.hours.fade", { clock: clockWord(f.fade) }) : null,
  ];
  for (const drop of [[], [0], [0, 2]]) {
    const s = parts.filter((p, i) => p && !drop.includes(i)).join(t("common.factSep"));
    if (tw(s, 11.5) <= w) return [s];
  }
  return [t("members.hours.top", { h })];
}
</script>

<template>
  <div ref="box" class="hw">
  <DCard :desc="t('members.hours.desc', { period: within })" :foot="foot" :busy="busy">
    <template #title><span>{{ t("members.hours.title", { name }) }}</span></template>
    <template #default="{ w, h }">
      <Plot :w="w" :h="layout(w, h).ch" :shapes="layout(w, h).shapes" @move="(x, y, ev) => onMove(layout(w, h), x, y, ev)" />
      <ChangesList v-if="evRows(h)" :changes="changes.slice(0, evRows(h))" :lookup="lookup" :style="{ height: evHOf(h) + 'px' }" @open="(id) => emit('open', id)" />
    </template>
  </DCard>
  </div>
</template>

<style scoped>
.hw {
  height: 100%;
  min-height: 0;
}
:deep(.allA) {
  fill: color-mix(in oklab, var(--muted-foreground) 30%, var(--card));
  opacity: 0.55;
}
:deep(.allL) {
  fill: none;
  stroke: var(--subtle-foreground);
  stroke-width: 1;
}
:deep(.lg) {
  font-size: 10.5px;
  fill: var(--muted-foreground);
}
</style>
