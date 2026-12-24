<script setup lang="ts">
// i card for browsers 在 Chrome 里看了什么 (vA charts_r2.py waffle): 100 cells (one = 1 %), filled row by row, one run
// per site in its icon colour with the icon in the middle of its run; a black / white icon's cells are outlined with the
// small icon inside (no borrowed colour); 本机网页 and 其他 N 个 stay quiet. Legend on the right: icon · name · % · time.
// Estimated from the hours where only this browser was open (backend `inside`).
import { computed } from "vue";
import { t, tn } from "../../i18n";
import { useRouter } from "vue-router";
import type { DetailInside, WebSite } from "../../lib/api";
import { siteName } from "../../lib/actions";
import { showTip, tip, tipIconTitle, tipRow, tipSub } from "../../lib/charts";
import { dur, periodWithin } from "../../lib/detail";
import { isMono, itemColor } from "../../lib/iconColor";
import { selToQuery, type Sel } from "../../lib/time";
import DCard from "./DCard.vue";
import Plot from "./Plot.vue";
import { clip, dark, mix, narrow, psp, type FootPart, type IconAt, type Sh } from "./geo";

const props = defineProps<{
  sel: Sel;
  color: string;
  name: string;
  inside: DetailInside;
  sites: WebSite[];
  busy?: boolean;
}>();
const router = useRouter();
const siteBy = computed(() => new Map(props.sites.map((s) => [s.id, s])));

interface Grp {
  key: string;
  name: string;
  site: WebSite | null;
  secs: number;
  cells: number;
  rest?: boolean;
  local?: boolean;
  color: string | null;
}
const groups = computed<Grp[]>(() => {
  const I = props.inside;
  const tot = I.webSecs || 1;
  const g: Grp[] = [];
  for (const r of I.sites) {
    if (r.local || r.secs / tot < 0.02 || g.length >= 7) continue;
    const s = siteBy.value.get(r.id) ?? null;
    g.push({ key: "s" + r.id, name: s ? siteName(s) : `#${r.id}`, site: s, secs: r.secs, cells: 0, color: null });
  }
  const loc = I.sites.filter((r) => r.local).reduce((a, r) => a + r.secs, 0);
  if (loc / tot >= 0.02) g.push({ key: "local", name: t("detail.inside.local"), site: null, secs: loc, cells: 0, local: true, color: null });
  g.sort((a, b) => b.secs - a.secs);
  const rest = tot - g.reduce((a, x) => a + x.secs, 0);
  if (rest > 0) g.push({ key: "rest", name: tn("detail.inside.rest", Math.max(0, I.count - g.length)), site: null, secs: rest, cells: 0, rest: true, color: null });
  // largest-remainder rounding to 100 cells
  const raw = g.map((x) => (100 * x.secs) / tot);
  g.forEach((x, i) => (x.cells = Math.floor(raw[i])));
  const left = 100 - g.reduce((a, x) => a + x.cells, 0);
  [...g.keys()]
    .sort((a, b) => raw[b] - g[b].cells - (raw[a] - g[a].cells))
    .slice(0, Math.max(0, left))
    .forEach((i) => g[i].cells++);
  g.forEach((x, i) => {
    if (x.site && !isMono(x.site.iconFile)) x.color = itemColor(x.site.iconFile, null, i, x.name);
  });
  return g;
});

interface L {
  shapes: Sh[];
  icons: IconAt[];
  cells: { x: number; y: number; s: number; g: Grp }[];
  legend: { y: number; h: number; g: Grp }[];
  lx: number;
}
function layout(w: number, h: number): L {
  const S: Sh[] = [];
  const icons: IconAt[] = [];
  const cs = Math.min((h - 4) / 10, (w * 0.5) / 10);
  const gp = cs > 18 ? 2.4 : 1.8;
  const oy = (h - 10 * cs) / 2;
  const cells: L["cells"] = [];
  let k = 0;
  const restFill = mix(props.color, dark.value ? 16 : 11);
  for (const g of groups.value) {
    const mine: { x: number; y: number }[] = [];
    for (let q = 0; q < g.cells && k < 100; q++, k++) {
      const cx = (k % 10) * cs;
      const cy = oy + Math.floor(k / 10) * cs;
      mine.push({ x: cx, y: cy });
      cells.push({ x: cx, y: cy, s: cs, g });
      const r = { t: "r" as const, x: cx + gp / 2, y: cy + gp / 2, w: cs - gp, h: cs - gp, rx: 3 };
      if (g.rest) S.push({ ...r, fill: restFill });
      else if (g.color) S.push({ ...r, fill: mix(g.color, dark.value ? 40 : 30) });
      else {
        S.push({ ...r, cls: "wout" });
        const isz = Math.round(Math.min(14, cs * 0.56));
        if (g.site) icons.push({ key: `c${k}`, x: cx + cs / 2 - isz / 2, y: cy + cs / 2 - isz / 2, size: isz, file: g.site.iconFile, name: g.name, round: true, op: 0.85 });
      }
    }
    if (g.color && g.site && mine.length) {
      const mx = mine.reduce((a, c) => a + c.x, 0) / mine.length;
      const my = mine.reduce((a, c) => a + c.y, 0) / mine.length;
      const b = mine.reduce((best, c) => ((c.x - mx) ** 2 + (c.y - my) ** 2 < (best.x - mx) ** 2 + (best.y - my) ** 2 ? c : best));
      const isz = Math.round(Math.min(16, cs - 6));
      icons.push({ key: `m${g.key}`, x: b.x + cs / 2 - isz / 2, y: b.y + cs / 2 - isz / 2, size: isz, file: g.site.iconFile, name: g.name, round: true });
    }
    if (g.rest && mine.length) {
      const lastY = mine[mine.length - 1].y;
      const row = mine.filter((c) => c.y === lastY);
      if (row.length * cs >= 60) S.push({ t: "x", x: row[row.length - 1].x + cs - 5, y: lastY + cs / 2 + 3.5, s: g.name, a: "end", cls: "ph" });
    }
  }
  // legend
  const lx = 10 * cs + 18;
  const lw = w - lx;
  const n = groups.value.length;
  const rh = Math.min(26, (h - 4) / Math.max(1, n));
  const y0 = (h - rh * n) / 2;
  const legend: L["legend"] = [];
  groups.value.forEach((g, gi) => {
    const yc = y0 + rh * (gi + 0.5);
    legend.push({ y: yc - rh / 2, h: rh, g });
    if (g.rest) S.push({ t: "r", x: lx, y: yc - 4.5, w: 9, h: 9, rx: 2, fill: restFill });
    else if (g.color) S.push({ t: "r", x: lx, y: yc - 4.5, w: 9, h: 9, rx: 2, fill: mix(g.color, dark.value ? 40 : 30) });
    else S.push({ t: "r", x: lx + 0.5, y: yc - 4, w: 8, h: 8, rx: 2, cls: "wout" });
    let nx = lx + 15;
    if (g.site) {
      icons.push({ key: `g${g.key}`, x: nx, y: yc - 8, size: 16, file: g.site.iconFile, name: g.name, round: true });
      nx += 21;
    }
    S.push({ t: "x", x: nx, y: yc + 4, s: clip(g.name, lw - (nx - lx) - 86, 11.5), cls: g.rest ? "ph" : "nm" });
    S.push({ t: "ts", x: w, y: yc + 4, a: "end", cls: "rv", parts: [{ s: `${g.cells}%`, cls: "b" }, { s: dur(g.secs), cls: "m", dx: 6 }] });
  });
  return { shapes: S, icons, cells, legend, lx };
}

function grpAt(L: L, x: number, y: number): Grp | null {
  const c = L.cells.find((c) => x >= c.x && x < c.x + c.s && y >= c.y && y < c.y + c.s);
  if (c) return c.g;
  if (x >= L.lx) return L.legend.find((r) => y >= r.y && y < r.y + r.h)?.g ?? null;
  return null;
}
function onMove(L: L, x: number, y: number, ev: MouseEvent) {
  const g = grpAt(L, x, y);
  if (!g) return;
  const tot = props.inside.webSecs || 1;
  showTip(
    ev,
    tip(
      tipIconTitle(g.name, g.site ? g.site.iconFile : undefined, "site"),
      tipRow(g.color, t("detail.inside.tip", { period: psp(props.sel), name: props.name }), dur(g.secs), { strong: true }),
      tipRow(null, t("detail.inside.share"), `${Math.round((100 * g.secs) / tot)}%`, { muted: true }),
      g.site && tipSub(t("detail.click.site")),
    ),
  );
}
function onTap(L: L, x: number, y: number) {
  const g = grpAt(L, x, y);
  if (g?.site) router.push({ path: `/site/${g.site.id}`, query: selToQuery(props.sel, "p", "week") });
}

const foot = computed<FootPart[]>(() => {
  const { browserSecs, webSecs } = props.inside;
  return [t("detail.inside.foot", { period: psp(props.sel), name: props.name, dur: dur(browserSecs), web: dur(webSecs) })];
});
</script>

<template>
  <DCard :desc="t(narrow ? 'detail.inside.desc.short' : 'detail.inside.desc')" :foot="foot" :busy="busy">
    <template #title><span>{{ t("detail.inside.title", { name }) }}</span></template>
    <template #default="{ w, h }">
      <div v-if="!inside.webSecs" class="empty">{{ t("detail.inside.none", { period: periodWithin(sel) }) }}</div>
      <template v-for="L in inside.webSecs ? [layout(w, h)] : []" :key="'l'">
        <Plot :w="w" :h="h" :shapes="L.shapes" :icons="L.icons" pointer @move="(x, y, ev) => onMove(L, x, y, ev)" @tap="(x, y) => onTap(L, x, y)" />
      </template>
    </template>
  </DCard>
</template>

<style scoped>
.empty {
  height: 100%;
  display: grid;
  place-items: center;
  font-size: 12px;
  color: var(--muted-foreground);
}
</style>
