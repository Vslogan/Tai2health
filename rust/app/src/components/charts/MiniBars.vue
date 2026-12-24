<script setup lang="ts">
// Tiny HTML bar distribution (09 §3 shadcn: one primary colour, 4px rounded tops, 2–6px gaps, hover dims the others
// and shows a small card value label). `highlight` keeps the "you are here" bar in colour, others neutral.
import { computed, ref } from "vue";
import { t } from "../../i18n";
import { DIM, durShort } from "../../lib/charts";

const props = withDefaults(
  defineProps<{
    values: number[];
    labels?: string[];
    height?: number;
    color?: string;
    mutedColor?: string;
    highlight?: number | null;
    format?: (v: number, i: number) => string;
    titles?: string[];
    emptyText?: string;
  }>(),
  { height: 128, color: "var(--primary)", mutedColor: "var(--chart-other)", highlight: undefined },
);
const emit = defineEmits<{ pick: [index: number] }>();

const hover = ref<number | null>(null);
const max = computed(() => Math.max(0, ...props.values));
const empty = computed(() => !(max.value > 0));
const gap = computed(() => (props.values.length <= 12 ? 6 : props.values.length <= 24 ? 2 : 1));
const fmt = (v: number, i: number) => (props.format ? props.format(v, i) : durShort(v));
const hasHl = computed(() => props.highlight !== undefined);
const barColor = (i: number) => (!hasHl.value || props.highlight === i ? props.color : props.mutedColor);
const active = computed(() => hover.value ?? (hasHl.value ? props.highlight ?? null : null));
const barH = (v: number) => (v > 0 ? `max(2px, ${(v / max.value) * 100}%)` : "1px");
</script>

<template>
  <div class="mb" :class="{ pad: !empty, hasAct: hover != null }" :style="{ height: height + 'px', '--dim': DIM }">
    <div v-if="empty" class="chart-empty">{{ emptyText ?? t('common.noRecords') }}</div>
    <template v-else>
      <div class="bars" :style="{ gap: gap + 'px' }" @mouseleave="hover = null">
        <div
          v-for="(v, i) in values"
          :key="i"
          class="slot"
          :class="{ act: active === i }"
          :title="titles?.[i]"
          @mouseenter="hover = i"
          @click="emit('pick', i)"
        >
          <span
            v-if="active === i"
            class="val tnum"
            :class="{ hl: hasHl && highlight === i }"
            :style="{ bottom: `calc(${v > 0 ? (v / max) * 100 : 0}% + 2px)` }"
            >{{ fmt(v, i) }}</span
          >
          <span
            class="bar"
            :class="{ zero: !(v > 0), dim: !hasHl }"
            :style="{ height: barH(v), background: v > 0 ? barColor(i) : undefined }"
          />
        </div>
      </div>
      <div v-if="labels" class="labels" :style="{ gap: gap + 'px' }">
        <span v-for="(_, i) in values" :key="i" class="lab">{{ labels[i] ?? "" }}</span>
      </div>
    </template>
  </div>
</template>

<style scoped>
.mb {
  display: flex;
  flex-direction: column;
  width: 100%;
  min-width: 0;
}
.mb.pad {
  padding-top: 14px;
}
.chart-empty {
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 12px;
  color: var(--muted-foreground);
}
.bars {
  flex: 1;
  display: flex;
  align-items: flex-end;
  min-height: 0;
}
.slot {
  position: relative;
  flex: 1;
  min-width: 0;
  height: 100%;
  display: flex;
  align-items: flex-end;
  justify-content: center;
  cursor: pointer;
}
.bar {
  display: block;
  width: 100%;
  max-width: 26px;
  border-radius: 4px 4px 0 0;
  transition: height 350ms cubic-bezier(0.33, 1, 0.68, 1), opacity 150ms, background-color 200ms;
  animation: mb-in 350ms ease-out both;
}
.hasAct .slot:not(.act) .bar {
  opacity: var(--dim, 0.45);
}
.bar.zero {
  background: var(--chart-track);
  border-radius: 1px;
  height: 2px !important;
  background: var(--muted);
}
.val {
  position: absolute;
  left: 50%;
  transform: translate(-50%, -2px);
  padding: 0 5px;
  border-radius: 6px;
  box-shadow: var(--shadow-pop);
  background: var(--popover, var(--card));
  border: 1px solid var(--border);
  font-size: 11px;
  line-height: 13px;
  font-weight: 500;
  white-space: nowrap;
  color: var(--foreground);
  pointer-events: none;
  z-index: 2;
}
@keyframes mb-in {
  from {
    opacity: 0;
  }
}
.tnum {
  font-variant-numeric: tabular-nums;
}
.labels {
  display: flex;
  height: 16px;
  align-items: flex-end;
}
.lab {
  flex: 1;
  min-width: 0;
  text-align: center;
  font-size: 11px;
  line-height: 12px;
  color: var(--muted-foreground);
  white-space: nowrap;
  overflow: visible;
}
@media (prefers-reduced-motion: reduce) {
  .bar {
    transition: none;
    animation: none;
  }
}
</style>
