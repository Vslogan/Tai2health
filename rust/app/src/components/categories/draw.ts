// Shared drawing helpers of the Categories page cards (design 16). Colours only from the category colour (catInfos) or
// the item's icon; 未分类 = the hatch pattern (CatDefs.vue, `HATCH`), black/white categories = `--chart-ink`.
import { computed, onBeforeUnmount, ref, watch, type Ref } from "vue";
import type { Key, Params, PluralKey } from "../../i18n";
import { dateText } from "../../i18n/fmt";
import { esc, parseRgb, resolveColor } from "../../lib/charts";
import { state } from "../../lib/store";

export { tw, clip } from "../appdetail/geo";
export { durShort as dur } from "../../lib/catalog";
export { hoursText as hf } from "../../lib/categories";

/** `url(#…)` of the 未分类 hatch (CatDefs.vue); `HATCH_L` = the lighter one for big areas. */
export const HATCH = "url(#tai-cat-hatch)";
export const HATCH_L = "url(#tai-cat-hatch-l)";
/** Outline colour of hatched (未分类) shapes. */
export const UNC_EDGE = "var(--cat-hatch)";
export const INK = "var(--chart-ink)";

export const dark = computed(() => state.dark);
/** `c` mixed into the card: p = 0 … 100 % of `c`. */
export const mix = (c: string, p: number) => `color-mix(in oklab, ${c} ${p}%, var(--card))`;
/** `c` pulled towards the foreground (readable coloured numbers on a tint). */
export const toFg = (c: string, p: number) => `color-mix(in oklab, ${c} ${p}%, var(--foreground))`;

const hueCache = new Map<string, { chroma: number; hue: number }>();
function hueOf(c: string): { chroma: number; hue: number } {
  const k = `${state.dark ? "d" : "l"}${c}`;
  const hit = hueCache.get(k);
  if (hit) return hit;
  let r = 0, g = 0, b = 0;
  try {
    [r, g, b] = parseRgb(c.startsWith("var(") || c.startsWith("color-mix") ? resolveColor(c) : c);
  } catch {
    /* default black */
  }
  const mx = Math.max(r, g, b);
  const mn = Math.min(r, g, b);
  let h = 0;
  if (mx - mn > 0) {
    if (mx === r) h = (60 * ((g - b) / (mx - mn)) + 360) % 360;
    else if (mx === g) h = 60 * ((b - r) / (mx - mn)) + 120;
    else h = 60 * ((r - g) / (mx - mn)) + 240;
  }
  const v = { chroma: mx - mn, hue: h };
  hueCache.set(k, v);
  return v;
}
/** A black / white / grey colour: drawn with the neutral ink instead. */
export const isAchromatic = (c: string) => !!c && !c.includes("--chart-uncategorized") && hueOf(c).chroma < 26;
/** Olive-prone hues (yellow / amber / lime): the dark theme tints them less so they do not turn muddy. */
export const isYellow = (c: string) => {
  const h = hueOf(c);
  return h.chroma >= 30 && h.hue >= 38 && h.hue <= 95;
};
/** Display colour of a category for marks: achromatic → ink. */
export const catCol = (c: string) => (isAchromatic(c) ? INK : c);

/** Merged-block colours (16 §7.2 / overview HeatCard): fill + 1 px outline of the same family. `id` 0 = 未分类 hatch. */
export function blockStyle(id: number, color: string, faint = false): { fill: string; stroke: string } {
  if (id === 0) return { fill: HATCH, stroke: `color-mix(in oklab, ${UNC_EDGE} 85%, transparent)` };
  const d = dark.value;
  let f: number, b: number;
  let c = color;
  if (isAchromatic(color)) {
    c = INK;
    [f, b] = d ? [24, 62] : [19, 58];
  } else if (d && isYellow(color)) [f, b] = [18, 50];
  else [f, b] = d ? [26, 56] : [18, 44];
  if (faint) {
    f = Math.round(f * 0.6);
    b = Math.round(b * 0.6);
  }
  return { fill: mix(c, f), stroke: mix(c, b) };
}
/** Hours / time label colour on a block tint. */
export function blockText(id: number, color: string): string {
  if (id === 0 || isAchromatic(color)) return "var(--muted-foreground)";
  return toFg(color, dark.value ? 72 : 62);
}

/** 12/6 of "yyyy-MM-dd". */
export const md = (s: string) => dateText("date.mdNum", s);
/** The line under a chart: a text for `<T>` and a gray part after it. */
export interface FootText {
  k: Key | PluralKey;
  n?: number;
  p: Params;
  grey?: string;
}
/** A small line in a tooltip: what a click does, a note. */
export const tipNote = (text: string, css = "") => `<div style="font-size:10.5px;color:var(--subtle-foreground);${css}">${esc(text)}</div>`;

/** Drag payload between the 未分类 rows and the category rows (same MIME as the old member panes). */
export const MEMBERS_MIME = "application/x-tai-members";
export interface DragMembers { kind: "app" | "site"; ids: number[]; name: string; n: number }
export function setDrag(e: DragEvent, p: DragMembers) {
  if (!e.dataTransfer) return;
  e.dataTransfer.setData(MEMBERS_MIME, JSON.stringify(p));
  e.dataTransfer.setData("text/plain", p.name);
  e.dataTransfer.effectAllowed = "move";
}
export const hasDrag = (e: DragEvent) => !!e.dataTransfer?.types.includes(MEMBERS_MIME);
export function readDrag(e: DragEvent): DragMembers | null {
  try {
    const raw = e.dataTransfer?.getData(MEMBERS_MIME);
    if (!raw) return null;
    const v = JSON.parse(raw) as DragMembers;
    return Array.isArray(v.ids) && v.ids.length ? v : null;
  } catch {
    return null;
  }
}

/** Element size as refs that also follows an element that appears later (v-if / slot rendered after mount). */
export function useElSize(el: Ref<HTMLElement | undefined | null>) {
  const w = ref(0);
  const h = ref(0);
  let ro: ResizeObserver | undefined;
  let raf = 0;
  const read = () => {
    const e = el.value;
    w.value = e ? e.clientWidth : 0;
    h.value = e ? e.clientHeight : 0;
  };
  watch(
    el,
    (e) => {
      ro?.disconnect();
      if (!e) return;
      read();
      ro = new ResizeObserver(() => {
        cancelAnimationFrame(raf);
        raf = requestAnimationFrame(read);
      });
      ro.observe(e);
    },
    { immediate: true, flush: "post" },
  );
  onBeforeUnmount(() => {
    cancelAnimationFrame(raf);
    ro?.disconnect();
  });
  return { w, h };
}
