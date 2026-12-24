<script setup lang="ts">
/**
 * MeterBar: inline progress meter for table / list cells (12-dense-varied §4 "progress-bar table"). A flat rounded bar
 * in a strong colour on a muted track; optional value text after it. Pure HTML; colour is a CSS expression (category
 * var / var(--chart-N) / var(--web)), so palette re-rolls re-theme for free.
 *
 * Props:
 *   value: number                 current value
 *   max?: number                  denominator (default 100)
 *   color?: string                default var(--primary)
 *   height?: number               bar thickness px (default 6; list meters 14–16 per 12 §3)
 *   track?: boolean               show the muted track (default true)
 *   label?: string                text after the bar (e.g. "2h 12m" or "34%"); omitted = none
 *   labelWidth?: number           px reserved for the label (default auto)
 *   segments?: { value: number; color: string; label?: string }[]   stacked meter (overrides value/color)
 *   title?: string                native tooltip
 */
import { computed } from "vue";
import { corner } from "../../lib/corners";

const props = withDefaults(
  defineProps<{
    value?: number;
    max?: number;
    color?: string;
    height?: number;
    track?: boolean;
    label?: string;
    labelWidth?: number;
    segments?: { value: number; color: string; label?: string }[];
    title?: string;
  }>(),
  { value: 0, max: 100, color: "var(--primary)", height: 6, track: true },
);
const clamp = (x: number) => Math.max(0, Math.min(100, x));
const w = computed(() => (props.max > 0 ? clamp((props.value / props.max) * 100) : 0));
const segs = computed(() =>
  props.segments?.map((s) => ({ ...s, w: props.max > 0 ? clamp((Math.max(0, s.value) / props.max) * 100) : 0 })),
);
</script>

<template>
  <span class="mtr" :title="title">
    <span class="mtr-tr" :class="{ track }" :style="{ height: height + 'px', borderRadius: corner(Math.min(4, height / 2)) + 'px' }">
      <template v-if="segs">
        <span v-for="(s, i) in segs" :key="i" class="mtr-f seg" :style="{ width: s.w + '%', background: s.color }" :title="s.label" />
      </template>
      <span v-else class="mtr-f" :style="{ width: (value > 0 ? Math.max(w, 1.5) : 0) + '%', background: color }" />
    </span>
    <span v-if="label != null" class="mtr-l" :style="labelWidth ? { width: labelWidth + 'px' } : undefined">{{ label }}</span>
  </span>
</template>

<style scoped>
.mtr {
  display: flex;
  align-items: center;
  gap: 6px;
  width: 100%;
  min-width: 0;
}
.mtr-tr {
  flex: 1;
  min-width: 12px;
  display: flex;
  overflow: hidden;
}
.mtr-tr.track {
  background: var(--muted);
}
.mtr-f {
  display: block;
  height: 100%;
  flex: none;
  transition: width var(--dur-4, 300ms) var(--ease-out, ease-out), background-color 200ms;
}
.mtr-f.seg + .mtr-f.seg {
  border-left: 1px solid var(--card);
}
.mtr-l {
  flex: none;
  text-align: right;
  font-size: var(--fs-sm);
  line-height: 1;
  color: var(--foreground);
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
</style>
