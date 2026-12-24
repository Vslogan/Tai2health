<script setup lang="ts">
import { computed } from "vue";
import { cornerCss } from "../../lib/corners";

const props = withDefaults(
  defineProps<{ width?: number | string; height?: number | string; radius?: number | string; circle?: boolean; count?: number }>(),
  { width: "100%", height: 12, radius: 4, circle: false, count: 1 },
);
const px = (v: number | string) => (typeof v === "number" ? v + "px" : v);
const items = computed(() =>
  Array.from({ length: Math.max(1, props.count) }, (_, i) => ({
    width: props.count > 1 && i === props.count - 1 ? "60%" : px(props.circle ? props.height : props.width),
    height: px(props.height),
    borderRadius: props.circle ? "50%" : typeof props.radius === "number" ? cornerCss(props.radius) : props.radius,
  })),
);
</script>

<template>
  <span v-if="count <= 1" class="ui-skel" :class="{ circle }" :style="items[0]" aria-hidden="true" />
  <span v-else class="ui-skel-stack" :style="{ width: px(width) }" aria-hidden="true">
    <span v-for="(s, i) in items" :key="i" class="ui-skel" :style="s" />
  </span>
</template>

<style scoped>
.ui-skel {
  display: block;
  flex: none;
  max-width: 100%;
  background: var(--muted);
  animation: ui-pulse 1.6s var(--ease-in-out) infinite alternate;
}
.ui-skel-stack {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
/* quiet opacity pulse (no shimmer gradient) */
@keyframes ui-pulse {
  from {
    opacity: 1;
  }
  to {
    opacity: 0.55;
  }
}
</style>
