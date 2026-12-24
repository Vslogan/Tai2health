// Apps page list (design 14 §2.4): column geometry, width-driven dropping, category look and text measuring.
// Geometry follows the approved mock (tai_tools/apps_rd4/fw/fgen.py `COLS`): row padding 8, column gap 6,
// name column flex with a 120 px floor, drop order 比上期 → 一共 → 分类.
import { ALL_COLUMNS, type ColumnKey, type SortKey } from "../../lib/catalog";
import { normalizeColor, tokens } from "../../lib/charts";
import { state } from "../../lib/store";
import { lang, t } from "../../i18n";
import type { CatalogKind } from "../../lib/api";

/** Layout columns (`sub` is not a column: it toggles the muted process / domain inside the name cell). */
export type LayoutKey = "cb" | "name" | "cat" | "last" | "t" | "cmp" | "ever" | "share" | "first" | "nd" | "pr" | "tr" | "chev";

export interface ColDef {
  key: LayoutKey;
  /** px; 0 = the flexible name column. */
  width: number;
  align: "l" | "r" | "c";
  /** Header click sorts by this key (none for cb / tr / pr / chev). */
  sort?: SortKey;
}

const DEFS: Record<LayoutKey, ColDef> = {
  cb: { key: "cb", width: 16, align: "c" },
  name: { key: "name", width: 0, align: "l", sort: "name" },
  cat: { key: "cat", width: 66, align: "l", sort: "cat" },
  last: { key: "last", width: 64, align: "l", sort: "last" },
  t: { key: "t", width: 50, align: "r", sort: "t" },
  cmp: { key: "cmp", width: 72, align: "l", sort: "cmp" },
  ever: { key: "ever", width: 46, align: "r", sort: "ever" },
  share: { key: "share", width: 38, align: "r", sort: "t" },
  first: { key: "first", width: 70, align: "r", sort: "first" },
  nd: { key: "nd", width: 56, align: "r", sort: "nd" },
  pr: { key: "pr", width: 98, align: "l" },
  tr: { key: "tr", width: 78, align: "l" },
  chev: { key: "chev", width: 14, align: "c" },
};
const ORDER: LayoutKey[] = ["cb", "name", "cat", "last", "t", "cmp", "ever", "share", "first", "nd", "pr", "tr", "chev"];
/** Only in the ≥ 1800 px default set (§2.4). */
export const WIDE_ONLY: ColumnKey[] = ["share", "first", "nd", "pr"];
/** `t` when it also shows 日均 under the time (multi-day periods, #185). */
const T_AVG_WIDTH = 62;
/** `last` where the words are longer than in Chinese ("2 days ago"). */
const LAST_WIDTH = 82;
/** Name column floor (§2.4). */
export const NAME_MIN = 120;
const GAP = 6;
/** Row horizontal padding (both sides). */
export const ROW_PAD = 8;
export const ROW_H = 30;
/** Drop order when the name column would be < 120 px: the spec's 比上期 → 一共 → 分类, then the user-added extras. */
const DROP: LayoutKey[] = ["cmp", "ever", "cat", "pr", "nd", "first", "share", "tr"];

/** Default column choice for a width tier (§2.4: < 1800 → base set, ≥ 1800 adds 占比 · 第一次用 · 用过几天 · 常用时段). */
export function defaultColumns(wide: boolean): ColumnKey[] {
  return wide ? [...ALL_COLUMNS] : ALL_COLUMNS.filter((k) => !WIDE_ONLY.includes(k));
}

export interface ColLayout {
  cols: ColDef[];
  /** Width the name column gets (px). */
  nameW: number;
  /** grid-template-columns. */
  gtc: string;
  /** Chosen columns that did not fit (dropped by width). */
  dropped: LayoutKey[];
}

/** Columns for `chosen` in a row box of `rowWidth` px (the scroller's client width; the row adds 8 px padding each side).
 *  `avg`: the period column shows 日均 too. */
export function layoutColumns(chosen: ColumnKey[], rowWidth: number, avg = false): ColLayout {
  const inner = rowWidth - 2 * ROW_PAD;
  const defs = { ...DEFS };
  if (avg) defs.t = { ...DEFS.t, width: T_AVG_WIDTH };
  if (!lang.value.startsWith("zh")) defs.last = { ...DEFS.last, width: LAST_WIDTH };
  let keys = ORDER.filter((k) => k === "cb" || k === "name" || k === "chev" || (chosen as string[]).includes(k));
  const nameW = () => inner - keys.reduce((s, k) => s + defs[k].width, 0) - GAP * (keys.length - 1);
  const dropped: LayoutKey[] = [];
  for (const k of DROP) {
    if (nameW() >= NAME_MIN) break;
    if (keys.includes(k)) {
      keys = keys.filter((x) => x !== k);
      dropped.push(k);
    }
  }
  const cols = keys.map((k) => defs[k]);
  return {
    cols,
    nameW: Math.max(0, nameW()),
    gtc: cols.map((c) => (c.width ? `${c.width}px` : "minmax(0,1fr)")).join(" "),
    dropped,
  };
}

// ------------------------------------------------------------------ category look (§2.4 分类 cell, §2.2 分类 menu)

export interface CatLook {
  id: number;
  name: string;
  /** Dot colour; null = 未分类 (hollow ring). Black / grey categories → neutral ink. */
  color: string | null;
}

function achromatic(hex: string): boolean {
  const m = /^#?([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})/i.exec(hex.trim());
  if (!m) return false;
  const [r, g, b] = [m[1], m[2], m[3]].map((x) => parseInt(x, 16));
  return Math.max(r, g, b) - Math.min(r, g, b) < 24;
}

/** Category list of a kind (state order) + 未分类 (id 0) last. */
export function catList(kind: CatalogKind): CatLook[] {
  const src = kind === "app" ? state.categories : state.webCategories;
  return [
    ...src.map((c) => ({
      id: c.id,
      name: c.name,
      color: !c.color ? "var(--chart-ink)" : achromatic(c.color) ? "var(--chart-ink)" : normalizeColor(c.color),
    })),
    { id: 0, name: t("cat.uncategorized"), color: null },
  ];
}
/** The name in a narrow cell. */
export const cellName = (c: CatLook): string => (c.id === 0 ? t("cat.uncategorizedCell") : c.name);

// ------------------------------------------------------------------ text measuring (process name hide rule, §2.4)

let ctx: CanvasRenderingContext2D | null = null;
const widths = new Map<string, number>();
let family = "";
/** Rendered width of a row name (500 weight, 12 px, the UI font). Cached. */
export function nameWidth(s: string): number {
  const fam = tokens().font;
  if (fam !== family) {
    family = fam;
    widths.clear();
    ctx ??= document.createElement("canvas").getContext("2d");
    if (ctx) ctx.font = `500 12px ${fam}`;
  }
  const hit = widths.get(s);
  if (hit !== undefined) return hit;
  const w = ctx ? ctx.measureText(s).width : s.length * 9;
  if (widths.size > 20000) widths.clear();
  widths.set(s, w);
  return w;
}

/** §2.4: the muted process / domain is hidden when it would get < 56 px. Icon 16 + gaps 8 + 8. */
export function subFits(nameW: number, name: string): boolean {
  return nameW - 16 - 8 - nameWidth(name) - 8 >= 56;
}
