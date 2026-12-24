// 屏幕时间 by category (#441): the bars of one day (24 hours) or of a range (days, weeks or months) and their layers.
import type { CategoryBucket } from "../../lib/api";
import { catOfId } from "../../lib/categories";
import { sum, weekStartOf } from "./data";

export type CatUnit = "hour" | "day" | "week" | "month";
/** One bar: its first and last day, and seconds by category (0 = 未分类, also deleted categories). */
export interface CatSlot {
  s: string;
  e: string;
  total: number;
  by: Map<number, number>;
}
export interface CatLayer {
  /** category id, 0 = 未分类, REST = 其余 N 类 */
  id: number;
  ids: number[];
  total: number;
}
export const REST = -1;
/** With 其余, 未分类 and the day before these are the 8 rows a tooltip has. */
const NAMED = 5;

/** What one bar stands for in a range of `n` days, so that the bars stay wide enough to point at. */
export const unitFor = (n: number): CatUnit => (n <= 120 ? "day" : n <= 731 ? "week" : "month");

/** Hourly or daily buckets → bars. */
export function foldSlots(buckets: CategoryBucket[], unit: CatUnit, known: Set<number>): CatSlot[] {
  const out = new Map<string, CatSlot>();
  for (const b of buckets) {
    const day = b.time.slice(0, 10);
    const key = unit === "hour" ? b.time : unit === "day" ? day : unit === "week" ? weekStartOf(day) : day.slice(0, 7);
    let slot = out.get(key);
    if (!slot) out.set(key, (slot = { s: day, e: day, total: 0, by: new Map() }));
    slot.e = day;
    for (const [id, v] of b.values) {
      if (v <= 0) continue;
      const k = catOfId(id, known);
      slot.by.set(k, (slot.by.get(k) ?? 0) + v);
      slot.total += v;
    }
  }
  // two apps can have the same minutes (another computer's data, old linked apps): an hour stays an hour, like everywhere
  if (unit === "hour")
    for (const s of out.values()) {
      if (s.total <= 3600) continue;
      for (const [k, v] of s.by) s.by.set(k, (v * 3600) / s.total);
      s.total = 3600;
    }
  return [...out.values()];
}

/** Bottom to top: the categories, most time first; the smallest as one layer when there are too many; 未分类. */
export function layersOf(slots: CatSlot[]): CatLayer[] {
  const tot = new Map<number, number>();
  for (const s of slots) for (const [k, v] of s.by) tot.set(k, (tot.get(k) ?? 0) + v);
  const one = (id: number): CatLayer => ({ id, ids: [id], total: tot.get(id)! });
  const named = [...tot.keys()].filter((k) => k !== 0).sort((a, b) => tot.get(b)! - tot.get(a)! || a - b);
  const keep = named.length > NAMED + 1 ? named.slice(0, NAMED) : named;
  const rest = named.slice(keep.length);
  return [...keep.map(one), ...(rest.length ? [{ id: REST, ids: rest, total: sum(rest.map((k) => tot.get(k)!)) }] : []), ...(tot.has(0) ? [one(0)] : [])];
}
export const layerAt = (l: CatLayer, s: CatSlot | undefined) => sum(l.ids.map((k) => s?.by.get(k) ?? 0));
