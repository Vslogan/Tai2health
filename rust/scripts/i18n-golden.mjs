// The Chinese texts the UI's modules build, compared with the ones from before the texts moved to language files.
//   node rust/scripts/i18n-golden.mjs compare   every text must be the same (CI); then the English sentences of 洞察 must
//                                               have no Chinese and nothing left unfilled
//   node rust/scripts/i18n-golden.mjs write     take the present texts as right: only for a wanted change of wording
//   node rust/scripts/i18n-golden.mjs print en  show the same texts in another language, to read them through
// Cases have fixed names. When a function changes its parameters, its line here changes and the texts do not.

import { readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { backend } from './i18n-data.mjs';
import { openUi } from './i18n-host.mjs';

const FILE = join(dirname(fileURLToPath(import.meta.url)), 'i18n-golden.json');
const M = 60;
const H = 3600;
const D = (s) => new Date(+s.slice(0, 4), +s.slice(5, 7) - 1, +s.slice(8, 10));

let out = {};
function put(name, value) {
  if (name in out) throw new Error(`two cases are called ${name}`);
  out[name] = JSON.parse(JSON.stringify(value ?? null));
}

const SELS = {
  'day/today': ['day', '2026-12-16'],
  'day/yesterday': ['day', '2026-12-15'],
  'day/this-year': ['day', '2026-12-05'],
  'day/last-year': ['day', '2025-03-09'],
  'week/now': ['week', '2026-12-16'],
  'week/last': ['week', '2026-12-08'],
  'week/two-months': ['week', '2026-12-01'],
  'week/two-years': ['week', '2025-12-31'],
  'month/now': ['month', '2026-12-16'],
  'month/past': ['month', '2026-11-03'],
  'month/january': ['month', '2026-01-20'],
  'month/last-year': ['month', '2025-06-20'],
  'year/now': ['year', '2026-12-16'],
  'year/past': ['year', '2025-05-01'],
  'custom/live': ['custom', '2026-11-20', '2026-12-16'],
  'custom/past': ['custom', '2026-12-01', '2026-12-09'],
  'custom/one-day': ['custom', '2026-12-03', '2026-12-03'],
  'custom/two-years': ['custom', '2025-06-01', '2026-05-31'],
};
const sels = Object.entries(SELS).map(([k, [period, a, e]]) => [k, { period, anchor: D(a), end: e ? D(e) : null }]);
const LENGTHS = [0, 8, 59, 60, 170, 310, 600, 45 * M, 52 * M, H, H + 3 * M, H + 12 * M, 1.5 * H, H + 50 * M, 2 * H + 3 * M, 9 * H + 59 * M, 10 * H, 47 * H, 99 * H, 100 * H, 3437 * H];
/** [time, usual] pairs that reach every branch of the comparing sentences. */
const PAIRS = [
  [0, 0], [12 * M, M], [2 * M, M], [30, 6 * M], [40 * M, 41 * M], [100 * M, 95 * M], [5 * H, 2 * H], [9 * H, 2 * H], [175 * M, 100 * M], [80 * M, 60 * M], [110 * M, 60 * M],
  [150 * M, 100 * M], [45 * M, 60 * M], [100 * M, 150 * M], [50 * M, 90 * M], [40 * M, 90 * M], [30 * M, 100 * M], [22 * M, 100 * M], [12 * M, 100 * M], [5 * M, 100 * M],
];
const pairName = ([x, u]) => `${Math.round(x / 6) / 10}m-of-${Math.round(u / 6) / 10}m`;

async function time(ui) {
  const m = await ui.load('lib/time.ts');
  const { dateRange, dateText } = await ui.load('i18n/fmt.ts');
  const { periodName, prevIn } = await ui.load('lib/period.ts');
  for (const [k, s] of sels) {
    const r = m.rangeOf(s.period, s.anchor, s.end);
    put(`time.periodLabel/${k}`, m.periodLabel(s.period, s.anchor, s.end));
    put(`time.periodLabel/${k}/short`, m.periodLabel(s.period, s.anchor, s.end, true));
    const one = r.start.getTime() === r.end.getTime();
    const n = m.spanDays(r);
    put(`time.range/${k}`, [m.rangeShort(r), one ? dateText(r.start.getFullYear() === 2026 ? 'date.md' : 'date.ymd', r.start) : dateRange(r.start, r.end, 'long'), periodName({ id: 'days', a: '', b: '', n }), prevIn({ id: 'days', d: '', n })]);
  }
  put('time.periodName', Object.fromEntries(['day', 'week', 'month', 'year', 'custom'].map((p) => [p, m.unitName(p)])));
  for (let i = 0; i < 7; i++) put(`time.weekdayName/${i}`, m.weekdayName(D(`2026-12-${14 + i}`)));
  for (const s of LENGTHS) put(`time.dur/${s}`, [m.dur(s), m.dur(s, true)]);
}

/** A website counted in an app category, as the categories pages get it. */
const siteShare = (id, catId, period) => ({
  id, catId, site: { id, title: `Site ${id}`, domain: `s${id}.com`, alias: '', iconFile: '', categoryId: 0 }, period, prev: 0, total: 2 * period, d30: Array(30).fill(1), months: [1, 2],
  firstDay: '2026-12-01', lastDay: '2026-12-16', lastUsed: '2026-12-16 10:00',
});
const row = (id, over = {}) => ({
  kind: 'app', id, name: `App ${id}`, sub: '', key: `app${id}`, iconFile: '', categoryId: 0, firstDay: '2024-01-01', lastDay: '2026-12-16', lastUsed: '2026-12-16 10:00',
  days: 5, total: 100 * H, period: 0, prev: 0, hidden: false, ignored: false, ...over,
});

async function catalog(ui) {
  const m = await ui.load('lib/catalog.ts');
  const { nonePrev } = await ui.load('lib/period.ts');
  const keys = ['last', 't', 'ever', 'first', 'name', 'cat', 'cmp', 'nd'];
  for (const [k, s] of sels) {
    put(`catalog.words/${k}`, {
      period: m.periodWord(s), scope: m.scopeLabel(s), sort: keys.map((x) => m.sortLabel(x, s)), header: m.periodHeader(s), cmp: m.cmpHeader(s), none: nonePrev(s, 'list'), trend: m.trendHeader(s),
    });
  }
  const now = new Date(2026, 11, 16, 14, 30);
  const last = ['2026-12-16 14:29', '2026-12-16 13:40', '2026-12-16 02:00', '2026-12-15 20:00', '2026-12-14 09:00', '2026-12-13 09:00', '2026-12-12 09:00', '2026-12-08 09:00', '2026-11-30 09:00', '2025-12-17 09:00'];
  for (const t of last) put(`catalog.lastUsed/${t}`, [m.lastUsedText(t, now), m.lastUsedBucket(t, now)]);
  // a Friday: earlier days of the week are more than two days away
  put('catalog.lastUsed/this-week', m.lastUsedBucket('2026-12-14 09:00', new Date(2026, 11, 18, 12)));
  for (const d of ['2026-05-20', '2024-05-24']) put(`catalog.firstDay/${d}`, m.firstDayText(d, now));
  for (const s of LENGTHS) put(`catalog.durShort/${s}`, m.durShort(s));
  put('catalog.share', [m.shareText(20, 1000), m.shareText(40, 90000), m.shareText(400, 1000), m.shareText(40, 0)]);
  for (const [k, s] of sels) {
    const start = m.catalogRange(s).start;
    const cell = (period, prev, over = {}) => m.cmpCell(row(1, { period, prev, ...over }), s, start);
    put(`catalog.cmpCell/${k}`, [cell(0, 0), cell(H, 0, { firstDay: start }), cell(H, 0), cell(0, H), cell(0, 30), cell(H, H + 60), cell(3 * H, H), cell(90 * M, H), cell(H, 2 * H)]);
  }
  const names = ['微信', 'QQ音乐', 'Code', 'claude', '安装程序', '10 秒', 'Édith', '阿里云盘', 'Zed'];
  put('catalog.sortByName', m.sortRows(names.map((name, i) => row(i, { name })), { key: 'name', dir: 'asc' }).map((r) => r.name));
  for (const n of ['Google Chrome', 'Telegram Desktop', 'Windows 资源管理器', 'Signin Ap-northeast-1', 'Bilibili T', 'Goofish', 'Foo Bar (x64)', '某某（测试版）', 'Microsoft Loop', 'BaiduNetdisk', 'mspaint.exe', 'WeChatAppEx']) put(`catalog.shortName/${n}`, m.shortName(n));
}

async function detail(ui) {
  const m = await ui.load('lib/detail.ts');
  const { t } = await ui.load('i18n/index.ts');
  const { prevName, prevRef } = await ui.load('lib/period.ts');
  put('detail.words', { verb: [m.verb('app'), m.verb('site')], item: [t('common.app'), t('common.site')], note: m.usualNote(), runs: m.runBins(), urls: m.urlBins() });
  for (const s of LENGTHS) put(`detail.dur/${s}`, [m.dur(s), m.dur(s, true)]);
  for (const d of ['2026-12-13', '2025-06-27']) put(`detail.day/${d}`, [m.md(d), m.ymdShort(d), m.weekday(d)]);
  put('detail.hourWord', [6, 12, 23, 24, 25, 30].map((h) => m.hourWord(h)));
  for (const k of ['2026-12-16 13', '2026-12-15 23', '2026-12-13 08', '2026-12-02 08', '2025-06-27 08']) put(`detail.relHour/${k}`, m.relHour(k));
  for (const [k, s] of sels) {
    put(`detail.period/${k}`, [m.periodShort(s), prevName(prevRef(s, 'detail'))]);
    const p = (total, ref) => ({ total, prev: ref ?? 0, usual: ref });
    for (const kind of ['app', 'site']) {
      put(`detail.compare/${k}/${kind}`, [p(H, null), p(H, 0), p(0, H), p(0, 0), p(H, H), p(3 * H, H), p(2.7 * H, H), p(1.5 * H, H), p(0.5 * H, H)].map((x) => m.compareText(x, s, kind)).map((c) => ({ ...c, text: c.text.replace(/^([比是和]) (?=\d)/, '$1') })));
    }
    const r = m.detailArgs(s);
    put(`detail.window/${k}`, [m.windowFor(s, r.start, r.end), m.windowFor(s, '2026-11-17', '2026-12-16'), m.windowFor(s, '2026-09-18', '2026-12-16'), m.windowFor(s, '2026-12-01', '2026-12-13'), m.windowFor(s, '2024-01-01', '2026-12-13', '2024-02-01')]);
  }
  const trend = { hour: ['2026-12-14 00', '2026-12-14 18', '2026-12-15 00', '2026-12-15 01'], day: ['2026-12-01', '2026-12-13'], month: ['2026-01', '2026-11'] };
  for (const [unit, keys] of Object.entries(trend)) {
    const t = { unit, keys };
    put(`detail.trend/${unit}`, [m.trendDesc(t, 'app'), m.trendDesc(t, 'site'), ...keys.map((_, i) => m.trendKeyLabel(t, i))]);
  }
  put('detail.rank', ['app', 'site'].flatMap((k) => [m.rankText({ rank: 1, ranked: 10, total: 46, all: 100 }, k), m.rankText({ rank: 9, ranked: 10, total: 1, all: 1000 }, k), m.rankText({ rank: null }, k)]));
  put('detail.coMultiplier', [[0.5, null], [0.5, 0], [0.7, 0.5], [0.9, 0.05], [0.5, 0.5]].map(([a, b]) => m.coMultiplier(a, b)).map((x) => x && m.coText(x)));
}

const CATS = [[1, '工作'], [2, 'AI'], [3, '游戏'], [4, 'python']].map(([id, name]) => ({ id, name, iconFile: '', color: '#336699', isDirectoryMatch: false, directories: [] }));

async function categories(ui) {
  const m = await ui.load('lib/categories.ts');
  const { nonePrev, periodName, periodRef } = await ui.load('lib/period.ts');
  const { state } = await ui.load('lib/store.ts');
  state.categories = CATS;
  state.webCategories = CATS.slice(0, 2);
  const catName = (id) => CATS.find((c) => c.id === id)?.name ?? '?';
  put('categories.names', { app: m.catInfos('app').map((c) => c.name), site: m.catInfos('site').map((c) => c.name), word: CATS.map((c) => m.catNameWord(c.name)), noun: [m.itemNoun('app'), m.itemNoun('site')] });
  for (const [k, s] of sels) {
    const { pw, prev, tag, live } = m.catWords(s);
    const pwLong = periodName(periodRef(s, s.period === 'week' ? 'word' : 'cat'));
    put(`categories.words/${k}`, { pw, pwLong, prev, prevNone: nonePrev(s, 'cat'), tag, tagNarrow: tag.split(' · ')[1], live });
    put(`categories.cmp/${k}`, [[0, 0], [H, 0], [0, H], [H, H + 300], [3 * H, H], [90 * M, H], [H, 2 * H]].map(([a, b]) => m.cmpWord(a, b, s)));
  }
  for (const d of ['', '2026-12-16', '2026-12-15', '2026-12-06', '2025-11-02']) put(`categories.day/${d || 'never'}`, [m.lastText(d), m.sinceText(d), m.recentText(d)]);
  const app = (id, name, categoryId, period) => ({ app: { id, name, alias: '', description: '', file: '', iconFile: '', categoryId }, firstDay: '2026-12-01', lastDay: '2026-12-16', lastUsed: '2026-12-16 10:00', days: 3, total: 2 * period, period, prev: 0, background: false, ignored: false });
  const shared = { items: [app(7, 'chrome', 0, 5 * H), app(8, 'Code', 1, H)], month0: '2026-11', sites: [siteShare(12, 1, 2 * H), siteShare(13, 2, 600), siteShare(14, 2, 0)], browsers: [{ id: 7, period: 2 * H + 600, prev: 0, total: 4 * H + 1200, d30: Array(30).fill(2), months: [1, 4] }],
    hosts: [{ id: 8, period: 1500, prev: 0, total: 3000, d30: Array(30).fill(1), months: [0, 1] }],
    windows: [{ ...siteShare(0, 2, 1500), app: 8, count: 3 }] };
  const items = m.sharedItems(shared);
  const monthly = new Map([[7, [5, 5]], [8, [1, 1]]]);
  m.shareSeries(monthly, shared, 'months', 2);
  put('categories.shared', {
    items: items.map((i) => [i.kind, m.codeSite(i.id) ?? i.id, i.name, i.categoryId, i.period, i.total]),
    taken: m.takenText(items),
    takenWindows: m.takenText([items[1]]),
    none: m.takenText([items[2]]),
    paths: items.map((i) => m.itemPath('app', i.id)),
    rows: m.groupCatalog('app', items, { cats: [] }).map((r) => [r.info.name, r.members, r.sites, r.period, r.rows.map((x) => x.key)]),
    members: [m.nMembers('app', 9, 3), m.nMembers('app', 9, 0), m.nMembers('app', 0, 3), m.nMembers('app', 0, 0), m.nMembers('app', 1, 1), m.nMembers('app', 9, 0, 2), m.nMembers('app', 0, 0, 1)],
    selected: m.nRows('app', [{ ids: [7] }, { ids: [m.siteCode(12)] }]),
    series: [...monthly].map(([id, v]) => [m.codeSite(id) ?? id, v]),
    link: m.itemLink('app', m.titleCode(8), { p: 'day' }),
    titleCodes: [m.codeTitle(-1), m.codeTitle(1), m.codeTitle(m.titleCode(1)), m.codeTitle(m.siteCode(1)), m.codeSite(m.titleCode(1))],
    codes: [m.codeSite(-1), m.codeSite(1), m.codeSite(m.siteCode(1)), m.codeSite(-2_000_000_000)],
  });
  put('categories.hours', [0, 20, 45 * M, 8.4 * H, 679 * H].map((s) => m.hoursText(s)));

  const unc = (over, ids = [1]) => ({ ids, name: 'X', short: 'X', period: 0, total: 0, recent: 0, first: '', last: '', hint: { id: 1, name: 'X', total: 0, recent: 0, first: '', last: '', installer: false, local: false, ...over } });
  const nameOf = () => 'Telegram Desktop';
  for (const kind of ['app', 'site']) {
    put(`categories.hint/${kind}`, [
      m.hintWord(kind, unc({}, [1, 2]), catName, nameOf),
      m.hintWord(kind, unc({ like: { catId: 2, exampleId: 9 } }), catName, nameOf),
      m.hintWord(kind, unc({ like: { catId: 2, exampleId: 9 } }), catName, nameOf, true),
      m.hintWord(kind, unc({}), catName, nameOf, false, 'QQ'),
      m.hintWord(kind, unc({ same: { catId: 3, n: 4 } }), catName, nameOf),
      m.hintWord(kind, unc({}), catName, nameOf),
    ]);
  }

  const months = (a, b) => Array.from({ length: 13 }, (_, i) => ({ month: `m${i}`, total: 100, by: new Map([[1, a(i)], [2, b(i)], [0, 100 - a(i) - b(i)]]) }));
  const flat = () => 20;
  put('categories.trendFoot', {
    flat: m.trendFoot(months(flat, flat), [1, 2], catName),
    doubled: m.trendFoot(months((i) => (i < 6 ? 10 : 20), flat), [1, 2], catName),
    times: m.trendFoot(months((i) => (i < 6 ? 5 : 40), flat), [1, 2], catName),
    'up-and-down': m.trendFoot(months((i) => (i < 6 ? 30 : 42), (i) => (i < 6 ? 40 : 25)), [1, 2], catName),
    gone: m.trendFoot(months(flat, (i) => (i < 6 ? 40 : 2)), [1, 2], catName),
    'from-nothing': m.trendFoot(months((i) => (i < 7 ? 0 : 30), flat), [1, 2], catName),
    'new-user': m.trendFoot(months(flat, flat).map((x, i) => (i < 9 ? { ...x, total: 0, by: new Map() } : x)), [1, 2], catName),
  });

  const series = (at, v) => Array.from({ length: 24 }, (_, i) => (at.includes(i) ? v : 0));
  const cat = (id, first, last, months, over = {}) => ({ id, first, last, lastAny: last, total: 200 * H, members: 3, months, topFirst: 11, topLast: 12, ...over });
  const item = (name, ids, catId, allUnc, first, last, months, total = 150 * H) => ({ name, ids, catId, allUnc, first, last, total, months });
  const timeline = {
    first: '2025-01-03', last: '2026-12-16', month0: '2025-01',
    cats: [cat(0, '2025-01-03', '2026-12-16', series([1], H)), cat(1, '2025-03-10', '2026-12-16', series([2, 3], 5 * H)), cat(3, '2025-01-04', '2026-09-01', series([4], 80 * H)), cat(4, '2025-06-01', '2026-10-10', series([5], 30 * H))],
    items: [
      item('Visual Studio Code', [11], 1, false, '2025-03-10', '2026-12-16', series([2, 3], 9 * H)),
      item('Telegram Desktop', [12], 3, false, '2025-04-01', '2026-08-01', series([3, 7], 20 * H).map((v, i) => (i === 7 ? 2 * v : v))),
      item('Claude', [13, 14], 0, true, '2026-05-01', '2026-12-16', series([16, 17], 40 * H)),
      item('旧应用', [15], 9, true, '2025-05-01', '2025-12-20', series([4], 120 * H), 300 * H),
    ],
  };
  for (const kind of ['app', 'site']) put(`categories.events/${kind}`, m.detectEvents(kind, timeline, catName, () => '无名').map((e) => [e.kind, e.month, e.head, e.ctx]));

  const year = { year: 2026, years: [2026], first: '2026-05-24', last: '2026-12-14', days: [] };
  const days = m.heatDays(year, true, 'site');
  put('categories.dashed', ['pre', 'fut', 'gap'].flatMap((s) => [m.dashedText(s, days, year), m.dashedText(s, days, year, true)]).concat(m.dashedText('fut', days.slice(0, -14), year)));
}

const textOf = (html) => String(html).replace(/<[^>]*>/g, '|').replace(/\|+/g, '|');

async function charts(ui, back) {
  const m = await ui.load('lib/charts.ts');
  const { weekdays } = await ui.load('i18n/fmt.ts');
  put('charts.words', { days: weekdays('short'), short: weekdays('narrow'), cats: m.appCats().map((c) => c.name), web: m.webCats().map((c) => c.name), avg: m.avgMarkLine(5).label.formatter });
  for (const d of ['2026-03-14', '2025-03-14']) put(`charts.dateTitle/${d}`, m.dateTitle(d));
  put('charts.numbers', { compact: [5, 1234, 12345, 1234567].map((n) => m.compactNum(n)), delta: [null, 0, 12.5, -3, 1234].map((n) => m.fmtDelta(n)), hours: [0, 9.5, 24].map((h) => m.hhmm(h)), axis: [50, 1000, 90000].map((s) => m.durTicks(s).ticks.map(m.durTicks(s).fmt)) });
  put('charts.durShort', LENGTHS.map((s) => m.durShort(s)));
  put('charts.buckets', [[0, 10], [10, 30], [30, 60], [60, 180], [600, 1800], [1800, null]].map(([minSec, maxSec]) => m.bucketText({ minSec, maxSec })));
  for (const [kind, t] of [['hour', '2026-12-14 09:00:00'], ['day', '2026-12-14 00:00:00'], ['month', '2026-11-01 00:00:00']]) put(`charts.label/${kind}`, [m.bucketLabel(t, kind), m.bucketLabel(t, kind, 'week'), m.tooltipTitle(t, kind)]);
  const items = [9, 8, 7, 6, 5].map((value, i) => ({ id: i + 1, name: `n${i}`, value: value * H, color: '#112233' }));
  put('charts.other', { top: m.topNWithOther(items, 2).map((x) => x.name), donut: m.collapseOther(items, 3).map((x) => x.name), rows: textOf(m.tipCatRows(items, undefined, 2)), groups: m.hierFromApps(back.apps.map((app, i) => ({ app, seconds: 9999 - i })), CATS, 3).map((g) => [g.name, g.children.map((c) => c.name)]) });
  const buckets = [1, 2, 3].map((h, i) => ({ time: `2026-12-${14 + i} 00:00:00`, seconds: h * H }));
  put('charts.tip', textOf(m.periodBarOption({ buckets, kind: 'day', avg: true }).tooltip.formatter([{ dataIndex: 2 }])));
}

async function actions(ui, back) {
  const m = await ui.load('lib/actions.ts');
  const { menu, dialog, resolveDialog } = await ui.load('lib/ui.ts');
  const { state, toasts, categoryOf, webCategoryOf } = await ui.load('lib/store.ts');
  const rem = await ui.load('lib/reminders.ts');
  put('store.names', [categoryOf(99).name, webCategoryOf(99).name]);
  put('reminders.words', { kinds: Object.fromEntries(['app', 'site', 'category', 'siteCategory'].map((k) => [k, rem.kindLabel(k)])), item: rem.reminderItem(rem.appTarget(back.apps[0])).label });

  const config = (white) => ({ Links: [{ Name: '一组', ProcessList: ['Code'] }], Reminders: [{ Kind: 'category', TargetId: 1 }], General: {}, Behavior: { IsWhiteList: white, IsURLWhiteList: white, URLWhiteList: [] } });
  let ignore = { ignored: false, byRegex: false, whiteListed: false };
  let white = false;
  const nothing = () => null;
  Object.assign(back.commands, { app_ignore_state: () => ignore, url_ignore_state: () => ignore, get_config: () => config(white), log_frontend: nothing });
  for (const c of ['set_app_alias', 'set_site_alias', 'set_list_entry', 'add_to_link']) back.commands[c] = nothing;
  // a year of an app with linked time, a website with sub-domains; nothing on a single day
  const cleared = (all, part) => ({ scope }) => (scope.kind === 'all' ? all : scope.start === scope.end ? { seconds: 0 } : part);
  back.commands.clear_app_preview = back.commands.clear_app = cleared({ seconds: 3275 * H, linkSeconds: 0 }, { seconds: 11 * H + 10 * M, linkSeconds: 30 * M });
  back.commands.clear_site_preview = back.commands.clear_site = cleared({ seconds: 40, siteIds: [1], subdomains: 0 }, { seconds: 5 * H + 2 * M, siteIds: [1, 2, 3, 4], subdomains: 3 });
  Object.defineProperty(globalThis.navigator, 'clipboard', { configurable: true, value: { writeText: async () => {} } });

  const ev = { clientX: 0, clientY: 0 };
  const router = { push: nothing };
  const ctx = { open: nothing, categories: [{ id: 1, name: '工作' }, { id: 0, name: '未分类' }], current: 1, setCategory: nothing };
  const app = back.apps[0];
  const site = back.sites[0];
  const labels = () => menu.value.items.map((i) => (i === '-' ? '-' : i.label));
  /** Run `f`; answer its dialog, if any; give what was shown. */
  const shown = async (f, ok = true) => {
    toasts.value = [];
    const p = Promise.resolve(f());
    await new Promise((r) => setTimeout(r));
    const d = dialog.value;
    const asked = d && { title: d.title, message: d.message, ok: d.ok, placeholder: d.placeholder };
    if (d) resolveDialog(ok);
    await p;
    await new Promise((r) => setTimeout(r));
    return { asked: asked ?? null, toasts: toasts.value.map((t) => t.text) };
  };
  const press = (label) => shown(() => menu.value.items.find((i) => i.label === label).run());

  for (const [name, state_, w] of [['plain', { ignored: false, byRegex: false, whiteListed: false }, false], ['ignored', { ignored: true, byRegex: false, whiteListed: true }, true], ['rule', { ignored: true, byRegex: true, whiteListed: false }, true]]) {
    ignore = state_;
    white = w;
    state.config = config(white);
    await m.appMenu(ev, app, router);
    put(`actions.appMenu/${name}`, labels());
    await m.appListMenu(ev, app, ctx);
    put(`actions.appListMenu/${name}`, labels());
    await m.siteMenu(ev, site, router);
    put(`actions.siteMenu/${name}`, labels());
    await m.siteListMenu(ev, site, ctx);
    put(`actions.siteListMenu/${name}`, labels());
  }
  // category 1 has rules, the app one a reminder too
  back.commands.apps_by_category = ({ categoryId }) => (categoryId === 1 ? [1, 2, 3] : [1]);
  back.commands.sites_by_category = () => [];
  back.commands.category_rules = ({ categoryId }) => (categoryId === 1 ? ['x*'] : []);
  const { confirmDeleteCategory: del } = await ui.load('lib/deleteCategory.ts');
  put('categories.delete', [await shown(() => del('app', 1, '工作')), await shown(() => del('app', 2, '工作')), await shown(() => del('site', 1, '视频')), await shown(() => del('site', 2, '视频'))]);
  m.selectionMenu(ev, 3, ctx.categories, nothing, nothing);
  put('actions.selectionMenu', labels());
  menu.value.items[0].run();
  put('actions.categoryMenu', labels());

  ignore = { ignored: false, byRegex: false, whiteListed: false };
  await m.appMenu(ev, app, router);
  const items = menu.value.items.filter((i) => i !== '-');
  put('actions.copy', await press(items.find((i) => i.icon === 'copy').label));
  put('actions.link', await press(items.find((i) => i.icon === 'link').label));
  put('actions.editAlias', [await shown(() => m.editAppAlias(app)), await shown(() => m.editSiteAlias(site)), await shown(() => m.editAppAlias(app), false)]);
  put('actions.ignore', [await shown(() => m.toggleIgnoreApp(app, true)), await shown(() => m.toggleIgnoreApp(app, false)), await shown(() => m.toggleIgnoreSite(site, true)), await shown(() => m.toggleIgnoreSite(site, false))]);
  state.config = config(true);
  put('actions.whiteSite', [await shown(() => m.toggleWhiteSite(site, true)), await shown(() => m.toggleWhiteSite(site, false))]);
  put('actions.white', [await shown(() => m.toggleWhiteApp(app, true)), await shown(() => m.toggleWhiteApp(app, false))]);
  const week = { period: 'week', anchor: D('2026-12-07'), end: null };
  const year = { period: 'year', anchor: D('2025-06-01'), end: null };
  const oneDay = { period: 'day', anchor: D('2026-12-07'), end: null };
  put('actions.clear', [await shown(() => m.clearAppData(app)), await shown(() => m.clearAppData(app, week)), await shown(() => m.clearAppData(app, oneDay))]);
  put('actions.clearSite', [await shown(() => m.clearSiteData(site)), await shown(() => m.clearSiteData(site, { group: true, sel: year }))]);
  await m.siteMenu(ev, site, router, undefined, { sel: week, group: [site.id] });
  put('actions.siteMenu/own-page', labels());

  // a website counted in an app category
  let pairs = [[site.id, 1]];
  Object.assign(back.commands, { site_app_categories: () => pairs, set_app_category_members: ({ siteIds, categoryId }) => ((pairs = categoryId ? siteIds.map((s) => [s, categoryId]) : []), null) });
  state.categories = CATS;
  state.siteAppCats = new Map(pairs);
  await m.siteListMenu(ev, site, ctx);
  put('actions.siteListMenu/app categories', labels());
  menu.value.items.find((i) => i.icon === 'layers').run();
  put('actions.appCategories', menu.value.items.map((i) => (i === '-' ? '-' : [i.label, !!i.checked])));
  put('categories.delete/websites', [await shown(() => del('app', 1, '工作')), await shown(() => del('app', 4, '工作'))]);
  put('actions.setAppCategory', [await shown(() => m.setSiteAppCategory([site.id], 2)), await shown(() => m.setSiteAppCategory([site.id], 0))]);
  state.categories = [];
  const many = Array.from({ length: 14 }, (_, i) => `App ${i}`);
  put('actions.ignoreMany', [await shown(() => m.ignoreMany('app', many, many)), await shown(() => m.ignoreMany('site', ['a', 'b'], ['a', 'b'])), await shown(() => m.ignoreMany('app', ['a'], ['a']), false)]);
  state.config = null;
}

async function overview(ui) {
  const w = await ui.load('components/overview/words.ts');
  const f = await ui.load('components/overview/fmt.ts');
  const d = await ui.load('components/overview/data.ts');
  const { weekdays } = await ui.load('i18n/fmt.ts');
  for (const s of LENGTHS) put(`words.time/${s}`, [w.tot(s), w.amt(s)]);
  put('words.frac', [3, 25, 30, 33, 42, 50, 54, 62, 67, 75, 90].map((p) => w.frac(p)));
  for (const p of PAIRS) put(`words.vs/${pairName(p)}`, [w.vsShort(...p), w.vsLong(...p, { id: 'usual' })]);
  put('fmt.greeting', [3, 8, 12, 15, 21].map((h) => f.greeting(h)));
  put('fmt.weekShort', weekdays('narrow'));
  for (const x of ['2026-12-16', '2026-12-15', '2026-12-14', '2026-12-01', '2025-12-01']) put(`fmt.day/${x}`, [f.dayTitle(x), f.md(x), f.weekdayOf(x)]);
  for (const [k, s] of sels) {
    if (s.period === 'month' || s.period === 'year') continue;
    const r = d.rangeFor(s.period === 'custom' ? 'range' : s.period, s.anchor, s.end);
    const { noun, prev } = f.wordsOf(r);
    put(`fmt.range/${k}`, [{ noun, prev }, f.weekTitle(r), f.rangeTitle(r)]);
  }
  put('fmt.spanText', [f.spanText({ first: 8, last: 24 }), f.spanText({ first: 9, last: 26 }), f.spanText({ first: 9.4, last: 22.6 }, true)]);
  put('fmt.moreLess', [f.moreLess(H, H), f.moreLess(3 * H, H), f.moreLess(H, 3 * H)]);
  put('fmt.delta', [f.deltaOf(H, null), f.deltaOf(H, H), f.deltaOf(2 * H, H), f.deltaOf(H, 2 * H), f.deltaOf(30 * H, H), f.signedDur(-1200), f.signedDur(4320)]);
  put('fmt.siteLabel', [f.siteLabel({}), f.siteLabel({ title: '0 127', domain: '127.0.0.1:5173' }), f.siteLabel({ title: 'Signin Ap-northeast-1', domain: 'ap-northeast-1.signin.aws.amazon.com' }), f.siteLabel({ title: '知乎', domain: 'zhihu.com' })]);
}

const IDS = [
  'total_vs_base', 'longest_run', 'start_end_shift', 'late_night', 'rest_gap', 'concentration', 'yesterday_recap', 'first_app', 'roll_total', 'app_riser', 'app_faller', 'young_app', 'new_app', 'comeback_app',
  'dropped_app', 'app_hour', 'site_shift', 'streak', 'app_n_day_high', 'day_rank', 'year_total', 'milestone',
];

/** The 洞察 rows of many days, weeks and ranges of the made-up records: one row per wording. */
async function insights(ui, back) {
  const m = await ui.load('components/overview/insights.ts');
  const L = await ui.load('components/overview/load.ts');
  const { rangeFor, sd } = await ui.load('components/overview/data.ts');
  const { MIN_HOUR_SEC } = await ui.load('components/overview/fmt.ts');
  const { clockWord } = await ui.load('i18n/fmt.ts');

  put('insights.clockWord', Array.from({ length: 30 }, (_, h) => clockWord(h)));
  put('insights.ago', [3, 13, 20, 28, 59, 60, 89, 90, 179, 180].map((n) => m.ago(n)));
  put('insights.frac', [0.03, 0.25, 0.54, 0.75, 0.9].map((n) => m.frac(n)));
  for (const p of PAIRS) put(`insights.vs/${pairName(p)}`, ['usual', 'weeks', 'weeksNow', 'before'].map((id) => m.vs(...p, { id })));

  const firstHourOf = (day, hours) => {
    const i = (hours.get(day) ?? []).findIndex((v, k) => k >= 5 && v >= MIN_HOUR_SEC);
    return i < 0 ? null : i;
  };
  const wordings = new Set();
  const names = [...back.apps.map((a) => a.alias || a.description.trim() || a.name), ...back.sites.map((s) => s.alias || s.title)].sort((a, b) => b.length - a.length);
  const shape = (texts) => names.reduce((s, n) => s.replaceAll(n, 'X'), JSON.stringify(texts)).replace(/\d+(\.\d+)?/g, '0');
  const ids = new Set();
  const heads = new Set();
  async function take(name, mode, a, e, now, hole) {
    back.view.cut = now;
    back.view.hole = hole ?? null;
    await ui.setNow(now);
    L.clearCaches();
    const r = rangeFor(mode, D(a), e ? D(e) : null);
    const b = await L.loadBento(r, true);
    const x = await L.loadInsightExtra(r, b, true, firstHourOf);
    const res = m.buildInsights({ r, b, x, now, webEnabled: true }, 400);
    const head = [res.basis, res.young, ...res.groups.map((g) => g.label)];
    if (!heads.has(JSON.stringify(head))) {
      heads.add(JSON.stringify(head));
      put(`insights/${name}`, head);
    }
    for (const i of res.groups.flatMap((g) => g.rows)) {
      const texts = { headline: i.headline, context: i.context, short: i.short, tip: i.tip };
      const s = i.id + shape(texts);
      if (wordings.has(s)) continue;
      wordings.add(s);
      ids.add(i.id);
      put(`insights/${name}/${i.key}`, texts);
    }
  }
  const noon = new Date(2026, 11, 31, 14, 30);
  for (let d = '2026-10-20'; d <= '2026-12-30'; d = sd(d, 1)) await take(`day/${d}`, 'day', d, null, noon);
  for (let d = '2026-08-03'; d <= '2026-12-27'; d = sd(d, 7)) await take(`week/${d}`, 'week', d, null, noon);
  for (const [a, e] of [['2026-12-01', '2026-12-09'], ['2026-11-20', '2026-12-14'], ['2026-11-10', '2026-11-14'], ['2026-12-20', '2026-12-31'], ['2026-06-01', '2026-08-20'], ['2026-07-04', '2026-07-31'], ['2025-02-01', '2025-02-20']]) await take(`range/${a}`, 'range', a, e, noon);
  for (let i = 0; i < 24; i++) {
    const d = sd('2026-11-26', i);
    const [y, mo, dd] = d.split('-').map(Number);
    await take(`live/${d}`, 'day', d, null, new Date(y, mo - 1, dd, [9, 14, 21, 17][i % 4], 20));
    if (i % 3 === 0) await take(`live-week/${d}`, 'week', d, null, new Date(y, mo - 1, dd, 14, 20));
  }
  // too few records to compare: the first days, and the days after a long break
  await take('young', 'day', '2025-01-06', null, new Date(2025, 0, 6, 15));
  await take('after-break/day', 'day', '2025-04-08', null, noon, ['2025-03-01', '2025-04-05']);
  await take('after-break/week', 'week', '2025-04-08', null, noon, ['2025-03-01', '2025-04-05']);
  await take('after-break/live', 'day', '2025-04-08', null, new Date(2025, 3, 8, 15), ['2025-03-01', '2025-04-05']);
  await take('after-break/live-week', 'week', '2025-04-08', null, new Date(2025, 3, 8, 15), ['2025-03-01', '2025-04-05']);
  await take('after-break/range', 'range', '2025-04-06', '2025-04-12', noon, ['2025-03-01', '2025-04-05']);
  const missing = IDS.filter((i) => !ids.has(i));
  if (missing.length) throw new Error(`no made-up day shows: ${missing.join(', ')}`);
  back.view.cut = back.view.hole = null;
}

/** What is wrong with the sentences of 洞察 in English: they are put together from more parts than any other text. */
let english = [];
async function checkEnglish(ui, back) {
  const kept = out;
  out = {};
  await ui.setLang('en');
  await insights(ui, back);
  const own = [...back.apps, ...back.sites].flatMap((x) => [x.alias, x.description, x.title]).filter((s) => /\p{Script=Han}/u.test(s ?? ''));
  english = Object.entries(out).filter(([, v]) => /[\p{Script=Han}\u3000-\u303f\uff00-\uffef]|undefined|NaN|\{\w+\}/u.test(own.reduce((s, n) => s.replaceAll(n, ''), JSON.stringify(v))));
  out = kept;
}

async function collect() {
  const back = backend();
  const ui = await openUi({ invoke: back.invoke });
  if (mode === 'print') await ui.setLang(process.argv[3] ?? 'en');
  try {
    for (const f of [time, catalog, detail, categories, charts, actions, overview, insights]) await f(ui, back);
    if (mode === 'compare') await checkEnglish(ui, back);
  } finally {
    await ui.close();
  }
}

const mode = process.argv[2];
if (!['write', 'compare', 'print'].includes(mode)) {
  console.error('usage: node i18n-golden.mjs write|compare|print <language>');
  process.exit(2);
}
// A template that throws is only a warning in the UI (its row is left out); here it is a failure.
let warned = 0;
const warn = console.warn;
console.warn = (...a) => {
  warned++;
  warn(...a);
};
await collect();
if (warned) {
  console.error(`${warned} warnings`);
  process.exit(1);
}
const names = Object.keys(out);
if (mode === 'print') {
  for (const k of names) console.log(`${k}  ${JSON.stringify(out[k])}`);
} else if (mode === 'write') {
  writeFileSync(FILE, `{\n${names.map((k) => `${JSON.stringify(k)}: ${JSON.stringify(out[k])}`).join(',\n')}\n}\n`);
  console.log(`${names.length} cases written`);
} else {
  const want = JSON.parse(readFileSync(FILE, 'utf8'));
  const all = [...new Set([...Object.keys(want), ...names])];
  const bad = all.filter((k) => JSON.stringify(want[k]) !== JSON.stringify(out[k]));
  for (const k of bad.slice(0, 40)) console.error(`${k}\n  was ${JSON.stringify(want[k])}\n  now ${JSON.stringify(out[k])}`);
  if (bad.length) {
    console.error(`${bad.length} of ${all.length} cases differ`);
    process.exit(1);
  }
  if (english.length) {
    for (const [k, v] of english.slice(0, 20)) console.error(`${k}\n  ${JSON.stringify(v)}`);
    console.error(`${english.length} sentences have Chinese or an unfilled part in English`);
    process.exit(1);
  }
  console.log(`${names.length} cases, all the same; the English sentences are complete`);
}
process.exit(0);
