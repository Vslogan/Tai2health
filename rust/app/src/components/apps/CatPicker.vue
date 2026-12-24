<script setup lang="ts">
// Category list used by the Apps-page list: the toolbar 分类 ▾ filter (with 全部分类 + member counts, final_cat.png),
// the inline 分类 cell dropdown, the batch bar 改分类 ▾ and the website page. 7 px colour dot (black / grey categories →
// neutral ink), 未分类 = hollow ring, always last. Keyboard: ↑/↓ + Enter. `create` adds 新建分类… at the bottom (#160),
// which emits `pick(NEW_CATEGORY)`; the caller opens the editor and assigns the new category.
// `follow` (windows of an app): the entry above the others that puts nothing in a category of its own → `pick(0)`.
// `appCats` (websites): a second group, the app category the website is counted in (#400) → `pickApp`, 0 = in none.
import { t } from "../../i18n";
import { NEW_CATEGORY } from "../../lib/newCategory";
import { computed, onMounted, ref } from "vue";
import Icon from "../Icon.vue";
import type { CatLook } from "./listCols";

const props = withDefaults(
  defineProps<{
    cats: CatLook[];
    /** Checked / highlighted entry; null = 全部分类 (filter) or nothing (pickers). */
    current: number | null;
    /** id → count. When given, entries are ordered by count (未分类 last) and categories with 0 are left out. */
    counts?: Map<number, number> | null;
    /** Show the `全部分类 N` entry (filter mode). */
    allEntry?: boolean;
    allCount?: number;
    /** Check mark instead of a filled highlight (pickers). */
    check?: boolean;
    /** Show 新建分类… at the bottom (pickers that assign a category). */
    create?: boolean;
    /** The first entry, for id 0; `cats` has no 未分类 then. */
    follow?: CatLook;
    /** App categories to count the website(s) in; empty = no second group. */
    appCats?: CatLook[];
    /** The one checked there (0 / null = none). */
    appCurrent?: number | null;
    /** Offer 不算进应用分类. */
    appNone?: boolean;
  }>(),
  { counts: null, allEntry: false, allCount: 0, check: false, create: false, appCats: () => [], appCurrent: null, appNone: false },
);
const emit = defineEmits<{ pick: [id: number | null]; pickApp: [id: number] }>();

const entries = computed(() => {
  let list = props.cats;
  if (props.counts) {
    const c = props.counts;
    list = list
      .filter((x) => (c.get(x.id) ?? 0) > 0)
      .sort((a, b) => (a.id === 0 ? 1 : 0) - (b.id === 0 ? 1 : 0) || (c.get(b.id) ?? 0) - (c.get(a.id) ?? 0) || a.id - b.id);
  } else if (props.follow) {
    list = [props.follow, ...list];
  } else {
    list = [...list.filter((x) => x.id !== 0), ...list.filter((x) => x.id === 0)];
  }
  return list;
});
/** Every entry in the order of the arrow keys. */
interface Opt { app: boolean; id: number | null }
const flat = computed<Opt[]>(() => [
  ...(props.allEntry ? [{ app: false, id: null }] : []),
  ...entries.value.map((e) => ({ app: false, id: e.id })),
  ...(props.create ? [{ app: false, id: NEW_CATEGORY }] : []),
  ...props.appCats.map((e) => ({ app: true, id: e.id })),
  ...(props.appCats.length && props.appNone ? [{ app: true, id: 0 }] : []),
]);
const at = (app: boolean, id: number | null) => flat.value.findIndex((o) => o.app === app && o.id === id);
const active = ref(-1);
const root = ref<HTMLElement>();
onMounted(() => {
  active.value = Math.max(0, at(false, props.current));
  root.value?.focus({ preventScroll: true });
});
function choose(o: Opt | undefined) {
  if (o?.app) emit("pickApp", o.id ?? 0);
  else emit("pick", o?.id ?? null);
}
function onKey(e: KeyboardEvent) {
  const n = flat.value.length;
  if (!n) return;
  if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    e.preventDefault();
    active.value = (active.value + (e.key === "ArrowDown" ? 1 : -1) + n) % n;
    root.value?.querySelectorAll<HTMLElement>(".ci")[active.value]?.scrollIntoView({ block: "nearest" });
  } else if (e.key === "Enter" || e.key === " ") {
    e.preventDefault();
    choose(flat.value[active.value]);
  }
}
</script>

<template>
  <div ref="root" class="cpk" :class="{ two: appCats.length }" role="listbox" tabindex="-1" @keydown="onKey">
    <template v-if="allEntry">
      <button
        type="button"
        class="ci"
        role="option"
        :aria-selected="current === null"
        :class="{ on: !check && current === null, act: active === at(false, null) }"
        @mousemove="active = at(false, null)"
        @click="emit('pick', null)"
      >
        <span class="nm">{{ t("apps.cat.all") }}</span>
        <span class="n tnum">{{ allCount }}</span>
      </button>
      <div class="sep" />
    </template>
    <div v-if="appCats.length" class="gh">{{ t("apps.pick.web") }}</div>
    <button
      v-for="c in entries"
      :key="c.id"
      type="button"
      class="ci"
      role="option"
      :aria-selected="current === c.id"
      :class="{ on: !check && current === c.id, act: active === at(false, c.id) }"
      @mousemove="active = at(false, c.id)"
      @click="emit('pick', c.id)"
    >
      <i class="dot" :class="{ none: c.color === null }" :style="c.color ? { background: c.color } : undefined" />
      <span class="nm">{{ c.name }}</span>
      <span v-if="counts" class="n tnum">{{ counts.get(c.id) ?? 0 }}</span>
      <Icon v-else-if="check && current === c.id" name="check" :size="12" class="ok" />
    </button>
    <template v-if="create">
      <div v-if="!appCats.length" class="sep" />
      <button
        type="button"
        class="ci new"
        role="option"
        :aria-selected="false"
        :class="{ act: active === at(false, NEW_CATEGORY) }"
        @mousemove="active = at(false, NEW_CATEGORY)"
        @click="emit('pick', NEW_CATEGORY)"
      >
        <Icon name="plus" :size="12" class="pl" />
        <span class="nm">{{ t("menu.newCategory") }}</span>
      </button>
    </template>
    <template v-if="appCats.length">
      <div class="sep" />
      <div class="gh">{{ t("apps.pick.app") }}</div>
      <div class="gn">{{ t("apps.pick.note") }}</div>
      <button
        v-for="c in appCats"
        :key="'a' + c.id"
        type="button"
        class="ci"
        role="option"
        :aria-selected="appCurrent === c.id"
        :class="{ act: active === at(true, c.id) }"
        @mousemove="active = at(true, c.id)"
        @click="emit('pickApp', c.id)"
      >
        <i class="dot" :style="{ background: c.color ?? undefined }" />
        <span class="nm">{{ c.name }}</span>
        <Icon v-if="appCurrent === c.id" name="check" :size="12" class="ok" />
      </button>
      <button
        v-if="appNone"
        type="button"
        class="ci new"
        role="option"
        :aria-selected="false"
        :class="{ act: active === at(true, 0) }"
        @mousemove="active = at(true, 0)"
        @click="emit('pickApp', 0)"
      >
        <Icon name="minus" :size="12" class="pl" />
        <span class="nm">{{ t("apps.pick.none") }}</span>
      </button>
    </template>
  </div>
</template>

<style scoped>
.cpk {
  min-width: 160px;
  max-height: min(420px, calc(100vh - 80px));
  overflow-y: auto;
  overflow-x: hidden;
  outline: none;
}
.two {
  width: 208px;
}
.gh {
  padding: 5px 8px 3px;
  font-size: 11px;
  font-weight: 600;
  color: var(--muted-foreground);
}
.gn {
  padding: 0 8px 5px;
  font-size: 11px;
  line-height: 15px;
  color: var(--subtle-foreground);
}
.ci {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  height: 28px;
  padding: 0 8px;
  border-radius: var(--radius-sm);
  font-size: var(--fs-base);
  color: var(--foreground);
  text-align: left;
  cursor: default;
}
.ci.act {
  background: var(--muted);
}
.ci.on {
  background: var(--muted);
  font-weight: 600;
}
.nm {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.n {
  margin-left: auto;
  font-size: 11px;
  color: var(--subtle-foreground);
}
.ok {
  margin-left: auto;
  color: var(--foreground);
}
.dot {
  flex: none;
  width: 7px;
  height: 7px;
  border-radius: 50%;
}
.new {
  color: var(--muted-foreground);
}
.pl {
  flex: none;
  margin-left: -2px;
}
.dot.none {
  box-shadow: inset 0 0 0 1px var(--subtle-foreground);
}
.sep {
  height: 1px;
  background: var(--border);
  margin: 4px -4px;
}
</style>
