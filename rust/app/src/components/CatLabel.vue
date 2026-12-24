<script setup lang="ts">
// Category of an app / site in a small list row: colour dot + name, 未分类 = hollow ring (same look as the 明细 list).
// `compact` = the dot only, the name in the tooltip.
import { computed } from "vue";
import type { CatalogKind } from "../lib/api";
import { state } from "../lib/store";
import { catList, cellName } from "./apps/listCols";

const props = defineProps<{ kind: CatalogKind; id: number; compact?: boolean }>();
const look = computed(() => {
  void state.dark; // colours are theme-normalised
  const all = catList(props.kind);
  return all.find((c) => c.id === props.id) ?? all[all.length - 1];
});
</script>

<template>
  <span class="cat" :class="{ compact }" :title="look.name">
    <i class="dot" :class="{ none: look.color === null }" :style="look.color ? { background: look.color } : undefined" />
    <span v-if="!compact" class="cn" :class="{ unc: look.id === 0 }">{{ cellName(look) }}</span>
  </span>
</template>

<style scoped>
.cat {
  flex: none;
  width: 72px;
  display: flex;
  align-items: center;
  gap: 5px;
}
.cat.compact {
  width: auto;
}
.dot {
  flex: none;
  width: 7px;
  height: 7px;
  border-radius: 50%;
}
.dot.none {
  box-shadow: inset 0 0 0 1px var(--subtle-foreground);
}
.cn {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 11.5px;
  color: var(--muted-foreground);
}
.cn.unc {
  color: var(--subtle-foreground);
}
</style>
