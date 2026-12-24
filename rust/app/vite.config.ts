import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";

/** 设置 › 外观 › 圆角 (src/lib/corners.ts): every radius in px follows the picked size, so components just write
 *  `border-radius: 6px`. Percentages, `--radius-full` and 0 stay as they are. */
const corners = {
  postcssPlugin: "tai-corners",
  Declaration(d: { prop: string; value: string }) {
    if (!/^(border-([a-z]+-)*radius|--radius-(sm|md|lg|xl|tile))$/.test(d.prop) || d.value.includes("--corner")) return;
    d.value = d.value.replace(/(?<![\w.-])(\d*\.?\d+)px/g, (px, n) => `calc(${px} * var(${Number(n) <= 3 ? "--corner-s" : "--corner"}))`);
  },
};

// https://v2.tauri.app/start/frontend/vite/
export default defineConfig({
  plugins: [vue()],
  css: { postcss: { plugins: [corners] } },
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**"] },
  },
  build: {
    target: "es2022",
    chunkSizeWarningLimit: 1500,
    rollupOptions: {
      // 提醒弹层是独立入口（无边框窗口只加载它），不跟主界面共享 Vue 那套启动流程
      input: {
        main: fileURLToPath(new URL("./index.html", import.meta.url)),
        reminder: fileURLToPath(new URL("./reminder.html", import.meta.url)),
      },
    },
  },
});
