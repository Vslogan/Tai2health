// Random, re-rollable palette engine (app/design/09-shadcn-random.md §2). The DEFAULT palette is the TimeTrail logo
// (LOGO_DEFAULT, design/13 §3: orange / navy / red / amber + teal / violet / sky / green; heat = neutral → logo orange;
// dark lifts the navy); rolls stay saturated and harmonious around their seed hue (never pastel).
// Pure TS (only `vue` for the reactive store). Deterministic: a 32-bit seed reproduces its palette exactly.
//
// Works in OKLCH, converts to sRGB hex with gamut clipping by chroma reduction, and enforces:
//  - primary: white text on it ≥ 4.5:1 (light); dark variant gets a dark or white foreground ≥ 4.5:1;
//    --primary-text ≥ 4.5:1 on the card (#FFFFFF light / #09090B dark);
//  - 8 chart colours (12 §2): L 0.55–0.75, C 0.14–0.22 (before gamut clipping; ≥ 0.12 after), every pair OKLab
//    ΔE ≥ 0.08, neighbouring indices ≥ 45° apart in hue — in light AND dark;
//  - dark variants: L +0.06…0.10, C −0.01;
//  - heat ramps (5 levels, level 0 neutral) from the primary hue and from the web colour.
// A failed candidate is re-rolled from the same PRNG stream (still deterministic); after enough failures the
// scheme falls back to "均分", and finally to a fixed safe layout that passes for every hue.
//
// applyPalette() writes <style id="tai-palette"> (light rules on :root, dark on html.dark; primary rules skip
// html.custom-accent so a fixed accent from Settings overrides the primary only) and dispatches window
// event `tai:palette` (detail = Palette).
//
// CSS variables written (both themes): --primary-base --primary-text --primary-foreground (not under
// .custom-accent), --chart-1..8, --heat-0..4, --heat-alt-0..4 (= heat), --heat-web-0..4, --heat-stand-0..4
// (= heat-web), --web, --web-text, --palette-primary (generated primary, even under custom accent).

import { computed, markRaw, reactive } from "vue";

// ------------------------------------------------------------------ types

export type SchemeId = "logo" | "analogous" | "split" | "triadic" | "tetradic" | "even";

export interface PaletteVariant {
  /** Primary (button fill / accent). */
  primary: string;
  /** Text on the primary fill (≥ 4.5:1). */
  primaryForeground: string;
  /** Primary used as text on the card (≥ 4.5:1). */
  primaryText: string;
  /** 8 chart colours. */
  chart: string[];
  /** 5-step heat ramp from the primary hue; [0] is neutral. */
  heat: string[];
  /** Web data colour. */
  web: string;
  /** Web colour as text on the card (≥ 4.5:1). */
  webText: string;
  /** 5-step heat ramp from the web hue; [0] is neutral. */
  heatWeb: string[];
}

export interface Palette extends PaletteVariant {
  seed: number;
  /** "#k3f9a2" */
  code: string;
  scheme: SchemeId;
  /** Index into chart[] of the web colour. */
  webIndex: number;
  dark: PaletteVariant;
}

// ------------------------------------------------------------------ PRNG + codes

/** mulberry32: tiny, fast, good-enough 32-bit PRNG. Returns floats in [0, 1). */
export function mulberry32(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const CODE_MIN = 36 ** 5; // "10000"
const CODE_SPAN = 36 ** 6 - CODE_MIN; // random seeds always have a 6-character code

/** Random seed in [36^5, 36^6): its code is always 6 base36 characters. */
export function randomSeed(): number {
  let r: number;
  const c = (globalThis as { crypto?: Crypto }).crypto;
  if (c?.getRandomValues) {
    const u = new Uint32Array(1);
    c.getRandomValues(u);
    r = u[0] / 4294967296;
  } else r = Math.random();
  return CODE_MIN + Math.floor(r * CODE_SPAN);
}

/** Seed → "#k3f9a2". */
export function paletteCode(seed: number): string {
  return "#" + (seed >>> 0).toString(36);
}

/** "#k3f9a2" / "k3f9a2" / " #K3F9A2 " → seed, or null when invalid. */
export function parseCode(str: string): number | null {
  const s = (str ?? "").trim().replace(/^#/, "").toLowerCase();
  if (!/^[0-9a-z]{1,7}$/.test(s)) return null;
  const n = parseInt(s, 36);
  return Number.isFinite(n) && n >= 0 && n <= 0xffffffff ? n : null;
}

// ------------------------------------------------------------------ colour maths (OKLab / OKLCH / sRGB)

type Vec3 = [number, number, number];

const toLin = (c: number) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
const fromLin = (c: number) => (c <= 0.0031308 ? 12.92 * c : 1.055 * c ** (1 / 2.4) - 0.055);

function oklabToLinear(L: number, a: number, b: number): Vec3 {
  const l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const s = (L - 0.0894841775 * a - 1.291485548 * b) ** 3;
  return [
    4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
    -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
    -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s,
  ];
}

function linearToOklab(r: number, g: number, b: number): Vec3 {
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  return [
    0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
    1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
    0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
  ];
}

const rad = (h: number) => (h * Math.PI) / 180;
const wrap = (h: number) => ((h % 360) + 360) % 360;

function lchToLinear(L: number, C: number, h: number): Vec3 {
  return oklabToLinear(L, C * Math.cos(rad(h)), C * Math.sin(rad(h)));
}

const EPS = 1e-6;
function inGamut(L: number, C: number, h: number): boolean {
  const [r, g, b] = lchToLinear(L, C, h);
  return r >= -EPS && r <= 1 + EPS && g >= -EPS && g <= 1 + EPS && b >= -EPS && b <= 1 + EPS;
}

/** Largest chroma ≤ C that is inside sRGB at (L, h): gamut clipping by chroma reduction. */
export function clipChroma(L: number, C: number, h: number): number {
  if (inGamut(L, C, h)) return C;
  let lo = 0;
  let hi = C;
  for (let i = 0; i < 24; i++) {
    const mid = (lo + hi) / 2;
    if (inGamut(L, mid, h)) lo = mid;
    else hi = mid;
  }
  return lo;
}

const hex2 = (v: number) =>
  Math.round(Math.min(1, Math.max(0, fromLin(Math.min(1, Math.max(0, v))))) * 255)
    .toString(16)
    .padStart(2, "0");

/** OKLCH → sRGB hex (chroma-clipped into gamut). */
export function oklch(L: number, C: number, h: number): string {
  L = Math.min(1, Math.max(0, L));
  const c = clipChroma(L, Math.max(0, C), wrap(h));
  const [r, g, b] = lchToLinear(L, c, wrap(h));
  return "#" + hex2(r) + hex2(g) + hex2(b);
}

function hexToLinear(hex: string): Vec3 {
  const n = parseInt(hex.slice(1), 16);
  return [toLin(((n >> 16) & 255) / 255), toLin(((n >> 8) & 255) / 255), toLin((n & 255) / 255)];
}

export function hexToOklab(hex: string): Vec3 {
  const [r, g, b] = hexToLinear(hex);
  return linearToOklab(r, g, b);
}

/** hex → [L, C, h°]. */
export function hexToOklch(hex: string): Vec3 {
  const [L, a, b] = hexToOklab(hex);
  return [L, Math.hypot(a, b), wrap((Math.atan2(b, a) * 180) / Math.PI)];
}

/** WCAG 2 contrast ratio between two hex colours. */
export function contrast(a: string, b: string): number {
  const Y = (hex: string) => {
    const [r, g, bl] = hexToLinear(hex);
    return 0.2126 * r + 0.7152 * g + 0.0722 * bl;
  };
  const ya = Y(a);
  const yb = Y(b);
  return (Math.max(ya, yb) + 0.05) / (Math.min(ya, yb) + 0.05);
}

/** OKLab Euclidean ΔE. */
export function deltaE(a: string, b: string): number {
  const p = hexToOklab(a);
  const q = hexToOklab(b);
  return Math.hypot(p[0] - q[0], p[1] - q[1], p[2] - q[2]);
}

const hueDist = (a: number, b: number) => {
  const d = Math.abs(wrap(a) - wrap(b));
  return Math.min(d, 360 - d);
};

// ------------------------------------------------------------------ constants

export const WHITE = "#ffffff";
/** shadcn zinc-950: dark background/card and dark-mode primary foreground. */
export const INK = "#09090b";
const CARD_LIGHT = WHITE;
const CARD_DARK = INK;
const HEAT0_LIGHT = "#f4f4f5"; // zinc-100 (muted)
const HEAT0_DARK = "#27272a"; // zinc-800 (muted)

export const MIN_DE = 0.08;
/** Neighbouring chart indices (chart-i / chart-i+1) differ by at least this hue angle (12 §2). */
export const MIN_HUE_STEP = 45;
/** Legacy (no longer used by the checks: neighbours must differ in hue). */
export const MIN_L_STEP = 0.08;
export const MIN_CONTRAST = 4.5;
/** Chart colours may lose chroma to gamut clipping, but never below this (12 §2: never pastel). */
export const MIN_CHART_C = 0.12;

// ------------------------------------------------------------------ generator

interface Lch {
  L: number;
  C: number;
  h: number;
}

/** Darken (dir -1) or lighten (dir +1) an OKLCH colour until `ok(hex)` holds. Chroma is re-clipped at every L
 *  (target `c.C`), so the returned colour is exactly the one that was tested. */
function adjustL(c: Lch, dir: 1 | -1, ok: (hex: string) => boolean): Lch {
  let L = c.L;
  for (let i = 0; i < 250; i++) {
    const C = clipChroma(L, c.C, c.h);
    if (ok(oklch(L, C, c.h))) return { L, C, h: c.h };
    L += dir * 0.004;
    if (L <= 0.005 || L >= 0.995) break;
  }
  L = Math.min(0.995, Math.max(0.005, L));
  return { L, C: clipChroma(L, c.C, c.h), h: c.h };
}

const hexOf = (c: Lch) => oklch(c.L, c.C, c.h);

function buildPrimary(rnd: () => number): { light: Lch; dark: Lch; darkFg: string } {
  for (let attempt = 0; ; attempt++) {
    const h = rnd() * 360;
    const C0 = 0.14 + rnd() * 0.08;
    const L0 = 0.55 + rnd() * 0.11;
    // white text on the primary ≥ 4.5:1 → darken as needed
    const light = adjustL({ L: L0, C: C0, h }, -1, (x) => contrast(WHITE, x) >= MIN_CONTRAST);
    // "clearly saturated": yellow hues can't keep chroma at the L that white text needs → re-roll the hue.
    if (attempt < 40 && (hexToOklch(hexOf(light))[1] < 0.12 || light.L < 0.45)) continue;
    const dL = 0.06 + rnd() * 0.04;
    // dark mode: foreground is near-black (shadcn) when it can be, else white; nudge L up until one passes
    const dark = adjustL({ L: light.L + dL, C: Math.max(0, C0 - 0.01), h }, 1, (x) => contrast(INK, x) >= MIN_CONTRAST || contrast(WHITE, x) >= MIN_CONTRAST);
    const dh = hexOf(dark);
    const darkFg = contrast(INK, dh) >= contrast(WHITE, dh) ? INK : WHITE;
    return { light, dark, darkFg };
  }
}

function chartHues(scheme: SchemeId, h0: number, rnd: () => number): number[] {
  const jit = (a: number) => (rnd() * 2 - 1) * a;
  switch (scheme) {
    case "analogous": {
      const span = 175 + rnd() * 45;
      const j = Math.floor(rnd() * 8);
      const hs: number[] = [];
      for (let k = 0; k < 8; k++) hs.push(h0 + ((k - j) * span) / 7);
      // primary hue first
      return [hs[j], ...hs.filter((_, k) => k !== j)];
    }
    case "split": {
      const s = 30 + rnd() * 10;
      const sg = rnd() < 0.5 ? 1 : -1;
      return [0, sg * s, -sg * s, sg * 2 * s, 180 - 1.5 * s, 180 - 0.5 * s, 180 + 0.5 * s, 180 + 1.5 * s].map(
        (o, i) => h0 + o + (i ? jit(3) : 0),
      );
    }
    case "triadic": {
      const d = 26 + rnd() * 10;
      return [0, 120, 240, d, 120 + d, 240 + d, -d, 120 - d].map((o, i) => h0 + o + (i ? jit(3) : 0));
    }
    case "tetradic": {
      const a = 60 + rnd() * 35;
      const d = 26 + rnd() * Math.max(0, Math.min(8, a - 54));
      return [0, a, 180, 180 + a, d, a + d, 180 + d, 180 + a + d].map((o, i) => h0 + o + (i ? jit(3) : 0));
    }
    default: {
      const start = jit(6);
      return Array.from({ length: 8 }, (_, i) => h0 + (i ? start + i * 45 + jit(7) : 0));
    }
  }
}

interface ChartSet {
  light: string[];
  dark: string[];
  lch: Lch[];
}

/** Lightness alternates around the hue circle (hue neighbours differ in L), then farthest-point ordering so
 *  each prefix (chart-1..k) is as distinct as possible and neighbouring indices contrast. */
function buildChart(hues: number[], rnd: () => number, safe: boolean): ChartSet {
  const n = hues.length;
  const byHue = hues.map((h, i) => ({ h: wrap(h), i })).sort((a, b) => a.h - b.h);
  const Ls = new Array<number>(n);
  const flip = rnd() < 0.5 ? 0 : 1;
  byHue.forEach((e, k) => {
    const hi = (k + flip) % 2 === 0;
    Ls[e.i] = safe ? (hi ? 0.72 : 0.6) : hi ? 0.68 + rnd() * 0.07 : 0.55 + rnd() * 0.07;
  });
  // cyan / teal hues (≈ 165–235°) only reach C ≈ 0.13 inside sRGB at the top of the band: lift them there
  hues.forEach((h, i) => {
    const w = wrap(h);
    if (w > 165 && w < 235) Ls[i] = Math.max(Ls[i], safe ? 0.72 : 0.7 + rnd() * 0.05);
  });
  const Cs = hues.map(() => (safe ? 0.17 : 0.14 + rnd() * 0.08));
  const lch: Lch[] = hues.map((h, i) => ({ L: Ls[i], C: clipChroma(Ls[i], Cs[i], wrap(h)), h: wrap(h) }));
  const hexes = lch.map(hexOf);

  // farthest-point order, primary hue fixed first
  const order = [0];
  const left = new Set(Array.from({ length: n }, (_, i) => i).filter((i) => i !== 0));
  while (left.size) {
    let best = -1;
    let bestD = -1;
    for (const i of left) {
      const d = Math.min(...order.map((o) => deltaE(hexes[i], hexes[o])));
      // neighbouring indices must be ≥ MIN_HUE_STEP apart in hue (12 §2): heavy penalty otherwise
      const step = hueDist(lch[i].h, lch[order[order.length - 1]].h);
      const score = d + (step >= MIN_HUE_STEP ? 1 : 0) + step * 0.0001;
      if (score > bestD) {
        bestD = score;
        best = i;
      }
    }
    order.push(best);
    left.delete(best);
  }
  const lchO = order.map((i) => lch[i]);
  const dL = 0.06 + rnd() * 0.04;
  const darkLch = order.map((i) => ({ L: lch[i].L + dL, C: clipChroma(lch[i].L + dL, Math.max(0, Cs[i] - 0.01), lch[i].h), h: lch[i].h }));
  return { light: lchO.map(hexOf), dark: darkLch.map(hexOf), lch: lchO };
}

function heatRamp(base: string, zero: string, dark: boolean): string[] {
  const [L, C, h] = hexToOklch(base);
  // 12 §2: neutral → FULL colour (level 1 is already clearly tinted, never a washed-out ramp)
  const L1 = dark ? 0.38 : 0.9;
  const C1 = dark ? 0.06 : 0.06;
  const out = [zero];
  for (let i = 1; i <= 4; i++) {
    const t = (i - 1) / 3;
    out.push(i === 4 ? base : oklch(L1 + (L - L1) * t, C1 + (C - C1) * t, h));
  }
  return out;
}

/** List of constraint violations ([] = palette is valid). Exported for the offline checker. */
export function paletteViolations(p: Palette): string[] {
  const v: string[] = [];
  if (contrast(WHITE, p.primary) < MIN_CONTRAST) v.push("light primary: white text < 4.5");
  if (contrast(p.dark.primaryForeground, p.dark.primary) < MIN_CONTRAST) v.push("dark primary: fg < 4.5");
  if (contrast(p.primaryText, CARD_LIGHT) < MIN_CONTRAST) v.push("light primary-text < 4.5");
  if (contrast(p.dark.primaryText, CARD_DARK) < MIN_CONTRAST) v.push("dark primary-text < 4.5");
  if (contrast(p.webText, CARD_LIGHT) < MIN_CONTRAST) v.push("light web-text < 4.5");
  if (contrast(p.dark.webText, CARD_DARK) < MIN_CONTRAST) v.push("dark web-text < 4.5");
  for (const [name, set] of [
    ["light", p.chart],
    ["dark", p.dark.chart],
  ] as const) {
    if (set.length !== 8) v.push(`${name}: ${set.length} chart colours`);
    const lch = set.map(hexToOklch);
    for (let i = 0; i < set.length; i++) {
      if (lch[i][1] < MIN_CHART_C) v.push(`${name} chart-${i + 1} C ${lch[i][1].toFixed(3)}`);
      for (let j = i + 1; j < set.length; j++) {
        const d = deltaE(set[i], set[j]);
        if (d < MIN_DE) v.push(`${name} ΔE(chart-${i + 1}, chart-${j + 1}) ${d.toFixed(3)}`);
      }
      if (i > 0) {
        const dh = hueDist(lch[i][2], lch[i - 1][2]);
        if (dh < MIN_HUE_STEP) v.push(`${name} chart-${i}/${i + 1} hue too close (Δh ${dh.toFixed(0)}°)`);
      }
    }
  }
  return v;
}

const SCHEMES: SchemeId[] = ["analogous", "split", "triadic", "tetradic", "even"];

function assemble(seed: number, scheme: SchemeId, prim: ReturnType<typeof buildPrimary>, cs: ChartSet): Palette {
  const h0 = prim.light.h;
  // web colour: chart colour farthest in hue from the primary (ties → lowest index, i.e. chart-2 first)
  let webIndex = 1;
  let far = -1;
  for (let i = 1; i < cs.lch.length; i++) {
    const d = hueDist(cs.lch[i].h, h0);
    if (d > far + 0.5) {
      far = d;
      webIndex = i;
    }
  }
  const primary = hexOf(prim.light);
  const primaryDark = hexOf(prim.dark);
  const web = cs.light[webIndex];
  const webDark = cs.dark[webIndex];
  const textOn = (hex: string, card: string, dir: 1 | -1) => {
    if (contrast(hex, card) >= MIN_CONTRAST) return hex;
    const [L, C, h] = hexToOklch(hex);
    return hexOf(adjustL({ L, C, h }, dir, (x) => contrast(x, card) >= MIN_CONTRAST));
  };
  const light: PaletteVariant = {
    primary,
    primaryForeground: WHITE,
    primaryText: textOn(primary, CARD_LIGHT, -1),
    chart: cs.light,
    heat: heatRamp(primary, HEAT0_LIGHT, false),
    web,
    webText: textOn(web, CARD_LIGHT, -1),
    heatWeb: heatRamp(web, HEAT0_LIGHT, false),
  };
  const dark: PaletteVariant = {
    primary: primaryDark,
    primaryForeground: prim.darkFg,
    primaryText: textOn(primaryDark, CARD_DARK, 1),
    chart: cs.dark,
    heat: heatRamp(primaryDark, HEAT0_DARK, true),
    web: webDark,
    webText: textOn(webDark, CARD_DARK, 1),
    heatWeb: heatRamp(webDark, HEAT0_DARK, true),
  };
  return { ...light, seed, code: paletteCode(seed), scheme, webIndex, dark };
}

/** Deterministic palette for `seed` (random seed when omitted). DEFAULT_SEED returns the curated logo palette
 *  (LOGO_DEFAULT, 13 §3); every other seed is generated and satisfies paletteViolations() === []. */
export function generatePalette(seed?: number): Palette {
  const s = seed === undefined ? randomSeed() : seed >>> 0;
  if (s === DEFAULT_SEED) return shadcnDefault();
  const rnd = mulberry32(s);
  const prim = buildPrimary(rnd);
  const first = SCHEMES[Math.floor(rnd() * SCHEMES.length)];
  let last: Palette | null = null;
  for (let attempt = 0; attempt < 80; attempt++) {
    const scheme: SchemeId = attempt < 50 ? first : "even";
    const cs = buildChart(chartHues(scheme, prim.light.h, rnd), rnd, false);
    last = assemble(s, scheme, prim, cs);
    if (!paletteViolations(last).length) return last;
  }
  // Fixed safe layout: 45° steps, alternating L 0.60/0.72, C 0.15 (verified for every primary hue).
  for (let k = 0; k < 8; k++) {
    const hues = Array.from({ length: 8 }, (_, i) => prim.light.h + i * 45 + k * 5 * (i ? 1 : 0));
    const p = assemble(s, "even", prim, buildChart(hues, mulberry32(s + k), true));
    if (!paletteViolations(p).length) return p;
    last = p;
  }
  return last!;
}

// ------------------------------------------------------------------ default

/** Seed of the default palette ("#5godvn"). generatePalette(DEFAULT_SEED) returns the curated LOGO palette below
 *  instead of a generated one (design/13 §3). Kept at the old value so a stored `current: null` / history entry still
 *  means "default". */
export const DEFAULT_SEED = 330342467;

/** TimeTrail logo colours (design/logo/mark.svg, 13 §3): amber→orange plate #FFC94D→#FF6A2B, navy #262A66 / #3B3F8F /
 *  #22255C, red head #FF6A84→#E8123A, cream tape #FFEBD6. */
export const LOGO = {
  orange: "#ff6a2b",
  amber: "#ffc94d",
  navy: "#3b3f8f",
  navyDeep: "#262a66",
  red: "#e8123a",
  redLight: "#ff6a84",
  cream: "#ffebd6",
} as const;

// chart-1..4 = the logo anchors (orange / navy / red / amber); 5..8 = evenly spaced partners (teal / violet / sky /
// green) at the same L/C band so they sit with the logo. Dark: navy lifted to periwinkle so it stays visible, the rest
// +0.03…0.08 L.
const DEF_LIGHT_CHART = ["#ff6a2b", "#3b3f8f", "#e8123a", "#f2b21f", "#1f9e8a", "#8b5cf6", "#2f8fdf", "#6ba539"];
const DEF_DARK_CHART = ["#ff7a3d", "#7b80e6", "#ff4d6a", "#ffc94d", "#2ec4b0", "#a78bfa", "#5aaaf0", "#8cc653"];

/** Default palette = the logo (13 §3). Primary = logo orange (data accent; text on it is zinc-950, 6.96:1 — chrome
 *  buttons use --btn-primary), --primary-text = orange-700 #C2410C (5.18:1 on white). Web = navy (lifted #7B80E6 in
 *  dark). Heat ramps run from the neutral muted cell to the full orange / navy.
 *  A curated set: exempt from paletteViolations() (its spacing rules are for random rolls). */
export const LOGO_DEFAULT: { light: PaletteVariant; dark: PaletteVariant } = {
  light: {
    primary: DEF_LIGHT_CHART[0],
    primaryForeground: INK,
    primaryText: "#c2410c",
    chart: DEF_LIGHT_CHART,
    heat: heatRamp(DEF_LIGHT_CHART[0], HEAT0_LIGHT, false),
    web: DEF_LIGHT_CHART[1],
    webText: DEF_LIGHT_CHART[1],
    heatWeb: heatRamp(DEF_LIGHT_CHART[1], HEAT0_LIGHT, false),
  },
  dark: {
    primary: DEF_DARK_CHART[0],
    primaryForeground: INK,
    primaryText: DEF_DARK_CHART[0],
    chart: DEF_DARK_CHART,
    heat: heatRamp(DEF_DARK_CHART[0], HEAT0_DARK, true),
    web: DEF_DARK_CHART[1],
    webText: DEF_DARK_CHART[1],
    heatWeb: heatRamp(DEF_DARK_CHART[1], HEAT0_DARK, true),
  },
};
/** Legacy name. */
export const SHADCN_DEFAULT = LOGO_DEFAULT;

function shadcnDefault(): Palette {
  const l = LOGO_DEFAULT.light;
  const d = LOGO_DEFAULT.dark;
  return {
    ...l,
    chart: [...l.chart],
    heat: [...l.heat],
    heatWeb: [...l.heatWeb],
    seed: DEFAULT_SEED,
    code: paletteCode(DEFAULT_SEED),
    scheme: "logo",
    webIndex: 1,
    dark: { ...d, chart: [...d.chart], heat: [...d.heat], heatWeb: [...d.heatWeb] },
  };
}

// ------------------------------------------------------------------ apply (DOM)

const STYLE_ID = "tai-palette";
const FADE_CLASS = "tai-palette-fade";
let fadeTimer: ReturnType<typeof setTimeout> | undefined;

function vars(v: PaletteVariant): { prim: string; data: string } {
  const d: string[] = [];
  v.chart.forEach((c, i) => d.push(`--chart-${i + 1}:${c}`));
  v.heat.forEach((c, i) => d.push(`--heat-${i}:${c}`, `--heat-alt-${i}:${c}`));
  v.heatWeb.forEach((c, i) => d.push(`--heat-web-${i}:${c}`, `--heat-stand-${i}:${c}`));
  d.push(`--web:${v.web}`, `--web-text:${v.webText}`, `--palette-primary:${v.primary}`);
  const prim = [`--primary-base:${v.primary}`, `--primary-text:${v.primaryText}`, `--primary-foreground:${v.primaryForeground}`];
  return { prim: prim.join(";"), data: d.join(";") };
}

/** CSS text for <style id="tai-palette">. Doubled :root raises specificity over style.css's :root/html.dark
 *  without !important; primary rules skip html.custom-accent (the user's fixed accent wins). */
export function paletteCss(p: Palette): string {
  const l = vars(p);
  const d = vars(p.dark);
  return [
    `:root:root{${l.data}}`,
    `:root:root:not(.custom-accent){${l.prim}}`,
    `:root:root.dark{${d.data}}`,
    `:root:root.dark:not(.custom-accent){${d.prim}}`,
    `html.${FADE_CLASS} *,html.${FADE_CLASS} *::before,html.${FADE_CLASS} *::after{transition:background-color .2s ease,border-color .2s ease,color .2s ease,fill .2s ease,stroke .2s ease !important}`,
  ].join("\n");
}

/** Write the palette's CSS variables and dispatch `tai:palette`. `fade` cross-fades colours for 200ms. */
export function applyPalette(p: Palette, opts: { fade?: boolean } = {}): void {
  if (typeof document === "undefined") return;
  let el = document.getElementById(STYLE_ID) as HTMLStyleElement | null;
  if (!el) {
    el = document.createElement("style");
    el.id = STYLE_ID;
  }
  // keep it last in <head> so equal-specificity rules injected later (dev HMR) can't shadow it
  document.head.appendChild(el);
  const root = document.documentElement;
  if (opts.fade && !window.matchMedia?.("(prefers-reduced-motion: reduce)").matches) {
    root.classList.add(FADE_CLASS);
    clearTimeout(fadeTimer);
    fadeTimer = setTimeout(() => root.classList.remove(FADE_CLASS), 260);
  }
  el.textContent = paletteCss(p);
  window.dispatchEvent(new CustomEvent<Palette>("tai:palette", { detail: p }));
}

// ------------------------------------------------------------------ persistence + reactive store

const STORE_KEY = "tai.palette";
const HISTORY_MAX = 30;

interface Stored {
  /** null = default palette (DEFAULT_SEED). */
  current: number | null;
  /** Oldest first, last 30. */
  history: number[];
  favorites: number[];
  /** Cursor into history (back/forward). */
  pos?: number;
}


const st = reactive({
  seed: DEFAULT_SEED,
  palette: markRaw(generatePalette(DEFAULT_SEED)) as Palette,
  history: [] as number[],
  pos: -1,
  favorites: [] as number[],
  ready: false,
});

function save() {
  try {
    if (typeof localStorage === "undefined") return;
    const data: Stored = {
      current: st.seed === DEFAULT_SEED ? null : st.seed,
      history: [...st.history],
      favorites: [...st.favorites],
      pos: st.pos,
    };
    localStorage.setItem(STORE_KEY, JSON.stringify(data));
  } catch {
    /* quota / private mode: ignore */
  }
}

function show(seed: number, fade: boolean) {
  st.seed = seed >>> 0;
  st.palette = markRaw(generatePalette(st.seed));
  applyPalette(st.palette, { fade });
}

/** Apply `seed` and append it to history (moved to the end if already present). */
function visit(seed: number): Palette {
  seed >>>= 0;
  const h = st.history.filter((s) => s !== seed);
  h.push(seed);
  st.history = h.slice(-HISTORY_MAX);
  st.pos = st.history.length - 1;
  show(seed, true);
  save();
  return st.palette;
}

/** Load the saved palette and apply it (call once at startup, before mounting). Idempotent. */
export function initPalette(): Palette {
  // Owner (2026-12-16): "去掉设置里的配色和主题色两个操作，还有随机色骰子也删掉" — no random palettes any more: the
  // app always uses the curated logo palette (DEFAULT_SEED). A seed saved by older builds is discarded.
  try {
    if (typeof localStorage !== "undefined") localStorage.removeItem(STORE_KEY);
  } catch {
    /* ignore */
  }
  st.history = [DEFAULT_SEED];
  st.pos = 0;
  st.favorites = [];
  st.ready = true;
  show(DEFAULT_SEED, false);
  return st.palette;
}

function ensureInit() {
  if (!st.ready) initPalette();
}

/** Roll a fresh random palette, apply it (cross-fade) and push it to history. */
export function roll(): Palette {
  ensureInit();
  let seed = randomSeed();
  while (seed === st.seed) seed = randomSeed();
  return visit(seed);
}

/** Previous palette in history; null when already at the oldest. */
export function back(): Palette | null {
  ensureInit();
  if (st.pos <= 0) return null;
  st.pos--;
  show(st.history[st.pos], true);
  save();
  return st.palette;
}

/** Next palette in history; null when already at the newest. */
export function forward(): Palette | null {
  ensureInit();
  if (st.pos >= st.history.length - 1) return null;
  st.pos++;
  show(st.history[st.pos], true);
  save();
  return st.palette;
}

/** Apply a specific seed (history / favourites click). */
export function select(seed: number): Palette {
  ensureInit();
  return visit(seed);
}

/** Toggle (or set with `on`) favourite for `seed` (default: current). Returns the new state. */
export function favorite(seed: number = st.seed, on?: boolean): boolean {
  ensureInit();
  seed >>>= 0;
  const has = st.favorites.includes(seed);
  const want = on ?? !has;
  if (want && !has) st.favorites = [seed, ...st.favorites];
  else if (!want && has) st.favorites = st.favorites.filter((s) => s !== seed);
  save();
  return want;
}

export function isFavorite(seed: number = st.seed): boolean {
  return st.favorites.includes(seed >>> 0);
}

/** Apply a palette code ("#k3f9a2"); false when the code is invalid. */
export function setCode(code: string): boolean {
  const seed = parseCode(code);
  if (seed === null) return false;
  select(seed);
  return true;
}

/** Back to the default (logo) palette. */
export function resetDefault(): Palette {
  return select(DEFAULT_SEED);
}

/** Current palette (non-reactive snapshot). */
export function currentPalette(): Palette {
  return st.palette;
}

const api = reactive({
  palette: computed(() => st.palette),
  seed: computed(() => st.seed),
  code: computed(() => paletteCode(st.seed)),
  isDefault: computed(() => st.seed === DEFAULT_SEED),
  /** Oldest first (last 30). */
  history: computed(() => st.history),
  /** Cursor into history. */
  pos: computed(() => st.pos),
  favorites: computed(() => st.favorites),
  canBack: computed(() => st.pos > 0),
  canForward: computed(() => st.pos < st.history.length - 1),
  isFavorite: computed(() => st.favorites.includes(st.seed)),
  roll,
  back,
  forward,
  select,
  favorite,
  setCode,
  resetDefault,
});

/** Reactive palette state + actions (refs are unwrapped: `pal.code`, `pal.palette.chart`, `pal.roll()`). */
export function usePalette() {
  ensureInit();
  return api;
}
