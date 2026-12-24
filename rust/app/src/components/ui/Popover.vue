<script setup lang="ts">
import { nextTick, onBeforeUnmount, ref, watch } from "vue";
import { openPopovers } from "./dialogs";

const props = withDefaults(
  defineProps<{
    placement?: "bottom" | "top" | "left" | "right";
    align?: "start" | "center" | "end";
    offset?: number;
    width?: number | "trigger" | "auto";
    padding?: "none" | "sm" | "md";
    closeOnClickOutside?: boolean;
    disabled?: boolean;
  }>(),
  { placement: "bottom", align: "start", offset: 4, width: "auto", padding: "sm", closeOnClickOutside: true, disabled: false },
);
const open = defineModel<boolean>("open", { default: false });
const emit = defineEmits<{ close: [] }>();

const trigger = ref<HTMLElement>();
const panel = ref<HTMLElement>();
const pos = ref<{ left: number; top: number; width?: number }>({ left: -9999, top: -9999 });
const side = ref(props.placement);

function toggle() {
  if (props.disabled) return;
  open.value = !open.value;
}
function close() {
  if (open.value) open.value = false;
}

function place() {
  const t = trigger.value?.getBoundingClientRect();
  const p = panel.value;
  if (!t || !p) return;
  const w = props.width === "trigger" ? t.width : typeof props.width === "number" ? props.width : undefined;
  if (w !== undefined) p.style.width = w + "px";
  const pr = p.getBoundingClientRect();
  const vw = window.innerWidth;
  const vh = window.innerHeight;
  const o = props.offset;
  const M = 6;
  const along = (start: number, size: number, psize: number) =>
    props.align === "start" ? start : props.align === "end" ? start + size - psize : start + size / 2 - psize / 2;
  const at = (s: string) => {
    switch (s) {
      case "top":
        return { left: along(t.left, t.width, pr.width), top: t.top - pr.height - o };
      case "left":
        return { left: t.left - pr.width - o, top: along(t.top, t.height, pr.height) };
      case "right":
        return { left: t.right + o, top: along(t.top, t.height, pr.height) };
      default:
        return { left: along(t.left, t.width, pr.width), top: t.bottom + o };
    }
  };
  const flip: Record<string, "top" | "bottom" | "left" | "right"> = { top: "bottom", bottom: "top", left: "right", right: "left" };
  let s: "top" | "bottom" | "left" | "right" = props.placement;
  let r = at(s);
  const overflows = (x: { left: number; top: number }) =>
    s === "bottom" ? x.top + pr.height > vh - M : s === "top" ? x.top < M : s === "left" ? x.left < M : x.left + pr.width > vw - M;
  if (overflows(r)) {
    const alt = at(flip[s]);
    const s2 = flip[s];
    const fits =
      s2 === "bottom" ? alt.top + pr.height <= vh - M : s2 === "top" ? alt.top >= M : s2 === "left" ? alt.left >= M : alt.left + pr.width <= vw - M;
    if (fits) {
      r = alt;
      s = s2;
    }
  }
  side.value = s;
  pos.value = {
    left: Math.max(M, Math.min(r.left, vw - pr.width - M)),
    top: Math.max(M, Math.min(r.top, vh - pr.height - M)),
    width: w,
  };
}

function onDown(e: PointerEvent) {
  if (!props.closeOnClickOutside) return;
  const t = e.target as Node;
  if (panel.value?.contains(t) || trigger.value?.contains(t)) return;
  close();
}
function onKey(e: KeyboardEvent) {
  if (e.key === "Escape") {
    e.stopPropagation();
    close();
  }
}
function onReflow() {
  place();
}
const me = Symbol();
function bind(on: boolean) {
  if (on) openPopovers.add(me);
  else openPopovers.delete(me);
  const f = on ? window.addEventListener : window.removeEventListener;
  f("pointerdown", onDown as EventListener, true);
  f("keydown", onKey as EventListener, true);
  f("resize", onReflow);
  f("scroll", onReflow, true);
  f("blur", close);
}

watch(
  open,
  async (v, old) => {
    if (v) {
      pos.value = { left: -9999, top: -9999 };
      bind(true);
      await nextTick();
      place();
    } else {
      bind(false);
      if (old) emit("close");
    }
  },
  { immediate: true },
);
watch(
  () => props.disabled,
  (d) => d && close(),
);
onBeforeUnmount(() => bind(false));
defineExpose({ reposition: place, close, toggle });
</script>

<template>
  <span ref="trigger" class="ui-pop-trigger">
    <slot name="trigger" :open="open" :toggle="toggle" :close="close" />
    <Teleport to="body">
    <Transition :name="`ui-pop-${side}`">
      <div
        v-if="open"
        ref="panel"
        class="ui-pop"
        :class="`p-${padding}`"
        :style="{ left: pos.left + 'px', top: pos.top + 'px', width: pos.width ? pos.width + 'px' : undefined }"
      >
        <slot :close="close" />
      </div>
    </Transition>
  </Teleport>
  </span>
</template>

<style scoped>
.ui-pop-trigger {
  display: inline-flex;
  min-width: 0;
}
.ui-pop {
  position: fixed;
  z-index: var(--z-popover);
  background: var(--popover);
  color: var(--popover-foreground);
  border: 1px solid var(--border);
  border-radius: var(--radius-lg);
  box-shadow: var(--shadow-pop);
  max-height: calc(100vh - 12px);
  overflow: auto;
}
.p-none {
  padding: 0;
}
.p-sm {
  padding: 4px;
}
.p-md {
  padding: 10px;
}
.ui-pop-bottom-enter-active,
.ui-pop-top-enter-active,
.ui-pop-left-enter-active,
.ui-pop-right-enter-active,
.ui-pop-bottom-leave-active,
.ui-pop-top-leave-active,
.ui-pop-left-leave-active,
.ui-pop-right-leave-active {
  transition: opacity var(--dur-2) var(--ease-out), transform var(--dur-2) var(--ease-out);
}
.ui-pop-bottom-enter-from,
.ui-pop-bottom-leave-to,
.ui-pop-right-enter-from,
.ui-pop-right-leave-to {
  opacity: 0;
}
.ui-pop-top-enter-from,
.ui-pop-top-leave-to,
.ui-pop-left-enter-from,
.ui-pop-left-leave-to {
  opacity: 0;
}
</style>
