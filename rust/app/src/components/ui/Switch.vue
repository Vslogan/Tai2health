<script setup lang="ts">
const props = withDefaults(defineProps<{ size?: "sm" | "md"; disabled?: boolean }>(), { size: "md", disabled: false });
const model = defineModel<boolean>({ default: false });
const emit = defineEmits<{ change: [v: boolean] }>();
function toggle() {
  if (props.disabled) return;
  model.value = !model.value;
  emit("change", model.value);
}
</script>

<template>
  <label class="ui-switch" :class="[`s-${size}`, { on: model, disabled }]" @click.prevent="toggle">
    <button
      type="button"
      role="switch"
      class="track"
      :aria-checked="!!model"
      :disabled="disabled"
      @keydown.space.prevent="toggle"
      @keydown.enter.prevent="toggle"
      @click.stop.prevent="toggle"
    >
      <span class="thumb" />
    </button>
    <span v-if="$slots.default" class="lb"><slot /></span>
  </label>
</template>

<style scoped>
/* Knob + equal inset on all sides: concentric by construction. -r vars hold the effective (pixel-snapped) sizes. */
.ui-switch {
  --sw-knob: 12px;
  --sw-inset: 2px;
  --sw-knob-r: var(--sw-knob);
  --sw-inset-r: var(--sw-inset);
  display: inline-flex;
  align-items: center;
  gap: 8px;
  font-size: var(--fs-base);
  cursor: pointer;
  min-width: 0;
}
.s-sm {
  --sw-knob: 10px;
}
.track {
  position: relative;
  flex: none;
  width: calc(var(--sw-knob-r) * 2 + var(--sw-inset-r) * 2);
  height: calc(var(--sw-knob-r) + var(--sw-inset-r) * 2);
  border-radius: var(--radius-full);
  background: var(--input-strong);
  transition: background var(--dur-3) var(--ease-out);
}
.track:focus-visible {
  outline: 2px solid var(--ring);
  outline-offset: 1px;
  border-radius: var(--radius-full);
}
.thumb {
  position: absolute;
  top: var(--sw-inset-r);
  left: var(--sw-inset-r);
  width: var(--sw-knob-r);
  height: var(--sw-knob-r);
  border-radius: 50%;
  background: var(--card);
  box-shadow: 0 1px 2px rgba(0, 0, 0, 0.15);
  transition: transform var(--dur-3) var(--ease-spring);
}
.on .track {
  background: var(--switch-on);
}
.on .thumb {
  transform: translateX(var(--sw-knob-r));
}
/* Snap to whole real pixels at any zoom (see lib/dpr.ts); the plain sizes above are the fallback. */
@supports (width: round(nearest, 1px, 1px)) {
  .ui-switch {
    --sw-knob-r: round(nearest, var(--sw-knob), var(--dpx, 1px));
    --sw-inset-r: round(nearest, var(--sw-inset), var(--dpx, 1px));
  }
}
.disabled {
  opacity: 0.5;
  pointer-events: none;
}
.lb {
  min-width: 0;
}
</style>
