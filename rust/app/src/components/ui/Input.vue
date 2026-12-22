<script setup lang="ts">
import { onMounted, ref } from "vue";
import Icon from "../Icon.vue";
import type { Size } from "./types";

const props = withDefaults(
  defineProps<{
    /** `time` 给健康提醒的勿扰时段用（值是 "HH:MM" 字符串）。 */
    type?: "text" | "number" | "password" | "time";
    placeholder?: string;
    size?: Size;
    icon?: string;
    maxlength?: number;
    disabled?: boolean;
    invalid?: boolean;
    autofocus?: boolean;
    selectOnFocus?: boolean;
  }>(),
  { type: "text", size: "md", disabled: false, invalid: false, autofocus: false, selectOnFocus: false },
);
const model = defineModel<string | number>({ default: "" });
const emit = defineEmits<{
  enter: [e: KeyboardEvent];
  escape: [e: KeyboardEvent];
  blur: [e: FocusEvent];
  focus: [e: FocusEvent];
}>();
const el = ref<HTMLInputElement>();

function onInput(e: Event) {
  const v = (e.target as HTMLInputElement).value;
  model.value = props.type === "number" && v !== "" && !isNaN(Number(v)) ? Number(v) : v;
}
function onFocus(e: FocusEvent) {
  if (props.selectOnFocus) el.value?.select();
  emit("focus", e);
}
function onKey(e: KeyboardEvent) {
  if (e.key === "Enter" && !e.isComposing) emit("enter", e);
  else if (e.key === "Escape") emit("escape", e);
}
onMounted(() => {
  if (props.autofocus) requestAnimationFrame(() => el.value?.focus());
});
defineExpose({ focus: () => el.value?.focus(), select: () => el.value?.select(), el });
</script>

<template>
  <div class="ui-input" :class="[`s-${size}`, { invalid, disabled, 'has-icon': !!icon }]" @mousedown.self.prevent="el?.focus()">
    <Icon v-if="icon" :name="icon" :size="size === 'sm' ? 12 : 14" class="ic" />
    <slot name="prefix" />
    <input
      ref="el"
      :type="type"
      :value="model"
      :placeholder="placeholder"
      :maxlength="maxlength"
      :disabled="disabled"
      spellcheck="false"
      autocomplete="off"
      @input="onInput"
      @keydown="onKey"
      @focus="onFocus"
      @blur="emit('blur', $event)"
    />
    <slot name="suffix" />
  </div>
</template>

<style scoped>
.ui-input {
  position: relative;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  height: var(--h-md);
  padding: 0 8px;
  border-radius: var(--radius-md);
  border: 1px solid var(--input);
  background: var(--input-bg);
  box-shadow: var(--shadow-xs);
  font-size: var(--fs-base);
  color: var(--muted-foreground);
  cursor: text;
  transition: border-color var(--dur-1), box-shadow var(--dur-1), background-color var(--dur-1);
}
.s-sm {
  height: var(--h-sm);
  font-size: var(--fs-base);
  padding: 0 7px;
}
.s-lg {
  height: var(--h-lg);
}
.ui-input:hover {
  border-color: var(--input-strong);
}
.ui-input:focus-within {
  border-color: var(--ring);
  box-shadow: 0 0 0 3px var(--ring-soft);
}
html.dark .ui-input {
  background: color-mix(in oklab, var(--input) 30%, transparent);
}
.invalid,
.invalid:hover,
.invalid:focus-within {
  border-color: var(--destructive);
}
.invalid:focus-within {
  box-shadow: 0 0 0 3px var(--destructive-soft);
}
.disabled {
  opacity: 0.5;
  pointer-events: none;
}
.ic {
  color: var(--muted-foreground);
  flex: none;
}
.has-icon {
  padding-left: 8px;
}
input {
  flex: 1;
  min-width: 0;
  text-overflow: ellipsis;
  width: 100%;
  height: 100%;
  border: 0;
  outline: none;
  background: transparent;
  padding: 0;
  font-size: inherit;
  color: var(--foreground);
}
input::placeholder {
  color: var(--subtle-foreground);
}
input[type="number"]::-webkit-inner-spin-button {
  opacity: 0.5;
  height: 16px;
}
</style>
