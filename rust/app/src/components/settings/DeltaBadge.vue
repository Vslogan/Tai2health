<script setup lang="ts">
// shadcn dashboard-01 Δ badge (11-shadcn-bento): outline pill, trend arrow + signed %, neutral foreground.
// delta: % change; null → "—" (nothing to compare with), 0 → 持平, undefined → nothing rendered.
import { computed } from "vue";
import { t } from "../../i18n";
import Icon from "../Icon.vue";

const props = defineProps<{ delta?: number | null; title?: string }>();

const text = computed(() => {
  const d = props.delta;
  if (d === null) return "—";
  if (d === undefined) return "";
  if (d === 0) return t("ui.delta.same");
  const a = Math.abs(d);
  return (d > 0 ? "+" : "−") + (a >= 1000 ? Math.round(a / 100) / 10 + "k" : a) + "%";
});
</script>

<template>
  <span v-if="delta !== undefined" class="db tnum" :title="title">
    <Icon v-if="delta" :name="delta > 0 ? 'arrow-up-right' : 'arrow-down-right'" :size="11" :stroke="2.2" />{{ text }}
  </span>
</template>

<style scoped>
.db {
  flex: none;
  display: inline-flex;
  align-items: center;
  gap: 3px;
  height: 20px;
  padding: 0 7px;
  border: 1px solid var(--border);
  border-radius: 6px;
  font-size: 11px;
  font-weight: 500;
  line-height: 1;
  color: var(--foreground);
  white-space: nowrap;
}
</style>
