<script setup lang="ts">
// Single top bar (44px, design/13 §4): it also carries the page header, so pages have no header row of their own.
//   left  : logo (grey when recording is paused) · "Tai" · RecordToggle (click = start / stop recording) · ThemeToggle
//           (浅色 → 深色 → 跟随系统) · <div id="tb-title"> — the page teleports its period title here
//   centre: capsule nav (概览 / 明细 / 分类 / 设置) — owner: "把设置也作为一个tab放上去，而不是单独右侧一个图标";
//           应用 + 网站 merged into 明细 (design 14 §13: "tab上面应用和网站就融合到一起吧")
//   right : <div id="tb-period"> — the page teleports <PeriodNav size="sm"/> here (empty on pages without a period)
//           | window controls   (owner: "这部分放到左侧去，右侧现在控件太多了")
// Pages use <Teleport to="#tb-title" defer> / <Teleport to="#tb-period" defer>; both targets live as long as the app.
// 12 §3 compact: 28px capsule, 24px controls, 12px text. Neutral chrome: colour only in the logo and the status dot.
// Width: the right cluster keeps its natural width; the left title truncates first, then the capsule drops its icons.
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { useRoute } from "vue-router";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { t, type Key } from "../i18n";
import { isTauri } from "../lib/api";
import { state } from "../lib/store";
import { updateNews } from "../lib/update";
import Icon from "./Icon.vue";
import LogoMark from "./LogoMark.vue";
import RecordToggle from "./RecordToggle.vue";
import ThemeToggle from "./ThemeToggle.vue";
import { Divider } from "./ui";
import { useIndicator } from "./ui/useIndicator";

const route = useRoute();

const nav: { to: string; label: Key; icon: string; match: (p: string) => boolean }[] = [
  { to: "/", label: "nav.overview", icon: "home", match: (p: string) => p === "/" },
  {
    to: "/apps",
    label: "nav.apps",
    icon: "list",
    match: (p: string) => p === "/apps" || p === "/web" || p.startsWith("/app/") || p.startsWith("/site/"),
  },
  { to: "/categories", label: "nav.categories", icon: "layers", match: (p: string) => p.startsWith("/categories") },
  { to: "/settings", label: "nav.settings", icon: "settings", match: (p: string) => p.startsWith("/settings") },
];
const activeIdx = computed(() => nav.findIndex((n) => n.match(route.path)));
const capsule = ref<HTMLElement>();
const { style: indStyle, ready } = useIndicator(capsule, () => activeIdx.value);

const paused = computed(() => state.status.state === "paused");

// ---- window controls
const win = isTauri ? getCurrentWindow() : null;
const maximized = ref(false);
let unlisten: (() => void) | undefined;
onMounted(async () => {
  if (!win) return;
  try {
    maximized.value = await win.isMaximized();
    unlisten = await win.onResized(async () => (maximized.value = await win.isMaximized()));
  } catch {
    /* ignore */
  }
});
onBeforeUnmount(() => unlisten?.());
const minimize = () => win?.minimize();
const toggleMax = () => win?.toggleMaximize();
// A close request: the shell hides the window to the tray, saves its size and tells store.ts to stop refreshing.
const hide = () => win?.close();
const maxTip = computed(() => t(maximized.value ? "top.restore" : "top.maximize"));
const closeTip = computed(() => (state.config?.General.ShowTrayIcon === false ? t("top.close") : t("top.closeToTray")));
</script>

<template>
  <header class="topbar" data-tauri-drag-region>
    <div class="left" data-tauri-drag-region>
      <LogoMark class="logo" :size="18" :paused="paused" data-tauri-drag-region />
      <span class="brand" data-tauri-drag-region>Tai</span>
      <div class="ltools">
        <RecordToggle />
        <ThemeToggle class="theme" />
      </div>
      <div id="tb-title" class="tb-title" data-tauri-drag-region />
    </div>

    <nav ref="capsule" class="capsule">
      <span class="ind" :class="{ ready }" :style="indStyle" />
      <router-link
        v-for="(n, i) in nav"
        :key="n.to"
        :to="n.to"
        class="nav-item"
        :data-active="i === activeIdx ? 'true' : undefined"
        :aria-current="i === activeIdx ? 'page' : undefined"
        :title="n.to === '/settings' && updateNews ? t('top.update', { v: updateNews.version }) : undefined"
        draggable="false"
      >
        <Icon :name="n.icon" :size="13" class="nav-ic" />
        <span>{{ t(n.label) }}</span>
        <i v-if="n.to === '/settings' && updateNews" class="new" />
      </router-link>
    </nav>

    <div class="right" data-tauri-drag-region>
      <span class="fill" data-tauri-drag-region />
      <div id="tb-period" class="tb-period" />
      <Divider vertical :height="16" :spacing="2" class="wc-div" />
      <div class="wc">
        <button type="button" :title="t('top.minimize')" :aria-label="t('top.minimize')" @click="minimize"><Icon name="min" :size="14" :stroke="1.5" /></button>
        <button type="button" :title="maxTip" :aria-label="maxTip" @click="toggleMax">
          <Icon :name="maximized ? 'restore' : 'max'" :size="12" :stroke="1.5" />
        </button>
        <button type="button" class="close" :title="closeTip" :aria-label="closeTip" @click="hide">
          <Icon name="close" :size="14" :stroke="1.5" />
        </button>
      </div>
    </div>
  </header>
</template>

<style scoped>
.topbar {
  position: relative;
  z-index: var(--z-topbar);
  flex: none;
  height: var(--topbar-h);
  display: flex;
  align-items: center;
  gap: 12px;
  background: var(--background);
  border-bottom: 1px solid var(--border);
}

.left {
  flex: 1 1 0;
  display: flex;
  align-items: center;
  gap: 8px;
  padding-left: 12px;
  height: 100%;
  min-width: 0;
}
/* page title slot: one line, truncates first when the bar gets narrow */
.tb-title {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  flex: 0 1 auto;
  overflow: hidden;
  white-space: nowrap;
  font-size: var(--fs-base);
  color: var(--muted-foreground);
}
.tb-title:empty {
  display: none;
}
.tb-title > :deep(*) {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}
/* the line before the title: part of it, so it goes when a page hides its title */
.tb-title > :deep(:first-child) {
  padding-left: 9px;
  background: linear-gradient(var(--border), var(--border)) 0 50% / 1px 14px no-repeat;
}
/* narrow windows: the page title is worth more than the wordmark next to the logo */
@media (max-width: 1279px) {
  .left:has(.tb-title:not(:empty)) .brand {
    display: none;
  }
}
.logo {
  flex: none;
}
.ltools {
  display: flex;
  align-items: center;
  gap: 2px;
  flex: none;
  margin-left: 4px;
}
.ltools > :first-child {
  margin-right: 4px;
}
.brand {
  flex: none;
  font-size: 13px;
  font-weight: var(--fw-semibold);
  letter-spacing: -0.01em;
  color: var(--foreground);
}

/* capsule nav */
.capsule {
  flex: none;
  position: relative;
  display: inline-flex;
  align-items: center;
  gap: 0;
  height: 28px;
  padding: 2px;
  border-radius: var(--radius-lg);
  background: var(--muted);
}
.ind {
  position: absolute;
  left: 0;
  top: 2px;
  bottom: 2px;
  z-index: 0;
  border-radius: var(--radius-md);
  background: var(--pill-bg);
  box-shadow: 0 1px 2px rgba(0, 0, 0, 0.06), 0 1px 3px rgba(0, 0, 0, 0.08);
  pointer-events: none;
}
html.dark .ind {
  background: color-mix(in oklab, var(--input) 30%, var(--background));
  box-shadow: inset 0 0 0 1px var(--input);
}
.ind.ready {
  transition: transform var(--dur-3) var(--ease-spring), width var(--dur-3) var(--ease-spring), opacity var(--dur-2) var(--ease-out);
}
.nav-item {
  position: relative;
  z-index: 1;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 24px;
  padding: 0 12px;
  border-radius: var(--radius-md);
  font-size: var(--fs-base);
  font-weight: var(--fw-medium);
  line-height: 1;
  color: var(--muted-foreground);
  text-decoration: none;
  white-space: nowrap;
  transition: color var(--dur-1);
  -webkit-user-drag: none;
}
.nav-item:hover {
  color: var(--foreground);
  text-decoration: none;
}
.nav-item[data-active="true"] {
  color: var(--foreground);
}
.nav-item[data-active="true"] .nav-ic {
  color: var(--foreground);
}
/* a newer version is out */
.new {
  position: absolute;
  top: 4px;
  right: 4px;
  width: 5px;
  height: 5px;
  border-radius: 50%;
  background: var(--primary);
}
.nav-item:focus-visible {
  outline-offset: -1px;
  border-radius: var(--radius-md);
}
/* the words of other languages are longer */
@media (max-width: 1160px) {
  html:not(:lang(zh)) .nav-ic {
    display: none;
  }
}
@media (max-width: 1000px) {
  .nav-ic {
    display: none;
  }
  .nav-item {
    padding: 0 10px;
  }
  html:not(:lang(zh)) .nav-item {
    padding: 0 6px;
  }
  html:not(:lang(zh)) .topbar {
    gap: 8px;
  }
  /* also in the settings */
  html:not(:lang(zh)) .theme {
    display: none;
  }
}

/* right side */
/* left and right both grow from 0 (capsule centred); the right never goes below its content width, so the left
   (title) gives way first */
.right {
  flex: 1 1 0;
  min-width: max-content;
  display: flex;
  align-items: center;
  gap: 8px;
  height: 100%;
}
.fill {
  flex: 1;
  align-self: stretch;
  min-width: 0;
}
.tb-period {
  display: flex;
  align-items: center;
  flex: none;
}
.tb-period:empty {
  display: none;
}
/* the divider only separates the period controls from the window controls */
.tb-period:empty + .wc-div {
  display: none;
}
.wc {
  display: flex;
  height: 100%;
  flex: none;
}
.wc button {
  width: 40px;
  height: 100%;
  display: grid;
  place-items: center;
  color: var(--muted-foreground);
  border-radius: 0;
  transition: background var(--dur-1), color var(--dur-1);
}
.wc button:hover {
  background: var(--hover-strong);
  color: var(--foreground);
}
.wc button:focus-visible {
  outline-offset: -2px;
  border-radius: 0;
}
.wc .close:hover {
  background: var(--destructive);
  color: #fff;
}
.wc .close:active {
  background: color-mix(in oklab, var(--destructive) 88%, black);
  color: #fff;
}
</style>
