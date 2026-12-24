// Shared geometry + drawing primitives of the detail-page chart cards (round-2 design A, mock detail_rd2/vA/gen.py).
// Every card lays its SVG out from the body size (DCard slot w/h) and hands a flat list of shapes to <Plot>;
// colours that mix the item colour with the card go through `style` (color-mix + var() work there in both themes).
import { computed, ref } from "vue";
import { lang } from "../../i18n";
import { parts } from "../../i18n/core";
import { corner } from "../../lib/corners";
import { state } from "../../lib/store";
import { dur, periodWithin } from "../../lib/detail";
import { addDays, parseYmd, ymd, type Sel } from "../../lib/time";

// ------------------------------------------------------------------ environment
const winW = ref(typeof window !== "undefined" ? window.innerWidth : 1440);
if (typeof window !== "undefined") window.addEventListener("resize", () => (winW.value = window.innerWidth), { passive: true });
/** < 1200 px: the 1080-wide layout (smaller gutters, icon-only buttons, shorter legend lines). */
export const narrow = computed(() => winW.value < 1200);
export const wide = computed(() => winW.value >= 1800);
export const dark = computed(() => state.dark);

// ------------------------------------------------------------------ shapes
interface Paint {
  cls?: string;
  fill?: string;
  stroke?: string;
  sw?: number;
  op?: number;
  dash?: string;
}
export type Sh =
  | ({ t: "r"; x: number; y: number; w: number; h: number; rx?: number } & Paint)
  | ({ t: "l"; x1: number; y1: number; x2: number; y2: number; cap?: "round" } & Paint)
  | ({ t: "c"; cx: number; cy: number; r: number } & Paint)
  | ({ t: "p"; d: string; cap?: "round"; join?: "round" } & Paint)
  | ({ t: "x"; x: number; y: number; s: string; a?: "start" | "middle" | "end"; fw?: number } & Paint)
  | ({ t: "ts"; x: number; y: number; a?: "start" | "middle" | "end"; parts: { s: string; cls?: string; dx?: number; fill?: string }[] } & Paint);

/** One footer sentence: plain text pieces and bold ones. */
export type FootPart = string | { b: string };
/** A text with `**bold**` marks as parts of a footer. */
export const say = (text: string): FootPart[] => parts(text).map((p) => (p.c === "b" ? { b: p.t } : p.t));
/** A chart asks the page to show another period. */
export interface Drill { period: "day" | "week" | "month"; date: string }
/** An icon drawn over the SVG (AppIcon keeps the dark-mode icon treatment). */
export interface IconAt { key: string; x: number; y: number; size: number; file: string; name: string; round: boolean; op?: number }

/** `color` mixed into the card colour: p = 0 … 100 % of the item colour. */
export const mix = (c: string, p: number) => `color-mix(in oklab, ${c} ${p}%, var(--card))`;

// ------------------------------------------------------------------ axes
const STEPS = [1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600, 7200, 10800, 14400, 21600, 36000, 72000, 144000, 288000, 360000, 720000, 1800000, 3600000, 7200000, 18000000];
/** Gridline step for a seconds axis (≤ 4 lines). */
export const step = (mx: number) => STEPS.find((x) => mx / x <= 4) ?? STEPS[STEPS.length - 1];
/** Gridline step for a count axis. */
export const cstep = (mx: number) => [1, 2, 5, 10, 20, 25, 50, 100, 200, 250, 500, 1000, 2000, 5000].find((x) => mx / x <= 4) ?? 10000;
/** Axis label of seconds: 0 · 15m · 1.5h · 2h. */
export function tlab(v: number): string {
  if (v === 0) return "0";
  if (v >= 3600 && v % 3600) return `${(v / 3600).toFixed(1).replace(/\.0$/, "")}h`;
  return dur(v, true);
}

// ------------------------------------------------------------------ text
/** Approximate rendered width (CJK = size, Latin ≈ 0.58 size). */
export function tw(s: string, size = 11): number {
  let w = 0;
  for (const ch of s) {
    const cp = ch.codePointAt(0) ?? 0;
    w += cp > 0x2e80 ? size : size * (" .,:;/|il1".includes(ch) ? 0.33 : 0.58);
  }
  return w;
}
/** Cut `s` with an ellipsis to fit `width`. */
export function clip(s: string, width: number, size = 11): string {
  if (tw(s, size) <= width) return s;
  let t = s;
  while (t.length > 1 && tw(t + "…", size) > width) t = t.slice(0, -1);
  return t + "…";
}
/** The period inside a sentence; Chinese puts a space between a digit and the verb: "12/13 " · "本周" · "12 月". */
export const psp = (sel: Sel) => {
  const p = periodWithin(sel);
  return lang.value.startsWith("zh") && /\d$/.test(p) ? p + " " : p;
};
export const pct = (a: number, b: number) => (b > 0 ? Math.round((100 * a) / b) : 0);

// ------------------------------------------------------------------ dates
export const DAY = 86400000;
export const daysBetween = (a: string | Date, b: string | Date) =>
  Math.round(((typeof b === "string" ? parseYmd(b) : b).getTime() - (typeof a === "string" ? parseYmd(a) : a).getTime()) / DAY);
export const plusDays = (s: string, n: number) => ymd(addDays(parseYmd(s), n));
export const doyOf = (d: Date) => Math.round((d.getTime() - new Date(d.getFullYear(), 0, 1).getTime()) / DAY) + 1;

/** Deterministic jitter (mulberry32). */
export function rng(seed: number) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** Pointer position inside the event's current target. */
export function local(ev: MouseEvent): { x: number; y: number } {
  const b = (ev.currentTarget as Element).getBoundingClientRect();
  return { x: ev.clientX - b.left, y: ev.clientY - b.top };
}

export const median = (a: number[]) => {
  const s = [...a].sort((x, y) => x - y);
  return s.length ? s[Math.floor(s.length / 2)] : 0;
};

// ------------------------------------------------------------------ merged heat blocks
/** Equal neighbouring cells of a level grid (`grid[row][col]`, 0 = empty) as merged blocks: one SVG path per
 *  4-connected region of one level, inset by `pad` on every edge (so different blocks keep a hairline gap), outer
 *  (convex) corners rounded by `r`, inner (concave) corners square — "merged blocks must look merged" (owner rule). */
export function mergedBlocks(grid: number[][], x0: number, y0: number, cw: number, rh: number, pad: number, r: number): { level: number; d: string }[] {
  const R = grid.length;
  const C = R ? grid[0].length : 0;
  const seen = grid.map((row) => row.map(() => false));
  const out: { level: number; d: string }[] = [];
  for (let r0 = 0; r0 < R; r0++)
    for (let c0 = 0; c0 < C; c0++) {
      const lv = grid[r0][c0];
      if (!lv || seen[r0][c0]) continue;
      // flood fill the region
      const cells: [number, number][] = [];
      const st: [number, number][] = [[r0, c0]];
      seen[r0][c0] = true;
      while (st.length) {
        const [r1, c1] = st.pop()!;
        cells.push([r1, c1]);
        for (const [dr, dc] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) {
          const r2 = r1 + dr;
          const c2 = c1 + dc;
          if (r2 < 0 || r2 >= R || c2 < 0 || c2 >= C || seen[r2][c2] || grid[r2][c2] !== lv) continue;
          seen[r2][c2] = true;
          st.push([r2, c2]);
        }
      }
      const inR = (r1: number, c1: number) => r1 >= 0 && r1 < R && c1 >= 0 && c1 < C && grid[r1][c1] === lv && seen[r1][c1];
      const mine = new Set(cells.map(([a, b]) => a * C + b));
      const has = (r1: number, c1: number) => inR(r1, c1) && mine.has(r1 * C + c1);
      // boundary edges, region on the right (clockwise on screen); points as "x,y" in grid units
      const edges = new Map<string, [number, number][]>();
      const add = (ax: number, ay: number, bx: number, by: number) => {
        const k = `${ax},${ay}`;
        const l = edges.get(k);
        if (l) l.push([bx, by]);
        else edges.set(k, [[bx, by]]);
      };
      for (const [r1, c1] of cells) {
        if (!has(r1 - 1, c1)) add(c1, r1, c1 + 1, r1);
        if (!has(r1, c1 + 1)) add(c1 + 1, r1, c1 + 1, r1 + 1);
        if (!has(r1 + 1, c1)) add(c1 + 1, r1 + 1, c1, r1 + 1);
        if (!has(r1, c1 - 1)) add(c1, r1 + 1, c1, r1);
      }
      let d = "";
      for (;;) {
        const startK = edges.keys().next().value as string | undefined;
        if (startK === undefined) break;
        const loop: [number, number][] = [];
        let [cx, cy] = startK.split(",").map(Number) as [number, number];
        let pdx = 0;
        let pdy = 0;
        for (let guard = 0; guard < 4 * cells.length + 8; guard++) {
          const k = `${cx},${cy}`;
          const l = edges.get(k);
          if (!l || !l.length) break;
          // at a pinch (two ways out) take the right turn: keeps the loops simple
          let pick = 0;
          if (l.length > 1) {
            const i = l.findIndex(([bx, by]) => pdx * (by - cy) - pdy * (bx - cx) > 0);
            if (i >= 0) pick = i;
          }
          const [nx, ny] = l.splice(pick, 1)[0];
          if (!l.length) edges.delete(k);
          loop.push([cx, cy]);
          pdx = nx - cx;
          pdy = ny - cy;
          cx = nx;
          cy = ny;
        }
        // drop collinear points
        const pts = loop.filter((p, i) => {
          const a = loop[(i - 1 + loop.length) % loop.length];
          const b = loop[(i + 1) % loop.length];
          return (p[0] - a[0]) * (b[1] - p[1]) - (p[1] - a[1]) * (b[0] - p[0]) !== 0;
        });
        const n = pts.length;
        if (n < 4) continue;
        const px = pts.map(([gx, gy]) => [x0 + gx * cw, y0 + gy * rh] as [number, number]);
        const dir = (a: [number, number], b: [number, number]) => {
          const l = Math.hypot(b[0] - a[0], b[1] - a[1]) || 1;
          return [(b[0] - a[0]) / l, (b[1] - a[1]) / l] as [number, number];
        };
        // inset: each vertex moves along both adjacent edges' inward (right-hand) normals
        const ins = px.map((p, i) => {
          const d1 = dir(px[(i - 1 + n) % n], p);
          const d2 = dir(p, px[(i + 1) % n]);
          return [p[0] + pad * (-d1[1] - d2[1]), p[1] + pad * (d1[0] + d2[0])] as [number, number];
        });
        for (let i = 0; i < n; i++) {
          const p = ins[i];
          const a = ins[(i - 1 + n) % n];
          const b = ins[(i + 1) % n];
          const d1 = dir(a, p);
          const d2 = dir(p, b);
          const convex = d1[0] * d2[1] - d1[1] * d2[0] > 0;
          const rr = convex ? Math.min(corner(r), Math.hypot(p[0] - a[0], p[1] - a[1]) / 2, Math.hypot(b[0] - p[0], b[1] - p[1]) / 2) : 0;
          const s = [p[0] - d1[0] * rr, p[1] - d1[1] * rr];
          const e = [p[0] + d2[0] * rr, p[1] + d2[1] * rr];
          d += `${i ? "L" : "M"}${s[0].toFixed(1)},${s[1].toFixed(1)}`;
          if (rr > 0) d += `Q${p[0].toFixed(1)},${p[1].toFixed(1)} ${e[0].toFixed(1)},${e[1].toFixed(1)}`;
        }
        d += "Z";
      }
      if (d) out.push({ level: lv, d });
    }
  return out;
}

/** Short display name for tight columns: vendor prefix and bracketed suffix dropped ("Google Chrome" → "Chrome",
 *  "T3 Code (Beta)" → "T3 Code", "Microsoft Edge" → "Edge"); the full name stays in the tooltip. */
export function shortName(name: string): string {
  let s = name.replace(/\s*[（(][^)）]*[)）]\s*$/, "").trim();
  const m = s.match(/^(Google|Microsoft|Mozilla|Adobe|Apple|JetBrains|Tencent|腾讯)\s+(.+)$/i);
  if (m) s = m[2];
  return s || name;
}
