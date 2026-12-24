<script setup lang="ts">
// Card-header range seg with 自定义 (design/13 §9.8.5 C "RangeSeg", overview-local): quiet 22px segmented buttons
// (same look as the 屏幕时间 seg); the last option 自定义 opens the RangePicker in a popover instead of switching at once
// (cancel keeps the old value). While a custom range is active its option shows "11/20–12/14" and reopens the picker.
import { computed, ref } from "vue";
import { t } from "../../i18n";
import { dateText } from "../../i18n/fmt";
import { parseYmd, rangeShort, ymd, type Period } from "../../lib/time";
import { Popover } from "../ui";
import RangePicker from "../RangePicker.vue";

export interface RangeOpt {
  v: string;
  l: string;
}
const props = withDefaults(
  defineProps<{
    options: RangeOpt[];
    /** current key; "custom" = the custom range */
    value: string;
    /** the active custom range (yyyy-MM-dd), shown as the option label */
    custom: { s: string; e: string } | null;
    /** fold into one button that opens the picker (narrow cards) */
    folded?: boolean;
  }>(),
  { folded: false },
);
const emit = defineEmits<{ pick: [v: string]; custom: [r: { s: string; e: string }] }>();
const open = ref(false);
const ALLOWED: Period[] = ["custom"];
const customLabel = computed(() => (props.value === "custom" && props.custom ? rangeShort({ start: parseYmd(props.custom.s), end: parseYmd(props.custom.e) }) : t("period.unit.custom")));
const foldedLabel = computed(() => (props.value === "custom" ? customLabel.value : props.options.find((o) => o.v === props.value)?.l ?? t("period.unit.custom")));
const pickTitle = computed(() =>
  props.value === "custom" && props.custom
    ? `${t("period.isoRange", { a: dateText("date.iso", props.custom.s), b: dateText("date.iso", props.custom.e) })} · ${t("period.pickDates")}`
    : t("period.pickAny"),
);
function apply(sel: { anchor: Date; end: Date | null }, close: () => void) {
  emit("custom", { s: ymd(sel.anchor), e: ymd(sel.end ?? sel.anchor) });
  close();
}
</script>

<template>
  <Popover v-model:open="open" placement="bottom" align="end" :offset="6" padding="md">
    <template #trigger="{ toggle }">
      <div class="seg" role="radiogroup">
        <template v-if="!folded">
          <button v-for="o in options" :key="o.v" type="button" role="radio" :aria-checked="value === o.v" :class="{ on: value === o.v }" @click="emit('pick', o.v)">{{ o.l }}</button>
        </template>
        <button
          type="button"
          role="radio"
          class="tnum"
          :aria-checked="value === 'custom' || folded"
          :class="{ on: value === 'custom' || folded }"
          :title="pickTitle"
          @click="toggle"
        >{{ folded ? foldedLabel : customLabel }}</button>
      </div>
    </template>
    <template #default="{ close }">
      <RangePicker
        :start="custom ? parseYmd(custom.s) : null"
        :end="custom ? parseYmd(custom.e) : null"
        :allowed="ALLOWED"
        single
        @apply="(sel) => apply(sel, close)"
        @cancel="close"
      />
    </template>
  </Popover>
</template>

<style scoped>
.seg {
  display: inline-flex;
  height: 22px;
  padding: 2px;
  gap: 1px;
  box-sizing: border-box;
  border-radius: 6px;
  background: var(--muted);
}
.seg button {
  all: unset;
  padding: 0 7px;
  font-size: 11px;
  line-height: 18px;
  border-radius: 4px;
  color: var(--muted-foreground);
  cursor: pointer;
  white-space: nowrap;
}
.seg button:hover {
  color: var(--foreground);
}
.seg button:focus-visible {
  outline: 2px solid var(--ring);
  outline-offset: 1px;
}
.seg button.on {
  background: var(--card);
  color: var(--foreground);
  font-weight: 500;
  box-shadow: 0 1px 2px rgb(0 0 0 / 0.08);
}
</style>
