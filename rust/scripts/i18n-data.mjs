// Two years of made-up records behind the commands the overview calls, for the text comparison (i18n-golden.mjs).
// Everything comes from a fixed seed: the same records on every run. No real data in here.

const FIRST = '2025-01-03';
const LAST = '2026-12-31';
/** The computer was off for these days: the days after it have nothing to compare with. */
const OFF = ['2025-03-01', '2025-04-05'];

const pad = (n) => String(n).padStart(2, '0');
const ymd = (d) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
const parse = (s) => new Date(+s.slice(0, 4), +s.slice(5, 7) - 1, +s.slice(8, 10));
const plus = (s, n) => {
  const d = parse(s);
  d.setDate(d.getDate() + n);
  return ymd(d);
};
function between(a, b) {
  const out = [];
  for (let d = a; d <= b; d = plus(d, 1)) out.push(d);
  return out;
}

function random(seed) {
  let a = seed;
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const app = (id, name, description, categoryId, alias = '') => ({ id, name, alias, description, file: `C:\\Apps\\${name}.exe`, categoryId, iconFile: '', totalTime: 0 });
const span = (a, b, w) => Array.from({ length: 24 }, (_, h) => (a <= b ? h >= a && h < b : h >= a || h < b) ? w : 0);
const add = (...xs) => xs[0].map((_, h) => xs.reduce((s, x) => s + x[h], 0));

/** `w` = weight per clock hour; `on(day, i)` = is the app used that day at all (i = days since FIRST). */
const APPS = [
  { ...app(1, 'Code', 'Visual Studio Code', 1), w: add(span(8, 12, 5), span(13, 19, 6), span(20, 23, 2)), on: () => true },
  { ...app(2, 'msedge', 'Microsoft Edge', 2), w: span(7, 2, 3), on: () => true },
  { ...app(3, 'WeChat', '微信', 3), w: span(7, 1, 1), on: () => true },
  { ...app(4, 'eldenring', 'ELDEN RING™', 4), w: add(span(19, 24, 9), span(0, 3, 9)), on: (d, i) => i % 71 < 24 },
  { ...app(5, 'PotPlayerMini64', 'PotPlayer', 5), w: span(18, 1, 4), on: (d, i) => i % 53 > 12 },
  { ...app(6, 'WINWORD', 'Microsoft Word', 1), w: span(9, 18, 2), on: (d) => ![0, 6].includes(parse(d).getDay()) },
  { ...app(7, 'Telegram', 'Telegram Desktop', 3), w: span(9, 24, 1.5), on: (d) => (d < '2026-12-02' && d > '2026-09-10') || d < '2025-11-20' },
  { ...app(8, 'claude', 'Claude', 0), w: span(9, 23, 6), on: (d) => d >= '2026-11-20' },
  { ...app(9, 'vs_setup', 'Visual Studio Installer', 0), w: span(14, 16, 6), on: (d, i) => i % 97 === 5 },
  { ...app(10, 'explorer', 'Windows 资源管理器', 0), w: span(8, 24, 0.6), on: () => true },
  { ...app(11, 'Audacity', 'Audacity', 0), w: span(15, 18, 5), on: (d, i) => i % 37 === 9 || i % 37 === 11 },
  { ...app(12, 'figma', 'a*b [[Figma]]', 0), w: span(10, 17, 3), on: (d) => d >= '2026-12-14' },
  { ...app(13, 'Obsidian', ' ', 1, '笔记'), w: add(span(6, 8, 8), span(21, 23, 2)), on: (d) => d >= '2026-10-08' && parse(d).getDate() % 9 !== 0 },
  { ...app(14, 'blender', 'Blender', 0), w: span(13, 18, 5), on: (d, i) => d >= '2026-08-02' && i % 5 < 2 },
  { ...app(15, 'cs2', 'Counter-Strike 2', 4), w: add(span(20, 24, 7), span(0, 2, 7)), on: (d, i) => i % 11 < 3 },
  { ...app(16, 'obs64', 'OBS Studio', 0), w: span(20, 23, 4), on: (d, i) => d >= '2025-10-15' && i % 29 === 3 },
];

const site = (id, title, domain, categoryId, alias = '') => ({ id, title, domain, alias, categoryId, iconFile: '', duration: 0 });
const SITES = [
  { ...site(1, '哔哩哔哩', 'www.bilibili.com', 1), w: 5 },
  { ...site(2, 'GitHub', 'github.com', 2), w: 4 },
  { ...site(3, '0 127', '127.0.0.1:5173', 0), w: 1 },
  { ...site(4, 'YouTube', 'www.youtube.com', 1, '油管'), w: 3 },
  { ...site(5, 'Signin Ap-northeast-1', 'ap-northeast-1.signin.aws.amazon.com', 0), w: 1 },
];

/** day → 24 × Map(app id → seconds) */
function records() {
  const rnd = random(20261216);
  const out = new Map();
  /** An app's mood changes slowly: weeks with much of it, weeks with little. */
  const mood = new Map(APPS.map((a) => [a.id, 1]));
  between(FIRST, LAST).forEach((day, i) => {
    const hours = Array.from({ length: 24 }, () => new Map());
    out.set(day, hours);
    // the same number of draws every day, so one rule can change without moving the rest
    const [off, late, start, stop, force, lazy] = Array.from({ length: 6 }, rnd);
    const today = new Map(APPS.map((a) => [a.id, Math.exp((rnd() - 0.5) * 2.4)]));
    const gaps = Array.from({ length: 24 }, rnd);
    for (const a of APPS) mood.set(a.id, Math.min(4, Math.max(0.15, mood.get(a.id) * Math.exp((rnd() - 0.5) * 0.5))));
    if (off < 0.04 || (day >= OFF[0] && day <= OFF[1])) return;
    const from = start < 0.08 ? 12 + Math.floor(start * 40) : start > 0.94 ? 5 : 8;
    const to = stop < 0.1 ? 17 + Math.floor(stop * 30) : 24;
    const nights = late < 0.12 ? 1 + Math.floor(late * 30) : 0;
    const level = lazy < 0.08 ? 0.18 : lazy > 0.93 ? 1.5 : 1;
    for (let h = 0; h < 24; h++) {
      if (h < 5 ? h >= nights : h < from || h >= to) continue;
      const busy = h < 5 ? 0.9 : (gaps[h] < 0.16 && force < 0.8 ? 0.04 : 0.35 + gaps[h] * 0.6) * level;
      const list = APPS.filter((a) => a.w[h] > 0 && a.on(day, i)).map((a) => [a.id, a.w[h] * mood.get(a.id) * today.get(a.id)]);
      const all = list.reduce((s, [, w]) => s + w, 0);
      for (const [id, w] of list) {
        const secs = Math.round((Math.min(1, busy) * 3600 * w) / all);
        if (secs > 0) hours[h].set(id, secs);
      }
    }
  });
  // this year catches up with last year at the end of November
  const total = (a, b) => between(a, b).reduce((s, d) => s + (out.get(d) ?? []).reduce((t, m) => t + [...m.values()].reduce((x, y) => x + y, 0), 0), 0);
  const k = total('2026-01-01', '2026-11-25') / total('2025-01-01', '2025-12-31');
  for (const [day, hours] of out) if (day < '2026-01-01') for (const m of hours) for (const [id, v] of m) m.set(id, Math.max(1, Math.round(v * Math.min(1, k))));
  return out;
}

const EMPTY = Array.from({ length: 24 }, () => new Map());
const strip = ({ w, on, ...x }) => x;

/** `invoke(cmd, args)` of a Tai with these records. `cut` = nothing after this moment; `hole` = days without records. */
export function backend() {
  const all = records();
  const apps = new Map(APPS.map((a) => [a.id, strip(a)]));
  const sites = new Map(SITES.map((s) => [s.id, strip(s)]));
  const view = { cut: null, hole: null };
  const hoursOf = (day) => {
    const { cut, hole } = view;
    if ((cut && day > ymd(cut)) || (hole && day >= hole[0] && day <= hole[1])) return EMPTY;
    const h = all.get(day) ?? EMPTY;
    return cut && day === ymd(cut) ? h.map((m, i) => (i <= cut.getHours() ? m : new Map())) : h;
  };
  const sums = (days, pick = () => true) => {
    const m = new Map();
    for (const d of days) hoursOf(d).forEach((h, i) => pick(i) && h.forEach((v, id) => m.set(id, (m.get(id) ?? 0) + v)));
    return m;
  };
  const list = (m, of, key, take = 1e9) => [...m].filter(([, v]) => v > 0).sort((a, b) => b[1] - a[1] || a[0] - b[0]).slice(0, take).map(([id, seconds]) => ({ [key]: of.get(id), seconds }));
  const sum = (m) => [...m.values()].reduce((s, v) => s + v, 0);
  /** Sites share the browser's time; how they share it changes from day to day. */
  const siteHours = (day) =>
    hoursOf(day).map((m, h) => {
      const web = (m.get(2) ?? 0) * 0.8;
      const seed = random(Number(day.replaceAll('-', '')));
      const ws = SITES.map((s) => [s.id, s.w * Math.exp((seed() - 0.5) * 3)]);
      const t = ws.reduce((s, [, w]) => s + w, 0);
      return new Map(h % 2 && web < 60 ? [] : ws.map(([id, w]) => [id, Math.round((web * w) / t)]));
    });
  const siteSums = (days) => {
    const m = new Map();
    for (const d of days) for (const h of siteHours(d)) h.forEach((v, id) => m.set(id, (m.get(id) ?? 0) + v));
    return m;
  };
  const firstDay = (id) => between(FIRST, view.cut ? ymd(view.cut) : LAST).find((d) => hoursOf(d).some((h) => h.has(id)));
  const series = (kind, start, end, one) =>
    kind === 'hour'
      ? between(start, end).flatMap((d) => hoursOf(d).map((m, h) => ({ time: `${d} ${pad(h)}:00:00`, seconds: one ? (m.get(one) ?? 0) : sum(m) })))
      : between(start, end).map((d) => ({ time: `${d} 00:00:00`, seconds: one ? (sums([d]).get(one) ?? 0) : sum(sums([d])) }));
  const webSeries = (kind, start, end) =>
    kind === 'hour'
      ? between(start, end).flatMap((d) => siteHours(d).map((m, h) => ({ time: `${d} ${pad(h)}:00:00`, seconds: sum(m) })))
      : between(start, end).map((d) => ({ time: `${d} 00:00:00`, seconds: sum(siteSums([d])) }));

  const commands = {
    app_usage: (a) => list(sums(between(a.start, a.end)), apps, 'app', a.take),
    app_usage_in_hour: (a) => list(hoursOf(a.hour.slice(0, 10))[+a.hour.slice(11, 13)], apps, 'app'),
    app_series: (a) => series(a.kind, a.start, a.end, a.appId),
    app_summary: (a) => {
      const now = sums(between(a.start, a.end));
      const prev = sums(between(a.prevStart, a.prevEnd));
      return { totalSeconds: sum(now), appCount: now.size, prevTotalSeconds: sum(prev), prevAppCount: prev.size, top: list(now, apps, 'app', 1)[0] ?? null };
    },
    category_totals: (a) => {
      const m = new Map();
      for (const [id, v] of sums(between(a.start, a.end))) m.set(apps.get(id).categoryId, (m.get(apps.get(id).categoryId) ?? 0) + v);
      return [...m].map(([categoryId, seconds]) => ({ categoryId, seconds }));
    },
    insight_new_apps: (a) =>
      APPS.map((x) => [x.id, firstDay(x.id)])
        .filter(([, d]) => d && d >= a.start && d <= a.end)
        .map(([id, d]) => ({ app: apps.get(id), firstSeen: d, seconds: sums(between(a.start, a.end)).get(id) ?? 0 })),
    insight_app_trends: (a) => {
      const days = between(a.start, a.end);
      const per = days.map((d) => sums([d]));
      return list(sums(days), apps, 'app', a.top).map(({ app: x, seconds }) => ({ app: x, total: seconds, series: per.map((m) => m.get(x.id) ?? 0) }));
    },
    insight_hour_profile: (a) => {
      const days = between(a.start, a.end);
      return Array.from({ length: 24 }, (_, h) => days.reduce((s, d) => s + (hoursOf(d)[h].get(a.appId) ?? 0), 0) / days.length);
    },
    web_summary: (a) => {
      const now = siteSums(between(a.start, a.end));
      const prev = siteSums(between(a.prevStart, a.prevEnd));
      return { totalSeconds: sum(now), sites: now.size, pages: now.size, prevTotalSeconds: sum(prev), prevSites: prev.size, prevPages: prev.size };
    },
    web_series: (a) => webSeries(a.kind, a.start, a.end),
    site_usage: (a) => list(siteSums(between(a.start, a.end)), sites, 'site', a.take),
    page_visits: () => [],
    insight_site_hour_matrix: () => [],
    insight_site_trends: (a) => {
      const days = between(a.start, a.end);
      const per = days.map((d) => siteSums([d]));
      return list(siteSums(days), sites, 'site', a.top).map(({ site: x, seconds }) => ({ site: x, total: seconds, series: per.map((m) => m.get(x.id) ?? 0) }));
    },
  };
  return {
    apps: [...apps.values()],
    sites: [...sites.values()],
    view,
    /** Extra answers (`{ command: (args) => value }`), for what is not about records. */
    commands,
    invoke: async (cmd, args = {}) => {
      if (!commands[cmd]) throw new Error(`no made-up answer for ${cmd}`);
      return structuredClone(commands[cmd](args));
    },
  };
}
