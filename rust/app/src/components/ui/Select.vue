<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { t } from "../../i18n";
import Icon from "../Icon.vue";
import ColorDot from "./ColorDot.vue";
import Popover from "./Popover.vue";
import type { SelectOption, Size } from "./types";

const props = withDefaults(
  defineProps<{
    options: SelectOption<any>[];
    placeholder?: string;
    size?: Size;
    width?: number | string;
    disabled?: boolean;
    searchable?: boolean;
    placement?: "bottom-start" | "bottom-end";
  }>(),
  { size: "md", width: "auto", disabled: false, searchable: false, placement: "bottom-start" },
);
const model = defineModel<string | number | null>({ default: null });
const emit = defineEmits<{ change: [v: any] }>();

const open = ref(false);
const q = ref("");
const activeIdx = ref(-1);
const listEl = ref<HTMLElement>();
const searchEl = ref<HTMLInputElement>();
const triggerEl = ref<HTMLButtonElement>();

const selected = computed(() => props.options.find((o) => o.value === model.value));
const filtered = computed(() => {
  const k = q.value.trim().toLowerCase();
  return k ? props.options.filter((o) => o.label.toLowerCase().includes(k) || String(o.value).toLowerCase().includes(k)) : props.options;
});
const triggerStyle = computed(() =>
  props.width === "auto" ? { minWidth: "120px" } : { width: typeof props.width === "number" ? props.width + "px" : props.width },
);

watch(open, async (v) => {
  if (!v) {
    q.value = "";
    return;
  }
  activeIdx.value = Math.max(0, filtered.value.findIndex((o) => o.value === model.value));
  await nextTick();
  if (props.searchable) searchEl.value?.focus();
  else listEl.value?.focus();
  scrollActive();
});
watch(q, () => (activeIdx.value = filtered.value.findIndex((o) => !o.disabled)));

function choose(o: SelectOption<any>) {
  if (o.disabled) return;
  open.value = false;
  triggerEl.value?.focus();
  if (o.value === model.value) return;
  model.value = o.value;
  emit("change", o.value);
}
function move(d: number) {
  const n = filtered.value.length;
  if (!n) return;
  let i = activeIdx.value;
  for (let k = 0; k < n; k++) {
    i = (i + d + n) % n;
    if (!filtered.value[i].disabled) break;
  }
  activeIdx.value = i;
  scrollActive();
}
function scrollActive() {
  nextTick(() => listEl.value?.querySelector<HTMLElement>(`[data-idx="${activeIdx.value}"]`)?.scrollIntoView({ block: "nearest" }));
}
function onKey(e: KeyboardEvent) {
  if (!open.value) {
    if (["ArrowDown", "ArrowUp", "Enter", " "].includes(e.key)) {
      e.preventDefault();
      if (!props.disabled) open.value = true;
    }
    return;
  }
  switch (e.key) {
    case "ArrowDown":
      e.preventDefault();
      move(1);
      break;
    case "ArrowUp":
      e.preventDefault();
      move(-1);
      break;
    case "Home":
      e.preventDefault();
      activeIdx.value = -1;
      move(1);
      break;
    case "End":
      e.preventDefault();
      activeIdx.value = filtered.value.length;
      move(-1);
      break;
    case "Enter": {
      e.preventDefault();
      const o = filtered.value[activeIdx.value];
      if (o) choose(o);
      break;
    }
    case "Escape":
      e.preventDefault();
      open.value = false;
      triggerEl.value?.focus();
      break;
    case "Tab":
      open.value = false;
      break;
  }
}
</script>

<template>
  <Popover
    v-model:open="open"
    :align="placement === 'bottom-end' ? 'end' : 'start'"
    width="auto"
    padding="none"
    :disabled="disabled"
  >
    <template #trigger="{ toggle }">
      <button
        ref="triggerEl"
        type="button"
        class="ui-sel"
        :class="[`s-${size}`, { open, disabled }]"
        :style="triggerStyle"
        :disabled="disabled"
        aria-haspopup="listbox"
        :aria-expanded="open"
        @click="toggle"
        @keydown="onKey"
      >
        <slot name="trigger-label" :option="selected">
          <template v-if="selected">
            <ColorDot v-if="selected.color" :color="selected.color" />
            <Icon v-else-if="selected.icon" :name="selected.icon" :size="size === 'sm' ? 12 : 14" class="oi" />
            <span class="lbl truncate">{{ selected.label }}</span>
          </template>
          <span v-else class="lbl truncate ph">{{ placeholder ?? t('ui.choose') }}</span>
        </slot>
        <Icon name="down" :size="12" class="chev" />
      </button>
    </template>
    <div class="ui-sel-panel" :style="{ minWidth: (triggerEl?.offsetWidth ?? 120) + 'px' }">
      <div v-if="searchable" class="srch">
        <Icon name="search" :size="12" />
        <input ref="searchEl" v-model="q" :placeholder="t('common.search')" spellcheck="false" @keydown="onKey" />
      </div>
      <div ref="listEl" class="list" role="listbox" tabindex="-1" @keydown="onKey">
        <div
          v-for="(o, i) in filtered"
          :key="String(o.value)"
          class="opt"
          role="option"
          :data-idx="i"
          :aria-selected="o.value === model"
          :class="{ active: i === activeIdx, disabled: o.disabled, desc: !!o.description }"
          @mousemove="activeIdx = i"
          @click="choose(o)"
        >
          <slot name="option" :option="o" :selected="o.value === model">
            <ColorDot v-if="o.color" :color="o.color" />
            <Icon v-else-if="o.icon" :name="o.icon" :size="14" class="oi" />
            <span class="txt">
              <span class="truncate">{{ o.label }}</span>
              <span v-if="o.description" class="d truncate">{{ o.description }}</span>
            </span>
          </slot>
          <Icon v-if="o.value === model" name="check" :size="14" class="ck" />
        </div>
        <div v-if="!filtered.length" class="none">{{ t('ui.noMatch') }}</div>
      </div>
    </div>
  </Popover>
</template>

<style scoped>
.ui-sel {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  height: var(--h-md);
  padding: 0 8px;
  border-radius: var(--radius-md);
  border: 1px solid var(--input);
  background: var(--input-bg);
  box-shadow: var(--shadow-xs);
  font-size: var(--fs-base);
  text-align: left;
  transition: border-color var(--dur-1), box-shadow var(--dur-1), background-color var(--dur-1);
}
html.dark .ui-sel {
  background: color-mix(in oklab, var(--input) 30%, transparent);
}
.s-sm {
  height: var(--h-sm);
  padding: 0 7px;
  font-size: var(--fs-base);
}
.s-lg {
  height: var(--h-lg);
}
.ui-sel:hover {
  border-color: var(--input-strong);
}
.ui-sel.open,
.ui-sel:focus-visible {
  outline: none;
  border-color: var(--ring);
  box-shadow: 0 0 0 3px var(--ring-soft);
}
.ui-sel:disabled {
  opacity: 0.5;
}
.lbl {
  flex: 1;
}
.ph {
  color: var(--subtle-foreground);
}
.oi {
  color: var(--muted-foreground);
}
.chev {
  color: var(--muted-foreground);
  margin-left: auto;
  transition: transform var(--dur-2) var(--ease-out);
}
.open .chev {
  transform: rotate(180deg);
}
.ui-sel-panel {
  max-width: 360px;
}
.srch {
  display: flex;
  align-items: center;
  gap: 6px;
  height: 30px;
  padding: 0 10px;
  border-bottom: 1px solid var(--border);
  color: var(--muted-foreground);
}
.srch input {
  flex: 1;
  min-width: 0;
  border: 0;
  outline: none;
  background: transparent;
  font-size: var(--fs-base);
  color: var(--foreground);
}
.srch input::placeholder {
  color: var(--subtle-foreground);
}
.list {
  max-height: 260px;
  overflow-y: auto;
  padding: 4px;
  outline: none;
}
.opt {
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 24px;
  padding: 0 8px;
  border-radius: var(--radius-sm);
  font-size: var(--fs-base);
  cursor: default;
}
.opt.desc {
  min-height: 36px;
}
.opt.active {
  background: var(--muted);
}
.opt.disabled {
  opacity: 0.45;
  pointer-events: none;
}
.txt {
  display: flex;
  flex-direction: column;
  min-width: 0;
  flex: 1;
  line-height: var(--lh-snug);
}
.d {
  font-size: var(--fs-xs);
  color: var(--muted-foreground);
}
.ck {
  color: var(--primary-text);
  margin-left: auto;
}
.none {
  padding: 8px;
  font-size: var(--fs-sm);
  color: var(--muted-foreground);
  text-align: center;
}
</style>
