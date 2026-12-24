<script setup lang="ts">
import { computed } from "vue";
import { cornerCss } from "../../lib/corners";

const props = withDefaults(
  defineProps<{ color: string; size?: number; shape?: "circle" | "square" | "bar"; ring?: boolean; title?: string }>(),
  { size: 8, shape: "circle", ring: false },
);
const style = computed(() => ({
  background: props.color,
  width: (props.shape === "bar" ? 3 : props.size) + "px",
  height: (props.shape === "bar" ? Math.round(props.size * 1.5) : props.size) + "px",
  borderRadius: props.shape === "circle" ? "50%" : cornerCss(2),
  boxShadow: props.ring ? "0 0 0 2px var(--card)" : undefined,
}));
</script>

<template>
  <span class="ui-dot" :style="style" :title="title" />
</template>

<style scoped>
.ui-dot {
  display: inline-block;
  flex: none;
  vertical-align: middle;
}
</style>
