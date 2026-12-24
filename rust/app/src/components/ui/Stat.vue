<script setup lang="ts">
// shadcn KPI card (09 §1/§3): label (+ Δ badge) on row 1, foreground numeral 22–26/700 (+ 0.6em unit) and hint on
// row 2, optional sparkline / mini area chart (`#spark`, 32–40px tall) at the bottom (or right with sparkSide).
// Δ badge: green up / red down with a tinted background ("semantic", honours deltaInverse); deltaMode "neutral" keeps
// it muted grey (no judgement).
import { computed } from "vue";
import { t } from "../../i18n";
import Icon from "../Icon.vue";
import Skeleton from "./Skeleton.vue";
import type { Tone } from "./types";

const props = withDefaults(
  defineProps<{
    label: string;
    value: string | number;
    unit?: string;
    delta?: number | null;
    deltaInverse?: boolean;
    deltaLabel?: string;
    /** "semantic" (default: green ↑ / red ↓ tinted badge, honours deltaInverse) or "neutral" (muted grey badge) */
    deltaMode?: "neutral" | "semantic";
    hint?: string;
    icon?: string;
    variant?: "card" | "plain" | "tile";
    /** numeral 18 / 24 / 26px */
    size?: "md" | "sm" | "lg";
    /** data role: tints the icon (move = primary, stand = web) */
    tone?: Tone;
    loading?: boolean;
    interactive?: boolean;
    active?: boolean;
    /** spark slot placement: "bottom" (default, full width, 36px) or "right" (compact row, ≤ 96×32) */
    sparkSide?: "bottom" | "right";
    /** spark height in px (bottom placement), default 36 */
    sparkHeight?: number;
  }>(),
  {
    delta: undefined,
    deltaInverse: false,
    deltaMode: "semantic",
    variant: "card",
    size: "md",
    tone: "default",
    loading: false,
    interactive: false,
    active: false,
    sparkSide: "bottom",
    sparkHeight: 36,
  },
);
defineEmits<{ click: [e: MouseEvent] }>();

const dTone = computed(() => {
  const d = props.delta;
  if (d === undefined || d === null || d === 0 || props.deltaMode === "neutral") return "flat";
  return d > 0 !== props.deltaInverse ? "up" : "down";
});
const dText = computed(() => {
  const d = props.delta;
  if (d === null) return "—";
  if (d === undefined) return "";
  if (d === 0) return t("ui.delta.same");
  const a = Math.abs(d);
  return (d > 0 ? "+" : "−") + (a >= 1000 ? Math.round(a / 100) / 10 + "k" : a) + "%";
});
const dTitle = computed(() => {
  const d = props.delta;
  if (d === null) return t("ui.delta.none");
  const label = props.deltaLabel ?? t("ui.delta.label");
  return d === 0 ? t("ui.delta.sameTip", { label }) : t("ui.delta.tip", { label, v: `${d! > 0 ? "+" : "−"}${Math.abs(d ?? 0)}%` });
});
</script>

<template>
  <div
    class="ui-stat"
    :class="[`v-${variant}`, `s-${size}`, `t-${tone}`, `sp-${sparkSide}`, { interactive, active }]"
    @click="$emit('click', $event)"
  >
    <div class="main">
      <div class="r1">
        <Icon v-if="icon" :name="icon" :size="13" class="ic" />
        <span class="lb truncate" :title="label">{{ label }}</span>
        <span v-if="delta !== undefined && !loading" class="chip tnum" :class="dTone" :title="dTitle">
          <Icon v-if="delta" :name="delta > 0 ? 'trend' : 'trend-down'" :size="11" :stroke="2" />{{ dText }}
        </span>
      </div>
      <div class="r2">
        <Skeleton v-if="loading" :width="72" :height="20" />
        <template v-else>
          <span class="val tnum" :title="String(value) + (unit ?? '')">{{ value }}<small v-if="unit" class="u">{{ unit }}</small></span>
          <span v-if="hint" class="hint truncate" :title="hint">{{ hint }}</span>
        </template>
      </div>
      <slot name="footer" />
    </div>
    <div v-if="$slots.spark" class="spark" :style="sparkSide === 'bottom' ? { height: sparkHeight + 'px' } : undefined">
      <slot name="spark" />
    </div>
  </div>
</template>

<style scoped>
.ui-stat {
  display: flex;
  flex-direction: column;
  gap: 6px;
  min-width: 0;
  min-height: 52px;
}
.sp-right {
  flex-direction: row;
  align-items: stretch;
  gap: 10px;
}
.v-card,
.v-tile {
  background: var(--card);
  border: 1px solid var(--card-border);
  border-radius: var(--radius-tile);
  box-shadow: var(--shadow-card);
  padding: 10px 12px;
}
.v-plain {
  padding: 2px 0;
}
.interactive {
  cursor: pointer;
  transition: background-color var(--dur-1), border-color var(--dur-1);
}
.v-card.interactive:hover,
.v-tile.interactive:hover {
  background: color-mix(in oklab, var(--card) 97%, var(--foreground));
  border-color: color-mix(in oklab, var(--card-border) 70%, var(--muted-foreground));
}
.v-plain.interactive:hover {
  background: var(--muted);
  border-radius: var(--radius-md);
}
.active {
  border-color: var(--primary);
  box-shadow: 0 0 0 1px var(--primary);
}
.v-plain.active {
  background: var(--muted);
  border-radius: var(--radius-md);
  box-shadow: none;
}
.main {
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  flex-direction: column;
  justify-content: center;
}
.r1 {
  display: flex;
  align-items: center;
  gap: 5px;
  height: 18px;
  min-width: 0;
}
.ic {
  color: var(--muted-foreground);
  flex: none;
}
.t-move .ic {
  color: var(--primary);
}
.t-stand .ic {
  color: var(--web);
}
.t-exercise .ic {
  color: var(--success);
}
.lb {
  font-size: var(--fs-base);
  font-weight: var(--fw-medium);
  color: var(--muted-foreground);
  line-height: 18px;
  flex: 0 1 auto;
}
.r2 {
  display: flex;
  align-items: baseline;
  gap: 6px;
  min-width: 0;
  margin-top: 2px;
  min-height: 28px;
}
.val {
  font-family: var(--font-display);
  font-size: var(--fs-2xl);
  font-weight: var(--fw-num);
  line-height: 1.15;
  letter-spacing: -0.02em;
  white-space: nowrap;
  color: var(--foreground);
  flex: none;
}
.s-sm .val {
  font-size: 20px;
}
.s-sm .r2 {
  min-height: 24px;
}
.s-lg .val {
  font-size: 26px;
}
.s-lg .r2 {
  min-height: 30px;
}
.u {
  font-size: 0.55em;
  font-weight: var(--fw-medium);
  color: var(--muted-foreground);
  margin: 0 2px 0 1px;
  letter-spacing: 0;
}
.hint {
  font-size: var(--fs-sm);
  color: var(--muted-foreground);
  min-width: 0;
}
/* Δ badge (shadcn): small tinted background */
.chip {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 20px;
  margin-left: auto;
  padding: 0 6px;
  border-radius: var(--radius-md);
  border: 1px solid var(--border);
  font-size: var(--fs-sm);
  font-weight: var(--fw-medium);
  line-height: 1;
  flex: none;
  color: var(--foreground);
  background: transparent;
}
.chip.up {
  color: var(--delta-up);
  background: var(--delta-up-soft);
}
.chip.down {
  color: var(--delta-down);
  background: var(--delta-down-soft);
}
.spark {
  min-width: 0;
  width: 100%;
}
.sp-right .spark {
  align-self: flex-end;
  flex: 0 1 96px;
  width: auto;
  min-width: 40px;
  max-width: 112px;
  height: 32px;
}
.s-lg.sp-right .spark {
  height: 40px;
}
</style>
