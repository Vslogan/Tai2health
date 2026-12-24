<script setup lang="ts">
// Grouped settings row (12-dense-varied §3: 12px label, 11px description, min-height 36): [outline icon square] label / description ……… [control] [›]
// The separator is inset to start at the label. `stack` puts the default slot under the row,
// full width (lists, editors). `clickable` turns the row into a button with a chevron (or ↗ for `external`).
// `keywords` extend the search text (label + description are always searchable). The `icon` slot replaces the icon square
// (22px, e.g. an app icon).
import { computed, inject, onBeforeUnmount, watchEffect } from "vue";
import Icon from "../Icon.vue";
import IconTile from "./IconTile.vue";
import type { TileTone } from "./tones";
import { SECTION_KEY, norm, useQuery } from "./context";

const props = withDefaults(
  defineProps<{
    label?: string;
    description?: string;
    icon?: string;
    tone?: TileTone;
    stack?: boolean;
    /** Top-align label and control instead of vertical centering. */
    alignTop?: boolean;
    disabled?: boolean;
    clickable?: boolean;
    external?: boolean;
    danger?: boolean;
    keywords?: string;
    /** Value text shown right-aligned before the chevron (iOS "detail" style). */
    detail?: string;
  }>(),
  { stack: false, alignTop: false, disabled: false, clickable: false, external: false, danger: false },
);
const emit = defineEmits<{ click: [e: MouseEvent] }>();

const q = useQuery();
const section = inject(SECTION_KEY, undefined);
const id = Symbol("row");
const selfMatch = computed(() => {
  const k = norm(q?.value ?? "");
  if (!k) return true;
  return norm(`${props.label ?? ""} ${props.description ?? ""} ${props.keywords ?? ""} ${props.detail ?? ""}`).includes(k);
});
const shown = computed(() => selfMatch.value || !!section?.titleMatch.value);
const hit = computed(() => !!norm(q?.value ?? "") && selfMatch.value);
watchEffect(() => section?.rows.set(id, selfMatch.value));
onBeforeUnmount(() => section?.rows.delete(id));

function onClick(e: MouseEvent) {
  if (props.clickable && !props.disabled) emit("click", e);
}
function onKey(e: KeyboardEvent) {
  if (props.clickable && !props.disabled) emit("click", new MouseEvent("click", { ctrlKey: e.ctrlKey }));
}
</script>

<template>
  <div
    v-show="shown"
    class="gr"
    :class="{ 'has-icon': !!icon || !!$slots.icon, stack, alignTop, disabled, clickable, danger, hit }"
    :role="clickable ? 'button' : undefined"
    :tabindex="clickable && !disabled ? 0 : undefined"
    @click="onClick"
    @keydown.enter.self="onKey"
  >
    <div class="main">
      <slot name="icon"><IconTile v-if="icon" :icon="icon" :tone="tone" class="ic" /></slot>
      <div class="lbl">
        <div class="l">
          <slot name="label">{{ label }}</slot>
        </div>
        <div v-if="description || $slots.description" class="d">
          <slot name="description">{{ description }}</slot>
        </div>
      </div>
      <div v-if="$slots.control || detail || clickable" class="ctl" @click="!clickable && $event.stopPropagation()">
        <slot name="control" />
        <span v-if="detail" class="dt tnum">{{ detail }}</span>
        <Icon v-if="clickable" :name="external ? 'external' : 'right'" :size="external ? 12 : 13" class="chev" />
      </div>
    </div>
    <div v-if="$slots.default" class="body"><slot /></div>
  </div>
</template>

<style scoped>
.gr {
  --gr-indent: 14px;
  position: relative;
  min-width: 0;
  padding: 0 14px;
  transition: background var(--dur-1);
}
.gr.has-icon {
  --gr-indent: 44px; /* 14 pad + 22 tile + 8 gap */
}
/* inset hairline */
.gr::after {
  content: "";
  position: absolute;
  left: var(--gr-indent);
  right: 0;
  bottom: 0;
  height: 1px;
  background: var(--border);
  pointer-events: none;
}
.main {
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: var(--group-row-h, 36px);
  padding: 6px 0;
  min-width: 0;
}
.gr.alignTop .main,
.gr.alignTop .ctl {
  align-items: flex-start;
}
.lbl {
  flex: 1;
  min-width: 0;
}
.l {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  font-size: 12px;
  font-weight: 500;
  line-height: 17px;
  color: var(--foreground);
}
.d {
  margin-top: 1px;
  font-size: 11px;
  line-height: 15px;
  color: var(--muted-foreground);
  min-width: 0;
}
.ctl {
  flex: none;
  margin-left: auto;
  display: flex;
  align-items: center;
  gap: 6px;
  max-width: 62%;
}
.dt {
  font-size: var(--fs-base);
  color: var(--muted-foreground);
  white-space: nowrap;
}
.chev {
  color: var(--subtle-foreground);
}
.body {
  min-width: 0;
  padding: 0 0 10px;
}
.has-icon .body {
  padding-left: 30px; /* align with the label */
}
.clickable {
  cursor: pointer;
}
.clickable:hover {
  background: color-mix(in oklab, var(--muted) 50%, transparent);
}
.clickable:active {
  background: var(--hover-strong);
}
.clickable:focus-visible {
  outline: 2px solid var(--ring);
  outline-offset: -2px;
}
.danger .l {
  color: var(--destructive);
}
.disabled .lbl,
.disabled .body {
  opacity: 0.5;
}
.hit .l {
  font-weight: var(--fw-semibold);
}
.hit {
  background: color-mix(in oklab, var(--muted) 60%, transparent);
}
</style>
