<script setup lang="ts">
/**
 * BigNumber: calm hero numeral (08-morandi §2). Neutral foreground, weight 600, units as smaller muted spans
 * ("6h 39m" → 6<small>h</small> 39<small>m</small>). Value changes fade in quietly; an optional short count-up
 * (≤ 300ms ease-out, `countUp`) is available but off by default.
 *
 * Props:
 *   value: number                       seconds (duration) | count (int) | ratio 0..1 or percent (pct, see below)
 *   format: "duration" | "int" | "pct"  duration → "6h 39m" / "45m" / "8s"; int → "1,172" (万 for ≥ 100000);
 *                                       pct → value ≤ 1 is treated as a ratio, otherwise as a percent
 *   size?: number                       font-size px, clamped to ≤ 40 (default: inherit; .tile-num etc.)
 *   tone?: "app" | "web" | "default"    kept for API compatibility; every tone renders in the neutral foreground
 *   gradient?: boolean                  kept for API compatibility; ignored (no gradient text)
 *   duration?: number                   count-up ms when `countUp` (clamped to ≤ 300)
 *   countUp?: boolean                   short ease-out count-up instead of the fade (default false)
 */
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { compactNum, num } from "../../i18n/fmt";

const props = withDefaults(
  defineProps<{
    value: number;
    format: "duration" | "int" | "pct";
    size?: number;
    tone?: "app" | "web" | "default";
    gradient?: boolean;
    duration?: number;
    countUp?: boolean;
  }>(),
  { tone: "default", gradient: false, duration: 300, countUp: false },
);

const reduced = typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
const shown = ref(props.countUp ? 0 : props.value);
const fadeKey = ref(0);
let raf = 0;
function animate(from: number, to: number) {
  cancelAnimationFrame(raf);
  const d = reduced || !props.countUp ? 0 : Math.min(300, Math.max(0, props.duration));
  if (d <= 0 || from === to || !Number.isFinite(to)) {
    shown.value = Number.isFinite(to) ? to : 0;
    return;
  }
  const t0 = performance.now();
  const step = (now: number) => {
    const k = Math.min(1, (now - t0) / d);
    const e = 1 - Math.pow(1 - k, 2);
    shown.value = from + (to - from) * e;
    if (k < 1) raf = requestAnimationFrame(step);
  };
  raf = requestAnimationFrame(step);
}
onMounted(() => {
  if (props.countUp) animate(0, props.value);
});
watch(
  () => props.value,
  (v, old) => {
    if (props.countUp) animate(shown.value, v);
    else {
      shown.value = Number.isFinite(v) ? v : 0;
      if (v !== old) fadeKey.value++;
    }
  },
);
onBeforeUnmount(() => cancelAnimationFrame(raf));

type Part = { n: string; u?: string };
const parts = computed<Part[]>(() => {
  const v = Math.max(0, shown.value);
  if (props.format === "duration") {
    const s = Math.round(v);
    const h = Math.floor(s / 3600);
    const m = Math.floor((s % 3600) / 60);
    if (h > 0) return m > 0 ? [{ n: String(h), u: "h" }, { n: String(m), u: "m" }] : [{ n: String(h), u: "h" }];
    if (m > 0) return [{ n: String(m), u: "m" }];
    return [{ n: String(s % 60), u: "s" }];
  }
  if (props.format === "pct") {
    const p = props.value <= 1 ? v * 100 : v;
    return [{ n: String(Math.round(p)), u: "%" }];
  }
  const n = Math.round(v);
  if (n >= 100000) {
    const [, digits, u] = /^([\d.]+)(.*)$/.exec(compactNum(n >= 1e6 ? Math.round(n / 1e4) * 1e4 : n))!;
    return [{ n: digits, u }];
  }
  return [{ n: num(n) }];
});
const label = computed(() => parts.value.map((p) => p.n + (p.u ?? "")).join(" "));
const fs = computed(() => (props.size ? Math.min(40, props.size) : undefined));
</script>

<template>
  <span class="bn" :style="fs ? { fontSize: fs + 'px' } : undefined" :aria-label="label">
    <span :key="fadeKey" class="bn-in">
      <template v-for="(p, i) in parts" :key="i">
        <span class="bn-n">{{ p.n }}</span><span v-if="p.u" class="bn-u">{{ p.u }}</span><span v-if="i < parts.length - 1" class="bn-sp"> </span>
      </template>
    </span>
  </span>
</template>

<style scoped>
.bn {
  display: inline-flex;
  align-items: baseline;
  max-width: 100%;
  font-family: var(--font-display);
  font-size: min(1em, 40px);
  font-weight: 600;
  line-height: 1.05;
  letter-spacing: -0.02em;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
  color: var(--foreground);
}
.bn-in {
  display: inline-flex;
  align-items: baseline;
  animation: bn-fade 200ms ease-out both;
}
.bn-u {
  font-size: 0.5em;
  font-weight: 500;
  letter-spacing: 0;
  margin-left: 0.05em;
  color: var(--muted-foreground);
}
.bn-sp {
  display: inline-block;
  width: 0.22em;
}
@keyframes bn-fade {
  from {
    opacity: 0;
  }
}
@media (prefers-reduced-motion: reduce) {
  .bn-in {
    animation: none;
  }
}
</style>
