<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from "vue";
import { t } from "../../i18n";
import Icon from "../Icon.vue";
import Input from "./Input.vue";
import Kbd from "./Kbd.vue";

const props = withDefaults(
  defineProps<{ placeholder?: string; width?: number | string; size?: "sm" | "md"; debounce?: number; hotkey?: boolean }>(),
  { width: 180, size: "md", debounce: 120, hotkey: false },
);
const model = defineModel<string>({ default: "" });
const emit = defineEmits<{ enter: [value: string] }>();

const local = ref(model.value ?? "");
const focused = ref(false);
const inp = ref<InstanceType<typeof Input>>();
let timer: ReturnType<typeof setTimeout> | undefined;

watch(model, (v) => {
  if ((v ?? "") !== local.value) local.value = v ?? "";
});
function onLocal(v: string | number) {
  local.value = String(v);
  clearTimeout(timer);
  if (props.debounce <= 0) model.value = local.value;
  else timer = setTimeout(() => (model.value = local.value), props.debounce);
}
function flush() {
  clearTimeout(timer);
  if (model.value !== local.value) model.value = local.value;
}
function clear() {
  clearTimeout(timer);
  local.value = "";
  model.value = "";
  inp.value?.focus();
}
function onEsc(e: KeyboardEvent) {
  if (local.value) {
    e.stopPropagation();
    clear();
  } else (e.target as HTMLInputElement).blur();
}
function onEnter() {
  flush();
  emit("enter", local.value);
}
function onKey(e: KeyboardEvent) {
  if (e.ctrlKey && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "f") {
    e.preventDefault();
    inp.value?.focus();
    inp.value?.select();
  }
}
onMounted(() => props.hotkey && window.addEventListener("keydown", onKey));
onBeforeUnmount(() => {
  window.removeEventListener("keydown", onKey);
  clearTimeout(timer);
});
defineExpose({ focus: () => inp.value?.focus() });
</script>

<template>
  <Input
    ref="inp"
    class="ui-search"
    :model-value="local"
    :placeholder="placeholder ?? t('common.search')"
    :size="size"
    icon="search"
    :style="{ width: typeof width === 'number' ? width + 'px' : width }"
    @update:model-value="onLocal"
    @escape="onEsc"
    @enter="onEnter"
    @focus="focused = true"
    @blur="(focused = false), flush()"
  >
    <template #suffix>
      <button v-if="local" type="button" class="clr" :title="t('ui.clearText')" :aria-label="t('ui.clearText')" @mousedown.prevent @click="clear">
        <Icon name="x" :size="12" />
      </button>
      <Kbd v-else-if="hotkey && !focused">Ctrl F</Kbd>
    </template>
  </Input>
</template>

<style scoped>
.clr {
  display: grid;
  place-items: center;
  flex: none;
  width: 16px;
  height: 16px;
  border-radius: var(--radius-sm);
  color: var(--muted-foreground);
  margin-right: -3px;
}
.clr:hover {
  background: var(--hover-strong);
  color: var(--foreground);
}
</style>
