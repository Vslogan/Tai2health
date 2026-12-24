// Tests of the text templates (rust/app/src/i18n/core.ts) and of the modules that need the page's surroundings.
//   node --test rust/scripts/i18n.test.mjs

import assert from 'node:assert/strict';
import { after, before, test } from 'node:test';
import { openUi } from './i18n-host.mjs';

let ui;
let core;
let i18n;
before(async () => {
  ui = await openUi();
  core = await ui.load('i18n/core.ts');
  i18n = await ui.load('i18n/index.ts');
});
after(() => ui?.close());

test('placeholders', () => {
  assert.equal(core.fill('{a} {b} {c}', { a: 1, b: 'x{a}' }), '1 x{a} {c}');
  assert.equal(core.fill('**{d}** on [[{n}]]', { d: '1h', n: 'a**b]]c' }), '**1h** on [[abc]]');
  assert.equal(core.fill('no marks: {n}', { n: 'a**b' }), 'no marks: a**b');
});

test('marks', () => {
  assert.deepEqual(core.parts('**1h** on [[abc]] ((x))'), [{ t: '1h', c: 'b' }, { t: ' on ', c: '' }, { t: 'abc', c: 'nm' }, { t: ' ((x))', c: '' }]);
  assert.equal(core.html('{d} ((· {name}))', { d: '3h', name: 'Foo (x86)' }), '3h <span class="m">· Foo (x86)</span>');
  assert.equal(core.html('**{n}** days((of {m}))', { n: 3, m: 7 }), '<b>3</b> days<span class="m">of 7</span>');
  assert.equal(core.html('[[{n}]] & more', { n: '<b>x</b>' }), '<span class="nm">&lt;b&gt;x&lt;/b&gt;</span> &amp; more');
});

test('capital first letter', () => {
  assert.equal(core.cap('**over** x'), '**Over** x');
  assert.equal(core.cap('[[iTunes]] x'), '[[iTunes]] x');
  assert.equal(core.cap('about 3h'), 'About 3h');
  assert.equal(core.cap('3h more'), '3h more');
});

test('test language keeps placeholders and marks', () => {
  const s = core.pseudo('**{n}** hours of [[{name}]]');
  assert.match(s, /^\*\*\{n\}\*\* höürs öf \[\[\{name\}\]\]~+$/);
  assert.equal(core.pseudo('{a}'), '{a}');
});

test('languages', async () => {
  const { t, tn, setLang, lang } = i18n;
  assert.equal(t('err.nameTaken'), '分类名称已存在');
  assert.equal(tn('rs.remind.body', 1), '你设的提醒是每天 1 分钟');
  await setLang('en');
  assert.equal(document.documentElement.lang, 'en');
  assert.equal(t('dur.hm', { h: 1, m: 2 }), '1h 2m');
  assert.equal(tn('rs.remind.body', 1), 'Your reminder: 1 minute a day');
  assert.equal(tn('rs.remind.body', 1234, { n: '1,234' }), 'Your reminder: 1,234 minutes a day');
  await setLang('nope');
  assert.equal(lang.value, 'en', 'an unknown language changes nothing');
  await Promise.all([setLang('en'), setLang('zh-CN')]);
  assert.equal(lang.value, 'zh-CN', 'the last call wins');
  await setLang('qps');
  assert.match(t('err.busy'), /~$/);
  await setLang('zh-CN');
});

const D = (s) => new Date(+s.slice(0, 4), +s.slice(5, 7) - 1, +s.slice(8, 10));
/** Each case in Chinese, then in English. */
async function both(cases) {
  for (const [i, code] of ['zh-CN', 'en'].entries()) {
    await i18n.setLang(code);
    for (const [f, ...want] of cases) assert.equal(f(), want[i], `${code}: ${f}`);
  }
  await i18n.setLang('zh-CN');
}

test('dates', async () => {
  const time = await ui.load('lib/time.ts');
  const f = await ui.load('i18n/fmt.ts');
  const label = (p, a, e, short) => () => time.periodLabel(p, D(a), e && D(e), short);
  await both([
    [label('day', '2026-12-14', null, true), '12月14日 周一', 'Mon, Dec 14'],
    [label('day', '2026-12-14'), '2026年12月14日 周一', 'Mon, Dec 14, 2026'],
    [label('day', '2026-12-15'), '昨天', 'Yesterday'],
    [label('week', '2026-12-16', null, true), '本周 · 12/14–12/20', 'This week · Dec 14–20'],
    [label('week', '2026-12-01'), '11月30日 - 12月6日', 'Nov 30 – Dec 6'],
    [label('month', '2026-11-03'), '2026年11月', 'November 2026'],
    [label('custom', '2026-12-01', '2026-12-14'), '12/01 – 12/14', 'Dec 1–14'],
    [label('custom', '2026-12-03', '2026-12-03'), '12/03', 'Dec 3'],
    [label('custom', '2025-06-01', '2026-05-31'), '2025/06/01 – 2026/05/31', 'Jun 1, 2025 – May 31, 2026'],
    [label('custom', '2025-06-01', '2025-06-20'), '2025/06/01 – 2025/06/20', 'Jun 1–20, 2025'],
    [label('custom', '2025-06-01', '2025-08-20'), '2025/06/01 – 2025/08/20', 'Jun 1 – Aug 20, 2025'],
    [() => f.weekdays('narrow').join(''), '一二三四五六日', 'MTWTFSS'],
    [() => f.wd(0, 'long'), '星期日', 'Sunday'],
    [() => f.dateText('date.m', '2026-11'), '11月', 'Nov'],
  ]);
});

test('periods', async () => {
  const p = await ui.load('lib/period.ts');
  const sel = (period, a, e) => ({ period, anchor: D(a), end: e ? D(e) : null });
  const name = (style, s) => () => p.periodName(p.periodRef(s, style));
  const inside = (style, s) => () => p.periodIn(p.periodRef(s, style));
  const week = sel('week', '2026-12-08');
  const month = sel('month', '2026-11-03');
  const nine = sel('custom', '2026-12-01', '2026-12-09');
  await both([
    [name('word', week), '12/7 那周', 'Week of Dec 7'],
    [inside('word', week), '12/7 那周', 'in the week of Dec 7'],
    [name('short', month), '11 月', 'Nov'],
    [inside('short', month), '11 月', 'in November'],
    [name('cat', nine), '这 9 天', 'These 9 days'],
    [inside('cat', nine), '这 9 天', 'in these 9 days'],
    [inside('cat', sel('day', '2026-12-16')), '今天', 'today'],
    [() => p.vsPrev(nine), '比前 9 天', 'vs. the 9 days before'],
    [() => p.vsPrev(sel('month', '2026-01-20')), '比 12 月', 'vs. December'],
    [() => p.vsPrev(sel('year', '2025-05-01')), '比 2024 年', 'vs. 2024'],
  ]);
});

test('clock times', async () => {
  const { aroundWord, clockWord, spanWord } = await ui.load('i18n/fmt.ts');
  await both([
    [() => clockWord(0), '凌晨 0 点', 'midnight'],
    [() => clockWord(9), '早上 9 点', '9 AM'],
    [() => clockWord(12), '中午 12 点', 'noon'],
    [() => clockWord(24), '半夜 12 点', 'midnight'],
    [() => clockWord(26), '凌晨 2 点', '2 AM'],
    [() => aroundWord(26), '2 点前后', 'around 2 AM'],
    [() => spanWord(14, 16), '下午 2–4 点', '2–4 PM'],
    [() => spanWord(22, 24), '晚上 10–12 点', '10 PM–midnight'],
    [() => spanWord(0, 3), '凌晨 0–3 点', 'midnight–3 AM'],
    [() => spanWord(9, 13), '早上 9 点到下午 1 点', '9 AM to 1 PM'],
  ]);
});

test('numbers and names', async () => {
  const { compactNum, compareNames, num } = await ui.load('i18n/fmt.ts');
  const list = ['微信', 'Chrome', '百度', '3D Viewer', '哔哩哔哩', 'Code'];
  await both([
    [() => compactNum(5), '5', '5'],
    [() => compactNum(1234), '1.2k', '1.2K'],
    [() => compactNum(12345), '1.2万', '12.3K'],
    [() => compactNum(1234567), '123.5万', '1.2M'],
    [() => num(1234567), '1,234,567', '1,234,567'],
    [() => [...list].sort(compareNames).join(), '3D Viewer,百度,哔哩哔哩,微信,Chrome,Code', '3D Viewer,Chrome,Code,百度,哔哩哔哩,微信'],
  ]);
});

test('language of the chart library', async () => {
  const { chartLocale } = await ui.load('lib/charts.ts');
  const got = [];
  for (const code of ['en', 'qps', 'zh-CN']) {
    await i18n.setLang(code);
    got.push(`${code} ${chartLocale()}`);
  }
  assert.deepEqual(got, ['en EN', 'qps EN', 'zh-CN ZH']);
});

test('screen time by category', async () => {
  const { REST, foldSlots, layerAt, layersOf, unitFor } = await ui.load('components/overview/catBars.ts');
  const day = (d, ...values) => ({ time: `${d} 00:00:00`, values });
  const known = new Set([1, 2, 3, 4, 5, 6, 7, 8]);
  // 9 was deleted; Sunday 6 and Monday 7 December are in different weeks
  const b = [day('2026-12-06', [1, 60], [9, 5]), day('2026-12-07', [1, 10], [2, 90], [0, 5]), day('2026-12-08')];
  const slots = foldSlots(b, 'day', known);
  assert.deepEqual(slots.map((s) => [s.s, s.total, [...s.by]]), [['2026-12-06', 65, [[1, 60], [0, 5]]], ['2026-12-07', 105, [[1, 10], [2, 90], [0, 5]]], ['2026-12-08', 0, []]]);
  assert.deepEqual(layersOf(slots), [{ id: 2, ids: [2], total: 90 }, { id: 1, ids: [1], total: 70 }, { id: 0, ids: [0], total: 10 }]);
  assert.deepEqual(foldSlots(b, 'week', known).map((s) => [s.s, s.e, s.total]), [['2026-12-06', '2026-12-06', 65], ['2026-12-07', '2026-12-08', 105]]);
  assert.deepEqual(foldSlots(b, 'month', known).map((s) => [s.s, s.e, s.total]), [['2026-12-06', '2026-12-08', 170]]);
  assert.equal(foldSlots(Array.from({ length: 24 }, (_, h) => ({ time: `2026-12-06 ${String(h).padStart(2, '0')}:00:00`, values: [] })), 'hour', known).length, 24);
  const over = foldSlots([{ time: '2026-12-06 14:00:00', values: [[1, 3600], [2, 1200]] }], 'hour', known);
  assert.deepEqual(over.map((s) => [s.total, ...s.by.values()]), [[3600, 2700, 900]]);
  const many = (n) => foldSlots([day('2026-12-06', ...Array.from({ length: n }, (_, i) => [i + 1, 100 - i]), [0, 500])], 'day', known);
  assert.deepEqual(layersOf(many(6)).map((l) => l.id), [1, 2, 3, 4, 5, 6, 0]);
  const l7 = layersOf(many(7));
  assert.deepEqual(l7.map((l) => l.id), [1, 2, 3, 4, 5, REST, 0]);
  assert.equal(layerAt(l7[5], many(7)[0]), 95 + 94);
  assert.deepEqual([31, 120, 121, 365, 732].map(unitFor), ['day', 'day', 'week', 'week', 'month']);
});

test('release notes', async () => {
  const { releaseNotes } = await ui.load('lib/notes.ts');
  const md = [
    '> **投票** / Vote', '', '## 新功能', '', '- **合并**：右键（[#440](https://github.com/o/r/issues/440)）', '', '  备份在 `Data\\backup`', '',
    '## 改进', '', '- a', '- <b>b</b>', '', '## What’s new in English', '', '- **Merge**: right-click', '', '## 下载 / Download', '', '- x.exe',
  ].join('\r\n');
  const show = (l) => l.map((b) => `${b.kind}${b.sub ? '+' : ''} ${b.text.map((x) => (x.url ? `<${x.t}|${x.url}>` : x.code ? `\`${x.t}\`` : x.b ? `*${x.t}*` : x.t)).join('')}`);
  assert.deepEqual(show(releaseNotes(md, 'zh-CN')), [
    'h 新功能', 'li *合并*：右键（<#440|https://github.com/o/r/issues/440>）', 'p+ 备份在 `Data\\backup`', 'h 改进', 'li a', 'li <b>b</b>',
  ]);
  assert.deepEqual(show(releaseNotes(md, 'en')), ['li *Merge*: right-click']);
  // written another way: everything there is
  assert.deepEqual(show(releaseNotes('Fixes\n\n---\n* one\n1. two [bad](javascript:x)', 'en')), ['p Fixes', 'li one', 'li two [bad](javascript:x)']);
  assert.deepEqual(show(releaseNotes('## 新功能\n- a\n## 下载\n- b', 'en')), ['h 新功能', 'li a']);
  assert.deepEqual(show(releaseNotes('> vote\n## What’s new in English\n- a\n## Download\n- b', 'zh-CN')), ['h What’s new in English', 'li a']);
  assert.deepEqual(show(releaseNotes('- [w](https://x.org/a_(b)) (see [c](http://d.org/e))', 'en')), ['li <w|https://x.org/a_(b)> (see <c|http://d.org/e>)']);
  assert.deepEqual(releaseNotes('', 'zh-CN'), []);
});

test('errors', async () => {
  const { errText } = await ui.load('lib/err.ts');
  assert.equal(errText('{"args":{},"code":"nameTaken"}'), '分类名称已存在');
  assert.equal(errText('{"args":{"backup":"D:\\\\x.db"},"code":"importRestoreFailed"}'), '导入失败，恢复也失败了，备份在 D:\\x.db');
  assert.equal(errText('os error 5'), 'os error 5');
  assert.equal(errText('{"code":"zzz"}'), '出错了（zzz）');
  assert.equal(errText(new Error('boom')), 'boom');
  const { describe } = await ui.load('lib/errlog.ts');
  assert.equal(describe('{"code":"ruleTaken","args":{"rule":"secret*"}}'), 'code ruleTaken');
  assert.equal(describe('{"args":{"rule":"secret*"},"code":"ruleTaken"}'), 'code ruleTaken');
  assert.equal(describe('plain'), 'plain');
});
