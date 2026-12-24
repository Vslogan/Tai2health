<script setup lang="ts">
// Row 2 of the 明细 list (design 14 §2.2, §13): `今日 20 · 全部 · 很久没用 521` — text tabs, one click, single choice.
// The used-in-period tab comes first and is the default (14 §13).
// Active = foreground 600 + 2 px underline; counts 10.5 px subtle. 全部 carries no number (the total lives in the tab).
import { t } from "../../i18n";
import type { Scope } from "../../lib/catalog";

defineProps<{ usedLabel: string; used: number; stale: number; /** counts of the previous period: hide them */ loading?: boolean }>();
const scope = defineModel<Scope>({ required: true });
</script>

<template>
  <div class="scope" role="tablist">
    <button type="button" role="tab" :aria-selected="scope === 'used'" :class="{ on: scope === 'used' }" @click="scope = 'used'">
      {{ usedLabel }}<em class="tnum" :class="{ wait: loading }">{{ used }}</em>
    </button>
    <button type="button" role="tab" :aria-selected="scope === 'all'" :class="{ on: scope === 'all' }" @click="scope = 'all'">{{ t("common.all") }}</button>
    <button type="button" role="tab" :aria-selected="scope === 'stale'" :class="{ on: scope === 'stale' }" @click="scope = 'stale'">
      {{ t("apps.scope.stale") }}<em class="tnum" :class="{ wait: loading }">{{ stale }}</em>
    </button>
  </div>
</template>

<style scoped>
em.wait {
  visibility: hidden;
}
.scope {
  height: 30px;
  flex: none;
  display: flex;
  align-items: stretch;
  gap: 18px;
  padding: 0 14px;
  white-space: nowrap;
}
button {
  position: relative;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 12px;
  color: var(--muted-foreground);
  cursor: pointer;
}
button:hover {
  color: var(--foreground);
}
em {
  font-style: normal;
  font-size: 10.5px;
  color: var(--subtle-foreground);
}
button.on {
  color: var(--foreground);
  font-weight: 600;
}
button.on em {
  color: var(--muted-foreground);
  font-weight: 500;
}
button.on::after {
  content: "";
  position: absolute;
  left: 0;
  right: 0;
  bottom: -1px;
  height: 2px;
  border-radius: 1px;
  background: var(--foreground);
}
button:focus-visible {
  outline: 2px solid var(--ring);
  outline-offset: -2px;
  border-radius: 3px;
}
</style>
