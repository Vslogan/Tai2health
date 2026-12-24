<script setup lang="ts">
// Two native date inputs styled like shadcn Input + quick range chips (muted Tabs track, white active pill).
// Values are yyyy-MM-dd strings.
import { computed } from "vue";
import { t as tx } from "../../i18n";
import { addMonths, ymd, today } from "../../lib/time";

const start = defineModel<string>("start", { required: true });
const end = defineModel<string>("end", { required: true });
withDefaults(defineProps<{ quick?: boolean }>(), { quick: true });

const MIN = "2020-01-01";
const max = computed(() => ymd(today()));
const invalid = computed(() => !!start.value && !!end.value && start.value > end.value);

const QUICK = [
  { key: "month", label: "period.name.thisMonth" },
  { key: "last", label: "period.name.lastMonth" },
  { key: "year", label: "period.name.thisYear" },
  { key: "all", label: "period.all" },
] as const;
type QKey = (typeof QUICK)[number]["key"];

function rangeFor(k: QKey): [string, string] {
  const t = today();
  const first = new Date(t.getFullYear(), t.getMonth(), 1);
  switch (k) {
    case "month":
      return [ymd(first), ymd(t)];
    case "last": {
      const s = addMonths(first, -1);
      return [ymd(s), ymd(new Date(first.getFullYear(), first.getMonth(), 0))];
    }
    case "year":
      return [ymd(new Date(t.getFullYear(), 0, 1)), ymd(t)];
    case "all":
      return [MIN, ymd(t)];
  }
}
const activeQuick = computed(() => QUICK.find((q) => {
  const [s, e] = rangeFor(q.key);
  return s === start.value && e === end.value;
})?.key);
function pick(k: QKey) {
  [start.value, end.value] = rangeFor(k);
}
function clamp(v: string): string {
  if (!v) return v;
  if (v < MIN) return MIN;
  if (v > max.value) return max.value;
  return v;
}
</script>

<template>
  <div class="dr">
    <div class="inputs">
      <input
        :value="start"
        type="date"
        class="di tnum"
        :class="{ invalid }"
        :min="MIN"
        :max="max"
        :title="tx('set.range.start')"
        @change="start = clamp(($event.target as HTMLInputElement).value)"
      />
      <span class="to">{{ tx("set.range.to") }}</span>
      <input
        :value="end"
        type="date"
        class="di tnum"
        :class="{ invalid }"
        :min="MIN"
        :max="max"
        :title="tx('set.range.end')"
        @change="end = clamp(($event.target as HTMLInputElement).value)"
      />
      <slot />
    </div>
    <div v-if="quick || invalid" class="qrow">
      <span v-if="invalid" class="err">{{ tx("set.range.wrong") }}</span>
      <div v-if="quick" class="quick">
        <button v-for="q in QUICK" :key="q.key" type="button" class="qc" :class="{ on: activeQuick === q.key }" @click="pick(q.key)">
          {{ tx(q.label) }}
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.dr {
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  gap: 4px;
}
.inputs {
  display: flex;
  align-items: center;
  gap: 6px;
}
.di {
  height: var(--h-sm);
  width: 116px;
  padding: 0 6px;
  border-radius: var(--radius-md);
  border: 1px solid var(--input);
  background: var(--input-bg);
  color: var(--foreground);
  font: inherit;
  font-size: var(--fs-sm);
  outline: none;
  color-scheme: light;
  transition: border-color var(--dur-1);
}
html.dark .di {
  color-scheme: dark;
}
.di:hover {
  border-color: var(--input-strong);
}
.di:focus {
  border-color: var(--ring);
  box-shadow: 0 0 0 2px var(--ring-soft);
}
.di.invalid {
  border-color: var(--destructive);
}
.di::-webkit-calendar-picker-indicator {
  opacity: 0.55;
  cursor: pointer;
}
.to {
  font-size: var(--fs-sm);
  color: var(--muted-foreground);
}
.quick {
  display: flex;
  align-items: center;
  gap: 1px;
  padding: 2px;
  border-radius: 6px;
  background: var(--muted);
}
.qc {
  height: 20px;
  padding: 0 8px;
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  font-size: 11px;
  color: var(--muted-foreground);
  transition: background var(--dur-1), color var(--dur-1);
}
.qc:hover {
  color: var(--foreground);
}
.qc.on {
  background: var(--pill-bg, var(--card));
  color: var(--foreground);
  font-weight: var(--fw-medium);
  box-shadow: var(--shadow-xs);
}
.qrow {
  display: flex;
  align-items: center;
  gap: 6px;
}
.err {
  font-size: var(--fs-xs);
  color: var(--destructive);
}
</style>
