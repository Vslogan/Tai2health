<script setup lang="ts">
// Global context menu, imperative dialogs and toasts, driven by lib/ui.ts + store.toasts.
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { t as tx } from "../i18n";
import { dialog, menu, closeMenu, resolveDialog, type MenuItem } from "../lib/ui";
import { runUndo, toasts, undoToast } from "../lib/store";
import Icon from "./Icon.vue";
import { Button, Dialog, Input } from "./ui";

// ------------------------------------------------------------- context menu
const menuEl = ref<HTMLDivElement>();
const pos = ref({ x: 0, y: 0 });
const origin = ref("top left");
const activeIdx = ref(-1);
const hasIcons = computed(() => !!menu.value?.items.some((it) => it !== "-" && it.icon));

watch(
  () => menu.value,
  async (m) => {
    activeIdx.value = -1;
    if (!m) return;
    pos.value = { x: m.x, y: m.y };
    origin.value = "top left";
    await nextTick();
    const r = menuEl.value?.getBoundingClientRect();
    if (!r) return;
    const M = 6;
    let x = m.x;
    let y = m.y;
    let ox = "left";
    let oy = "top";
    if (x + r.width > window.innerWidth - M) {
      x = m.x - r.width >= M ? m.x - r.width : window.innerWidth - r.width - M;
      ox = "right";
    }
    if (y + r.height > window.innerHeight - M) {
      y = m.y - r.height >= M ? m.y - r.height : window.innerHeight - r.height - M;
      oy = "bottom";
    }
    pos.value = { x: Math.max(M, x), y: Math.max(M, y) };
    origin.value = `${oy} ${ox}`;
    menuEl.value?.focus();
  },
);

function run(it: MenuItem) {
  if (it.disabled) return;
  closeMenu();
  it.run();
}
const enabledIdx = () => (menu.value?.items ?? []).map((it, i) => (it !== "-" && !it.disabled ? i : -1)).filter((i) => i >= 0);
function moveActive(d: number) {
  const ids = enabledIdx();
  if (!ids.length) return;
  const cur = ids.indexOf(activeIdx.value);
  activeIdx.value = cur < 0 ? (d > 0 ? ids[0] : ids[ids.length - 1]) : ids[(cur + d + ids.length) % ids.length];
}

// ------------------------------------------------------------- dialog
const dlg = ref<InstanceType<typeof Dialog>>();
const dlgOpen = computed({
  get: () => !!dialog.value,
  set: (v: boolean) => {
    if (!v && dialog.value) resolveDialog(false);
  },
});
const promptValue = computed({
  get: () => dialog.value?.input ?? "",
  set: (v: string | number) => {
    if (dialog.value) dialog.value.input = String(v);
  },
});

// ------------------------------------------------------------- global keys
function onKey(e: KeyboardEvent) {
  // confirm dialogs: Enter = OK (prompt dialogs handle Enter on the input)
  if (dialog.value && dialog.value.input === undefined && e.key === "Enter" && !e.isComposing && dlg.value?.onTop()) {
    e.preventDefault();
    resolveDialog(true);
    return;
  }
  if (menu.value) {
    switch (e.key) {
      case "Escape":
        e.preventDefault();
        closeMenu();
        return;
      case "ArrowDown":
        e.preventDefault();
        moveActive(1);
        return;
      case "ArrowUp":
        e.preventDefault();
        moveActive(-1);
        return;
      case "Enter":
      case " ": {
        const it = menu.value.items[activeIdx.value];
        if (it && it !== "-") {
          e.preventDefault();
          run(it);
        }
        return;
      }
    }
  }
}
function closeOnEnv() {
  if (menu.value) closeMenu();
}
onMounted(() => {
  window.addEventListener("keydown", onKey);
  window.addEventListener("blur", closeOnEnv);
  window.addEventListener("resize", closeOnEnv);
});
onBeforeUnmount(() => {
  window.removeEventListener("keydown", onKey);
  window.removeEventListener("blur", closeOnEnv);
  window.removeEventListener("resize", closeOnEnv);
});

function closeUndo() {
  undoToast.value = null;
}
function dismissToast(id: number) {
  toasts.value = toasts.value.filter((t) => t.id !== id);
}
</script>

<template>
  <Teleport to="body">
    <div v-if="menu" class="menu-mask" @click="closeMenu" @contextmenu.prevent="closeMenu" @wheel.passive="closeMenu">
      <div
        ref="menuEl"
        class="menu"
        role="menu"
        tabindex="-1"
        :style="{ left: pos.x + 'px', top: pos.y + 'px', transformOrigin: origin }"
        @click.stop
        @contextmenu.stop.prevent
      >
        <template v-for="(it, i) in menu.items" :key="i">
          <div v-if="it === '-'" class="sep" role="separator" />
          <button
            v-else
            type="button"
            role="menuitem"
            tabindex="-1"
            class="mi"
            :class="{ danger: it.danger, active: i === activeIdx }"
            :disabled="it.disabled"
            @mousemove="activeIdx = i"
            @mouseleave="activeIdx = -1"
            @click="run(it)"
          >
            <Icon v-if="it.icon" :name="it.icon" :size="14" class="mic" />
            <span v-else-if="hasIcons" class="mic-pad" />
            <span class="lbl">{{ it.label }}</span>
            <span v-if="it.shortcut || it.checked" class="rt">
              <span v-if="it.shortcut" class="sc">{{ it.shortcut }}</span>
              <Icon v-if="it.checked" name="check" :size="14" class="chk" />
            </span>
          </button>
        </template>
      </div>
    </div>

    <div class="toasts">
      <TransitionGroup name="toast">
        <div v-for="t in toasts" :key="t.id" class="toast" :class="t.kind" role="status" @click="dismissToast(t.id)">
          <Icon :name="t.kind === 'error' ? 'alert' : 'check-circle'" :size="14" class="tic" />
          <span>{{ t.text }}</span>
        </div>
      </TransitionGroup>
    </div>
    <Transition name="toast">
      <div
        v-if="undoToast"
        :key="undoToast.id"
        class="utoast"
        :class="{ placed: !!undoToast.at, wide: !!undoToast.label }"
        role="status"
        :style="undoToast.at ? { left: undoToast.at.left + 12 + 'px', top: undoToast.at.bottom - 36 - 42 + 'px', width: undoToast.at.width - 24 + 'px' } : undefined"
      >
        <Icon :name="undoToast.sticky ? 'info' : 'check'" :size="13" :stroke="2.2" />
        <span class="ut">{{ undoToast.text }}</span>
        <button type="button" class="ub" @click="runUndo">{{ undoToast.label ?? tx('common.undo') }}</button>
        <button type="button" class="ux" :aria-label="tx('common.close')" @click="closeUndo"><Icon name="x" :size="12" /></button>
      </div>
    </Transition>
  </Teleport>

  <Dialog
    ref="dlg"
    v-model:open="dlgOpen"
    :title="dialog?.title ?? ''"
    :description="dialog?.message"
    :width="360"
    :show-close="false"
  >
    <Input
      v-if="dialog && dialog.input !== undefined"
      v-model="promptValue"
      size="md"
      autofocus
      select-on-focus
      :maxlength="dialog.maxLength"
      :placeholder="dialog.placeholder"
      @enter="resolveDialog(true)"
    />
    <template #footer>
      <Button @click="resolveDialog(false)">{{ tx('common.cancel') }}</Button>
      <Button :variant="dialog?.danger ? 'destructive' : 'primary'" @click="resolveDialog(true)">{{ dialog?.ok ?? tx('common.ok') }}</Button>
    </template>
  </Dialog>
</template>

<style scoped>
.menu-mask {
  position: fixed;
  inset: 0;
  z-index: var(--z-menu);
}
.menu {
  position: fixed;
  min-width: 176px;
  max-width: 280px;
  padding: 4px;
  border-radius: var(--radius-md);
  background: var(--popover);
  color: var(--popover-foreground);
  border: 1px solid var(--border);
  box-shadow: var(--shadow-pop);
  outline: none;
  animation: menu-in var(--dur-2) var(--ease-out);
}
@keyframes menu-in {
  from {
    opacity: 0;
  }
}
.mi {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  height: 26px;
  padding: 0 8px;
  border-radius: var(--radius-sm);
  text-align: left;
  font-size: var(--fs-base);
  color: var(--foreground);
  cursor: default;
}
.mi.active {
  background: var(--muted);
}
.mi:disabled {
  opacity: 0.45;
}
.mic {
  color: var(--muted-foreground);
}
.mi.active .mic {
  color: var(--foreground);
}
.mic-pad {
  width: 14px;
  flex: none;
}
.lbl {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.mi.danger,
.mi.danger .mic {
  color: var(--destructive);
}
.mi.danger.active {
  background: var(--destructive-soft);
}
.rt {
  margin-left: auto;
  display: inline-flex;
  align-items: center;
  gap: 8px;
  padding-left: 8px;
}
.sc {
  font-family: var(--font-mono);
  font-size: var(--fs-xs);
  color: var(--subtle-foreground);
}
.chk {
  color: var(--primary-text);
}
.sep {
  height: 1px;
  background: var(--border);
  margin: 4px -4px;
}

.toasts {
  position: fixed;
  left: 50%;
  bottom: 16px;
  transform: translateX(-50%);
  z-index: var(--z-toast);
  display: flex;
  flex-direction: column-reverse;
  align-items: center;
  gap: 6px;
  pointer-events: none;
}
.toast {
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 30px;
  max-width: 420px;
  padding: 8px 12px 8px 10px;
  border-radius: var(--radius-lg);
  background: var(--popover);
  color: var(--foreground);
  border: 1px solid var(--border);
  box-shadow: var(--shadow-pop);
  font-size: var(--fs-base);
  font-weight: var(--fw-medium);
  white-space: pre-wrap;
  pointer-events: auto;
  cursor: pointer;
}
.toast.info .tic {
  color: var(--success);
}
.toast.error .tic {
  color: var(--destructive);
}
/* undo toast (16 §8.6): dark plate, 撤销 link, sits over the card the move came from */
.utoast {
  position: fixed;
  left: 50%;
  bottom: 16px;
  transform: translateX(-50%);
  z-index: var(--z-toast);
  height: 36px;
  max-width: 420px;
  min-width: 260px;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 0 8px 0 12px;
  border-radius: 8px;
  background: var(--foreground);
  color: var(--background);
  box-shadow: 0 8px 24px rgba(0, 0, 0, 0.2);
  font-size: 12px;
  white-space: nowrap;
}
.utoast.placed {
  bottom: auto;
  transform: none;
  max-width: none;
  min-width: 0;
}
.utoast .ut {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}
.utoast.wide {
  max-width: calc(100vw - 32px);
}
.utoast .ub {
  border: 0;
  background: none;
  color: inherit;
  font: inherit;
  font-weight: 600;
  text-decoration: underline;
  text-underline-offset: 3px;
  cursor: pointer;
  padding: 0 4px;
}
.utoast .ux {
  border: 0;
  background: none;
  color: inherit;
  opacity: 0.6;
  cursor: pointer;
  display: grid;
  place-items: center;
  padding: 2px;
}
.toast-enter-active,
.toast-leave-active {
  transition: opacity var(--dur-3) var(--ease-out);
}
.toast-enter-from {
  opacity: 0;
}
.toast-leave-to {
  opacity: 0;
}
</style>
