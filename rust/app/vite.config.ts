import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";

// https://v2.tauri.app/start/frontend/vite/
export default defineConfig({
  plugins: [vue()],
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
