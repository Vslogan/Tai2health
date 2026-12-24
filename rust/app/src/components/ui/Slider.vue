<script setup lang="ts">
// Range slider: thin track filled up to the thumb, `mark` = a tick under the track (the default value).
import { computed } from "vue";

const props = withDefaults(defineProps<{ min?: number; max?: number; step?: number; mark?: number; width?: number; label?: string }>(), {
  min: 0,
  max: 100,
  step: 1,
  width: 132,
});
const model = defineModel<number>({ required: true });
const at = (v: number) => (Math.min(props.max, Math.max(props.min, v)) - props.min) / (props.max - props.min || 1);
const style = computed(() => ({ width: props.width + "px", "--p": at(model.value), "--m": at(props.mark ?? props.min) }));
</script>

<template>
  <span class="ui-slider" :style="style">
    <input
      type="range"
      :min="min"
      :max="max"
      :step="step"
      :value="model"
      :aria-label="label"
      @input="model = Number(($event.target as HTMLInputElement).value)"
    />
    <i v-if="mark != null" class="mark" />
  </span>
</template>

<style scoped>
.ui-slider {
  --th: 14px; /* thumb */
  position: relative;
  display: inline-block;
  flex: none;
  height: 24px;
}
input {
  appearance: none;
  display: block;
  width: 100%;
  height: 100%;
  margin: 0;
  background: none;
  cursor: pointer;
  outline: none;
}
input::-webkit-slider-runnable-track {
  height: 4px;
  border-radius: var(--radius-full);
  background: linear-gradient(
    to right,
    var(--foreground) calc(var(--th) / 2 + var(--p) * (100% - var(--th))),
    var(--input-strong) 0
  );
}
input::-webkit-slider-thumb {
  appearance: none;
  width: var(--th);
  height: var(--th);
  margin-top: -5px;
  border-radius: 50%;
  border: 1.5px solid var(--foreground);
  background: var(--background);
  transition: box-shadow var(--dur-1);
}
input:hover::-webkit-slider-thumb {
  box-shadow: 0 0 0 3px color-mix(in oklab, var(--foreground) 10%, transparent);
}
input:focus-visible::-webkit-slider-thumb {
  box-shadow: 0 0 0 2px var(--background), 0 0 0 4px var(--ring);
}
.mark {
  position: absolute;
  left: calc(var(--th) / 2 + var(--m) * (100% - var(--th)) - 0.5px);
  bottom: 0;
  width: 1px;
  height: 4px;
  background: var(--subtle-foreground);
  pointer-events: none;
}
</style>
