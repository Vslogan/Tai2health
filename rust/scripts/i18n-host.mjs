// Load the UI's modules in Node, for the text comparison (i18n-golden.mjs) and the tests (i18n.test.mjs).
// The clock stands at 2026-12-16 14:30 in Shanghai, so that every text with a date comes out the same.

process.env.TZ = 'Asia/Shanghai';

import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const APP = join(dirname(fileURLToPath(import.meta.url)), '..', 'app');
let now = new Date(2026, 11, 16, 14, 30).getTime();

function fakeClock() {
  const Real = Date;
  globalThis.Date = class extends Real {
    constructor(...a) {
      super(...(a.length ? a : [now]));
    }
    static now() {
      return now;
    }
  };
}

function fakePage() {
  const noop = () => {};
  const list = { add: noop, remove: noop, toggle: noop, contains: () => false };
  const el = () => ({ style: { setProperty: noop, removeProperty: noop }, classList: list, dataset: {}, setAttribute: noop, getContext: () => null, appendChild: noop, addEventListener: noop });
  const g = globalThis;
  g.window = g;
  // lib/charts.ts starts a clock when it loads: it must not keep Node running
  const every = g.setInterval;
  g.setInterval = (...a) => every(...a).unref();
  g.matchMedia = () => ({ matches: false, addEventListener: noop });
  g.addEventListener ??= noop;
  g.innerWidth = 1440;
  g.innerHeight = 900;
  g.document = { documentElement: el(), createElement: el, addEventListener: noop, body: el(), head: el() };
  g.getComputedStyle = () => ({ color: 'rgb(0, 0, 0)', getPropertyValue: () => '' });
  g.MutationObserver ??= class { observe() {} };
  g.ResizeObserver ??= class { observe() {} };
  const store = new Map();
  Object.defineProperty(g, 'localStorage', { configurable: true, value: { getItem: (k) => store.get(k) ?? null, setItem: (k, v) => store.set(k, String(v)), removeItem: (k) => store.delete(k) } });
}

/** `invoke(cmd, args)`: what answers the UI's calls to the shell (default: nothing does). */
export async function openUi({ invoke } = {}) {
  const { createServer } = await import(pathToFileURL(join(APP, 'node_modules/vite/dist/node/index.js')).href);
  const { default: vue } = await import(pathToFileURL(join(APP, 'node_modules/@vitejs/plugin-vue/dist/index.mjs')).href);
  const server = await createServer({
    configFile: false,
    root: APP,
    cacheDir: join(APP, 'node_modules/.vite-i18n'),
    logLevel: 'error',
    appType: 'custom',
    plugins: [vue()],
    server: { middlewareMode: true, hmr: false, ws: false, watch: null },
    optimizeDeps: { noDiscovery: true, include: [] },
    ssr: { external: true },
  });
  fakeClock();
  fakePage();
  if (invoke) globalThis.__TAURI_INTERNALS__ = { invoke, transformCallback: () => 0, convertFileSrc: (f) => f };
  const load = (path) => server.ssrLoadModule(`/src/${path}`);
  return {
    load,
    setLang: async (code) => (await load('i18n/index.ts')).setLang(code),
    /** Move the clock; the pages' "today" follows. */
    setNow: async (d) => {
      now = d.getTime();
      (await load('lib/time.ts')).refreshDay();
    },
    close: () => server.close(),
  };
}
