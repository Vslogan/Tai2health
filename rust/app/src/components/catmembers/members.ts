// 分类成员页 (design 16 §8) — page-local data shapes and wording shared by the catmembers cards.
// Data comes from lib/categories (period words, merge keys, undo) + lib/catalog (period sums); nothing here talks to
// the backend. Seconds everywhere; days "yyyy-MM-dd".
import { t, tn } from "../../i18n";
import { dateText } from "../../i18n/fmt";
import type { CatalogKind, MemberChange, NearItem } from "../../lib/api";
import { itemKey, mergeItems, nItems, nameKey, type CatWords } from "../../lib/categories";
import { shortName, type CatalogItem } from "../../lib/catalog";
import { today } from "../../lib/time";

/** One members-table row: records with the same display name (+ §8.2 接替 pairs) merged, biggest record first. */
export interface MRow {
  key: string;
  /** "site" also for a website counted in an app category (its ids are codes then, see `siteCode`; those of windows are
   *  `titleCode`s). */
  kind: CatalogKind;
  /** `ids[0]` = icon / detail page; move them all. */
  ids: number[];
  name: string;
  short: string;
  /** Muted second text: `2 个版本（含 WeChat）`, else the process / domain when it differs from the name. */
  sub: string;
  iconFile: string;
  period: number;
  prev: number;
  total: number;
  firstDay: string;
  lastDay: string;
  items: CatalogItem[];
}

/** One 同目录 / 同域名 candidate row (§8.3). */
export interface NearRow {
  key: string;
  ids: number[];
  name: string;
  short: string;
  iconFile: string;
  /** `2 个程序 · 未分类 · 在 企业微信 目录下`. */
  sub: string;
  period: number;
  prev: number;
  total: number;
  lastDay: string;
  /** Category it is in now (0 = 未分类). */
  catId: number;
  /** Short name of the member whose folder / domain it shares. */
  via: string;
}

/** Drag payload between the 从未分类里加 rows and the members table. */
export const DRAG_MIME = "application/x-tai-cat-items";
export interface DragLoad { ids: number[]; label: string }

/** Members of one category: catalogue rows (+ never-used records as zero rows) merged by display name, then the
 *  接替 pairs of `changes` folded into the newer record's row. Period seconds first, then all-time. */
export function memberRows(items: CatalogItem[], known: Set<number>, changes: MemberChange[]): MRow[] {
  const merged = mergeItems(items, known);
  // 接替 pairs: fold the old record's row into the new one's (the new one stays the row's face)
  const rowOf = (id: number) => merged.findIndex((m) => m.ids.includes(id));
  for (const c of changes) {
    if (c.kind !== "swap" || c.oldId == null) continue;
    const a = rowOf(c.id);
    const b = rowOf(c.oldId);
    if (a < 0 || b < 0 || a === b) continue;
    const A = merged[a];
    const B = merged[b];
    A.ids = [...A.ids, ...B.ids];
    A.items = [...A.items, ...B.items];
    A.period += B.period;
    A.prev += B.prev;
    A.total += B.total;
    if (B.firstDay && (!A.firstDay || B.firstDay < A.firstDay)) A.firstDay = B.firstDay;
    if (B.lastDay > A.lastDay) A.lastDay = B.lastDay;
    merged.splice(b, 1);
  }
  const rows: MRow[] = merged.map((m) => {
    const big = m.items[0];
    const others = m.items.filter((x) => nameKey(x.name) !== nameKey(big.name));
    const sub =
      m.ids.length > 1
        ? others.length
          ? tn("members.versionsWith", m.ids.length, { name: shortName(others[0].name) })
          : tn("cat.hint.versions", m.ids.length)
        : big.sub && !nameKey(big.name).includes(nameKey(big.sub.replace(/\.exe$/i, "")))
          ? big.sub
          : "";
    return {
      key: m.key,
      kind: m.kind,
      ids: m.ids,
      name: m.name,
      short: m.short,
      sub,
      iconFile: m.iconFile,
      period: m.period,
      prev: m.prev,
      total: m.total,
      firstDay: m.firstDay,
      lastDay: m.lastDay,
      items: m.items,
    };
  });
  rows.sort((a, b) => b.period - a.period || b.total - a.total || a.ids[0] - b.ids[0]);
  return rows;
}

/** 同目录 / 同域名 rows (§8.3) from `category_near`, with period sums from the catalogue. */
export function nearRows(
  kind: CatalogKind,
  near: NearItem[],
  byId: Map<number, CatalogItem>,
  catName: (id: number) => string,
  nameOf: (id: number) => string,
): NearRow[] {
  return near.map((n) => {
    const its = n.ids.map((id) => byId.get(id)).filter((x): x is CatalogItem => !!x);
    const head = its[0];
    const via = shortName(nameOf(n.viaId));
    const where = kind === "app" ? t("cat.hint.dir", { dir: via }) : t("members.near.domain", { name: via, domain: n.domain ?? "" }).trim();
    const count = n.ids.length < 2 ? "" : kind === "app" ? tn("members.near.nPrograms", n.ids.length) : nItems(kind, n.ids.length);
    return {
      key: head ? itemKey(head) : `n${n.id}`,
      ids: n.ids,
      name: n.name,
      short: shortName(n.name),
      iconFile: head?.iconFile ?? "",
      sub: [count, catName(n.catId), where].filter(Boolean).join(" · "),
      period: its.reduce((s, x) => s + x.period, 0),
      prev: its.reduce((s, x) => s + x.prev, 0),
      total: n.total,
      lastDay: n.lastDay,
      catId: n.catId,
      via,
    };
  });
}

// ------------------------------------------------------------------ wording

/** Exact to the minute (facts): `12h 1m` · `44m` · `<1m` · `0`. */
export function durx(sec: number): string {
  if (sec <= 0) return "0";
  const m = Math.round(sec / 60);
  if (m < 1) return "<1m";
  if (m < 60) return `${m}m`;
  const h = Math.floor(m / 60);
  const mm = m % 60;
  if (h >= 100) return `${Math.round(m / 60)}h`;
  return mm ? `${h}h ${mm}m` : `${h}h`;
}
/** All-time totals: `1030h` (>= 10 h), else exact. */
export const durBig = (sec: number) => (sec >= 36000 ? `${Math.round(sec / 3600)}h` : durx(sec));
/** `2024/5/24`. */
export const ymdText = (d: string) => (d ? dateText("date.ymdNum", d) : "—");
/** Change-list date: `11/19` this year, `2025/5` before. */
export function whenText(d: string, now: Date = today()): string {
  return d ? dateText(+d.slice(0, 4) === now.getFullYear() ? "date.mdNum" : "date.ymNum", d) : "";
}
/** `早上 9 点` / `中午 12 点` / `下午 3 点` / `晚上 10 点`: 早上 lasts until noon here. */
export function clockWord(h: number): string {
  if (h < 12) return t("clock.w.morning", { h });
  if (h === 12) return t("clock.w.noon");
  return t(h < 18 ? "clock.w.afternoon" : "clock.w.evening", { h: h - 12 });
}
/** 本期 column header. */
export const nowHeader = (w: CatWords) => t("period.nowHead", { period: w.pw });
/** 上期 column header: `上周这时` reads `上周同期` in a column (§8.3), the rest as the facts word. */
export const prevHeader = (w: CatWords) => (w.period === "week" && w.live ? t("period.prevHead.week") : t("period.prevHead", { period: w.prev }));
