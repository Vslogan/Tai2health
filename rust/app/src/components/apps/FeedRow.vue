<script setup lang="ts">
// One row of the 明细 list's hour-grouped feed (design 14 §13), apps and pages alike (28 px):
//   checkbox (hover / selection mode) · icon · main text · muted second text · [apps: 分类 dot + name] · seconds.
// Click = open (the parent decides where), Ctrl/Shift-click or the checkbox = select, right-click = menu.
import { t } from "../../i18n";
import { dur } from "../../lib/time";
import AppIcon from "../AppIcon.vue";
import Icon from "../Icon.vue";
import { cellName, type CatLook } from "./listCols";

defineProps<{
  icon: string;
  /** Letter fallback for the icon. */
  iconName: string;
  /** No favicon: a globe instead of a letter. */
  globe?: boolean;
  title: string;
  sub: string;
  /** Apps: the category cell (click → inline dropdown). Pages: none. */
  look?: CatLook | null;
  secs: number;
  tip: string;
  selected: boolean;
  selMode: boolean;
  focused: boolean;
  catOpen?: boolean;
  ctxOpen?: boolean;
  /** Ignored item: muted text. */
  muted?: boolean;
}>();
const emit = defineEmits<{ open: [e: MouseEvent]; toggle: [e: MouseEvent]; menu: [e: MouseEvent]; cat: [el: HTMLElement] }>();

function onClick(e: MouseEvent) {
  if (e.ctrlKey || e.metaKey || e.shiftKey) emit("toggle", e);
  else emit("open", e);
}
</script>

<template>
  <div
    class="frow"
    :class="{ sel: selected, selmode: selMode, kf: focused, copen: catOpen, hov: ctxOpen, ign: muted }"
    role="row"
    :aria-selected="selected"
    :title="tip"
    @click="onClick"
    @contextmenu.prevent="emit('menu', $event)"
  >
    <span class="cb" @click.stop="emit('toggle', $event)" @mousedown.prevent>
      <span class="box" :class="{ on: selected }"><Icon v-if="selected" name="check" :size="10" :stroke="2.6" /></span>
    </span>
    <Icon v-if="globe" name="globe" :size="15" class="noic" />
    <AppIcon v-else :file="icon" :name="iconName" :size="16" :radius="3" />
    <span class="tt">{{ title }}</span>
    <span v-if="sub" class="sub">{{ sub }}</span>
    <span class="sp" />
    <span v-if="look" class="cat" :title="t('menu.list.category')" @click.stop="emit('cat', $event.currentTarget as HTMLElement)">
      <i class="dot" :class="{ none: look.color === null }" :style="look.color ? { background: look.color } : undefined" />
      <span class="cn" :class="{ unc: look.id === 0 }">{{ cellName(look) }}</span>
    </span>
    <span class="du tnum">{{ dur(secs, true) }}</span>
  </div>
</template>

<style scoped>
.frow {
  display: flex;
  align-items: center;
  gap: 8px;
  height: 28px;
  padding: 0 8px;
  border-radius: 6px;
  font-size: 12px;
  cursor: pointer;
  white-space: nowrap;
}
.frow:hover,
.frow.copen,
.frow.hov {
  background: var(--muted);
}
.frow.sel {
  background: var(--row-sel);
}
.frow.sel:hover {
  background: color-mix(in oklab, var(--row-sel) 70%, var(--muted));
}
.frow.kf {
  box-shadow: inset 0 0 0 1px var(--ring);
}
.cb {
  flex: none;
  display: grid;
  place-items: center;
  width: 16px;
  height: 100%;
}
.box {
  display: grid;
  place-items: center;
  width: 14px;
  height: 14px;
  border-radius: min(4px, 35%); /* never as round as a radio button */
  box-shadow: inset 0 0 0 1px var(--subtle-foreground);
  color: var(--btn-primary-foreground);
  opacity: 0;
}
.frow:hover .box,
.hov .box,
.selmode .box,
.kf .box {
  opacity: 1;
}
.box.on {
  opacity: 1;
  background: var(--btn-primary);
  box-shadow: none;
}
.noic {
  flex: none;
  color: var(--subtle-foreground);
  margin: 0 0.5px;
}
.tt {
  flex: 0 1 auto;
  min-width: 48px;
  overflow: hidden;
  text-overflow: ellipsis;
  font-weight: 500;
}
.frow:hover .tt,
.hov .tt {
  text-decoration: underline;
  text-decoration-thickness: 1px;
  text-underline-offset: 3px;
  text-decoration-color: color-mix(in oklab, var(--foreground) 60%, transparent);
}
.ign .tt {
  color: var(--muted-foreground);
  font-weight: 400;
}
.sub {
  flex: 0 10000 auto;
  min-width: 0;
  max-width: 40%;
  overflow: hidden;
  text-overflow: ellipsis;
  font-size: 11px;
  color: var(--subtle-foreground);
}
.sp {
  flex: 1 1 0;
  min-width: 0;
}
.cat {
  flex: none;
  width: 72px;
  display: flex;
  align-items: center;
  gap: 5px;
  height: 22px;
  overflow: hidden;
}
.dot {
  flex: none;
  width: 7px;
  height: 7px;
  border-radius: 50%;
}
.dot.none {
  box-shadow: inset 0 0 0 1px var(--subtle-foreground);
}
.cn {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  font-size: 11.5px;
  color: var(--muted-foreground);
}
.cn.unc {
  color: var(--subtle-foreground);
}
.frow:hover .cn,
.hov .cn,
.copen .cn {
  color: var(--foreground);
}
.du {
  flex: none;
  width: 48px;
  text-align: right;
  font-size: 11.5px;
  color: var(--muted-foreground);
  font-variant-numeric: tabular-nums;
}
</style>
