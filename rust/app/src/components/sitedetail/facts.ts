// 全部记录 rows of the site identity card (mock vA ident(), site branch). Values are small HTML strings
// (<b> = strong, <span class="m"> = muted); every name that comes from data is escaped.
import { t, th, tn } from "../../i18n";
import { dateRange, num } from "../../i18n/fmt";
import type { SiteDetail } from "../../lib/api";
import { displayName } from "../../lib/actions";
import { esc } from "../../lib/charts";
import { dur, md, relHour, splitHour, ymdShort } from "../../lib/detail";
import { today, ymd } from "../../lib/time";

export interface FactRow {
  k: string;
  /** HTML */
  v: string;
  /** hover text: the detail a narrow window leaves out */
  tip?: string;
}

const muted = (s: string) => `<span class="m">${esc(s)}</span>`;
/** 6 天 · 10/5–10/10, the part behind the dot muted. */
const withNote = (v: string, note: string) => esc(v) + muted(` · ${note}`);

/** `short` (narrow window): bracketed notes and "按小时估算" move into the row's hover text. */
export function siteFactRows(d: SiteDetail, short = false): FactRow[] {
  const f = d.facts;
  const rows: FactRow[] = [];
  const add = (k: string, v: string, tip?: string) => rows.push({ k, v, tip });
  if (!f.first) {
    add(t("detail.fact.first.site"), muted(t("detail.never.site")));
    return rows;
  }
  const first = splitHour(f.first);
  add(t("detail.fact.first.site"), th("detail.fact.dateHour", { date: ymdShort(first.day), h: first.hour }));
  const last = splitHour(f.last);
  const webEnd = d.dataEnd ? d.dataEnd.slice(0, 10) : "";
  if (webEnd && webEnd < ymd(today())) {
    const at = { date: md(last.day), h: last.hour };
    if (short) add(t("detail.fact.last.site"), esc(t("clock.dateHour", at)), t("detail.webEnd", { date: md(webEnd) }));
    else add(t("detail.fact.last.site"), th("detail.fact.lastEnd", { ...at, end: md(webEnd) }));
  } else add(t("detail.fact.last.site"), esc(relHour(f.last)));
  add(t("apps.col.ever"), `<b>${esc(dur(f.total))}</b>`);
  add(t("detail.fact.days.site"), th("detail.fact.daysOf.site", { n: f.days, m: f.span }));
  const subs = d.grouped ? d.members.length - 1 : 0;
  const pages = t("detail.count", { n: num(d.urlCountAll) });
  add(t("detail.fact.pages"), subs > 0 ? withNote(pages, tn("detail.fact.subdomains", subs)) : esc(pages));
  add(t("detail.fact.avg.site"), esc(dur(f.avg)));
  if (f.peakShare > 0) add(t("detail.fact.usual"), th("detail.fact.usualAt", { a: f.peakHour, b: (f.peakHour + 3) % 24 || 24, p: Math.round(f.peakShare * 100) }));
  if (f.bestDay) add(t("detail.fact.best"), esc(ymdShort(f.bestDay)) + muted(" · ") + esc(dur(f.bestSecs)));
  const lr = f.longestRun;
  add(t("detail.fact.longest.site"), lr && lr.days > 1 ? withNote(tn("common.nDays", lr.days), dateRange(lr.from, lr.to, "days")) : esc(t("detail.fact.noStreak")));
  if (f.currentRun && f.currentRun.days > 1) add(t("detail.fact.current"), esc(tn("common.nDays", f.currentRun.days)));
  const g = f.longestGap;
  if (g && g.days > 0) add(t("detail.fact.gap.site"), withNote(tn("common.nDays", g.days), t("detail.fact.gapIn", { range: dateRange(g.from, g.to, "week") })));
  if (f.rank) add(t("detail.fact.rank", { y: f.rankYear }), th(short ? "detail.fact.rankShort" : "detail.fact.rankOf.site", { n: f.rank, total: f.ranked }));
  const w30 = (v: number) => (v <= 0 ? t("detail.notUsed.site") : v < 60 ? t("detail.fact.hardly.site") : dur(v));
  add(tn("period.lastDays", 30), f.last30 || f.prev30 ? withNote(w30(f.last30), t("detail.fact.before30", { dur: w30(f.prev30) })) : muted(t("detail.fact.none30.site")));
  const bt = d.browsers.reduce((s, b) => s + b.secs, 0);
  const b0 = d.browsers.find((b) => b.appId >= 0);
  if (b0 && bt > 0) {
    const app = b0.appId > 0 ? d.apps.find((a) => a.id === b0.appId) : undefined;
    const name = app ? t("detail.fact.browserIn", { name: displayName(app) }) : t("detail.fact.browserMany");
    const p = Math.round((100 * b0.secs) / bt);
    if (short) add(t("detail.fact.browser"), withNote(name, `${p}%`), t("detail.fact.byHour"));
    else add(t("detail.fact.browser"), withNote(name, t("detail.fact.byHourNote", { p })));
  }
  return rows;
}
