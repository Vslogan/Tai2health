<script setup lang="ts">
// Tiny stacked daily bars for a date range (数据 › 导出 / 清空 preview, 12-dense-varied §3 small flat bars): apps = --primary (or --destructive for
// the clear preview), web = --web, 1px gap between the two segments, 2px top radius. ≤ 64 columns (days are summed
// into equal chunks for long ranges). Hover shows a shadcn tooltip card. Pure HTML; colours are CSS vars, so a palette
// roll re-themes it instantly.
import { computed } from "vue";
import { t, tn } from "../../i18n";
import { dateRange, dateText } from "../../i18n/fmt";
import { durShort, hideTip, showTip, tip, tipRow, tipTitle } from "../../lib/charts";
import { dur } from "../../lib/time";
import { chunkDays, type DayRow } from "./usage";

const props = withDefaults(
  defineProps<{
    rows: DayRow[];
    height?: number;
    tone?: "primary" | "danger";
    loading?: boolean;
  }>(),
  { height: 26, tone: "primary", loading: false },
);

const cols = computed(() => chunkDays(props.rows, 64));
const span = computed(() => (props.rows.length ? Math.ceil(props.rows.length / Math.max(1, cols.value.length)) : 1));
const max = computed(() => Math.max(0, ...cols.value.map((c) => c.app + c.web)));
const total = computed(() => props.rows.reduce((s, r) => s + r.app + r.web, 0));
const active = computed(() => props.rows.filter((r) => r.app + r.web > 0).length);
const appColor = computed(() => (props.tone === "danger" ? "var(--destructive)" : "var(--primary)"));
const h = (v: number) => (max.value > 0 && v > 0 ? `max(1px, ${(v / max.value) * 100}%)` : "0");

function enter(e: MouseEvent, i: number) {
  const c = cols.value[i];
  if (!c) return;
  const end = span.value > 1 ? props.rows[Math.min(props.rows.length - 1, (i + 1) * span.value - 1)]?.date : null;
  showTip(
    e,
    tip(
      tipTitle(end && end !== c.date ? dateRange(c.date, end, "iso") : dateText("date.iso", c.date)),
      tipRow(appColor.value, t("common.apps"), dur(c.app, true)),
      c.web > 0 && tipRow("var(--web)", t("common.sites"), dur(c.web, true)),
    ),
  );
}
defineExpose({ total, active });
</script>

<template>
  <div class="rb">
    <div class="bars" :style="{ height: height + 'px' }" @mouseleave="hideTip()">
      <span v-if="loading" class="msg">{{ t("common.loading") }}</span>
      <span v-else-if="!(max > 0)" class="msg">{{ t("set.range.none") }}</span>
      <template v-else>
        <span v-for="(c, i) in cols" :key="c.date" class="col" @mousemove="enter($event, i)">
          <i class="w" :style="{ height: h(c.web) }" />
          <i class="a" :class="{ top: !(c.web > 0) }" :style="{ height: h(c.app), background: appColor }" />
        </span>
      </template>
    </div>
    <div class="meta tnum">
      <span>{{ loading ? "…" : tn("set.range.recorded", active) }}</span>
      <b>{{ loading ? "" : durShort(total) }}</b>
    </div>
  </div>
</template>

<style scoped>
.rb {
  display: flex;
  flex-direction: column;
  gap: 3px;
  margin-top: 2px;
  min-width: 0;
}
.bars {
  display: flex;
  align-items: flex-end;
  gap: 1px;
  padding: 0 1px;
  border-bottom: 1px solid var(--border);
}
.col {
  flex: 1;
  min-width: 1px;
  max-width: 10px;
  height: 100%;
  display: flex;
  flex-direction: column;
  justify-content: flex-end;
  gap: 1px;
  cursor: default;
}
.col:hover {
  background: var(--muted);
}
.col i {
  display: block;
  width: 100%;
  transition: height 300ms ease-out, background-color 200ms;
}
.col .w {
  border-radius: 2px 2px 0 0;
  background: var(--web);
}
.col .a.top {
  border-radius: 2px 2px 0 0;
}
.msg {
  align-self: center;
  margin: auto;
  font-size: 11px;
  color: var(--muted-foreground);
}
.meta {
  display: flex;
  justify-content: space-between;
  gap: 8px;
  font-size: 11px;
  color: var(--muted-foreground);
}
.meta b {
  font-weight: 600;
  color: var(--foreground);
}
</style>
