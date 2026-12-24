<script setup lang="ts">
// Icon of a reminder's target: the app / site icon, or the category's emoji.
import type { ReminderKind } from "../lib/api";
import AppIcon from "./AppIcon.vue";
import CatIcon from "./categories/CatIcon.vue";

withDefaults(defineProps<{ kind: ReminderKind; id: number; name: string; iconFile: string; color?: string; size?: number }>(), { color: "", size: 18 });
</script>

<template>
  <AppIcon v-if="kind === 'app' || kind === 'site'" :file="iconFile" :name="name" :size="size" />
  <CatIcon v-else :id="id" :icon-file="iconFile" :color="color" :size="size" />
</template>
