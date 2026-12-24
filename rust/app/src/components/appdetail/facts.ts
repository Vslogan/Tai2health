// 全部记录 rows of the identity card (vA gen.py ident()): plain key / value pairs over all history.
import { t, th, tn } from "../../i18n";
import { dateRange } from "../../i18n/fmt";
import type { DetailFacts } from "../../lib/api";
import { esc } from "../../lib/charts";
import { dur, relHour, ymdShort } from "../../lib/detail";

/** `v` is HTML: `<b>` and `<span class="m">` (muted). */
export interface Fact {
  k: string;
  v: string;
}
const bold = (s: string) => `<b>${esc(s)}</b>`;
const muted = (s: string) => `<span class="m">${esc(s)}</span>`;
/** 6 天 · 10/5–10/10, the part behind the dot muted. */
const withNote = (v: string, note: string) => esc(v) + muted(` · ${note}`);

/** `short` (narrow window): long muted tails shrink so the rows are never cut with "…". `linked` = all-time seconds
 *  credited through a 关联 group (not in 一共 or any total), shown as its own row when > 0. */
export function identityFacts(f: DetailFacts, short = false, linked = 0): Fact[] {
  const rows: Fact[] = [];
  const add = (k: string, v: string) => rows.push({ k, v });
  const addLinked = () => linked > 0 && add(t("detail.fact.linked"), short ? esc(dur(linked)) : withNote(dur(linked), t("detail.fact.linkedNote")));
  if (!f.first) {
    add(t("apps.col.ever"), esc(t("detail.never.app")));
    addLinked();
    return rows;
  }
  add(t("detail.fact.first.app"), th("detail.fact.dateHour", { date: ymdShort(f.first.slice(0, 10)), h: Number(f.first.slice(11, 13)) }));
  add(t("detail.fact.last.app"), esc(relHour(f.last)));
  add(t("apps.col.ever"), bold(dur(f.total)));
  addLinked();
  add(t("detail.fact.days.app"), th("detail.fact.daysOf.app", { n: f.days, m: f.span }));
  add(t("detail.fact.avg.app"), esc(dur(f.avg)));
  add(t("detail.fact.usual"), th("detail.fact.usualAt", { a: f.peakHour, b: (f.peakHour + 3) % 24 || 24, p: Math.round(f.peakShare * 100) }));
  if (f.bestSecs) add(t("detail.fact.best"), withNote(ymdShort(f.bestDay), dur(f.bestSecs)));
  const lr = f.longestRun;
  add(t("detail.fact.longest.app"), lr && lr.days > 1 ? withNote(tn("common.nDays", lr.days), dateRange(lr.from, lr.to, "days")) : esc(t("detail.fact.noStreak")));
  if (f.currentRun && f.currentRun.days > 1) add(t("detail.fact.current"), esc(tn("common.nDays", f.currentRun.days)));
  const g = f.longestGap;
  if (g) add(t("detail.fact.gap.app"), withNote(tn("common.nDays", g.days), short ? t("detail.fact.gapFrom", { date: ymdShort(g.from) }) : t("detail.fact.gapIn", { range: dateRange(g.from, g.to, "week") })));
  if (f.rank) add(t("detail.fact.rank", { y: f.rankYear }), th(short ? "detail.fact.rankShort" : "detail.fact.rankOf.app", { n: f.rank, total: f.ranked }));
  const w30 = (v: number) => (v <= 0 ? t("detail.notUsed.app") : v < 60 ? t("detail.fact.hardly.app") : dur(v));
  add(tn("period.lastDays", 30), f.last30 || f.prev30 ? withNote(w30(f.last30), t("detail.fact.before30", { dur: w30(f.prev30) })) : muted(t("detail.fact.none30.app")));
  return rows;
}
