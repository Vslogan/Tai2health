// Chart theme, tokens, formatters, tooltip HTML helpers, data shapers and option builders.
// Spec: app/design/12-dense-varied.md (authoritative for size: 10–11px ticks, tight grid margins, compact card tooltip,
// 8px square legend; saturated multi-hue palette) over 11-shadcn-bento.md (plain shadcn/ui charts — FLAT fills, bar tops radius 4 (6 for
// big bars), dashed `--border` horizontal gridlines only, no axis lines / ticks, muted 11–12px ticks, shadcn card
// tooltip (label, then colour square · name · value rows), square legend, 2px lines, very light flat area fills,
// 300ms motion; NO glow / gradient / shadowBlur anywhere) over 09-shadcn-random.md §2 (colours from the random
// palette `--chart-1..8` / `--heat-*` / `--primary` / `--web`). Live re-theme: every token getter reads the CSS variables at call
// time; `themeTick` bumps on dark-mode / accent / `tai:palette` (lib/palette applyPalette) so computed options and
// SVG charts re-render, and Chart.vue re-applies its ECharts theme in place.
// All ECharts charts render through components/Chart.vue; SVG/HTML charts use showTip()/hideTip() for tooltips.
import { nextTick, ref, watch } from "vue";
import type { EChartsCoreOption } from "echarts/core";
import { lang, t as tx, tn } from "../i18n";
import { dateText } from "../i18n/fmt";
import { corner, cornerCss } from "./corners";
import { state } from "./store";
import { dur, parseYmd, today, weekdayName, ymd, ym, type Period } from "./time";
import { displayName, siteName } from "./actions";
import { iconUrl } from "./api";
import type { App, AppUsage, Bucket, CategoryBucket, PageVisit, SeriesKind, SiteUsage, WebSite } from "./api";
import type { AppCompare, CategoryAppLink, DurationBucket, PunchCell } from "./insights";

// ------------------------------------------------------------------ tokens & theme reactivity

/** Bumped (after the DOM class flip) whenever dark mode / accent / the random palette changes. */
export const themeTick = ref(0);
/** The language of the texts ECharts brings along; it has these two built in. */
let textCtx: CanvasRenderingContext2D | null = null;
/** Width of a text in px, `font` = weight and size ("600 10px"). */
export function textPx(s: string, font: string): number {
  textCtx ??= document.createElement("canvas").getContext("2d");
  if (!textCtx) return s.length * 7;
  textCtx.font = `${font} ${getComputedStyle(document.body).fontFamily}`;
  return textCtx.measureText(s).width;
}
/** Every how many months a name goes under a year of `w` pixels: `least`, or more where the names would touch. */
export function monthStep(names: string[], w: number, least: number): number {
  const need = Math.max(...names.map((s) => textPx(s, "10px"))) + 4;
  return [1, 2, 3, 4].find((n) => n >= least && (w / 12) * n >= need) ?? 6;
}
export const chartLocale = (): "ZH" | "EN" => (lang.value.startsWith("zh") ? "ZH" : "EN");
let cache: ChartTokens | null = null;
let cacheDark: boolean | null = null;
const rootIsDark = () => document.documentElement.classList.contains("dark");
function invalidateTheme() {
  cache = null;
  normCache.clear();
  themeTick.value++;
}
watch(
  () => [state.dark, state.config?.General.Theme, state.config?.General.ThemeColor],
  () => nextTick(invalidateTheme),
);
// Also follow the real <html> class/style (dark, custom-accent, --user-accent), whoever flips it: tokens read
// while the class was stale would otherwise stick (light gridlines / white calendar cells on a dark page).
if (typeof MutationObserver !== "undefined" && typeof document !== "undefined") {
  let lastSig = "";
  const sig = () => document.documentElement.className + "|" + document.documentElement.style.cssText;
  lastSig = sig();
  new MutationObserver(() => {
    const s = sig();
    if (s === lastSig) return;
    lastSig = s;
    invalidateTheme();
  }).observe(document.documentElement, { attributes: true, attributeFilter: ["class", "style"] });
}
// Random palette (09 §2): applyPalette() rewrites <style id="tai-palette"> and dispatches `tai:palette`. Re-read every
// token now (getComputedStyle forces the style recalc) and once more on the next frame in case the event fired before
// the <style> text landed.
if (typeof window !== "undefined") {
  window.addEventListener("tai:palette", () => {
    invalidateTheme();
    requestAnimationFrame(() => {
      const before = cache ? cache.palette.join() + cache.primary : "";
      cache = null;
      const after = tokens().palette.join() + tokens().primary;
      if (before && after !== before) invalidateTheme();
    });
  });
}
/** Force every chart to re-read the theme tokens (e.g. after injecting CSS variables by hand). */
export const refreshChartTheme = () => invalidateTheme();

/** Wall-clock minute tick: "now" cursors / clock hands re-render once per minute. */
export const minuteTick = ref(Date.now());
setInterval(() => (minuteTick.value = Date.now()), 60_000);

/** Data colour roles: "move" = app data (palette primary), "stand" = web data (`--web`), "exercise" = positive.
 *  Names are legacy (no rings exist any more). */
export type RingKey = "move" | "exercise" | "stand";
export interface RingColors {
  /** Fill colour. */
  color: string;
  /** Legacy gradient end: identical to `color`. */
  end: string;
  /** Text colour on the current background. */
  text: string;
  /** Chart fill on the current background. */
  bar: string;
  /** Track: colour at ~14%. */
  track: string;
  /** Soft wash for chips (12%). */
  soft: string;
}

export interface ChartTokens {
  fg: string;
  muted: string;
  subtle: string;
  border: string;
  grid: string;
  axis: string;
  card: string;
  popover: string;
  popoverFg: string;
  primary: string;
  primarySoft: string;
  /** Legacy: = primary. */
  coral: string;
  coralSoft: string;
  /** Categorical palette `--chart-1..8` (random palette, 09 §2). */
  palette: string[];
  /** Primary-hue 5-step heat ramp `--heat-0..4` (0 = no data). */
  heat: string[];
  /** Legacy alias of `heat`. */
  heatAlt: string[];
  /** Web-colour 5-step ramp (web charts). */
  heatStand: string[];
  rings: Record<RingKey, RingColors>;
  /** = rings.move: app / screen-time data (primary). */
  app: RingColors;
  /** = rings.stand: web / browsing data (`--web`). */
  web: RingColors;
  /** Callout bubble fill (neutral popover). */
  callout: string;
  /** Vertical selection rule. */
  rule: string;
  /** Dashed 平均 line (subtle-fg). */
  avg: string;
  /** Legacy accent names mapped onto palette slots: yellow = 3, orange = 7, blue = 2, purple = 5, teal = 1, gray = 8. */
  yellow: string;
  orange: string;
  blue: string;
  purple: string;
  teal: string;
  gray: string;
  other: string;
  uncategorized: string;
  /** Empty track (bars / gauges). */
  track: string;
  positive: string;
  negative: string;
  /** Amber warning (semantic, not a palette slot). */
  warning: string;
  font: string;
  mono: string;
  shadowPop: string;
  /** Tooltip / callout card shadow (shadcn). */
  shadowTip: string;
  /** Bar-chart hover cursor band (shadcn `cursor={{ fill: muted }}`). */
  cursor: string;
}

/** Opacity of non-selected bars / segments while one is selected. */
export const DIM = 0.45;

export function tokens(): ChartTokens {
  void themeTick.value;
  const dark = rootIsDark();
  if (cache && cacheDark !== dark) cache = null; // never serve light tokens on a dark page (or vice versa)
  cacheDark = dark;
  return (cache ??= readTokens());
}

/** Background tint for the 0–5h late-night band (ActivityBarcode, DayRhythm, RhythmBand): a faint neutral wash. */
export const lateBand = () => alpha(tokens().fg, rootIsDark() ? 0.045 : 0.035);
/** Late-night accent (caps, tooltip dots): neutral muted grey, not a third data hue. */
export const nightColor = () => tokens().subtle;
export const palette = () => tokens().palette;
export type HeatRampName = "move" | "exercise" | "stand";
export const heatRamp = (name: HeatRampName = "move") =>
  name === "exercise" ? tokens().heatAlt : name === "stand" ? tokens().heatStand : tokens().heat;
/** Colour role: "move" = app (primary), "stand" = web, "exercise" = positive. */
export const ringColors = (key: RingKey) => tokens().rings[key];
/** App / screen-time colour role (primary). */
export const appColors = () => tokens().app;
/** Web / browsing colour role (`--web`). */
export const webColors = () => tokens().web;
export const isDark = rootIsDark;

let probe: HTMLSpanElement | null = null;
let ctx: CanvasRenderingContext2D | null = null;
/** Any CSS colour expression (incl. var()/color-mix()) → `rgb()`/`rgba()` that zrender understands. */
export function resolveColor(expr: string): string {
  if (!probe) {
    probe = document.createElement("span");
    probe.style.display = "none";
    // the palette cross-fade puts transitions on colours: the probe must report the target value, not a mid-fade one
    probe.style.transition = "none";
    document.body.appendChild(probe);
  }
  probe.style.color = "";
  probe.style.color = expr;
  const css = getComputedStyle(probe).color;
  ctx ??= Object.assign(document.createElement("canvas"), { width: 1, height: 1 }).getContext("2d", { willReadFrequently: true });
  if (!ctx) return css;
  ctx.clearRect(0, 0, 1, 1);
  ctx.fillStyle = "#000";
  ctx.fillStyle = css;
  ctx.fillRect(0, 0, 1, 1);
  const [r, g, b, a] = ctx.getImageData(0, 0, 1, 1).data;
  return a >= 255 ? `rgb(${r}, ${g}, ${b})` : `rgba(${r}, ${g}, ${b}, ${+(a / 255).toFixed(3)})`;
}

/** Logo-palette defaults (13 §3, = palette.ts LOGO_DEFAULT; zinc chrome) used as var() fallbacks when a token
 *  is missing (the palette engine normally provides every one of them). */
const FALLBACK = {
  light: {
    palette: ["#FF6A2B", "#3B3F8F", "#E8123A", "#F2B21F", "#1F9E8A", "#8B5CF6", "#2F8FDF", "#6BA539"],
    heat: ["#F4F4F5", "#FFD3C3", "#FFB499", "#FF926A", "#FF6A2B"],
    primary: "#FF6A2B", primaryText: "#C2410C", web: "#3B3F8F", webText: "#3B3F8F", positive: "#16A34A",
    negative: "#DC2626", other: "#D4D4D8", uncategorized: "#A1A1AA", grid: "#E4E4E7", axis: "#71717A",
  },
  dark: {
    palette: ["#FF7A3D", "#7B80E6", "#FF4D6A", "#FFC94D", "#2EC4B0", "#A78BFA", "#5AAAF0", "#8CC653"],
    heat: ["#27272A", "#5D3728", "#904D30", "#C66338", "#FF7A3D"],
    primary: "#FF7A3D", primaryText: "#FF7A3D", web: "#7B80E6", webText: "#7B80E6", positive: "#22C55E",
    negative: "#F87171", other: "#3F3F46", uncategorized: "#71717A", grid: "#27272A", axis: "#A1A1AA",
  },
};

function readTokens(): ChartTokens {
  const F = rootIsDark() ? FALLBACK.dark : FALLBACK.light;
  /** var(--a, var(--b, … fallback)) resolved to rgb(). */
  const v = (names: string | string[], fb = "transparent") =>
    resolveColor(([] as string[]).concat(names).reduceRight((acc, n) => `var(--${n}, ${acc})`, fb));
  const raw = (n: string) => getComputedStyle(document.documentElement).getPropertyValue(`--${n}`).trim();
  const fg = v("foreground", rootIsDark() ? "#FAFAFA" : "#09090B");
  const card = v("card", "#FFFFFF");
  const palette = [1, 2, 3, 4, 5, 6, 7, 8].map((i) => v(`chart-${i}`, F.palette[i - 1]));
  const heat = [0, 1, 2, 3, 4].map((i) => v(`heat-${i}`, F.heat[i]));
  const primary = v("primary", F.primary);
  const web = v(["web", "stand-bar", "stand"], F.web);
  const positive = v(["positive", "success"], F.positive);
  const role = (color: string, text: string): RingColors => ({
    color,
    end: color,
    text,
    bar: color,
    track: alpha(color, 0.14),
    soft: alpha(color, 0.12),
  });
  const rings: Record<RingKey, RingColors> = {
    move: role(primary, v("primary-text", F.primaryText)),
    stand: role(web, v(["web-text", "stand-text"], F.webText)),
    exercise: role(positive, positive),
  };
  // web heat ramp: the palette engine's --heat-web-* (or legacy --heat-stand-*), else derived from --web on the same
  // empty cell as the primary ramp
  const derived = [heat[0], mixColor(web, card, 0.25), mixColor(web, card, 0.5), mixColor(web, card, 0.75), web];
  const webRamp = [0, 1, 2, 3, 4].map((i) => (raw(`heat-web-${i}`) || raw(`heat-stand-${i}`) ? v([`heat-web-${i}`, `heat-stand-${i}`], derived[i]) : derived[i]));
  return {
    fg,
    muted: v("muted-foreground", F.axis),
    subtle: v(["subtle-foreground", "muted-foreground"], F.axis),
    border: v("border", F.grid),
    grid: v(["chart-grid", "border"], F.grid),
    axis: v(["chart-axis", "muted-foreground"], F.axis),
    card,
    popover: v("popover", card),
    popoverFg: v(["popover-foreground", "foreground"], rootIsDark() ? "#FAFAFA" : "#09090B"),
    primary,
    primarySoft: alpha(primary, 0.12),
    coral: primary,
    coralSoft: alpha(primary, 0.12),
    palette,
    heat,
    heatAlt: heat,
    heatStand: webRamp,
    rings,
    app: rings.move,
    web: rings.stand,
    callout: v(["popover", "card"], card),
    rule: v("chart-rule", alpha(fg, 0.25)),
    avg: v(["chart-avg", "muted-foreground"], F.axis),
    yellow: palette[2],
    orange: palette[6],
    blue: palette[1],
    purple: palette[4],
    teal: palette[0],
    gray: palette[7],
    other: v("chart-other", F.other),
    uncategorized: v("chart-uncategorized", F.uncategorized),
    track: v(["chart-track", "muted"], rootIsDark() ? "#27272A" : "#F4F4F5"),
    positive,
    negative: v(["negative", "destructive"], F.negative),
    warning: v("warning", rootIsDark() ? "#FBBF24" : "#D97706"),
    font: raw("font") || "Segoe UI, Microsoft YaHei UI, sans-serif",
    mono: raw("font-mono") || "Consolas, monospace",
    shadowPop: "0 4px 14px -6px rgba(0, 0, 0, 0.12)",
    shadowTip: rootIsDark() ? "0 10px 15px -3px rgba(0, 0, 0, 0.5)" : "0 10px 15px -3px rgba(0, 0, 0, 0.1), 0 4px 6px -4px rgba(0, 0, 0, 0.1)",
    cursor: v(["chart-cursor", "muted"], rootIsDark() ? "#18181B" : "#F4F4F5"),
  };
}

// ------------------------------------------------------------------ colour utilities

export function parseRgb(c: string): [number, number, number, number] {
  const s = c.trim();
  const hex = s.match(/^#([0-9a-f]{3,8})$/i);
  if (hex) {
    let h = hex[1];
    if (h.length === 3 || h.length === 4) h = [...h].map((x) => x + x).join("");
    const n = (i: number) => parseInt(h.slice(i, i + 2), 16);
    return [n(0), n(2), n(4), h.length >= 8 ? +(n(6) / 255).toFixed(3) : 1];
  }
  const m = s.match(/^rgba?\(\s*([\d.]+)[\s,]+([\d.]+)[\s,]+([\d.]+)(?:[\s,/]+([\d.]+%?))?\s*\)$/i);
  if (m) {
    const a = m[4] == null ? 1 : m[4].endsWith("%") ? parseFloat(m[4]) / 100 : parseFloat(m[4]);
    return [+m[1], +m[2], +m[3], a];
  }
  if (typeof document === "undefined") return [0, 0, 0, 1];
  const r = resolveColor(s);
  return r === s ? [0, 0, 0, 1] : parseRgb(r);
}

/** t = 1 → a, t = 0 → b. Returns rgb() (alpha of the mix ignored when both opaque). */
export function mixColor(a: string, b: string, t: number): string {
  const x = parseRgb(a);
  const y = parseRgb(b);
  const k = Math.max(0, Math.min(1, t));
  const ch = (i: number) => Math.round(x[i] * k + y[i] * (1 - k));
  const al = x[3] * k + y[3] * (1 - k);
  return al >= 0.999 ? `rgb(${ch(0)}, ${ch(1)}, ${ch(2)})` : `rgba(${ch(0)}, ${ch(1)}, ${ch(2)}, ${+al.toFixed(3)})`;
}

export function alpha(c: string, a: number): string {
  const [r, g, b, a0] = parseRgb(c);
  return `rgba(${r}, ${g}, ${b}, ${+(a0 * a).toFixed(3)})`;
}

/** WCAG relative luminance of any colour (0..1). */
export function luminance(c: string): number {
  const [r, g, b] = parseRgb(c);
  const lin = (v: number) => {
    const x = v / 255;
    return x <= 0.03928 ? x / 12.92 : Math.pow((x + 0.055) / 1.055, 2.4);
  };
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
}
/** WCAG contrast ratio between two colours. */
export function contrast(a: string, b: string): number {
  const x = luminance(a), y = luminance(b);
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}
/** Text colour for labels drawn ON a filled shape (sunburst ring, share bar, bar-list fill): whichever of near-black
 *  zinc or white has the higher contrast on the (saturated) fill. */
export function onColor(bg: string): string {
  const L = luminance(bg);
  // contrast vs #09090B (L≈0.0027) and vs white (L=1)
  return (L + 0.05) / 0.0527 >= 1.05 / (L + 0.05) ? "rgba(9, 9, 11, 0.9)" : "rgba(255, 255, 255, 0.96)";
}
/** `var(--x)` / any CSS colour → concrete rgb() (canvas needs it); hex / rgb pass through. */
export const cssColor = (c: string | undefined | null, fallback?: string): string =>
  !c ? (fallback ?? tokens().primary) : /^(#|rgb)/i.test(c) ? c : resolveColor(c);
/** Categorical colour #i (0-based, wraps) from the live palette. */
export const seriesColor = (i: number) => palette()[((i % 8) + 8) % 8];
/** CSS expression for categorical colour #i: `var(--chart-N)` (SVG/HTML charts then re-theme for free). */
export const chartVar = (i: number) => `var(--chart-${(((i % 8) + 8) % 8) + 1})`;

// ------------------------------------------------------------------ theme object

/** Animation timing shared by every chart (11: 300ms). */
export const ANIM = { enter: 300, update: 300, easing: "cubicOut" as const };
/** Axis tick / legend font size (12 §3: 10–11px). */
export const TICK_FS = 10;
/** Tooltip text size (compact card). */
export const TIP_FS = 11;
/** Legend square size (px). */
export const LEGEND_SQ = 8;
/** Dashed gridline pattern (shadcn `strokeDasharray="3 3"`). */
export const GRID_DASH: [number, number] = [3, 3];

/** shadcn charts style at dense sizes (12 §3): no axis lines / ticks, dashed horizontal gridlines in the border colour
 *  (no vertical grid), muted 10px ticks, sparse x labels, compact shadcn card tooltip (1px border, radius 6, 11px), 8px
 *  square legend below, FLAT bars with 4px top radius, 2px monotone lines, 300ms cubic-out motion. No glow / gradients. */
export function chartTheme(): object {
  const t = tokens();
  const axisLabel = { color: t.muted, fontSize: TICK_FS, margin: 6, fontFamily: t.font };
  const valueAxis = {
    position: "left",
    axisLine: { show: false, onZero: false },
    axisTick: { show: false },
    axisLabel: { ...axisLabel },
    splitLine: { show: true, lineStyle: { color: t.grid, type: GRID_DASH, width: 1 } },
    splitNumber: 3,
  };
  return {
    color: t.palette,
    backgroundColor: "transparent",
    textStyle: { fontFamily: t.font, fontSize: TICK_FS, color: t.muted },
    animationDuration: ANIM.enter,
    animationDurationUpdate: ANIM.update,
    animationEasing: ANIM.easing,
    animationEasingUpdate: ANIM.easing,
    grid: { left: 2, right: 4, top: 6, bottom: 2 },
    categoryAxis: {
      axisLine: { show: false },
      axisTick: { show: false },
      axisLabel: { ...axisLabel, hideOverlap: true },
      splitLine: { show: false },
    },
    valueAxis,
    timeAxis: { ...valueAxis, position: "bottom", splitLine: { show: false } },
    logAxis: valueAxis,
    tooltip: {
      backgroundColor: t.popover,
      borderColor: t.border,
      borderWidth: 1,
      padding: [5, 8],
      textStyle: { color: t.popoverFg, fontSize: TIP_FS, fontFamily: t.font },
      extraCssText: `border-radius:${cornerCss(6)};box-shadow:${t.shadowTip};line-height:1.4;z-index:80;min-width:112px;`,
      appendTo: "body",
      transitionDuration: 0.12,
      hideDelay: 60,
      axisPointer: { lineStyle: { color: t.border, width: 1, type: "solid" }, shadowStyle: { color: t.cursor } },
    },
    legend: {
      icon: "roundRect",
      itemWidth: LEGEND_SQ,
      itemHeight: LEGEND_SQ,
      itemGap: 12,
      bottom: 0,
      textStyle: { color: t.muted, fontSize: TICK_FS },
    },
    line: {
      symbol: "circle",
      symbolSize: 6,
      showSymbol: false,
      smooth: true,
      smoothMonotone: "x",
      lineStyle: { width: 2, cap: "round", join: "round" },
      emphasis: { lineStyle: { width: 2 } },
    },
    bar: { barMaxWidth: 32, itemStyle: { color: t.primary, borderRadius: [corner(4), corner(4), 0, 0] } },
    pie: { itemStyle: { borderColor: t.card, borderWidth: 0, borderRadius: 0 }, padAngle: 0 },
    calendar: {
      splitLine: { show: false },
      itemStyle: { color: "transparent", borderColor: t.card, borderWidth: 1.5 },
      dayLabel: { color: t.muted, fontSize: TICK_FS },
      monthLabel: { color: t.muted, fontSize: TICK_FS },
      yearLabel: { show: false },
    },
    radar: {
      axisName: { color: t.muted, fontSize: TICK_FS },
      splitLine: { lineStyle: { color: t.grid, type: GRID_DASH } },
      splitArea: { show: false },
      axisLine: { lineStyle: { color: t.grid } },
    },
    visualMap: { show: false },
  };
}

// ------------------------------------------------------------------ chart primitives (11)

/** Area fill (shadcn `fillOpacity={0.4}`): a FLAT, very light tint of `color` (default 25%). No gradient (11). */
export function areaFill(color: string, opacity = 0.25): string {
  return alpha(cssColor(color), Math.max(0, Math.min(1, opacity)));
}
/** Legacy name: now the same flat light fill as areaFill (`_bottom` ignored; gradients are banned by 11). */
export const areaGradient = (color: string, opacity = 0.25, _bottom = 0): string => areaFill(color, opacity);

/** One series of a shadcn chart ("chartConfig" entry): `key` = data field, `label` = legend / tooltip name,
 *  `color` = any CSS colour / var() (default var(--chart-N) by position). */
export interface ChartSeries {
  key: string;
  label: string;
  color?: string;
  /** Stack id (BarChart / AreaChart): series with the same id stack. `stacked` on the chart = one shared stack. */
  stack?: string;
  /** Dashed line (LineChart / AreaChart), e.g. the previous period. */
  dashed?: boolean;
  /** The app / site this series IS (IconRef; "" = letter avatar): legend + callout / tooltip rows show its icon. */
  icon?: IconRef;
  /** "site" = round favicon (default "app"). */
  kind?: "app" | "site";
}
/** A plain data row: `{ [index]: label, [series.key]: number, … }`. */
export type ChartRow = Record<string, any>;
/** Resolve a series colour (var()/hex) for canvas; default var(--chart-(i+1)). */
export const seriesFill = (s: ChartSeries, i: number) => cssColor(s.color || chartVar(i));

/** Signed % change (one decimal; null when there is no base). */
export function deltaPct(cur: number, prev: number): number | null {
  if (!(prev > 0)) return cur > 0 ? null : 0;
  return Math.round(((cur - prev) / prev) * 1000) / 10;
}
/** "+12.5%" / "−3%" / "0%" / "—" for Δ badges and footers. */
export function fmtDelta(d: number | null | undefined): string {
  if (d == null || !Number.isFinite(d)) return "—";
  if (d === 0) return "0%";
  const a = Math.abs(d);
  const s = a >= 1000 ? `${Math.round(a / 100) / 10}k` : `${+a.toFixed(1)}`;
  return `${d > 0 ? "+" : "−"}${s}%`;
}

/** Dashed horizontal 平均 line (Screen Time): markLine payload for a bar/line series. `null` when avg ≤ 0. */
export function avgMarkLine(avg: number, label = tx("common.average")): object | undefined {
  if (!(avg > 0)) return undefined;
  const t = tokens();
  return {
    silent: true,
    symbol: "none",
    animation: false,
    lineStyle: { color: t.avg, type: GRID_DASH, width: 1, opacity: 0.9 },
    label: {
      position: "insideEndTop",
      distance: [0, 2],
      color: t.avg,
      fontSize: TICK_FS,
      fontWeight: 500,
      formatter: label,
    },
    data: [{ yAxis: avg }],
  };
}

/** Bar series defaults (11): flat fill, 4px rounded top corners (pass radius 6 for big bars), single primary colour
 *  unless the data overrides it, stacked segments butt together (shadcn: only the top segment is rounded, `top`),
 *  grow from the baseline in 300ms. */
export function appleBar(o: { stacked?: boolean; top?: boolean; radius?: number } = {}): Record<string, unknown> {
  const r = corner(Math.min(8, o.radius ?? 4));
  return {
    type: "bar",
    itemStyle: {
      borderRadius: o.stacked && !o.top ? 0 : [r, r, 0, 0],
    },
    emphasis: { focus: "none", itemStyle: { opacity: 1 } },
    blur: { itemStyle: { opacity: DIM } },
    animationDuration: ANIM.enter,
    animationEasing: ANIM.easing,
  };
}
/** Alias of appleBar (shadcn naming). */
export const barSeries = appleBar;

/** shadcn value axis: LEFT, no line/ticks, dashed border-colour gridlines, muted 11px labels. `show: false` hides
 *  the labels (gridlines stay). Legacy name kept. */
export function appleValueAxis<T extends object>(axis: T, o: { show?: boolean; position?: "left" | "right" } = {}): T & Record<string, unknown> {
  const t = tokens();
  const base = axis as any;
  return {
    ...base,
    position: o.position ?? "left",
    axisLine: { show: false, onZero: false },
    axisTick: { show: false },
    splitLine: { show: true, lineStyle: { color: t.grid, width: 1, type: GRID_DASH } },
    axisLabel: { color: t.muted, fontSize: TICK_FS, margin: 6, ...(base.axisLabel ?? {}), show: o.show !== false },
  };
}
/** Alias of appleValueAxis (shadcn naming). */
export const valueAxis = appleValueAxis;

/** Line series defaults (11): 2px monotone line, optional dots (card-coloured ring), optional flat light area. */
export function lineSeries(color: string, o: { area?: boolean | number; dots?: boolean; width?: number; dashed?: boolean } = {}): Record<string, unknown> {
  const t = tokens();
  const c = cssColor(color);
  return {
    type: "line",
    smooth: true,
    smoothMonotone: "x",
    symbol: "circle",
    symbolSize: o.dots ? 6 : 5,
    showSymbol: !!o.dots,
    lineStyle: { width: o.width ?? 2, color: c, cap: "round", join: "round", ...(o.dashed ? { type: [4, 3] } : {}) },
    itemStyle: { color: c, borderColor: t.card, borderWidth: o.dots ? 1.5 : 1 },
    emphasis: { focus: "none", scale: 1.4, lineStyle: { width: o.width ?? 2 } },
    ...(o.area ? { areaStyle: { color: areaFill(c, typeof o.area === "number" ? o.area : 0.25), opacity: 1 } } : {}),
    animationDuration: ANIM.enter,
    animationEasing: ANIM.easing,
  };
}

/** Sparse x labels: hours → 0 / 6 / 12 / 18; else every n-th so ≤ `max` labels show. */
export function sparseInterval(n: number, kind: "hour" | "auto" = "auto", max = 7): number | ((i: number) => boolean) {
  if (kind === "hour" || n === 24) return (i: number) => i % 6 === 0;
  if (n <= max) return 0;
  return Math.ceil(n / max) - 1;
}

/** SVG path through points with monotone-x cubic interpolation (Fritsch–Carlson; no overshoot, Swift Charts
 *  `.monotone`). Points must be sorted by x. */
export function monotonePath(pts: [number, number][]): string {
  const n = pts.length;
  if (!n) return "";
  const f = (v: number) => +v.toFixed(2);
  if (n === 1) return `M${f(pts[0][0])},${f(pts[0][1])}`;
  if (n === 2) return `M${f(pts[0][0])},${f(pts[0][1])}L${f(pts[1][0])},${f(pts[1][1])}`;
  const dx: number[] = [], m: number[] = [];
  for (let i = 0; i < n - 1; i++) {
    dx.push(pts[i + 1][0] - pts[i][0]);
    m.push(dx[i] ? (pts[i + 1][1] - pts[i][1]) / dx[i] : 0);
  }
  const tg: number[] = [m[0]];
  for (let i = 1; i < n - 1; i++) {
    if (m[i - 1] * m[i] <= 0) tg.push(0);
    else {
      const w1 = 2 * dx[i] + dx[i - 1], w2 = dx[i] + 2 * dx[i - 1];
      tg.push((w1 + w2) / (w1 / m[i - 1] + w2 / m[i]));
    }
  }
  tg.push(m[n - 2]);
  let d = `M${f(pts[0][0])},${f(pts[0][1])}`;
  for (let i = 0; i < n - 1; i++) {
    const [x0, y0] = pts[i], [x1, y1] = pts[i + 1];
    const h = dx[i] / 3;
    d += `C${f(x0 + h)},${f(y0 + tg[i] * h)} ${f(x1 - h)},${f(y1 - tg[i + 1] * h)} ${f(x1)},${f(y1)}`;
  }
  return d;
}

/** 5-level single-hue heat ramp (0 = empty cell) derived from any colour (normalised first): empty, 25%, 50%, 75%,
 *  100% over the surface. var(--primary) → the `--heat-*` tokens; var(--web) → the web ramp. */
export function rampFrom(color: string): string[] {
  const t = tokens();
  const c0 = color.startsWith("var(") ? resolveColor(color) : color;
  if (c0 === t.primary) return t.heat;
  if (c0 === t.web.color) return t.heatStand;
  const c = normalizeColor(c0);
  return [t.heat[0], mixColor(c, t.card, 0.25), mixColor(c, t.card, 0.5), mixColor(c, t.card, 0.75), c];
}

/** Nice value-axis ticks for a seconds scale (≤ 4 lines incl. 0): returns tick values + label formatter. */
export function durTicks(maxSec: number, unit: "hour" | "auto" = "auto"): { max: number; ticks: number[]; fmt: (v: number) => string } {
  const a = unit === "hour" ? hourAxis(maxSec) : durAxis(maxSec);
  const ticks: number[] = [];
  for (let v = 0; v <= a.max + 1e-6; v += a.interval) ticks.push(v);
  return { max: a.max, ticks, fmt: a.axisLabel.formatter };
}

// ------------------------------------------------------------------ callout (selection bubble)

// ------------------------------------------------------------------ identity icons (apps / sites)
//
// RULE: a mark that stands for a SPECIFIC app or site (callout / tooltip row, legend entry, treemap tile, strip…) shows
// that app's / site's real icon, never a bare colour key. Colour may stay as a secondary cue (bar fill, series line);
// categories (user-defined, no icon) keep their colour squares. Convention everywhere (same as MeterTable):
//   icon === undefined   → no identity: colour square (category / comparison / 其他 / dashed series)
//   icon === ""          → an app / site without an icon file: letter avatar (AppIcon fallback)
//   icon = DB path / URL → the icon (letter avatar if it fails to load)
//
// API
//   type IconRef = string | { file?: string; url?: string; name?: string; kind?: "app" | "site" }
//       string = DB icon path (`AppIcons\x.png`, `WebFavicons\y.ico`) or URL; object form when the name / kind differ
//       from the row's (kind "site" = round favicon).
//   iconRefSrc(ref) → img src ("" = none) · iconRefFile(ref) → file / URL for <AppIcon :file> · iconRefKind(ref, kind?)
//   tipIcon(ref, name, { size = 12, kind }) → HTML mark (img; letter avatar when there is no src or it fails to load)
//   tipRow(color, label, value, { icon, kind, iconName, … })   icon set → the icon replaces the colour square
//   tipIconTitle(name, ref, kind?)        tooltip title line led by the icon (tooltips whose subject IS the app / site)
//   tipAppRow(app, value, o?) / tipSiteRow(site, value, o?)   tipRow with displayName / siteName + iconFile
//   iconRich(ref, size = 14, kind?) → ECharts rich-text style ({i|} fragment: axis labels, treemap / legend labels)
//   echartsIcon(ref) → "image://…" symbol (legend `data[].icon`, markPoint `symbol`) or undefined
//   CalloutContent.rows[].icon / .kind, CalloutContent.icon / .iconKind   (ChartCallout renders <AppIcon> 12px)
//   ChartSeries.icon / .kind (AreaChart legend + callout, BarChart legend + tooltip)
//   Vue: components/AppIcon.vue (`file` also accepts a URL) — 12–16px, radius 3 (app) / round (site).

/** An app / site icon: DB icon path or URL, or an object (see the API block above). */
export type IconRef = string | { file?: string; url?: string; name?: string; kind?: "app" | "site" };
const isUrl = (f: string) => /^(https?:|data:|blob:|\/)/.test(f);
/** File / URL of an IconRef ("" = none; undefined = no icon at all). Feed to <AppIcon :file>. */
export function iconRefFile(r: IconRef | undefined | null): string | undefined {
  if (r == null) return undefined;
  return typeof r === "string" ? r : (r.url ?? r.file ?? "");
}
/** img src of an IconRef ("" when unavailable). */
export const iconRefSrc = (r: IconRef | undefined | null): string => {
  const f = iconRefFile(r);
  return !f ? "" : isUrl(f) ? f : iconUrl(f);
};
export const iconRefKind = (r: IconRef | undefined | null, kind?: "app" | "site"): "app" | "site" =>
  kind ?? (r && typeof r === "object" ? r.kind : undefined) ?? "app";
/** Corner radius for an icon of `size` px: sites are round favicons, apps a soft square (AppIcon look). */
export const iconRadius = (size: number, kind: "app" | "site" = "app") => (kind === "site" ? Math.ceil(size / 2) : size >= 16 ? 4 : 3);
/** `rad` = iconRadius(size, …) as the value of border-radius: a round icon stays round, with 方圆 too (style.css). */
const iconCorner = (rad: number, size: number) => (rad >= size / 2 ? "50%;corner-shape:round!important" : cornerCss(rad, true));
/** Hue of the letter avatar (same hash as components/AppIcon.vue). */
export function letterHue(name: string): number {
  let h = 0;
  for (const c of name) h = (h * 31 + c.charCodeAt(0)) % 360;
  return h;
}
const letterOf = (name: string) => (name.trim()[0] ?? "?").toUpperCase();
function letterColors(name: string): { bg: string; fg: string } {
  const h = letterHue(name);
  return typeof document !== "undefined" && rootIsDark()
    ? { bg: `oklch(0.6 0.13 ${h})`, fg: "#fff" }
    : { bg: `oklch(0.6 0.14 ${h})`, fg: "#fff" };
}
function letterHtml(name: string, size: number, radius: number): string {
  const c = letterColors(name);
  return (
    `<span style="width:${size}px;height:${size}px;border-radius:${iconCorner(radius, size)};flex:none;display:inline-grid;place-items:center;` +
    `font-size:${Math.max(7, Math.round(size * 0.6))}px;font-weight:600;line-height:1;background:${c.bg};color:${c.fg}">${esc(letterOf(name))}</span>`
  );
}
/** Image srcs known to fail (letter avatar from then on; also used by canvas rich-text icons). */
const brokenIcons = new Set<string>();
// CSP forbids inline onerror: one capturing listener swaps a failed tooltip icon (<img data-tai-ic>) for its letter.
if (typeof document !== "undefined") {
  document.addEventListener(
    "error",
    (e) => {
      const img = e.target;
      if (!(img instanceof HTMLImageElement) || img.dataset.taiIc == null) return;
      brokenIcons.add(img.getAttribute("src") ?? "");
      const size = Number(img.dataset.taiIc) || 12;
      const tmp = document.createElement("span");
      tmp.innerHTML = letterHtml(img.dataset.name ?? "?", size, Number(img.dataset.r) || 3);
      if (tmp.firstChild) img.replaceWith(tmp.firstChild);
    },
    true,
  );
}
/** HTML icon mark for tooltips: the icon (`size` px, radius 3 / round for sites), or a letter avatar when there is no
 *  src or it fails to load. */
export function tipIcon(icon: IconRef | undefined | null, name: string, o: { size?: number; kind?: "app" | "site" } = {}): string {
  const size = o.size ?? 12;
  const kind = iconRefKind(icon, o.kind);
  const rad = iconRadius(size, kind);
  const nm = (icon && typeof icon === "object" && icon.name) || name;
  const src = iconRefSrc(icon);
  if (!src || brokenIcons.has(src)) return letterHtml(nm, size, rad);
  return (
    `<img src="${esc(src)}" alt="" data-tai-ic="${size}" data-r="${rad}" data-name="${esc(nm)}" ` +
    `style="width:${size}px;height:${size}px;border-radius:${iconCorner(rad, size)};flex:none;object-fit:contain">`
  );
}
// Canvas (ECharts) icons fail silently (an empty / undecodable favicon draws nothing): every src a canvas helper sees is
// probed once with an Image; a failure joins brokenIcons and bumps `brokenTick`, which those helpers read, so any chart
// option computed that used them re-renders with the letter avatar.
const brokenTick = ref(0);
const probed = new Set<string>();
/** true when `src` is usable on a canvas (unknown srcs are probed; reactive via brokenTick) */
function canvasOk(src: string): boolean {
  void brokenTick.value;
  if (!src || brokenIcons.has(src)) return false;
  if (!probed.has(src) && typeof Image !== "undefined") {
    probed.add(src);
    const im = new Image();
    im.onerror = () => {
      brokenIcons.add(src);
      brokenTick.value++;
    };
    im.onload = () => {
      if (!im.naturalWidth) {
        brokenIcons.add(src);
        brokenTick.value++;
      }
    };
    im.src = src;
  }
  return true;
}
// ------------------------------------------------------------------ icon surfaces (13 §9.3.1 / §9.3.2)
//
// No contrast plates: icons are drawn bare everywhere. Surfaces that carry an item colour (treemap tiles, bar-list
// bars) are quiet instead: `quietFill(c)` (7% / 9% of the colour over the card) + a faint 1px hairline (no left accent edge, 13 §9.3.3), text in
// the foreground, the time in `accentText(c, fill)`. Icons that would vanish or read as a "plate" on a dark card are
// measured once (`iconLook`) and adjusted by <AppIcon> in dark mode only: a baked-in white background is cut away,
// a dark glyph on transparency is lightness-inverted (shape and hue kept), a dim grey glyph is brightened.

/** How an icon is drawn in dark mode (13 §9.3.1: never a plate, the icon itself must read on a dark card):
 *  - `cut`: a white background baked into the image (QQ's white square, Apple's white disc) that is connected to the
 *    outside is knocked out (flood fill from the edges; enclosed white such as the penguin's belly stays); the cut
 *    image is a data URL. The cut glyph is then judged like any other icon.
 *  - `fx`: "invert" for a dark glyph on transparency (GitHub, Apple after the cut), "lift" for a dim neutral glyph
 *    (Codex grey knot, Windows Terminal) that is brightened, "" for everything else. */
export interface IconLook {
  cut: string | null;
  fx: "" | "invert" | "lift";
  /** a self-backed black square (T3 Code, X): its edge melts into a dark card, so <AppIcon> draws a 1px hairline */
  edge: boolean;
}
const lookCache = new Map<string, IconLook>();
const lookProbed = new Set<string>();
const inkTick = ref(0);
/** Icons served by the app's icon protocol answer with CORS, so they can be read back untainted. */
const readable = (src: string) => /^https?:\/\/taiicon\.localhost\//i.test(src) || src.startsWith("taiicon:");
const lum = (r: number, g: number, b: number) => (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255;
/** dark / dim / neutral test over the opaque pixels of RGBA data `px` (N×N) */
function judge(px: Uint8ClampedArray, N: number): "" | "invert" | "lift" {
  let opaque = 0, dark = 0, clear = 0, sumL = 0, sumC = 0;
  for (let i = 0; i < px.length; i += 4) {
    if (px[i + 3] < 96) {
      clear++;
      continue;
    }
    opaque++;
    const l = lum(px[i], px[i + 1], px[i + 2]);
    sumL += l;
    sumC += (Math.max(px[i], px[i + 1], px[i + 2]) - Math.min(px[i], px[i + 1], px[i + 2])) / 255;
    if (l < 0.25) dark++;
  }
  if (!opaque || clear / (N * N) < 0.2) return "";
  if (dark / opaque >= 0.6) return "invert";
  if (sumL / opaque < 0.56 && sumC / opaque < 0.16) return "lift";
  return "";
}
function measureLook(im: HTMLImageElement): IconLook {
  try {
    const N = Math.min(64, Math.max(16, im.naturalWidth));
    const c = document.createElement("canvas");
    c.width = c.height = N;
    const g = c.getContext("2d", { willReadFrequently: true });
    if (!g) return { cut: null, fx: "", edge: false };
    g.drawImage(im, 0, 0, N, N);
    const img = g.getImageData(0, 0, N, N);
    const px = img.data;
    let bOpq = 0, bN = 0, bL = 0;
    for (let y = 0; y < N; y++) for (let x = 0; x < N; x++) {
      if (x > 1 && y > 1 && x < N - 2 && y < N - 2) continue;
      bN++;
      const k = (y * N + x) * 4;
      if (px[k + 3] < 200) continue;
      bOpq++;
      bL += lum(px[k], px[k + 1], px[k + 2]);
    }
    const edge = bOpq / bN >= 0.5 && bL / bOpq < 0.2;
    // flood the outside: transparent pixels and near-white opaque ones, starting from the border
    const out = new Uint8Array(N * N);
    /** near-white, near-neutral (a baked-in background, including its grey anti-aliased rim) */
    const white = (k: number) => {
      const r = px[k * 4], gg = px[k * 4 + 1], b = px[k * 4 + 2];
      return px[k * 4 + 3] > 40 && Math.min(r, gg, b) >= 200 && Math.max(r, gg, b) - Math.min(r, gg, b) <= 24;
    };
    const open = (k: number) => px[k * 4 + 3] <= 40 || white(k);
    const stack: number[] = [];
    for (let i = 0; i < N; i++) for (const k of [i, (N - 1) * N + i, i * N, i * N + N - 1]) if (!out[k] && open(k)) {
      out[k] = 1;
      stack.push(k);
    }
    while (stack.length) {
      const k = stack.pop()!;
      const x = k % N, y = (k - x) / N;
      for (const [dx, dy] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) {
        const nx = x + dx, ny = y + dy;
        if (nx < 0 || ny < 0 || nx >= N || ny >= N) continue;
        const nk = ny * N + nx;
        if (!out[nk] && open(nk)) {
          out[nk] = 1;
          stack.push(nk);
        }
      }
    }
    let removed = 0, opaque = 0;
    let x0 = N, x1 = -1, y0 = N, y1 = -1;
    for (let k = 0; k < N * N; k++) {
      if (px[k * 4 + 3] >= 96) opaque++;
      if (!(out[k] && white(k))) continue;
      removed++;
      const x = k % N, y = (k - x) / N;
      x0 = Math.min(x0, x); x1 = Math.max(x1, x); y0 = Math.min(y0, y); y1 = Math.max(y1, y);
    }
    let cut: string | null = null;
    // a background spans the whole icon (≥ 90% both ways; WeChat's white bubbles do not) and leaves a real glyph
    if (removed / (N * N) >= 0.12 && (x1 - x0 + 1) / N >= 0.9 && (y1 - y0 + 1) / N >= 0.9 && (opaque - removed) / (N * N) >= 0.08) {
      for (let k = 0; k < N * N; k++) if (out[k] && white(k)) px[k * 4 + 3] = 0;
      // soften the anti-aliased rim next to the removed area (light pixels fade by how light they are)
      for (let k = 0; k < N * N; k++) {
        if (out[k] || px[k * 4 + 3] === 0) continue;
        const x = k % N, y = (k - x) / N;
        const near = [[1, 0], [-1, 0], [0, 1], [0, -1]].some(([dx, dy]) => {
          const nx = x + dx, ny = y + dy;
          return nx >= 0 && ny >= 0 && nx < N && ny < N && out[ny * N + nx] === 1;
        });
        const l = lum(px[k * 4], px[k * 4 + 1], px[k * 4 + 2]);
        if (near && l > 0.7) px[k * 4 + 3] = Math.round(px[k * 4 + 3] * Math.max(0, 1 - (l - 0.7) / 0.3));
      }
      g.putImageData(img, 0, 0);
      cut = c.toDataURL("image/png");
    }
    return { cut, fx: judge(px, N), edge };
  } catch {
    return { cut: null, fx: "", edge: false }; // tainted (no CORS)
  }
}
/** dark-mode look of the icon at `src`; undefined until measured. Reactive. */
export function iconLook(src: string): IconLook | undefined {
  void inkTick.value;
  if (!src) return undefined;
  const hit = lookCache.get(src);
  if (hit !== undefined || !readable(src) || lookProbed.has(src) || typeof Image === "undefined") return hit;
  lookProbed.add(src);
  const im = new Image();
  im.crossOrigin = "anonymous";
  im.decoding = "async";
  im.onload = () => {
    // a 0-byte / undecodable favicon "loads" with no size: letter avatar (same guard as canvasOk / AppIcon)
    if (!im.naturalWidth || !im.naturalHeight) {
      brokenIcons.add(src);
      brokenTick.value++;
      return;
    }
    lookCache.set(src, measureLook(im));
    inkTick.value++;
  };
  im.onerror = () => {
    brokenIcons.add(src);
    brokenTick.value++;
  };
  im.src = src;
  return undefined;
}

/** Quiet surface for an item colour (13 §9.3.2): `c` mixed into the card, 7% light / 9% dark (`o.light` / `o.dark`
 *  override). Text on it is the plain foreground. */
export function quietFill(color: string, o: { light?: number; dark?: number } = {}): string {
  const t = tokens();
  return mixColor(cssColor(color), t.card, rootIsDark() ? (o.dark ?? 0.09) : (o.light ?? 0.07));
}
/** The item colour as readable text on `bg` (13 §9.3.2: the coloured time label): `c` pulled toward the foreground in
 *  10% steps until it reaches `min` (default 4.5:1) contrast on `bg`. */
export function accentText(color: string, bg: string, min = 4.5): string {
  const t = tokens();
  const c = cssColor(color);
  for (let k = 0; k <= 10; k++) {
    const x = k ? mixColor(t.fg, c, k / 10) : c;
    if (contrast(x, bg) >= min) return x;
  }
  return t.fg;
}

/** ECharts rich-text style that draws the icon (use as `{i|}` with `rich: { i: iconRich(ref) }`). No src / known broken
 *  → a tinted letter tile (write the fragment as `{i|X}` with X = letter, see `iconRichText`). Bare icon, no plate. */
export function iconRich(icon: IconRef | undefined | null, size = 14, kind?: "app" | "site", name = "?"): Record<string, unknown> {
  const src = iconRefSrc(icon);
  const k = iconRefKind(icon, kind);
  const nm = (icon && typeof icon === "object" && icon.name) || name;
  const r = k === "site" ? iconRadius(size, k) : corner(iconRadius(size, k));
  if (canvasOk(src)) return { width: size, height: size, borderRadius: r, backgroundColor: { image: src } };
  const lc = letterColors(nm);
  return {
    width: size, height: size, lineHeight: size, borderRadius: r, align: "center", verticalAlign: "middle",
    backgroundColor: lc.bg, color: lc.fg, fontSize: Math.max(7, Math.round(size * 0.6)), fontWeight: 600,
  };
}
/** Rich-text fragment for `iconRich` style `key`: `{i|}` (image) or `{i|X}` (letter fallback). */
export function iconRichText(icon: IconRef | undefined | null, name: string, key = "i"): string {
  const src = iconRefSrc(icon);
  const nm = (icon && typeof icon === "object" && icon.name) || name;
  return canvasOk(src) ? `{${key}|}` : `{${key}|${letterOf(nm).replace(/[{}|]/g, "")}}`;
}
/** ECharts symbol for an icon ("image://src"), undefined when unavailable (keep the default symbol). */
export const echartsIcon = (icon: IconRef | undefined | null): string | undefined => {
  const s = iconRefSrc(icon);
  return canvasOk(s) ? `image://${s}` : undefined;
};

/** One callout row: colour square · name · value; with `icon` (see IconRef) the icon replaces the square. */
export interface CalloutRow {
  color: string;
  name: string;
  value: string;
  /** App / site icon (undefined = colour square; "" = letter avatar). */
  icon?: IconRef;
  /** "site" = round favicon (default "app"). */
  kind?: "app" | "site";
}
/** Content of the selection callout (components/charts/ChartCallout.vue, shadcn tooltip card). */
export interface CalloutContent {
  /** Main value (large, semibold), e.g. "1h 24m". */
  value: string;
  /** Secondary line (muted), e.g. "14:00–15:00" or "12月14日 周一". */
  label?: string;
  /** Optional rows (stack breakdown / an hour's top apps); ChartCallout shows at most 8. */
  rows?: CalloutRow[];
  /** Optional colour square before the value (single-series charts). */
  color?: string;
  /** Optional icon before the value instead of the square (single app / site series). */
  icon?: IconRef;
  iconKind?: "app" | "site";
}
/** A function from category index → callout content (null = no callout for that index). */
export type CalloutFn = (index: number) => CalloutContent | null;

/** Plot rectangle + x of category index `i` in an ECharts instance (grid 0). */
export function categoryPixel(chart: any, i: number): { x: number; top: number; bottom: number } | null {
  try {
    const grid = chart?.getModel?.()?.getComponent?.("grid", 0)?.coordinateSystem;
    const rect = grid?.getRect?.();
    const px = chart.convertToPixel({ gridIndex: 0 }, [i, 0]) as number[];
    if (!px || !Number.isFinite(px[0])) return null;
    if (!rect) return { x: px[0], top: 0, bottom: Number.isFinite(px[1]) ? px[1] : chart.getHeight?.() ?? 0 };
    return { x: px[0], top: rect.y, bottom: rect.y + rect.height };
  } catch {
    return null;
  }
}

/** Dim every value except `index` to 45% (selection). Plain values become `{ value, itemStyle }`. */
export function dimOthers<T>(values: T[], index: number | null | undefined, color?: string): ({ value: T; itemStyle?: object } | T)[] {
  if (index == null || index < 0) return values;
  return values.map((v, i) => ({ value: v, itemStyle: { opacity: i === index ? 1 : DIM, ...(color && i === index ? { color } : {}) } }));
}

/** Selection on a cartesian option (used by Chart.vue when `callout`/`selected` is set): every bar of every
 *  bar series except category `index` dims (multiplied with any existing opacity); line series show a ringed dot on
 *  the selected point (series that already show dots keep them, the selected one grows). Returns a shallow copy. With
 *  `reset`, a null index still writes explicit symbol settings so a merged setOption clears the previous dot. */
export function applySelection(option: any, index: number | null | undefined, reset = false): any {
  if (!option || !option.series) return option;
  const has = index != null && index >= 0;
  if (!has && !reset) return option;
  const t = tokens();
  const list = ([] as any[]).concat(option.series);
  const series = list.map((s) => {
    if (!s || s.coordinateSystem === "polar" || s.silent) return s;
    const dots = s.type === "line" && s.showSymbol === true;
    if (!has) return s.type === "line" && s.id !== "__base" ? { ...s, showSymbol: dots, ...(dots ? { symbolSize: s.symbolSize ?? 6 } : {}) } : s;
    if (s.type === "bar" && Array.isArray(s.data)) {
      return {
        ...s,
        data: s.data.map((d: any, i: number) => {
          if (i === index) return d;
          const obj = d != null && typeof d === "object" && !Array.isArray(d) ? d : { value: d };
          const op = obj.itemStyle?.opacity ?? s.itemStyle?.opacity ?? 1;
          return { ...obj, itemStyle: { ...(obj.itemStyle ?? {}), opacity: op * DIM } };
        }),
      };
    }
    if (s.type === "line" && s.id !== "__base") {
      const color = s.lineStyle?.color ?? s.itemStyle?.color;
      return {
        ...s,
        showSymbol: true,
        symbol: "circle",
        symbolSize: (_v: unknown, p: any) => (p?.dataIndex === index ? 8 : dots ? (typeof s.symbolSize === "number" ? s.symbolSize : 6) : 0),
        itemStyle: { ...(s.itemStyle ?? {}), ...(typeof color === "string" ? { color } : {}), borderColor: t.card, borderWidth: 2 },
      };
    }
    return s;
  });
  return { ...option, series: Array.isArray(option.series) ? series : series[0] };
}

// ------------------------------------------------------------------ events

export interface ChartEvent {
  componentType: string;
  seriesType?: string;
  seriesIndex: number;
  seriesId?: string;
  dataIndex: number;
  name: string;
  data: unknown;
  value: unknown;
  event?: MouseEvent;
}

// ------------------------------------------------------------------ categories

export interface CatMeta { id: number; name: string; color: string }
const HEX = /^#[0-9a-f]{6}([0-9a-f]{2})?$/i;

// DB category colours (legacy Tai: #000000, #0000A0, #FF0000, #FFFFFF …) pass a contrast-safe normaliser (09 §3):
// keep hue AND reasonable saturation, clamp only the extremes — lightness into a readable band (0.45–0.80 light /
// 0.55–0.85 dark) and chroma ≤ 0.22 (pure neon #00FF00 / #FF00FF calmed a little). Achromatic inputs stay neutral.
const normCache = new Map<string, string>();
const srgbToLin = (c: number) => {
  const x = c / 255;
  return x <= 0.04045 ? x / 12.92 : Math.pow((x + 0.055) / 1.055, 2.4);
};
const linToSrgb = (x: number) => {
  const v = x <= 0.0031308 ? 12.92 * x : 1.055 * Math.pow(Math.max(0, x), 1 / 2.4) - 0.055;
  return Math.round(Math.max(0, Math.min(1, v)) * 255);
};
/** sRGB 0–255 → OKLCH [L 0..1, C, h radians]. */
export function rgbToOklch(r: number, g: number, b: number): [number, number, number] {
  const R = srgbToLin(r), G = srgbToLin(g), B = srgbToLin(b);
  const l = Math.cbrt(0.4122214708 * R + 0.5363325363 * G + 0.0514459929 * B);
  const m = Math.cbrt(0.2119034982 * R + 0.6806995451 * G + 0.1073969566 * B);
  const s = Math.cbrt(0.0883024619 * R + 0.2817188376 * G + 0.6299787005 * B);
  const L = 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s;
  const A = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s;
  const Bb = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s;
  return [L, Math.hypot(A, Bb), Math.atan2(Bb, A)];
}
/** OKLCH → sRGB 0–255 (channels clipped; callers keep C small so clipping is negligible). */
export function oklchToRgb(L: number, C: number, h: number): [number, number, number] {
  const A = C * Math.cos(h), Bb = C * Math.sin(h);
  const l = (L + 0.3963377774 * A + 0.2158037573 * Bb) ** 3;
  const m = (L - 0.1055613458 * A - 0.0638541728 * Bb) ** 3;
  const s = (L - 0.0894841775 * A - 1.291485548 * Bb) ** 3;
  return [
    linToSrgb(4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s),
    linToSrgb(-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s),
    linToSrgb(-0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s),
  ];
}
/** Normaliser bounds per theme (09 §3: contrast-safe, saturation kept). Legacy name. */
export const MORANDI = { maxChroma: 0.22, light: [0.45, 0.8] as const, dark: [0.55, 0.85] as const };
/** Alias with the current meaning. */
export const COLOR_BOUNDS = MORANDI;
/** True when OKLCH (L, C, h) is inside sRGB. */
function inGamut(L: number, C: number, h: number): boolean {
  const A = C * Math.cos(h), Bb = C * Math.sin(h);
  const l = (L + 0.3963377774 * A + 0.2158037573 * Bb) ** 3;
  const m = (L - 0.1055613458 * A - 0.0638541728 * Bb) ** 3;
  const q = (L - 0.0894841775 * A - 1.291485548 * Bb) ** 3;
  const r = 4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * q;
  const g = -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * q;
  const b = -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * q;
  const e = 1e-4;
  return r >= -e && r <= 1 + e && g >= -e && g <= 1 + e && b >= -e && b <= 1 + e;
}
/** Make any colour (hex / rgb() / var()) safe for data marks on the current theme: hue and saturation kept; only
 *  extremes are clamped — L into 0.45–0.80 (light) / 0.55–0.85 (dark), C ≤ 0.22, then gamut-mapped by chroma
 *  reduction. Palette tokens pass through unchanged. Cached; cleared on theme / palette change. */
export function normalizeColor(c: string): string {
  if (!c) return c;
  const dark = rootIsDark();
  const key = (dark ? "d" : "l") + c;
  const hit = normCache.get(key);
  if (hit) return hit;
  const [r, g, b, a] = parseRgb(c.startsWith("var(") ? resolveColor(c) : c);
  // design tokens (primary, web, palette, 其他 / 未分类) are already tuned: pass through unchanged
  const t = tokens();
  const sig = `rgb(${r}, ${g}, ${b})`;
  if ([t.primary, t.web.color, t.other, t.uncategorized, ...t.palette].includes(sig)) {
    const out = a >= 0.999 ? sig : `rgba(${r}, ${g}, ${b}, ${a})`;
    normCache.set(key, out);
    return out;
  }
  const [L0, C0, h] = rgbToOklch(r, g, b);
  const [lo, hi] = dark ? MORANDI.dark : MORANDI.light;
  // Idempotent clamp (colours often pass through twice). Out-of-band lightness lands in a thin 0.04 strip inside the
  // edge, ordered by the source lightness, so black vs navy vs maroon categories don't collapse onto one value.
  const L = L0 < lo - 0.004 ? lo + 0.04 * Math.max(0, L0 / lo) : L0 > hi + 0.004 ? hi - 0.04 * Math.max(0, (1 - L0) / (1 - hi)) : L0;
  let C = Math.min(MORANDI.maxChroma, C0);
  while (C > 0.001 && !inGamut(L, C, h)) C -= 0.004;
  const rgb = oklchToRgb(L, Math.max(0, C), h);
  const out = a >= 0.999 ? `rgb(${rgb[0]}, ${rgb[1]}, ${rgb[2]})` : `rgba(${rgb[0]}, ${rgb[1]}, ${rgb[2]}, ${a})`;
  normCache.set(key, out);
  return out;
}
/** Legacy alias: category colour → contrast-safe colour (same as normalizeColor). */
export const morandi = normalizeColor;

/** DB colour wins (contrast-normalised); invalid/empty → palette by position; id 0 → uncategorized. */
export function colorForCategory(id: number, cats: CatMeta[]): string {
  if (id === 0) return tokens().uncategorized;
  const i = cats.findIndex((c) => c.id === id);
  if (i >= 0 && cats[i].color && (HEX.test(cats[i].color) || cats[i].color.startsWith("rgb"))) return normalizeColor(cats[i].color);
  return palette()[Math.abs(i >= 0 ? i : id) % 8];
}

const catName = (id: number, cats: CatMeta[]) => (id && cats.find((c) => c.id === id)?.name) || tx("cat.uncategorized");

/** [...state.categories, 未分类(id 0)] with resolved colours. Reactive. */
export function appCats(): CatMeta[] {
  const p = palette();
  return [
    ...state.categories.map((c, i) => ({ id: c.id, name: c.name, color: HEX.test(c.color) ? normalizeColor(c.color) : p[i % 8] })),
    { id: 0, name: tx("cat.uncategorized"), color: tokens().uncategorized },
  ];
}
export function webCats(): CatMeta[] {
  const p = palette();
  return [
    ...state.webCategories.map((c, i) => ({ id: c.id, name: c.name, color: HEX.test(c.color) ? normalizeColor(c.color) : p[i % 8] })),
    { id: 0, name: tx("cat.uncategorized"), color: tokens().uncategorized },
  ];
}

// ------------------------------------------------------------------ formatters

export const pad2 = (n: number) => String(n).padStart(2, "0");
export const hourRange = (h: number, end = h + 1) => `${pad2(h)}:00–${pad2(end)}:00`;
/** Short duration for axes/chips: "2h 3m" / "10h" / "45m" / "8s". */
export const durShort = (s: number) => dur(s, true);
export const pct = (part: number, total: number) => (total > 0 ? Math.round((part / total) * 100) : 0);
/** Monday = 0. */
export const weekdayIndex = (d: Date) => (d.getDay() + 6) % 7;
export const todayYmd = () => ymd(today());
/** Fractional hour → "HH:mm". */
export const hhmm = (h: number) => {
  const m = Math.round(h * 60);
  return `${pad2(Math.floor(m / 60) % 25)}:${pad2(m % 60)}`;
};

/** "3月14日 周六" (adds "2025年" when not this year). */
export function dateTitle(s: string): string {
  return dateText(+s.slice(0, 4) === new Date().getFullYear() ? "date.mdw" : "date.ymdw", s);
}

/** Value-axis settings for a seconds axis. Data stays in SECONDS; labels pick s/m/h. */
export function durAxis(
  maxSec: number,
  ticks = 3,
): { type: "value"; max: number; interval: number; axisLabel: { formatter: (v: number) => string } } {
  const unit = maxSec >= 7200 ? 3600 : maxSec >= 120 ? 60 : 1;
  const sym = unit === 3600 ? "h" : unit === 60 ? "m" : "s";
  const steps = unit === 3600 ? [0.5, 1, 2, 3, 4, 6, 8, 12, 24, 48, 100, 200, 500, 1000] : [1, 2, 5, 10, 15, 20, 30, 40, 60];
  const raw = Math.max(maxSec, unit) / unit / ticks;
  const step = steps.find((s) => s >= raw) ?? Math.ceil(raw);
  const interval = step * unit;
  return {
    type: "value",
    interval,
    max: Math.max(interval, Math.ceil(maxSec / interval) * interval),
    axisLabel: { formatter: (v: number) => (v === 0 ? "0" : `${+(v / unit).toFixed(1)}${sym}`) },
  };
}
/** A nice upper bound for a seconds scale. */
export const niceMax = (maxSec: number) => durAxis(maxSec).max;

/** Hour-of-day stacks: a bucket never exceeds one hour → 0–60m scale. When the busiest hour is under 30m
 *  (single app / single site, short days) the scale follows the data instead, so bars aren't flattened. */
export const hourAxis = (maxSec?: number) =>
  maxSec != null && maxSec < 1800
    ? durAxis(Math.max(60, maxSec))
    : {
        type: "value" as const,
        max: 3600,
        interval: 1200,
        axisLabel: { formatter: (v: number) => (v ? `${v / 60}m` : "0") },
      };
export { compactNum } from "../i18n/fmt";

// ------------------------------------------------------------------ heat pieces

export interface HeatPiece { min?: number; max?: number; gt?: number; lte?: number; color: string }
/** Piecewise visualMap pieces (5 levels): 0 → heat-0; non-zero values split by quartiles → heat-1..4.
 *  `ramp` picks the move (default) / exercise / stand ramp, or pass 5 colours. */
export function heatPieces(values: number[], ramp: HeatRampName | string[] = "move"): HeatPiece[] {
  const h = Array.isArray(ramp) ? ramp : heatRamp(ramp);
  const nz = values.filter((v) => v > 0).sort((a, b) => a - b);
  if (!nz.length) return [{ min: 0, max: 0, color: h[0] }];
  const q = (p: number) => nz[Math.min(nz.length - 1, Math.floor(p * nz.length))];
  const [q1, q2, q3] = [q(0.25), q(0.5), q(0.75)];
  const all: HeatPiece[] = [
    { min: 0, max: 0, color: h[0] },
    { gt: 0, lte: q1, color: h[1] },
    { gt: q1, lte: q2, color: h[2] },
    { gt: q2, lte: q3, color: h[3] },
    { gt: q3, color: h[4] },
  ];
  return all.filter((p, i, a) => i < 2 || (p.gt ?? 0) > (a[i - 1].gt ?? -1));
}
/** Alias of heatPieces: quantile (not linear) 5-level heat, so long-tail data doesn't render as a blank sheet. */
export const quantilePieces = heatPieces;
/** Quantile level 0..4 for SVG/HTML heat (0 = no data). Returns a classifier built once over `values`. */
export function quantileLevels(values: number[]): (v: number) => 0 | 1 | 2 | 3 | 4 {
  const nz = values.filter((v) => v > 0).sort((a, b) => a - b);
  if (!nz.length) return () => 0;
  const q = (p: number) => nz[Math.min(nz.length - 1, Math.floor(p * nz.length))];
  const [q1, q2, q3] = [q(0.25), q(0.5), q(0.75)];
  return (v) => (!(v > 0) ? 0 : v <= q1 ? 1 : v <= q2 ? 2 : v <= q3 ? 3 : 4);
}
export function pieceColor(pieces: HeatPiece[], v: number): string {
  for (const p of pieces) {
    if (p.min != null && p.max != null && v >= p.min && v <= p.max) return p.color;
    if (p.gt != null && v > p.gt && (p.lte == null || v <= p.lte)) return p.color;
  }
  return pieces[pieces.length - 1]?.color ?? tokens().primary;
}

// ------------------------------------------------------------------ tooltip HTML helpers

export const esc = (s: string) =>
  String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
/** Tooltip label line (shadcn ChartTooltipContent: the label first, medium weight, foreground). */
export const tipTitle = (t: string) =>
  `<div style="font-weight:600;font-size:11px;line-height:15px;margin-bottom:3px;color:var(--popover-foreground)">${esc(t)}</div>`;
export const tipSub = (t: string) => `<div style="font-size:11px;color:var(--muted-foreground);margin-top:2px">${esc(t)}</div>`;
/** Tooltip title led by the app / site icon (tooltips whose subject is one app or site). */
export const tipIconTitle = (t: string, icon: IconRef | undefined | null, kind?: "app" | "site") =>
  icon === undefined
    ? tipTitle(t)
    : `<div style="display:flex;align-items:center;gap:5px;font-weight:600;font-size:11px;line-height:15px;margin-bottom:3px;color:var(--popover-foreground)">` +
      `${tipIcon(icon, t, { size: 14, kind })}<span style="min-width:0;max-width:220px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${esc(t)}</span></div>`;
/** One compact shadcn tooltip row: [8px colour square, radius 2] name (muted) ........ value (right, tabular, medium,
 *  foreground). color null → no square. `o.icon` (IconRef; "" = letter avatar) → a 12px app / site icon replaces the
 *  square (`o.kind` "site" = round; `o.iconName` = letter-fallback name, default `label`). */
export function tipRow(
  color: string | null,
  label: string,
  value: string,
  o: { strong?: boolean; muted?: boolean; valueColor?: string; icon?: IconRef; kind?: "app" | "site"; iconName?: string } = {},
): string {
  const sq =
    o.icon !== undefined
      ? tipIcon(o.icon, o.iconName ?? label, { kind: o.kind })
      : color
        ? `<i style="width:8px;height:8px;border-radius:${cornerCss(2)};background:${color};flex:none"></i>`
        : "";
  return (
    `<div style="display:flex;align-items:center;gap:6px;min-width:120px;font-size:11px;line-height:16px;color:var(--muted-foreground);">` +
    `${sq}<span style="flex:1;min-width:0;max-width:170px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${esc(label)}</span>` +
    `<span style="margin-left:12px;font-variant-numeric:tabular-nums;font-size:11px;font-weight:${o.strong ? 600 : 500};color:${o.valueColor ?? (o.muted ? "var(--muted-foreground)" : "var(--popover-foreground)")}">${esc(value)}</span></div>`
  );
}
/** tipRow for an app: displayName + its icon. */
export const tipAppRow = (app: App, value: string, o: { strong?: boolean; muted?: boolean; valueColor?: string } = {}) =>
  tipRow(null, displayName(app), value, { ...o, icon: app.iconFile ?? "" });
/** tipRow for a site: siteName + its favicon (round). */
export const tipSiteRow = (site: WebSite, value: string, o: { strong?: boolean; muted?: boolean; valueColor?: string } = {}) =>
  tipRow(null, siteName(site), value, { ...o, icon: site.iconFile ?? "", kind: "site" });
export const tipDivider = () => `<div style="height:1px;background:var(--border);margin:4px 0"></div>`;
export const tip = (...parts: (string | false | null | undefined)[]) => parts.filter(Boolean).join("");

/** Category rows (desc), at most `cap`; the rest folded into a muted「其他 N 项」row. */
export function tipCatRows(rows: { color: string; name: string; value: number }[], fmt: (v: number) => string = durShort, cap = 8): string {
  const sorted = rows.filter((r) => r.value > 0).sort((a, b) => b.value - a.value);
  const head = sorted.slice(0, cap).map((r) => tipRow(r.color, r.name, fmt(r.value)));
  const rest = sorted.slice(cap);
  if (rest.length) head.push(tipRow(null, tn("common.nOthers", rest.length), fmt(rest.reduce((s, r) => s + r.value, 0)), { muted: true }));
  return head.join("");
}

// ------------------------------------------------------------------ shared data types

export interface HierLeaf { id: number; name: string; value: number; iconFile?: string }
export interface HierGroup { id: number; name: string; color: string; children: HierLeaf[] }
export interface DonutItem { id: number; name: string; value: number; color: string }
export interface DivergingRow { id: number; name: string; iconFile: string; current: number; previous: number }

// ------------------------------------------------------------------ data shapers

function hierFrom<T>(
  list: T[],
  cats: CatMeta[],
  top: number,
  pick: (x: T) => { id: number; name: string; value: number; iconFile: string; cat: number },
): HierGroup[] {
  const rows = list.map(pick).filter((r) => r.value > 0).sort((a, b) => b.value - a.value);
  const groups = new Map<number, HierGroup>();
  const other = new Map<number, number>();
  rows.forEach((r, i) => {
    let g = groups.get(r.cat);
    if (!g) groups.set(r.cat, (g = { id: r.cat, name: catName(r.cat, cats), color: colorForCategory(r.cat, cats), children: [] }));
    if (i < top) g.children.push({ id: r.id, name: r.name, value: r.value, iconFile: r.iconFile });
    else other.set(r.cat, (other.get(r.cat) ?? 0) + r.value);
  });
  for (const [cat, v] of other) groups.get(cat)!.children.push({ id: -1 - cat, name: tx("common.other"), value: v });
  const total = (g: HierGroup) => g.children.reduce((s, c) => s + c.value, 0);
  return [...groups.values()]
    .filter((g) => g.children.length)
    .map((g) => ({ ...g, children: g.children.sort((a, b) => (a.id < 0 ? 1 : b.id < 0 ? -1 : b.value - a.value)) }))
    .sort((a, b) => total(b) - total(a));
}

/** Top `top` apps grouped by category; the rest folded into one "其他" leaf (id -1 - categoryId) per category. */
export function hierFromApps(list: AppUsage[], cats: CatMeta[], top = 30): HierGroup[] {
  return hierFrom(list, cats, top, (u) => ({
    id: u.app.id,
    name: displayName(u.app),
    value: u.seconds,
    iconFile: u.app.iconFile,
    cat: u.app.categoryId,
  }));
}
export function hierFromSites(list: SiteUsage[], cats: CatMeta[], top = 30): HierGroup[] {
  return hierFrom(list, cats, top, (u) => ({
    id: u.site.id,
    name: siteName(u.site),
    value: u.seconds,
    iconFile: u.site.iconFile,
    cat: u.site.categoryId,
  }));
}
/** insights.categoryApps → groups (no "其他"; already top-N per category). */
export function hierFromLinks(links: CategoryAppLink[], cats: CatMeta[]): HierGroup[] {
  return hierFrom(links, cats, Number.MAX_SAFE_INTEGER, (l) => ({
    id: l.app.id,
    name: displayName(l.app),
    value: l.seconds,
    iconFile: l.app.iconFile,
    cat: l.categoryId,
  }));
}
export const compareRows = (list: AppCompare[]): DivergingRow[] =>
  list.map((c) => ({ id: c.app.id, name: displayName(c.app), iconFile: c.app.iconFile, current: c.current, previous: c.previous }));

/** Sum of each CategoryBucket (for KPI sparklines). */
export const bucketTotals = (b: CategoryBucket[]) => b.map((x) => x.values.reduce((s, [, v]) => s + v, 0));

/** Daily CategoryBuckets of one year → 12 month buckets ("yyyy-MM-01 00:00:00"). */
export function toMonthBuckets(daily: CategoryBucket[]): CategoryBucket[] {
  if (!daily.length) return [];
  const year = daily[0].time.slice(0, 4);
  const months = Array.from({ length: 12 }, () => new Map<number, number>());
  for (const b of daily) {
    const m = Number(b.time.slice(5, 7)) - 1;
    if (b.time.slice(0, 4) !== year || m < 0 || m > 11) continue;
    for (const [id, v] of b.values) months[m].set(id, (months[m].get(id) ?? 0) + v);
  }
  return months.map((m, i) => ({ time: `${year}-${pad2(i + 1)}-01 00:00:00`, values: [...m.entries()] as [number, number][] }));
}

/** Sum equal chunks so length <= maxPoints. */
export function downsample(values: number[], maxPoints: number): number[] {
  if (values.length <= maxPoints || maxPoints < 1) return values.slice();
  const chunk = Math.ceil(values.length / maxPoints);
  const out: number[] = [];
  for (let i = 0; i < values.length; i += chunk) out.push(values.slice(i, i + chunk).reduce((s, v) => s + v, 0));
  return out;
}

/** PageVisit[] → 168 zero-filled PunchCells (Monday = 0). */
export function punchFromVisits(visits: PageVisit[]): PunchCell[] {
  const cells: PunchCell[] = [];
  for (let w = 0; w < 7; w++) for (let h = 0; h < 24; h++) cells.push({ weekday: w, hour: h, seconds: 0 });
  for (const v of visits) {
    const d = parseYmd(v.logTime);
    const h = Number(v.logTime.slice(11, 13)) || 0;
    cells[weekdayIndex(d) * 24 + Math.min(23, h)].seconds += v.seconds;
  }
  return cells;
}
export function hoursFromVisits(visits: PageVisit[]): number[] {
  const out = new Array(24).fill(0);
  for (const v of visits) out[Math.min(23, Number(v.logTime.slice(11, 13)) || 0)] += v.seconds;
  return out;
}

/** Generic ranked item used by ShareBar / BubbleCloud / StreamGraph helpers. */
export interface RankItem {
  id: number | string;
  name: string;
  value: number;
  color?: string;
  /** Icon file from the DB (AppIcons/…, WebFavicons/…) or a ready URL (http:, data:, /…). */
  icon?: string;
}
export type OtherItem = RankItem & { id: -1; other: true; count: number };
/** The `n` largest items (value > 0, desc) + one「其他」item (id -1, `count` = folded items) when anything is left.
 *  Result length ≤ n + 1. The 其他 colour is the `--chart-other` token. */
export function topNWithOther<T extends RankItem>(items: T[], n: number, otherName = tx("common.other")): (T | OtherItem)[] {
  const s = items.filter((i) => i.value > 0).sort((a, b) => b.value - a.value);
  if (s.length <= n) return s;
  const rest = s.slice(n);
  const other: OtherItem = {
    id: -1,
    name: otherName,
    value: rest.reduce((a, i) => a + i.value, 0),
    color: tokens().other,
    other: true,
    count: rest.length,
  };
  return [...s.slice(0, n), other];
}
export const isOther = (i: RankItem): i is OtherItem => (i as OtherItem).other === true;

/** Icon file (DB path) or URL → img src ("" when unavailable). */
export const iconSrc = (f?: string | null) => (!f ? "" : isUrl(f) ? f : iconUrl(f));

/** One hour of RhythmBand. `segments` (category split) drive the colour; omit for a single-colour band. */
export interface RhythmSegment { id: number | string; name: string; color: string; seconds: number }
/** QuadrantScatter point: x = seconds (log axis, > 0), y = e.g. active days. */
export interface QuadPoint { id: number | string; name: string; x: number; y: number; color?: string; icon?: string; sub?: string }
/** ActivityBarcode day: first/last = fractional hours (null = no activity), hours = active hour indexes 0..23. */
export interface BarcodeDay { date: string; first: number | null; last: number | null; hours: number[] }
/** StreamGraph series: values in seconds, one per label. */
export interface StreamSeries { name: string; color?: string; values: number[] }
export interface RhythmHour { hour: number; seconds: number; segments?: RhythmSegment[] }
/** Hour CategoryBuckets (kind "hour", one day) → 24 RhythmHours (zero-filled) with category segments. */
export function rhythmFromBuckets(buckets: CategoryBucket[], cats: CatMeta[]): RhythmHour[] {
  const out: RhythmHour[] = Array.from({ length: 24 }, (_, hour) => ({ hour, seconds: 0, segments: [] }));
  for (const b of buckets) {
    const h = Number(b.time.slice(11, 13));
    if (!(h >= 0 && h < 24)) continue;
    for (const [id, v] of b.values) {
      if (!(v > 0)) continue;
      out[h].seconds += v;
      const seg = out[h].segments!.find((s) => s.id === id);
      if (seg) seg.seconds += v;
      else out[h].segments!.push({ id, name: catName(id, cats), color: colorForCategory(id, cats), seconds: v });
    }
  }
  for (const h of out) h.segments!.sort((a, b) => b.seconds - a.seconds);
  return out;
}

// ------------------------------------------------------------------ DOM tooltip for SVG/HTML charts

let tipEl: HTMLDivElement | null = null;
/** What the pointer was on when the tooltip was shown. */
let tipOf: Node | null = null;
/** An element that is removed under the pointer sends no `mouseleave`: its tooltip goes with the next move (#433). */
const dropTip = () => tipOf && !tipOf.isConnected && hideTip();
/** Show the shared chart tooltip (shadcn card, same look as the ECharts tooltip) near the pointer. `html` from
 *  tip()/tipRow(). */
export function showTip(ev: MouseEvent | { clientX: number; clientY: number }, html: string) {
  if (typeof document === "undefined") return;
  if (!tipEl) {
    tipEl = document.createElement("div");
    tipEl.className = "tai-chart-tip";
    tipEl.style.cssText =
      "position:fixed;left:0;top:0;z-index:80;pointer-events:none;background:var(--popover);color:var(--popover-foreground);" +
      `border:1px solid var(--border);border-radius:${cornerCss(6)};` +
      "padding:5px 8px;font:11px/1.4 var(--font);min-width:112px;" +
      "box-shadow:var(--shadow-pop);max-width:300px;transition:opacity 120ms ease-out;opacity:0;";
    document.body.appendChild(tipEl);
    window.addEventListener("mousemove", dropTip, { passive: true });
  }
  tipOf = ("currentTarget" in ev && (ev.currentTarget as Node | null)) || null;
  tipEl.innerHTML = html;
  tipEl.style.opacity = "1";
  const r = tipEl.getBoundingClientRect();
  const vw = window.innerWidth, vh = window.innerHeight;
  let x = ev.clientX + 14, y = ev.clientY + 14;
  if (x + r.width > vw - 6) x = ev.clientX - r.width - 14;
  if (y + r.height > vh - 6) y = ev.clientY - r.height - 14;
  tipEl.style.transform = `translate(${Math.max(6, x)}px, ${Math.max(6, y)}px)`;
}
export function hideTip() {
  tipOf = null;
  if (tipEl) tipEl.style.opacity = "0";
}

/** At most `max` items (largest first), the rest folded into {id:-1, name:"其他"}. */
export function collapseOther(items: DonutItem[], max = 6): DonutItem[] {
  const s = items.filter((i) => i.value > 0).sort((a, b) => b.value - a.value);
  if (s.length <= max) return s;
  const head = s.slice(0, max - 1);
  const rest = s.slice(max - 1).reduce((a, i) => a + i.value, 0);
  return [...head, { id: -1, name: tx("common.other"), value: rest, color: tokens().other }];
}

/** Histogram bucket label from minSec/maxSec: <10秒 · 10–30秒 · 30秒–1分 · … · ≥30分. */
export function bucketText(b: Pick<DurationBucket, "minSec" | "maxSec">): string {
  const secs = (s: number) => s < 60;
  const num = (s: number) => (secs(s) ? s : +(s / 60).toFixed(1));
  const f = (s: number) => tx(secs(s) ? "chart.bin.s" : "chart.bin.m", { n: num(s) });
  if (b.minSec === 0 && b.maxSec != null) return `<${f(b.maxSec)}`;
  if (b.maxSec == null) return `≥${f(b.minSec)}`;
  return secs(b.minSec) === secs(b.maxSec) ? `${num(b.minSec)}–${f(b.maxSec)}` : `${f(b.minSec)}–${f(b.maxSec)}`;
}

// ------------------------------------------------------------------ bucket labels

export function bucketLabel(time: string, kind: SeriesKind, period?: Period): string {
  if (kind === "hour") return `${Number(time.slice(11, 13))}`;
  if (kind === "month") return dateText("date.m", time);
  const d = parseYmd(time);
  return period === "week" ? weekdayName(d) : `${d.getDate()}`;
}

export function tooltipTitle(time: string, kind: SeriesKind): string {
  if (kind === "hour") return hourRange(Number(time.slice(11, 13)));
  if (kind === "month") return dateText("date.ym", time);
  return dateTitle(time);
}

/** Index of the bucket containing "now" (-1 if none). */
export function nowIndex(times: string[], kind: SeriesKind): number {
  void minuteTick.value;
  const n = new Date();
  const d = ymd(n);
  if (kind === "hour") return times.findIndex((t) => t.slice(0, 10) === d && Number(t.slice(11, 13)) === n.getHours());
  if (kind === "month") return times.findIndex((t) => t.slice(0, 7) === ym(n));
  return times.findIndex((t) => t.slice(0, 10) === d);
}
/** True when the bucket starts after now. */
export function isFuture(time: string, kind: SeriesKind): boolean {
  const n = new Date();
  if (kind === "hour") {
    const d = time.slice(0, 10);
    const td = ymd(n);
    return d > td || (d === td && Number(time.slice(11, 13)) > n.getHours());
  }
  if (kind === "month") return time.slice(0, 7) > ym(n);
  return time.slice(0, 10) > ymd(n);
}

// ------------------------------------------------------------------ period bar builder

/** Period bars (one colour, primary by default): 4px-rounded bars, left dashed-grid y axis, sparse x labels, dashed 平均 line (`avg`), `highlight` dims the others to 45%. Future buckets are blank. Pair with periodCallout() and
 *  `<Chart :callout>` for the selection bubble; without it the (restyled) ECharts tooltip is used. */
export function periodBarOption(o: {
  buckets: Bucket[];
  kind: SeriesKind;
  period?: Period;
  color?: string;
  avg?: boolean;
  highlight?: number | null;
}): EChartsCoreOption {
  const t = tokens();
  void minuteTick.value;
  const color = o.color ? (o.color.startsWith("rgb") || o.color.startsWith("#") ? o.color : resolveColor(o.color)) : t.primary;
  const { buckets, kind } = o;
  const max = Math.max(0, ...buckets.map((b) => b.seconds));
  const past = buckets.filter((b) => !isFuture(b.time, kind));
  const avg = past.length ? past.reduce((s, b) => s + b.seconds, 0) / past.length : 0;
  const hl = o.highlight;
  const data = buckets.map((b, i) => ({
    value: b.seconds,
    itemStyle: {
      color,
      opacity: isFuture(b.time, kind) ? 0 : hl != null && hl !== i ? DIM : 1,
    },
  }));
  const n = buckets.length;
  return {
    grid: { left: 2, right: 4, top: 12, bottom: 2 },
    xAxis: {
      type: "category",
      data: buckets.map((b) => bucketLabel(b.time, kind, o.period)),
      axisLabel: { interval: sparseInterval(n, kind === "hour" ? "hour" : "auto", o.period === "week" ? 7 : 8) },
    },
    yAxis: appleValueAxis(kind === "hour" ? hourAxis(Math.max(max, avg)) : durAxis(Math.max(max, avg))),
    tooltip: {
      trigger: "axis",
      axisPointer: { type: "shadow", shadowStyle: { color: t.cursor } },
      formatter: (ps: any) => {
        const p = Array.isArray(ps) ? ps[0] : ps;
        const b = buckets[p?.dataIndex];
        if (!b) return "";
        const diff = avg > 0 ? Math.round(((b.seconds - avg) / avg) * 100) : null;
        return tip(
          tipTitle(tooltipTitle(b.time, kind)),
          tipRow(color, tx("chart.used"), dur(b.seconds, true)),
          o.avg && diff != null && tipRow(null, tx("chart.vsAverage"), `${diff >= 0 ? "+" : ""}${diff}%`, { muted: true }),
        );
      },
    },
    series: [
      {
        ...appleBar({ radius: n > 40 ? 2 : n <= 12 ? 6 : 4 }),
        id: "period",
        data,
        barCategoryGap: n > 40 ? "18%" : "20%",
        barMaxWidth: kind === "hour" ? 18 : 48,
        markLine: o.avg ? avgMarkLine(avg) : undefined,
      },
    ],
  };
}

/** Callout content for periodBarOption buckets (use with `<Chart :callout="periodCallout(...)">`). */
export function periodCallout(buckets: Bucket[], kind: SeriesKind, color?: string): CalloutFn {
  return (i) => {
    const b = buckets[i];
    if (!b || isFuture(b.time, kind)) return null;
    return { value: dur(b.seconds, true), label: tooltipTitle(b.time, kind), color: color ?? "var(--primary)" };
  };
}
