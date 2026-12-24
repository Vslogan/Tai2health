<script setup lang="ts">
import { t } from "../../i18n";
import Icon from "../Icon.vue";

withDefaults(defineProps<{ icon?: string; title?: string; description?: string; size?: "sm" | "md" }>(), {
  icon: "inbox",
  size: "md",
});
</script>

<template>
  <div class="ui-empty" :class="`s-${size}`">
    <template v-if="size === 'sm'">
      <Icon :name="icon" :size="14" />
      <span class="t">{{ title ?? t('common.noData') }}</span>
    </template>
    <template v-else>
      <span class="ic"><Icon :name="icon" :size="18" /></span>
      <div class="t">{{ title ?? t('common.noData') }}</div>
      <div v-if="$slots.default || description" class="d"><slot>{{ description }}</slot></div>
    </template>
    <div v-if="$slots.action" class="a"><slot name="action" /></div>
  </div>
</template>

<style scoped>
.ui-empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  text-align: center;
  gap: 6px;
  padding: 28px 12px;
  color: var(--muted-foreground);
}
.ic {
  display: grid;
  place-items: center;
  width: 34px;
  height: 34px;
  border-radius: 8px;
  background: var(--muted);
  color: var(--muted-foreground);
  margin-bottom: 2px;
}
.s-md .t {
  font-size: var(--fs-base);
  font-weight: var(--fw-medium);
  color: var(--foreground);
}
.d {
  font-size: var(--fs-sm);
  color: var(--muted-foreground);
  max-width: 280px;
  line-height: var(--lh-base);
}
.a {
  margin-top: 6px;
}
.s-sm {
  flex-direction: row;
  padding: 16px;
}
.s-sm .t {
  font-size: var(--fs-sm);
}
.s-sm .a {
  margin: 0 0 0 4px;
}
</style>
