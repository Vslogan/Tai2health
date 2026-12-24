// 明细 list (design 14 §13): the flat entry list the list card virtualises — table rows (optionally under 最近使用
// dividers) or the hour-grouped feed (day header → hour header → rows, like the old 网站 page's history feed).
import type { WebHistoryRow } from "../../lib/insights";
import { t } from "../../i18n";
import { dateText } from "../../i18n/fmt";
import { lastUsedBucket, normText, type CatalogItem } from "../../lib/catalog";
import { dayTitle, pad2 } from "../web/webUtil";

export type Entry =
  /** `prior`: a day before the selected single day (the feed keeps going like a browser history) */
  | { k: "day"; key: string; label: string; n: number; secs: number; prior?: boolean }
  | { k: "hour"; key: string; label: string; n: number; secs: number; partial: boolean }
  | { k: "bucket"; key: string; label: string; n: number }
  /** feed: the selected day has nothing yet ("今天还没有记录 · 下面是 12/18") */
  | { k: "note"; key: string; label: string }
  /** table row */
  | { k: "row"; key: string; item: CatalogItem }
  /** feed: one app in one clock hour ("yyyy-MM-dd HH") */
  | { k: "app"; key: string; hour: string; item: CatalogItem; secs: number }
  /** feed: one page (site + title) in one clock hour; `item` = its site (null: not in the catalogue); `secs` = summed
   *  over the merged visits, `urls` = their distinct URLs (tooltip) */
  | { k: "page"; key: string; hour: string; page: WebHistoryRow; item: CatalogItem | null; secs: number; urls: string[] };
export type RowEntry = Extract<Entry, { k: "row" | "app" | "page" }>;

/** px per entry kind. */
export const ENTRY_H: Record<Entry["k"], number> = { day: 30, hour: 24, bucket: 26, note: 28, row: 30, app: 28, page: 28 };

export const isRowEntry = (e: Entry): e is RowEntry => e.k === "row" || e.k === "app" || e.k === "page";
/** The id a row acts on (selection, category, detail page): app id / site id (0 = a page without a site). */
export const entryId = (e: RowEntry): number => (e.k === "page" ? e.page.siteId : e.item.id);

/** One feed row before grouping. `hour` = "yyyy-MM-dd HH" (13 chars); `uid` counts distinct items per day. */
export interface FeedIn {
  hour: string;
  secs: number;
  uid: string;
  e: RowEntry;
}

/** Newest-hour-first rows → [day header] · hour header · rows (most seconds first). Hour / day totals cap each clock
 *  hour at 60 m (pages of one hour may overlap).
 *  `multiDay`: a day header above every day. `focusDay` (single-day period): that day carries no header (the context
 *  line names it); earlier days that follow get a faint `prior` header, and when the focus day has no rows at all a
 *  note row says so (`focusWord` = 今天 / 12/14, inside a sentence). `partialLast`: more rows are still to be loaded → the last hour's
 *  count gets a "+". `priorBefore`: days before it are the faint lead-in of a running period. */
export function groupByHour(
  list: FeedIn[],
  opt: { multiDay: boolean; partialLast: boolean; focusDay?: string; focusWord: string; priorBefore?: string },
): Entry[] {
  const out: Entry[] = [];
  let i = 0;
  let lastDay = "";
  let dayE: Extract<Entry, { k: "day" }> | null = null;
  let dayIds = new Set<string>();
  const fd = opt.focusDay;
  if (fd && list.length && list[0].hour.slice(0, 10) !== fd)
    out.push({ k: "note", key: "note" + fd, label: t("apps.feed.none", { period: opt.focusWord, date: dateText("date.mdNum", list[0].hour) }) });
  while (i < list.length) {
    const h = list[i].hour;
    let j = i;
    let raw = 0;
    while (j < list.length && list[j].hour === h) raw += list[j++].secs;
    const secs = Math.min(3600, raw);
    const day = h.slice(0, 10);
    if (day !== lastDay) {
      lastDay = day;
      dayE = null;
      if (opt.multiDay || (fd && day !== fd)) {
        dayE = { k: "day", key: "d" + day, label: dayTitle(day), n: 0, secs: 0, prior: !!opt.priorBefore && day < opt.priorBefore };
        dayIds = new Set();
        out.push(dayE);
      }
    }
    const grp = list.slice(i, j).sort((a, b) => b.secs - a.secs);
    if (dayE) {
      dayE.secs += secs;
      for (const g of grp) dayIds.add(g.uid);
      dayE.n = dayIds.size;
    }
    const hh = Number(h.slice(11, 13));
    out.push({ k: "hour", key: "h" + h, label: `${pad2(hh)}:00 – ${pad2(hh + 1)}:00`, n: j - i, secs, partial: opt.partialLast && j === list.length });
    for (const g of grp) out.push(g.e);
    i = j;
  }
  return out;
}

/** Feed summary of the rows inside [from, to] (days, "yyyy-MM-dd"): distinct items (apps) or rows (pages) and the
 *  capped hour total — the context line's "17 个网页 · 25m". */
export function feedSummary(es: Entry[], from: string, to: string): { n: number; secs: number } {
  const ids = new Set<string>();
  let secs = 0;
  let inside = false;
  for (const e of es) {
    if (e.k === "hour") {
      const d = e.key.slice(1, 11);
      inside = d >= from && d <= to;
      if (inside) secs += e.secs;
    } else if (inside && e.k === "app") ids.add("a" + e.item.id);
    else if (inside && e.k === "page") ids.add(e.key);
  }
  return { n: ids.size, secs };
}

/** Table rows sorted by 最近使用 → divider per last-used bucket (今天 · 昨天 · … · 12 月 · 2025 年) with its count. */
export function withBuckets(rows: CatalogItem[], now: Date): Entry[] {
  const out: Entry[] = [];
  const b = rows.map((r) => lastUsedBucket(r.lastUsed, now));
  let i = 0;
  while (i < rows.length) {
    let j = i;
    while (j < rows.length && b[j] === b[i]) j++;
    out.push({ k: "bucket", key: `b${i}|${b[i]}`, label: b[i], n: j - i });
    for (let k = i; k < j; k++) out.push({ k: "row", key: rows[k].kind + rows[k].id, item: rows[k] });
    i = j;
  }
  return out;
}

export const plainEntries = (rows: CatalogItem[]): Entry[] => rows.map((r) => ({ k: "row", key: r.kind + r.id, item: r }));

/** Search on a page row: every term in title / url / domain / alias / site name (case- and width-insensitive). */
export function matchPage(p: WebHistoryRow, site: CatalogItem | null, q: string): boolean {
  const terms = q.normalize("NFKC").toLowerCase().split(/\s+/).filter(Boolean);
  if (!terms.length) return true;
  const hay = normText([p.title, p.url, p.domain, p.siteAlias, site?.name ?? ""].join("\u0001"));
  return terms.every((t) => hay.includes(t));
}

/** "yyyy-MM-dd HH…" → "yyyy-MM-dd HH". */
export const hourOf = (t: string) => t.slice(0, 13);
