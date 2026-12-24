<script setup lang="ts">
// Top-bar theme toggle (design/13 §4): one icon button cycling 浅色 → 深色 → 跟随系统 (sun / moon / monitor).
// Writes General.Theme (0 light / 1 dark / 2 system) through store.saveConfig, the same field Settings edits, so both
// stay in sync (Settings pulls external config changes in). applyTheme() follows state.config immediately.
import { computed, ref } from "vue";
import { t as tx } from "../i18n";
import { fail, saveConfig, state } from "../lib/store";
import { IconButton } from "./ui";

const NAMES = ["theme.name.light", "theme.name.dark", "theme.name.system"] as const;
const ICONS = ["sun", "moon", "monitor"] as const;

const mode = computed(() => {
  const t = state.config?.General.Theme ?? 2;
  return t === 0 || t === 1 ? t : 2;
});
const next = computed(() => (mode.value + 1) % 3);
const title = computed(() => tx("theme.tip", { a: tx(NAMES[mode.value]), b: tx(NAMES[next.value]) }));
const busy = ref(false);

async function cycle() {
  const c = state.config;
  if (!c || busy.value) return;
  const copy = JSON.parse(JSON.stringify(c)) as typeof c;
  copy.General.Theme = next.value;
  busy.value = true;
  try {
    await saveConfig(copy);
  } catch (e) {
    fail(e);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <IconButton :icon="ICONS[mode]" :title="title" :disabled="!state.config" @click="cycle" />
</template>
