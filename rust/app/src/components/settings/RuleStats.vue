<script setup lang="ts">
// 行为 › 规则概况 (12-dense-varied §3: 26px rows, 14px bars; shadcn "Bar Chart – Horizontal", stacked): one row per filter list (忽略应用 / 忽略网址 /
// 白名单 / 网址白名单), a flat stacked bar of 普通 / 正则 / 无效 entries scaled to the longest list (4px radius, 1px gaps, no track),
// the count outside on the right, square legend below. Clicking a row emits `pick` (the page scrolls to that list). Colours are CSS vars (rules.ts) → live re-theme on palette rolls.
import { computed } from "vue";
import { t } from "../../i18n";
import { RULE_COLORS, ruleCounts, ruleKind, urlRuleKind, type RuleKind } from "./rules";

const props = defineProps<{
  rows: { key: string; label: string; list: string[]; urls?: boolean; off?: boolean }[];
}>();
const emit = defineEmits<{ pick: [key: string] }>();

const KINDS: RuleKind[] = ["plain", "regex", "bad"];
const data = computed(() => props.rows.map((r) => ({ ...r, c: ruleCounts(r.list, r.urls ? urlRuleKind : (v) => ruleKind(v)) })));
const max = computed(() => Math.max(1, ...data.value.map((r) => r.c.total)));
const sums = computed(() => {
  const s = { plain: 0, regex: 0, bad: 0 };
  for (const r of data.value) for (const k of KINDS) s[k] += r.c[k];
  return s;
});
</script>

<template>
  <div class="rs">
    <button v-for="r in data" :key="r.key" type="button" class="row" :class="{ off: r.off }" @click="emit('pick', r.key)">
      <span class="lb">{{ r.label }}</span>
      <span class="track">
        <template v-for="k in KINDS" :key="k">
          <i
            v-if="r.c[k]"
            :style="{ width: (r.c[k] / max) * 100 + '%', background: RULE_COLORS[k] }"
            :title="`${t(`rule.${k}`)} ${r.c[k]}`"
          />
        </template>
        <span class="n tnum">{{ r.c.total }}<small v-if="r.off">{{ t("set.rules.off") }}</small></span>
      </span>
    </button>
    <div class="lg">
      <span v-for="k in KINDS" :key="k" class="li" :class="{ zero: !sums[k] }">
        <i :style="{ background: RULE_COLORS[k] }" />{{ t(`rule.${k}`) }} <b class="tnum">{{ sums[k] }}</b>
      </span>
    </div>
  </div>
</template>

<style scoped>
.rs {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
  --lb: 60px;
}
/* "Website allowlist" */
html:not(:lang(zh)) .rs {
  --lb: 92px;
}
.row {
  display: grid;
  grid-template-columns: var(--lb) minmax(0, 1fr);
  align-items: center;
  gap: 8px;
  height: 26px;
  padding: 0;
  border: 0;
  border-radius: 6px;
  background: transparent;
  text-align: left;
  cursor: pointer;
}
.row:hover .lb {
  color: var(--foreground);
}
.lb {
  font-size: 11px;
  color: var(--muted-foreground);
  white-space: nowrap;
  transition: color var(--dur-1);
}
.track {
  display: flex;
  align-items: center;
  gap: 1px;
  height: 100%;
  min-width: 0;
  padding-right: 64px;
  position: relative;
}
.track i {
  height: 14px;
  min-width: 3px;
  transition: width 300ms cubic-bezier(0.33, 1, 0.68, 1), background-color 200ms;
}
.track i:first-child {
  border-radius: 4px 0 0 4px;
}
.track i:last-of-type {
  border-radius: 0 4px 4px 0;
}
.track i:first-child:last-of-type {
  border-radius: 4px;
}
.off .track i {
  opacity: 0.4;
}
.n {
  margin-left: 8px;
  font-size: 11px;
  font-weight: 600;
  color: var(--foreground);
  white-space: nowrap;
}
.n small {
  margin-left: 4px;
  font-size: 11px;
  font-weight: 400;
  color: var(--muted-foreground);
}
.lg {
  display: flex;
  justify-content: flex-start;
  gap: 14px;
  padding: 4px 0 0 calc(var(--lb) + 8px);
}
.li {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 11px;
  color: var(--muted-foreground);
}
.li i {
  width: 8px;
  height: 8px;
  border-radius: 2px;
  transition: background-color 200ms;
}
.li b {
  font-weight: 600;
  color: var(--foreground);
}
.li.zero {
  opacity: 0.55;
}
</style>
