<script setup lang="ts">
import Icon from "../Icon.vue";

const props = withDefaults(defineProps<{ indeterminate?: boolean; disabled?: boolean; label?: string }>(), {
  indeterminate: false,
  disabled: false,
});
const model = defineModel<boolean>({ default: false });
const emit = defineEmits<{ change: [v: boolean] }>();
function toggle() {
  if (props.disabled) return;
  model.value = props.indeterminate ? true : !model.value;
  emit("change", model.value);
}
</script>

<template>
  <label class="ui-cb" :class="{ disabled }" @click.prevent="toggle">
    <button
      type="button"
      role="checkbox"
      class="box"
      :class="{ on: model || indeterminate }"
      :aria-checked="indeterminate ? 'mixed' : !!model"
      :disabled="disabled"
      @keydown.space.prevent="toggle"
      @click.stop.prevent="toggle"
    >
      <Icon v-if="indeterminate" name="minus" :size="10" :stroke="2.5" />
      <Icon v-else-if="model" name="check" :size="10" :stroke="2.5" />
    </button>
    <span v-if="$slots.default || label" class="lb"><slot>{{ label }}</slot></span>
  </label>
</template>

<style scoped>
.ui-cb {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: var(--fs-base);
  cursor: pointer;
  min-width: 0;
}
.ui-cb:not(:has(.lb)) {
  display: flex;
  line-height: 0;
}
.box {
  display: grid;
  place-items: center;
  flex: none;
  width: 14px;
  height: 14px;
  border-radius: min(var(--radius-sm), 35%); /* never as round as a radio button */
  border: 1px solid var(--subtle-foreground);
  background: var(--input-bg);
  color: var(--btn-primary-foreground);
  transition: background var(--dur-1), border-color var(--dur-1);
}
.ui-cb:hover .box:not(.on) {
  border-color: var(--muted-foreground);
}
.box.on {
  background: var(--btn-primary);
  border-color: var(--btn-primary);
}
.box:focus-visible {
  outline: 2px solid var(--ring);
  outline-offset: 1px;
}
.disabled {
  opacity: 0.5;
  pointer-events: none;
}
</style>
