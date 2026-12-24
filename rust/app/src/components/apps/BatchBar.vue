<script setup lang="ts">
// Footer of the Apps-page list while rows are selected (design 14 §2.6, mock final_filter.png):
// `[−] 已选 3 个 · 改分类 ▾ · 忽略 · 取消 …… 符合 168 个`. The leading box is half-checked (never ✓, so it does not read
// as "all selected"); the right side only appears when a filter is on.
import { ref } from "vue";
import { t, tn } from "../../i18n";
import Icon from "../Icon.vue";
import { Popover } from "../ui";
import CatPicker from "./CatPicker.vue";
import type { CatLook } from "./listCols";

defineProps<{
  count: number;
  cats: CatLook[];
  /** Rows matching the filters; null = no filter on (right side hidden). */
  matched: number | null;
  /** Websites: the app categories to count them in, and whether some are in one. */
  appCats: CatLook[];
  appNone: boolean;
  busy?: boolean;
}>();
const emit = defineEmits<{ setCategory: [id: number]; setAppCategory: [id: number]; ignore: []; clear: [] }>();
const open = ref(false);
function pick(id: number | null) {
  open.value = false;
  if (id !== null) emit("setCategory", id);
}
function pickApp(id: number) {
  open.value = false;
  emit("setAppCategory", id);
}
</script>

<template>
  <div class="lfoot batch" role="toolbar" :aria-label="t('apps.batch')">
    <button type="button" class="half" :title="t('apps.batch.clear')" :aria-label="t('apps.batch.clear')" @click="emit('clear')">
      <Icon name="minus" :size="10" :stroke="2.8" />
    </button>
    <b class="tnum">{{ t("common.nSelected", { n: count }) }}</b>
    <Popover v-model:open="open" placement="top" align="start" :offset="6">
      <template #trigger="{ toggle }">
        <button type="button" class="bb" :disabled="busy" @click="toggle">{{ t("menu.list.category") }}<Icon name="down" :size="10" :stroke="2.2" /></button>
      </template>
      <CatPicker :cats="cats" :current="null" check create :app-cats="appCats" :app-none="appNone" @pick="pick" @pick-app="pickApp" />
    </Popover>
    <button type="button" class="bb ghost" :disabled="busy" @click="emit('ignore')">{{ t("common.ignore") }}</button>
    <button type="button" class="bb ghost" @click="emit('clear')">{{ t("common.cancel") }}</button>
    <span class="sp" />
    <span v-if="matched !== null" class="mu tnum">{{ tn("apps.batch.match", matched) }}</span>
  </div>
</template>

<style scoped>
.lfoot {
  height: 30px;
  flex: none;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 0 12px;
  margin: 0 4px;
  font-size: 11.5px;
  color: var(--muted-foreground);
  border-top: 1px solid var(--border-soft);
  white-space: nowrap;
}
b {
  color: var(--foreground);
  font-weight: 600;
}
.half {
  display: grid;
  place-items: center;
  width: 14px;
  height: 14px;
  border-radius: min(4px, 35%); /* never as round as a radio button */
  background: var(--btn-primary);
  color: var(--btn-primary-foreground);
  flex: none;
  cursor: pointer;
}
.bb {
  height: 22px;
  padding: 0 9px;
  border-radius: 6px;
  background: var(--btn-primary);
  color: var(--btn-primary-foreground);
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 11.5px;
  cursor: pointer;
}
.bb:hover {
  background: var(--btn-primary-hover);
}
.bb.ghost {
  background: none;
  color: var(--foreground);
  box-shadow: inset 0 0 0 1px var(--border);
}
.bb.ghost:hover {
  background: var(--muted);
}
.bb:disabled {
  opacity: 0.5;
  pointer-events: none;
}
.sp {
  flex: 1;
}
.mu {
  color: var(--muted-foreground);
}
</style>
