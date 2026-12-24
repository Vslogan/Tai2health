<script setup lang="ts">
// E 时段热力 card (design/13-header-insights.md §9.8.4 + §9.8.5 E). One batched `insight_hour_tops` call per range feeds
// both modes, so the card never fans out per day or per hour:
//   时长  the colour heatmap (HourHeat): day rows = seconds per hour, bucket rows = the per-day average
//   应用 / 网站  icon mode: each cell = the item used most in that hour (heatIcons.ts: ≥ 120 s per day, sticky rule).
//         Same-item cells that touch (left/right or up/down) form ONE shape: the fill also covers the gaps between
//         them and only the shape's outer corners are rounded, with a hairline only on its outer edge (owner:
//         "为什么没合并好还是有圆角？"). One icon per region at the left of its largest rectangle, sized to that
//         block (+ name and total when they fit in full), a bare icon on any other ≥ 2 × 3 block.
//         Fill = icon colour mixed into the card, ONE step per region (its average time per day per cell).
// Dense ranges (> 8 rows, e.g. 年): the legend line and the description fold away (the foot already names the
// leader), the row gap shrinks to 1px, the tick row to 12px, and the card emits `need` = the card height (px) at which
// every row gets its target height (icons 22px, 时长 18px); the overview gives its grid row that height as far as the
// other rows allow (owner: "年度时间就太小了，看看如何动态调解", §9.8.8). Below 14px rows only main blocks keep a
// (≥ 10px) icon, without name / total.
// Header: seg [时长 | 应用 | 网站] (网站 only with web data) + range [周 | 月 | 年 | 自定义] (folded into one button on
// narrow cards). Rows: 周 = 7 days · 月 = Mon–Sun weeks (stubs join) · 年 = 12 months · 自定义 ≤ 14 d days, ≤ 120 d weeks,
// ≤ 24 months months, else quarters. A 日 page opens on the week of that day. The card range follows the page period
// until the user picks one here; {mode, range, s, e} persist in localStorage `tai.ov.heat.v1`.
// Click: a day row opens the hour popover at the hour under the pointer; a week / month / quarter row drills into it
// (back chip); an icon opens the app / site page for the block's days; right-click = app / site menu.
// No plates, no thick left edges, no opacity-as-time (§9.3.1, §9.3.3).
import { computed, onBeforeUnmount, ref, watch, watchEffect } from "vue";
import { t as tx, tn } from "../../i18n";
import { dateRange, dateText } from "../../i18n/fmt";
import { api, dataGen, type App, type HourTops, type HourTopsBucket, type TopCell, type WebSite } from "../../lib/api";
import { displayName } from "../../lib/actions";
import { state } from "../../lib/store";
import { accentText, cssColor, hideTip, mixColor, showTip, textPx as textW, tip, tipRow, tipSub, tipTitle, tokens } from "../../lib/charts";
import { isMono, itemColor } from "../../lib/iconColor";
import { corner } from "../../lib/corners";
import { addDays, bucketsOf, parseYmd, rangeShort, spanDays, weekStart, ymd, type Unit } from "../../lib/time";
import AppIcon from "../AppIcon.vue";
import { Skeleton } from "../ui";
import BCard from "./BCard.vue";
import CardRange from "./CardRange.vue";
import HourHeat from "./HourHeat.vue";
import { buildModel, stepOf, type HeatRow, type Rect } from "./heatIcons";
import { durShort, siteLabel } from "./fmt";
import { useSize } from "./useSize";
import type { CRange } from "./data";

const props = defineProps<{ r: CRange; webEnabled: boolean; tick: number; pagePeriod?: string }>();
const emit = defineEmits<{
  hour: [p: { kind: "app" | "site"; date: string; hour: number; x: number; y: number }];
  open: [to: string];
  menu: [p: { kind: "app" | "site"; item: App | WebSite; ev: MouseEvent }];
  /** card height (px, border box) at which every row reaches its target height; 0 = no extra height needed (≤ 8 rows) */
  need: [px: number];
}>();

// ------------------------------------------------------------------ persisted choice
type HMode = "time" | "app" | "site";
type RKey = "week" | "month" | "year" | "custom";
interface Saved { mode: HMode; range: RKey | null; s?: string; e?: string }
const KEY = "tai.ov.heat.v1";
function readSaved(): Saved {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "null") as Saved | null;
    if (v && ["time", "app", "site"].includes(v.mode)) return { mode: v.mode, range: v.range && ["week", "month", "year", "custom"].includes(v.range) ? v.range : null, s: v.s, e: v.e };
  } catch {
    /* ignore */
  }
  return { mode: "time", range: null };
}
const saved = ref<Saved>(readSaved());
watch(saved, (v) => {
  try {
    localStorage.setItem(KEY, JSON.stringify(v));
  } catch {
    /* ignore */
  }
}, { deep: true });
const mode = computed<HMode>(() => (saved.value.mode === "site" && !props.webEnabled ? "app" : saved.value.mode));
const kind = computed<"app" | "site">(() => (mode.value === "site" ? "site" : "app"));

// ------------------------------------------------------------------ range → rows
const YMD = /^\d{4}-\d{2}-\d{2}$/;
/** the card's range key: the user's pick, else the page period (日 → 周) */
const rkey = computed<RKey>(() => {
  const s = saved.value;
  if (s.range && (s.range !== "custom" || (s.s && s.e && YMD.test(s.s) && YMD.test(s.e)))) return s.range;
  if (props.pagePeriod === "month" || props.pagePeriod === "year") return props.pagePeriod;
  return props.r.mode === "range" ? "custom" : "week";
});
const customSE = computed(() => {
  const s = saved.value;
  if (s.range === "custom" && s.s && s.e) return { s: s.s, e: s.e < props.r.today ? s.e : props.r.today };
  if (props.r.mode === "range") return { s: props.r.start, e: props.r.end };
  return null;
});
/** `label`: its name on the back chip */
interface View { s: string; e: string; bucket: HourTopsBucket; label: () => string }
function viewFor(k: RKey): View {
  const ref = parseYmd(props.r.refDay);
  if (k === "week") {
    const ws = weekStart(ref);
    return { s: ymd(ws), e: ymd(addDays(ws, 6)), bucket: "day", label: () => tx("ov.heat.back.week") };
  }
  if (k === "month") return { s: ymd(new Date(ref.getFullYear(), ref.getMonth(), 1)), e: ymd(new Date(ref.getFullYear(), ref.getMonth() + 1, 0)), bucket: "week", label: () => dateText("date.mSp", ref) };
  if (k === "year") return { s: `${ref.getFullYear()}-01-01`, e: `${ref.getFullYear()}-12-31`, bucket: "month", label: () => dateText("date.ySp", ref) };
  const c = customSE.value ?? { s: ymd(addDays(ref, -6)), e: props.r.refDay };
  const n = spanDays({ start: parseYmd(c.s), end: parseYmd(c.e) });
  return { ...c, bucket: n <= 14 ? "day" : n <= 120 ? "week" : n <= 731 ? "month" : "quarter", label: () => rangeShort({ start: parseYmd(c.s), end: parseYmd(c.e) }) };
}
/** drill stack (week / month / quarter row → its days / weeks / months); reset when the base view changes */
const drill = ref<View[]>([]);
const base = computed(() => viewFor(rkey.value));
watch(() => `${base.value.s}|${base.value.e}|${base.value.bucket}`, () => (drill.value = []));
const view = computed(() => drill.value[drill.value.length - 1] ?? base.value);
const backLabel = computed(() => (drill.value.length ? (drill.value[drill.value.length - 2] ?? base.value).label() : ""));

function pickRange(v: string) {
  saved.value = { ...saved.value, range: v as RKey };
}
function pickCustom(c: { s: string; e: string }) {
  saved.value = { ...saved.value, range: "custom", s: c.s, e: c.e };
}
function setMode(m: HMode) {
  saved.value = { ...saved.value, mode: m };
}

// ------------------------------------------------------------------ data (one call per view; past views cached)
const cache = new Map<string, HourTops>();
const data = ref<HourTops | null>(null);
const dataKey = ref("");
const loading = ref(false);
let seq = 0;
async function load() {
  const v = view.value;
  const end = v.e < props.r.today ? v.e : props.r.today;
  const k = `${kind.value}|${v.s}|${end}|${v.bucket}`;
  if (v.s > props.r.today) {
    data.value = { rows: [], apps: [], sites: [] };
    dataKey.value = k;
    return;
  }
  const hit = cache.get(k);
  if (hit && end < props.r.today) {
    data.value = hit;
    dataKey.value = k;
    return;
  }
  const s = ++seq;
  loading.value = true;
  try {
    const res = await api.hourTops(kind.value, v.s, end, v.bucket);
    if (s !== seq) return;
    if (end < props.r.today) {
      if (cache.size > 40) cache.clear();
      cache.set(k, res);
    }
    data.value = res;
    dataKey.value = k;
  } catch {
    if (s === seq) data.value = { rows: [], apps: [], sites: [] };
  } finally {
    if (s === seq) loading.value = false;
  }
}
watch(() => [view.value.s, view.value.e, view.value.bucket, kind.value, props.r.today], load, { immediate: true });
watch(() => props.tick, () => view.value.e >= props.r.today && load());
watch(dataGen, () => {
  cache.clear();
  void load();
});

/** web data in the view (网站 is offered only then): one cheap summary call per view */
const hasWeb = ref(true);
watch(
  () => [props.webEnabled, view.value.s, view.value.e] as const,
  async ([on, s, e]) => {
    if (!on) return void (hasWeb.value = false);
    const end = e < props.r.today ? e : props.r.today;
    try {
      const w = await api.webSummary(s, end, s, end);
      hasWeb.value = (w?.totalSeconds ?? 0) > 0;
    } catch {
      hasWeb.value = true;
    }
  },
  { immediate: true },
);
const modeOpts = computed(() => [
  { v: "time" as HMode, l: tx("common.duration") },
  { v: "app" as HMode, l: tx("common.apps") },
  ...(props.webEnabled && (hasWeb.value || mode.value === "site") ? [{ v: "site" as HMode, l: tx("common.sites") }] : []),
]);

// ------------------------------------------------------------------ rows (past from the backend + future buckets)
const unitOfBucket = (b: HourTopsBucket): Unit | null => (b === "quarter" ? null : b);
const rows = computed<HeatRow[]>(() => {
  const d = data.value;
  const v = view.value;
  if (!d) return [];
  const out: HeatRow[] = d.rows.map((x) => ({ key: x.key, from: x.from, to: x.to, days: spanDays({ start: parseYmd(x.from), end: parseYmd(x.to) }), hours: x.hours, future: false }));
  const last = out.length ? out[out.length - 1].to : ymd(addDays(parseYmd(v.s), -1));
  const u = unitOfBucket(v.bucket);
  if (u && last < v.e) {
    // whole buckets of the view that start after the last past row (the current month / week is already a past row)
    for (const sp of bucketsOf({ start: parseYmd(v.s), end: parseYmd(v.e) }, u))
      if (sp.start > last) out.push({ key: sp.start, from: sp.start, to: sp.end, days: sp.days, hours: new Array(24).fill(null), future: true });
  }
  return out;
});
const isDayRows = computed(() => view.value.bucket === "day");
const crossYear = computed(() => view.value.s.slice(0, 4) !== view.value.e.slice(0, 4));
function rowLabel(x: HeatRow, b = view.value.bucket): string {
  if (b === "day") return dateText("date.rowDay", x.from);
  if (b === "week") return dateRange(x.from, x.to, "tiny");
  if (b === "month") return dateText(crossYear.value ? "date.ymNum" : "date.m", x.key);
  return `${x.key.slice(0, 4)} Q${Math.floor((Number(x.key.slice(5, 7)) - 1) / 3) + 1}`;
}
function rowTitle(x: HeatRow, b = view.value.bucket): string {
  if (b === "day") return dateText("date.mdNumW", x.from);
  return x.from === x.to ? dateText("date.mdNum", x.from) : dateRange(x.from, x.to, "days");
}
const labelW = computed(() => {
  const usual = { day: 40, week: 58, month: crossYear.value ? 40 : 28, quarter: 48 }[view.value.bucket];
  const w = Math.ceil(Math.max(0, ...rows.value.map((x) => textW(rowLabel(x), "600 10px"))));
  return w > usual + 3 ? w : usual;
});
/** a row's capped total (each hour ≤ 1 h per day) */
const cellCap = (c: TopCell | null, days: number) => (c ? Math.min(3600 * days, c.total) : 0);
const rowTotal = (x: HeatRow) => x.hours.reduce((s, c) => s + cellCap(c, x.days), 0);

// ------------------------------------------------------------------ items
const appBy = computed(() => new Map((data.value?.apps ?? []).map((a) => [a.id, a])));
const siteBy = computed(() => new Map((data.value?.sites ?? []).map((s) => [s.id, s])));
interface Item { id: number; name: string; icon: string; color: string }
const rankBy = computed(() => new Map(model.value.counts.map((c, i) => [c.id, i])));
function itemOf(id: number): Item {
  if (kind.value === "site") {
    const s = siteBy.value.get(id);
    const name = s ? siteLabel(s) : "?";
    return { id, name, icon: s?.iconFile ?? "", color: itemColor(s?.iconFile, "", rankBy.value.get(id) ?? id) };
  }
  const a = appBy.value.get(id);
  return { id, name: a ? displayName(a) : "?", icon: a?.iconFile ?? "", color: itemColor(a?.iconFile, "", rankBy.value.get(id) ?? id) };
}

// ------------------------------------------------------------------ icon-mode model + geometry
/** dense views (年 / long 自定义) keep at most this many items as blocks (§9.8.8 audit: a year of sites was confetti) */
const DENSE_KEEP = 8;
const model = computed(() => buildModel(rows.value, rows.value.length > 8 ? DENSE_KEEP : 0));
const box = ref<HTMLElement>();
const { w: W, h: Hh } = useSize(box);
const TOT_W = 34;
/** many rows (年 / long 自定义): no legend line, no description, 1px row gap, 12px tick row, and a taller grid row
 *  from the page (`need`) */
const dense = computed(() => rows.value.length > 8);
const TICK_H = computed(() => (dense.value ? 12 : 14));
const LEG_H = computed(() => (dense.value ? 0 : 22));
const GAP_V = computed(() => (dense.value ? 1 : 2));
/** target row height: icons need room for an 18px icon + name; 时长 only for a readable colour cell */
const ROW_TARGET = computed(() => (mode.value === "time" ? 18 : 22));
/** card chrome (header, body padding, footer, border) measured from the card itself, so the need is exact */
const needPx = computed(() => {
  const n = rows.value.length;
  if (n <= 8 || Hh.value <= 0) return 0;
  const card = box.value?.closest(".bc") as HTMLElement | null;
  if (!card) return 0;
  const chrome = card.offsetHeight - Hh.value;
  const fut = rows.value.filter((x) => x.future).length;
  // 时长 = HourHeat (past rows only, 2px row gap, 11px tick row); icons = this grid (1px gap in dense, TICK_H, the
  // future rows folded into one FUT_H line)
  const content =
    mode.value === "time"
      ? (n - fut) * (ROW_TARGET.value + 2) + 11
      : // geo: rowH = floor(avail / past) − GAP, so each past row needs target + GAP in full
        (n - fut) * (ROW_TARGET.value + GAP_V.value) + (fut ? FUT_H + GAP_V.value : 0) + TICK_H.value + LEG_H.value;
  return Math.ceil(chrome + content);
});
watch(needPx, (v) => emit("need", v), { immediate: true });
onBeforeUnmount(() => emit("need", 0));
/** all future rows (rest of the week / month / year) fold into ONE dashed "还没到" line of this height, so they never
 *  take a third of the grid (§9.6 no blank areas); the freed height goes to the rows that have data */
const FUT_H = 14;
const futRows = computed(() => rows.value.filter((x) => x.future));
const futText = computed(() => {
  const f = futRows.value;
  if (!f.length) return "";
  const a = f[0].from;
  const b = f[f.length - 1].to;
  return tx("cat.dash.futDate", { date: a === b ? dateText("date.mdNum", a) : dateRange(a, b, "spaced") });
});
const geo = computed(() => {
  const GAP = GAP_V.value;
  const n = rows.value.length;
  const fut = futRows.value.length;
  const past = Math.max(1, n - fut);
  const avail = Hh.value - TICK_H.value - LEG_H.value - (fut ? FUT_H + GAP : 0);
  const rowH = Math.max(8, Math.min(34, Math.floor(avail / past) - GAP));
  const gridX = labelW.value + 6;
  const gridW = Math.max(48, W.value - gridX - 6 - TOT_W);
  const cw = gridW / 24;
  const ys: number[] = [];
  const hs: number[] = [];
  let y = 0;
  let futSeen = false;
  for (const x of rows.value) {
    // the first future row carries the folded line, the others take no room
    const h = x.future ? (futSeen ? 0 : FUT_H) : rowH;
    if (x.future) futSeen = true;
    ys.push(y);
    hs.push(h);
    if (h > 0) y += h + GAP;
  }
  const icon = Math.max(10, Math.min(18, Math.min(rowH - 4, cw + 2)));
  return { rowH, gridX, gridW, cw, ys, hs, gridH: Math.max(0, y - GAP), icon };
});
const dark = computed(() => state.dark);
const STEP_PCT = computed(() => (dark.value ? [0, 12, 17, 22] : [0, 10, 16, 22]));
const fillOf = (color: string, step: number) => `color-mix(in oklab, ${color} ${STEP_PCT.value[step]}%, var(--card))`;

/** one cell of a region: the cell plus the gaps towards same-region neighbours; outer corners rounded, outer edges
 *  hairlined — so touching cells of one item read as one block, never as separate rounded cells */
interface Piece { key: string; region: number; x: number; y: number; w: number; h: number; bg: string; br: string; bw: string; bc?: string }
interface Mark { key: string; region: number; id: number; x: number; y: number; size: number; name: string; total: string; nameColor: string; totColor: string; lw: number }
const draw = computed(() => {
  const g = geo.value;
  const m = model.value;
  const pieces: Piece[] = [];
  const marks: Mark[] = [];
  if (mode.value === "time" || !rows.value.length || W.value < 40) return { pieces, marks };
  void tokens();
  const colorBy = new Map<number, string>();
  const col = (id: number) => colorBy.get(id) ?? (colorBy.set(id, itemOf(id).color), colorBy.get(id)!);
  // black / white icons (Codex, GitHub, X, T3 …) fill with the neutral ink; a darker ink outline keeps those blocks
  // clearly apart from the quiet empty cells (audit: grey Codex block read as "no record")
  const monoBy = new Map<number, boolean>();
  const mono = (id: number) => monoBy.get(id) ?? (monoBy.set(id, isMono(itemOf(id).icon) || col(id) === "var(--chart-ink)"), monoBy.get(id)!);
  const regAt: number[][] = m.cells.map((line) => line.map(() => -1));
  for (const run of m.runs) for (let h = run.a; h < run.b; h++) regAt[run.row][h] = run.region;
  // one fill per region (its average time per day per cell): a merged block reads as ONE block, not a patchwork of
  // shades — how long each hour was is what 时长 mode shows
  const regStep = new Map<number, 1 | 2 | 3>();
  for (const reg of m.regions) {
    let tot = 0;
    let days = 0;
    for (const run of reg.runs) for (let h = run.a; h < run.b; h++) {
      tot += m.cells[run.row][h].total;
      days += rows.value[run.row].days;
    }
    regStep.set(reg.idx, stepOf(tot, days));
  }
  const nR = rows.value.length;
  const same = (r: number, h: number, reg: number) => r >= 0 && r < nR && h >= 0 && h < 24 && !rows.value[r].future && regAt[r][h] === reg;
  for (let r = 0; r < nR; r++) {
    if (rows.value[r].future) continue;
    for (let h = 0; h < 24; h++) {
      const reg = regAt[r][h];
      if (reg < 0) continue;
      const L = same(r, h - 1, reg), R = same(r, h + 1, reg), U = same(r - 1, h, reg), D = same(r + 1, h, reg);
      const x0 = g.gridX + h * g.cw + (L ? 0 : 1);
      const x1 = g.gridX + (h + 1) * g.cw + (R ? 1.5 : -1);
      const y0 = g.ys[r];
      const y1 = D ? g.ys[r + 1] + 0.5 : g.ys[r] + g.hs[r];
      const rad = Math.max(0, Math.min(corner(4), g.hs[r] / 2, g.cw / 2 - 1));
      const c = (a: boolean, b: boolean) => (!a && !b ? rad : 0);
      pieces.push({
        key: `${r}:${h}`, region: reg, x: x0, y: y0, w: x1 - x0, h: y1 - y0,
        // mono items never take the lightest step: at 10% the neutral ink is as pale as an empty cell
        bg: fillOf(col(m.cells[r][h].id), mono(m.cells[r][h].id) ? Math.max(2, regStep.get(reg) ?? 2) : (regStep.get(reg) ?? 2)),
        br: `${c(U, L)}px ${c(U, R)}px ${c(D, R)}px ${c(D, L)}px`,
        bw: `${U ? 0 : 1}px ${R ? 0 : 1}px ${D ? 0 : 1}px ${L ? 0 : 1}px`,
        bc: mono(m.cells[r][h].id) ? "color-mix(in oklab, var(--chart-ink) 34%, transparent)" : undefined,
      });
    }
  }
  // icons: one per region (+ name / total when they fit in full), bare icons on other big rectangles.
  // Dense views (年 / long 自定义): every item keeps one icon on its largest region; its other small pieces (main
  // block < 4 cells) stay colour only, so the same app does not repeat as a row of tiny icons (audit).
  const t = tokens();
  const isDense = dense.value;
  const biggest = new Map<number, number>();
  for (const reg of m.regions) {
    const b = biggest.get(reg.id);
    if (b === undefined || reg.cells > m.regions[b].cells) biggest.set(reg.id, reg.idx);
  }
  for (const reg of m.regions) {
    const it = itemOf(reg.id);
    const mainArea = reg.main.rows * (reg.main.b - reg.main.a);
    // dense: one-cell pieces are colour only (a year of one-off favicons / letter avatars read as confetti)
    // (sites need 3 cells: many favicons are wordmarks or near-identical letter avatars, unreadable on 2 cells)
    if (isDense && (mainArea < (kind.value === "site" ? 3 : 2) || (biggest.get(reg.id) !== reg.idx && mainArea < 4))) continue;
    const place = (rect: Rect, labelled: boolean) => {
      const x = g.gridX + rect.a * g.cw;
      const w = (rect.b - rect.a) * g.cw;
      let y0 = g.ys[rect.row];
      let y1 = g.ys[rect.row + rect.rows - 1] + g.hs[rect.row + rect.rows - 1];
      // a one-column strip over several rows: centre the icon in its middle row, never across a row boundary
      if (rect.b - rect.a === 1 && rect.rows > 1) {
        const mid = rect.row + Math.floor((rect.rows - 1) / 2);
        y0 = g.ys[mid];
        y1 = g.ys[mid] + g.hs[mid];
      }
      // icon sized to its block (a merged block of several rows gets a bigger, readable icon)
      const size = Math.round(Math.max(10, Math.min(20, y1 - y0 - 4, w - 4)));
      const single = rect.b - rect.a === 1 || w < size + 10;
      const ix = single ? x + (w - size) / 2 : x + 4;
      const iy = (y0 + y1) / 2 - size / 2;
      let name = "";
      let total = "";
      let lw = 0;
      // a name only on blocks of ≥ 3 cells (a lone "X" beside a one-cell icon read as a stray character); the block,
      // not the row, has to be tall enough, so big merged blocks keep their name on flat 年 rows too
      if (labelled && (rect.b - rect.a) * rect.rows >= 3 && y1 - y0 >= 12) {
        const room = w - (ix - x) - size - 6;
        const nw = textW(it.name, "500 10.5px");
        if (nw + 4 <= room) {
          name = it.name;
          lw = nw;
          const tt = durShort(reg.seconds);
          if (room - nw - 6 >= Math.max(38, textW(tt, "600 10px"))) total = tt;
        }
      }
      const bg = mixColor(cssColor(it.color), t.card, (STEP_PCT.value[2] ?? 16) / 100);
      marks.push({
        key: `${reg.idx}:${rect.row}:${rect.a}`, region: reg.idx, id: reg.id, x: ix, y: iy, size, name, total, lw,
        nameColor: "var(--foreground)", totColor: total ? accentText(it.color, bg) : "",
      });
    };
    place(reg.main, true);
    // very flat rows (< 14px): main blocks only, so icons never crowd
    if (g.rowH >= 14) for (const r of reg.extra) place(r, false);
  }
  return { pieces, marks };
});

// ------------------------------------------------------------------ hover / click (icon mode)
const hov = ref<{ r: number; h: number; x: number; y: number } | null>(null);
const hovRegion = computed(() => {
  const h = hov.value;
  if (!h) return -1;
  const run = model.value.runs.find((x) => x.row === h.r && x.a <= h.h && h.h < x.b);
  return run ? run.region : -1;
});
function cellAt(ev: MouseEvent): { r: number; h: number } | null {
  const el = box.value;
  if (!el) return null;
  const b = el.getBoundingClientRect();
  const px = ev.clientX - b.left - geo.value.gridX;
  const py = ev.clientY - b.top;
  if (px < 0 || px >= geo.value.gridW) return null;
  const h = Math.floor(px / geo.value.cw);
  const r = geo.value.ys.findIndex((y, i) => py >= y && py < y + geo.value.hs[i] + GAP_V.value);
  if (r < 0 || rows.value[r]?.future) return null;
  return { r, h };
}
function onMove(ev: MouseEvent) {
  const c = cellAt(ev);
  hov.value = c ? { ...c, x: ev.clientX, y: ev.clientY } : null;
  if (!c) hideTip();
}
function onLeave() {
  hov.value = null;
  hideTip();
}
const nameOfId = (id: number) => itemOf(id).name;
function tipTop(c: TopCell | null, days: number): string {
  if (!c) return "";
  return c.top
    .map(([id, s]) => {
      const it = itemOf(id);
      return tipRow(null, it.name, days > 1 ? tx("ov.heat.tip.perDay", { dur: durShort(s), avg: durShort(s / days) }) : durShort(s), { icon: it.icon, kind: kind.value });
    })
    .join("");
}
watchEffect(() => {
  const h = hov.value;
  if (!h || mode.value === "time") return;
  const row = rows.value[h.r];
  if (!row) return;
  const run = model.value.runs.find((x) => x.row === h.r && x.a <= h.h && h.h < x.b);
  const a = run ? run.a : h.h;
  const b = run ? run.b : h.h + 1;
  const cell = row.hours[h.h];
  const sum = row.hours.slice(a, b).reduce((s, c) => s + cellCap(c, row.days), 0);
  const n = b - a;
  const head = tipTitle(`${rowTitle(row)} · ${tx("clock.hours", { a, b })}`);
  const lead = run ? tipSub(tx("ov.heat.tip.top", { name: nameOfId(run.id) })) : "";
  const body = cell ? tipTop(cell, row.days) : tipSub(tx("chart.none"));
  const foot = sum > 0 ? tipSub([tn("ov.heat.tip.sum", n, { dur: durShort(sum) }), row.days > 1 && tx("ov.heat.tip.avg", { dur: durShort(sum / row.days) })].filter(Boolean).join(" · ")) : "";
  showTip({ clientX: h.x, clientY: h.y }, tip(head, lead, `<div style="height:1px;background:var(--border);margin:4px 0"></div>`, body, foot));
});

function drillInto(row: HeatRow) {
  const b = view.value.bucket;
  const next: HourTopsBucket = b === "week" ? "day" : b === "month" ? "week" : "month";
  const label = () => (b === "week" ? rowTitle(row, b) : b === "month" ? dateText("date.mSp", row.key) : rowLabel(row, b));
  hideTip();
  hov.value = null;
  drill.value = [...drill.value, { s: row.from, e: row.to, bucket: next, label }];
}
function onGridClick(ev: MouseEvent) {
  const c = cellAt(ev);
  if (!c) return;
  const row = rows.value[c.r];
  if (!isDayRows.value) return drillInto(row);
  if (!row.hours[c.h]) return;
  hideTip();
  emit("hour", { kind: kind.value, date: row.from, hour: c.h, x: ev.clientX, y: ev.clientY });
}
function regionSpan(idx: number): { s: string; e: string } {
  const reg = model.value.regions[idx];
  const rs = reg.runs.map((x) => rows.value[x.row]);
  return { s: rs.reduce((m, x) => (x.from < m ? x.from : m), rs[0].from), e: rs.reduce((m, x) => (x.to > m ? x.to : m), rs[0].to) };
}
function openMark(mk: Mark) {
  hideTip();
  const sp = regionSpan(mk.region);
  const q = sp.s === sp.e ? `p=day&d=${sp.s}` : `p=custom&s=${sp.s}&e=${sp.e}`;
  emit("open", `/${kind.value}/${mk.id}?${q}`);
}
function menuAt(ev: MouseEvent, id?: number) {
  let item: App | WebSite | undefined;
  let iid = id;
  if (iid == null) {
    const c = cellAt(ev);
    if (!c) return;
    iid = model.value.cells[c.r][c.h].id;
  }
  if (!iid) return;
  item = kind.value === "site" ? siteBy.value.get(iid) : appBy.value.get(iid);
  if (!item) return;
  ev.preventDefault();
  hideTip();
  emit("menu", { kind: kind.value, item, ev });
}

// ------------------------------------------------------------------ legend + plain line
const legend = computed(() => {
  const m = model.value;
  const secs = new Map<number, number>();
  m.cells.forEach((line) => line.forEach((c) => c.id && secs.set(c.id, (secs.get(c.id) ?? 0) + c.seconds)));
  const list = m.counts.slice(0, 5).map((c) => ({ ...itemOf(c.id), n: c.n, secs: secs.get(c.id) ?? 0 }));
  // drop from the end what does not fit on one line (leave room for the back chip in the bottom-right when drilled)
  const avail = W.value - 4 - (drill.value.length ? textW(`← ${backLabel.value}`, "400 10.5px") + 24 : 0);
  let used = 0;
  const out: typeof list = [];
  for (const it of list) {
    const w = 14 + 4 + textW(it.name, "500 11px") + 4 + textW(durShort(it.secs), "400 11px") + 12;
    if (used + w > avail && out.length) break;
    used += w;
    out.push(it);
  }
  return out;
});
const foot = computed(() => {
  if (mode.value === "time") {
    const rs = rows.value.filter((x) => !x.future);
    const byHour = Array.from({ length: 24 }, (_, h) => rs.reduce((s, x) => s + cellCap(x.hours[h], x.days), 0));
    const peak = byHour.reduce((b, v, h) => (v > byHour[b] ? h : b), 0);
    if (!(byHour[peak] > 0)) return { foot: "", sub: "" };
    const active = rs.reduce((s, x) => s + x.hours.filter((c) => cellCap(c, x.days) / x.days >= 120).length, 0);
    return { foot: tx("ov.heat.peak", { a: peak, b: peak + 1 }), sub: tn(isDayRows.value ? "ov.heat.active.hour" : "ov.heat.active.slot", active) };
  }
  const m = model.value;
  const top = m.counts[0];
  if (!top) return { foot: "", sub: "" };
  const day = isDayRows.value;
  return { foot: tn(day ? "ov.heat.top.hour" : "ov.heat.top.slot", top.n, { name: nameOfId(top.id) }), sub: tn(day ? "ov.heat.all.hour" : "ov.heat.all.slot", m.recorded) };
});
const empty = computed(() => !!data.value && !rows.value.some((x) => x.hours.some(Boolean)));

// ------------------------------------------------------------------ 时长 mode (HourHeat)
const heat = computed(() => {
  // future rows are left out (they are always the tail): no outlined empty rows taking the card's height
  const rs = rows.value.filter((x) => !x.future);
  const today = props.r.today;
  return {
    days: rs.map((x) => x.from),
    titles: rs.map((x) => rowTitle(x)),
    labels: isDayRows.value ? undefined : rs.map((x) => rowLabel(x)),
    values: rs.map((x) => (x.future ? null : Array.from({ length: 24 }, (_, h) => Math.min(3600, cellCap(x.hours[h], x.days) / x.days)))),
    mark: rs.findIndex((x) => x.from <= (isDayRows.value ? props.r.anchor : today) && (isDayRows.value ? props.r.anchor : today) <= x.to),
  };
});
function heatTip(r: number, h: number): string {
  const row = rows.value[r];
  return row ? tipTop(row.hours[h], row.days) : "";
}
function onHeatPick(p: { row: number; day: string; hour: number; x: number; y: number }) {
  const row = rows.value[p.row];
  if (!row) return;
  if (!isDayRows.value) return drillInto(row);
  emit("hour", { kind: "app", date: row.from, hour: p.hour, x: p.x, y: p.y });
}

// ------------------------------------------------------------------ header words
const cardW = computed(() => W.value + 24);
const folded = computed(() => cardW.value > 0 && cardW.value < 480);
const rangeOpts = computed(() => (["week", "month", "year"] as const).map((v) => ({ v, l: tx(`period.unit.${v}`) })));
const desc = computed(() => {
  return tx(`ov.heat.desc.${mode.value === "time" ? view.value.bucket : kind.value}`);
});
const totText = (x: HeatRow) => {
  if (x.future) return "";
  const v = rowTotal(x) / (isDayRows.value ? 1 : x.days);
  if (!(v > 0)) return "—";
  return v >= 3600 ? `${(v / 3600).toFixed(v >= 36000 ? 0 : 1)}h` : `${Math.round(v / 60)}m`;
};
const markRow = computed(() => heat.value.mark);
</script>

<template>
  <BCard :title="tx('ov.heat.title')" :description="dense ? '' : desc" :foot="foot.foot" :foot-sub="foot.sub">
    <template #right>
      <div class="seg" role="radiogroup" :aria-label="tx('ov.heat.show')">
        <button v-for="o in modeOpts" :key="o.v" type="button" role="radio" :aria-checked="mode === o.v" :class="{ on: mode === o.v }" @click="setMode(o.v)">{{ o.l }}</button>
      </div>
      <CardRange :options="rangeOpts" :value="rkey" :custom="customSE" :folded="folded" @pick="pickRange" @custom="pickCustom" />
    </template>
    <div ref="box" class="hc" :class="{ dim: loading && !!data }">
      <Skeleton v-if="!data" height="100%" :radius="6" />
      <template v-else>
        <button v-if="drill.length" type="button" class="back" @click="drill = drill.slice(0, -1)">← {{ backLabel }}</button>
        <!-- 时长 -->
        <HourHeat
          v-if="mode === 'time'"
          :key="dataKey"
          :days="heat.days"
          :titles="heat.titles"
          :labels="heat.labels"
          :label-w="labelW"
          :values="heat.values"
          :highlight="markRow >= 0 ? markRow : null"
          :tip-of="heatTip"
          :value-label="tx(isDayRows ? 'common.duration' : 'ov.heat.perDay')"
          :max-aspect="heat.days.length <= 5 ? 3.2 : 1.9"
          @pick="onHeatPick"
        />
        <!-- 应用 / 网站 -->
        <div v-else class="ic" @mousemove="onMove" @mouseleave="onLeave" @click="onGridClick" @contextmenu="menuAt($event)">
          <template v-for="(x, i) in rows" :key="x.key">
            <span v-if="!x.future" class="rl" :class="{ hl: i === markRow }" :style="{ top: geo.ys[i] + 'px', height: geo.hs[i] + 'px', width: labelW + 'px' }" :title="rowTitle(x)">{{ rowLabel(x) }}</span>
            <span v-if="x.future" v-show="geo.hs[i] > 0" class="fut" :style="{ left: geo.gridX + 1 + 'px', top: geo.ys[i] + 'px', width: geo.gridW - 2 + 'px', height: geo.hs[i] + 'px' }">{{ futText }}</span>
            <template v-else>
              <span
                v-for="h in 24"
                v-show="!model.cells[i][h - 1].id"
                :key="h"
                class="c0"
                :class="{ low: !!x.hours[h - 1] }"
                :style="{ left: geo.gridX + (h - 1) * geo.cw + 1 + 'px', top: geo.ys[i] + 'px', width: geo.cw - 2 + 'px', height: geo.hs[i] + 'px' }"
              />
            </template>
            <span v-if="!x.future" class="rt tnum" :class="{ hl: i === markRow }" :style="{ top: geo.ys[i] + 'px', height: geo.hs[i] + 'px', left: geo.gridX + geo.gridW + 6 + 'px' }">{{ totText(x) }}</span>
          </template>
          <span
            v-for="c in draw.pieces"
            :key="'p' + c.key"
            class="pc"
            :class="{ on: hovRegion === c.region }"
            :style="{ left: c.x + 'px', top: c.y + 'px', width: c.w + 'px', height: c.h + 'px', background: c.bg, borderRadius: c.br, borderWidth: c.bw, borderColor: c.bc }"
          />
          <span
            v-for="mk in draw.marks"
            :key="'m' + mk.key"
            class="mk"
            :style="{ left: mk.x + 'px', top: mk.y + 'px', height: mk.size + 'px' }"
            @click.stop="openMark(mk)"
            @contextmenu.stop="menuAt($event, mk.id)"
          >
            <AppIcon :file="itemOf(mk.id).icon" :name="itemOf(mk.id).name" :size="mk.size" :radius="kind === 'site' ? Math.ceil(mk.size / 2) : undefined" />
            <span v-if="mk.name" class="nm">{{ mk.name }}</span>
            <span v-if="mk.total" class="tt tnum" :style="{ color: mk.totColor }">{{ mk.total }}</span>
          </span>
          <span class="ticks" :style="{ left: geo.gridX + 'px', top: geo.gridH + TICK_H - 11 + 'px', width: geo.gridW + 'px' }">
            <span v-for="t in [0, 6, 12, 18, 24]" :key="t" :style="{ left: (t / 24) * 100 + '%' }">{{ t }}</span>
          </span>
          <div v-if="!dense" class="leg" :style="{ top: geo.gridH + TICK_H + 'px' }">
            <span v-for="it in legend" :key="it.id" class="li">
              <AppIcon :file="it.icon" :name="it.name" :size="14" :radius="kind === 'site' ? 7 : undefined" />
              <span class="ln">{{ it.name }}</span>
              <span class="lt tnum">{{ durShort(it.secs) }}</span>
            </span>
          </div>
        </div>
        <div v-if="empty" class="none">{{ tx("common.noRecords") }}</div>
      </template>
    </div>
  </BCard>
</template>

<style scoped>
.seg {
  display: inline-flex;
  height: 22px;
  padding: 2px;
  gap: 1px;
  box-sizing: border-box;
  border-radius: 6px;
  background: var(--muted);
}
.seg button {
  all: unset;
  padding: 0 7px;
  font-size: 11px;
  line-height: 18px;
  border-radius: 4px;
  color: var(--muted-foreground);
  cursor: pointer;
  white-space: nowrap;
}
.seg button:hover {
  color: var(--foreground);
}
.seg button:focus-visible {
  outline: 2px solid var(--ring);
  outline-offset: 1px;
}
.seg button.on {
  background: var(--card);
  color: var(--foreground);
  font-weight: 500;
  box-shadow: 0 1px 2px rgb(0 0 0 / 0.08);
}
.hc {
  position: relative;
  flex: 1;
  min-height: 0;
  min-width: 0;
  overflow: hidden;
  transition: opacity 0.15s;
}
.hc.dim {
  opacity: 0.55;
}
.hc > :deep(.hh-box) {
  position: absolute;
  inset: 0;
}
.back {
  all: unset;
  position: absolute;
  right: 0;
  bottom: 0;
  z-index: 3;
  height: 18px;
  padding: 0 6px;
  font-size: 10.5px;
  line-height: 18px;
  border: 1px solid var(--card-border);
  border-radius: 5px;
  background: var(--card);
  color: var(--foreground);
  cursor: pointer;
}
.back:hover {
  background: var(--muted);
}
.ic {
  position: absolute;
  inset: 0;
  cursor: pointer;
}
.ic > span,
.ic > div {
  position: absolute;
}
.rl,
.rt {
  display: flex;
  align-items: center;
  font-size: 10px;
  line-height: 1;
  color: var(--muted-foreground);
  white-space: nowrap;
}
.rl {
  left: 0;
  justify-content: flex-end;
}
.rl.hl,
.rt.hl {
  color: var(--foreground);
  font-weight: 600;
}
/* empty hours and hours under 2 minutes a day: neutral, quieter than any item fill (never the orange heat ramp,
   which would read as Claude / Chrome blocks) */
.c0 {
  border-radius: 3px;
  background: color-mix(in oklab, var(--foreground) 3%, var(--card));
}
.c0.low {
  background: color-mix(in oklab, var(--foreground) 6%, var(--card));
}
.fut {
  display: flex;
  align-items: center;
  justify-content: center;
  border: 1px dashed var(--border);
  border-radius: 3px;
  box-sizing: border-box;
  font-size: 10px;
  line-height: 1;
  color: var(--subtle-foreground, var(--muted-foreground));
  white-space: nowrap;
  cursor: default;
}
/* region piece: hairline only on the region's outer edges (per-side widths inline) */
.pc {
  box-sizing: border-box;
  border-style: solid;
  border-color: color-mix(in oklab, var(--foreground) 7%, transparent);
  pointer-events: none;
  transition: border-color 0.12s;
}
.pc.on {
  border-color: color-mix(in oklab, var(--foreground) 70%, transparent) !important;
  z-index: 1;
}
.mk {
  z-index: 2;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  white-space: nowrap;
}
.mk .nm {
  font-size: 10.5px;
  font-weight: 500;
  color: var(--foreground);
  pointer-events: none;
}
.mk .tt {
  font-size: 10px;
  font-weight: 600;
  pointer-events: none;
}
.ticks {
  height: 11px;
}
.ticks span {
  position: absolute;
  transform: translateX(-50%);
  font-size: 10px;
  line-height: 11px;
  color: var(--muted-foreground);
}
.ticks span:first-child {
  transform: none;
}
.ticks span:last-child {
  transform: translateX(-100%);
}
.leg {
  left: 0;
  right: 0;
  bottom: 0;
  display: flex;
  align-items: center;
  gap: 12px;
  overflow: hidden;
  cursor: default;
}
.li {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  flex: none;
  font-size: 11px;
  white-space: nowrap;
}
.ln {
  font-weight: 500;
  color: var(--foreground);
}
.lt {
  color: var(--muted-foreground);
}
.none {
  position: absolute;
  inset: 0;
  display: grid;
  place-items: center;
  font-size: var(--fs-sm);
  color: var(--muted-foreground);
  pointer-events: none;
}
</style>
