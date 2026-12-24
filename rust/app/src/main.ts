import { createApp } from "vue";
import { createRouter, createWebHashHistory } from "vue-router";
import "./style.css";
import "./skins.css";
import App from "./App.vue";
import { boot, state } from "./lib/store";
import { initPalette } from "./lib/palette";
import { initPixelGrid } from "./lib/dpr";
import { hideTip } from "./lib/charts";
import { logError } from "./lib/errlog";

// Frontend errors go to the log file too (the WebView console is invisible in release builds).
window.addEventListener("error", (e) => {
  // Chromium's harmless "ResizeObserver loop completed with undelivered notifications" (error = null, no file) is
  // not a bug; neither is an event without error object and location.
  if (!e.error && (String(e.message ?? "").startsWith("ResizeObserver loop") || !e.filename)) return;
  logError("window error", e.error ?? e.message, e.filename ? `${e.filename}:${e.lineno}:${e.colno}` : "");
});
window.addEventListener("unhandledrejection", (e) => logError("unhandled rejection", e.reason));

// Random palette (09 §2): apply the saved palette's CSS variables before anything renders.
try {
  initPalette();
} catch (e) {
  console.error("palette init failed", e);
  logError("palette init failed", e);
}

// Publish --dpx before the first paint.
initPixelGrid();

const router = createRouter({
  history: createWebHashHistory(),
  routes: [
    // meta.fit: one-screen pages (no page scroll by design) — the shell does not reserve a scrollbar gutter for them
    { path: "/", component: () => import("./pages/Overview.vue"), meta: { fit: true } },
    { path: "/apps", component: () => import("./pages/Apps.vue"), meta: { fit: true } },
    // 明细 (design 14 §13): the old 网站 page is the list's 网站 tab now; the period query (p, d, s, e) is kept
    { path: "/web", redirect: (to) => ({ path: "/apps", query: { ...to.query, tab: "sites" } }) },
    { path: "/categories", component: () => import("./pages/Categories.vue"), meta: { fit: true } },
    { path: "/categories/:kind/:id", component: () => import("./pages/CategoryMembers.vue"), meta: { fit: true } },
    { path: "/app/:id", component: () => import("./pages/AppDetail.vue") },
    { path: "/site/:id", component: () => import("./pages/SiteDetail.vue") },
    { path: "/settings", component: () => import("./pages/Settings.vue") },
    // chart gallery: not in the nav; registered in every build (lazy chunk) so QA can capture it from debug builds too
    { path: "/_gallery", component: () => import("./components/charts/Gallery.vue") },
    // legacy routes from the first-pass UI
    { path: "/stats", redirect: "/apps" },
    { path: "/data", redirect: "/apps" },
    { path: "/:pathMatch(.*)*", redirect: "/" },
  ],
});

// A chart tooltip shown when a click navigates away would otherwise stay up over the next page.
router.afterEach(() => hideTip());

// No browser context menu / reload shortcuts in the desktop shell.
window.addEventListener("contextmenu", (e) => {
  const t = e.target as HTMLElement;
  if (!t.closest("input, textarea")) e.preventDefault();
});
window.addEventListener("keydown", (e) => {
  if (e.key === "F5" || (e.ctrlKey && e.key.toLowerCase() === "r")) e.preventDefault();
});

router.onError((e) => logError("router", e));

boot()
  .catch((e) => {
    console.error("boot failed", e);
    logError("boot failed", e);
  })
  .finally(() => {
    // Start page from settings (0 overview, 1 统计 → apps, 2 详细 → apps, 3 categories).
    const start = ["/", "/apps", "/apps", "/categories"][state.config?.General.StartPage ?? 0] ?? "/";
    if (location.hash === "" || location.hash === "#/") router.replace(start);
    const app = createApp(App);
    app.config.errorHandler = (err, _vm, info) => {
      console.error(err);
      logError(`vue (${info})`, err);
    };
    app.use(router).mount("#app");
  });
