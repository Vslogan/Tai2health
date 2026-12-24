<script setup lang="ts">
import { nextTick, onBeforeUnmount, ref, watch } from "vue";
import { t } from "../../i18n";
import { openDialogs } from "./dialogs";
import IconButton from "./IconButton.vue";

const props = withDefaults(
  defineProps<{
    title: string;
    description?: string;
    width?: number;
    closeOnMask?: boolean;
    closeOnEsc?: boolean;
    showClose?: boolean;
    busy?: boolean;
  }>(),
  { width: 360, closeOnMask: true, closeOnEsc: true, showClose: true, busy: false },
);
const open = defineModel<boolean>("open", { default: false });
const emit = defineEmits<{ close: [] }>();
const panel = ref<HTMLElement>();
let restore: HTMLElement | null = null;
const me = Symbol();
const level = ref(0);
const onTop = () => openDialogs[openDialogs.length - 1] === me;
defineExpose({ onTop });
function unlist() {
  const i = openDialogs.indexOf(me);
  if (i >= 0) openDialogs.splice(i, 1);
}

function close() {
  if (!open.value) return;
  open.value = false;
}
function onMask() {
  if (props.closeOnMask && !props.busy) close();
}
function onKey(e: KeyboardEvent) {
  if (e.key === "Escape" && props.closeOnEsc && !props.busy && onTop()) {
    // Not for the dialog below this one, which listens at the same place.
    e.stopImmediatePropagation();
    close();
  }
}
watch(
  open,
  async (v, old) => {
    if (v) {
      level.value = openDialogs.length;
      openDialogs.push(me);
      restore = document.activeElement as HTMLElement | null;
      window.addEventListener("keydown", onKey);
      await nextTick();
      const f = panel.value?.querySelector<HTMLElement>(
        "input:not([disabled]), textarea:not([disabled]), select, [tabindex]:not([tabindex='-1']), .bd button:not([disabled]), .ft button:not([disabled])",
      );
      (f ?? panel.value)?.focus();
    } else {
      unlist();
      window.removeEventListener("keydown", onKey);
      if (old) {
        restore?.focus?.();
        restore = null;
        emit("close");
      }
    }
  },
  { immediate: true },
);
onBeforeUnmount(() => {
  unlist();
  window.removeEventListener("keydown", onKey);
});
</script>

<template>
  <Teleport to="body">
    <Transition name="ui-dlg">
      <div v-if="open" class="ui-dlg-mask" :style="{ zIndex: `calc(var(--z-dialog) + ${level})` }" @mousedown.self="onMask">
        <div
          ref="panel"
          class="ui-dlg"
          role="dialog"
          aria-modal="true"
          tabindex="-1"
          :style="{ width: width + 'px' }"
        >
          <div class="hd">
            <h2 class="t"><slot name="title">{{ title }}</slot></h2>
            <p v-if="description" class="d">{{ description }}</p>
          </div>
          <IconButton v-if="showClose" class="x" icon="close" size="sm" :title="t('common.close')" :disabled="busy" @click="close" />
          <div v-if="$slots.default" class="bd"><slot /></div>
          <div v-if="$slots.footer" class="ft"><slot name="footer" /></div>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>

<style scoped>
.ui-dlg-mask {
  position: fixed;
  inset: 0;
  display: grid;
  place-items: center;
  background: rgba(0, 0, 0, 0.4);
}
html.dark .ui-dlg-mask {
  background: rgba(0, 0, 0, 0.7);
}
.ui-dlg {
  position: relative;
  display: flex;
  flex-direction: column;
  max-width: calc(100vw - 32px);
  max-height: calc(100vh - 64px);
  padding: 16px;
  background: var(--popover);
  color: var(--popover-foreground);
  border: 1px solid var(--border);
  border-radius: var(--radius-xl);
  box-shadow: var(--shadow-pop);
  outline: none;
}
.hd {
  padding-right: 24px;
}
.t {
  font-size: var(--fs-lg);
  font-weight: 600;
  line-height: var(--lh-snug);
}
.d {
  margin-top: 4px;
  font-size: var(--fs-base);
  color: var(--muted-foreground);
  white-space: pre-wrap;
}
.x {
  position: absolute;
  top: 10px;
  right: 10px;
}
.bd {
  margin-top: 14px;
  display: flex;
  flex-direction: column;
  gap: 12px;
  overflow-y: auto;
  min-height: 0;
}
.ft {
  margin-top: 16px;
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}
.ui-dlg-enter-active,
.ui-dlg-leave-active {
  transition: opacity var(--dur-2) var(--ease-out);
}
.ui-dlg-enter-active .ui-dlg,
.ui-dlg-leave-active .ui-dlg {
  transition: transform var(--dur-2) var(--ease-out), opacity var(--dur-2) var(--ease-out);
}
.ui-dlg-enter-from,
.ui-dlg-leave-to {
  opacity: 0;
}
.ui-dlg-enter-from .ui-dlg,
.ui-dlg-leave-to .ui-dlg {
  opacity: 0;
}
</style>
