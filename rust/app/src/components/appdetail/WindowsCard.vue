<script setup lang="ts">
// 用过哪些窗口: the windows of the period (same title = one row, most time first), then 其他窗口 (windows without a title of
// their own), then 「以前用过的 · 全部记录」. The list scrolls (virtualised, 26 px rows). A click or a right click opens the
// menu: count it in another category (this one, or all with such a title), copy the title, delete what is recorded of it.
// Shares its place with 占电脑时间 / the dots: the page passes the switch in `tools`.
import { computed, ref, watch } from "vue";
import { t, tn } from "../../i18n";
import { api, type AppWindows, type WindowRow } from "../../lib/api";
import { normText } from "../../lib/catalog";
import { hideTip, showTip, tip, tipRow, tipSub, tipTitle } from "../../lib/charts";
import { dur, md, periodWithin, ymdShort } from "../../lib/detail";
import { NEW_CATEGORY, createCategory } from "../../lib/newCategory";
import { categoryOf, fail, loadWindowRules, state, toast } from "../../lib/store";
import type { Sel } from "../../lib/time";
import { confirm, copyText, openMenu } from "../../lib/ui";
import CatPicker from "../apps/CatPicker.vue";
import { catList, type CatLook } from "../apps/listCols";
import { Popover, SearchInput } from "../ui";
import DCard from "./DCard.vue";
import WindowRuleDialog from "./WindowRuleDialog.vue";
import { narrow } from "./geo";

const props = defineProps<{ sel: Sel; appId: number; /** of the app */ name: string; /** of the app */ category: number; windows: AppWindows; busy?: boolean }>();
const emit = defineEmits<{ changed: [] }>();

const ROW = 26;
const HEAD = 24;
const q = ref("");
const needle = computed(() => normText(q.value));
const hit = (r: WindowRow) => normText(r.name).includes(needle.value);
const searchable = computed(() => props.windows.count + props.windows.olderCount > 20);
watch(searchable, (on) => on || (q.value = ""));

/** w = of the period, x = other windows, h = the line above the older ones, o = older */
type Item = { k: "w" | "o"; r: WindowRow } | { k: "x" } | { k: "h"; n: number };
const now = computed(() => (needle.value ? props.windows.rows.filter(hit) : props.windows.rows));
const items = computed<Item[]>(() => {
  const w = props.windows;
  const older = needle.value ? w.older.filter(hit) : w.older;
  const out: Item[] = now.value.map((r) => ({ k: "w", r }));
  if (w.otherSecs > 0 && !needle.value) out.push({ k: "x" });
  if (older.length) {
    out.push({ k: "h", n: needle.value ? older.length : w.olderCount });
    for (const r of older) out.push({ k: "o", r });
  }
  return out;
});
/** the period has none, older ones follow */
const onlyOlder = computed(() => !needle.value && items.value[0]?.k === "h");

const scroller = ref<HTMLElement>();
const top = ref(0);
watch([needle, () => props.sel], () => {
  top.value = 0;
  if (scroller.value) scroller.value.scrollTop = 0;
});
function visible(h: number) {
  const from = Math.max(0, Math.floor(top.value / ROW) - 8);
  return items.value.slice(from, from + Math.ceil(h / ROW) + 16).map((it, i) => ({ it, top: (from + i) * ROW }));
}
const keyOf = (it: Item) => (it.k === "w" || it.k === "o" ? it.k + it.r.name : it.k);
const hour = (last: string) => t("clock.h", { h: Number(last.slice(11, 13)) });
const lastText = (r: WindowRow, old: boolean) => (props.sel.period === "day" && !old ? hour(r.last) : ymdShort(r.last.slice(0, 10)));

const foot = computed(() => {
  const w = props.windows;
  const period = periodWithin(props.sel);
  if (!w.count) return [t("detail.win.none", { period })];
  const top3 = w.rows.slice(0, 3).reduce((a, r) => a + r.secs, 0);
  const rest = w.appSecs - w.namedSecs - w.otherSecs;
  return [
    [
      tn("detail.win.foot", w.count, { period }),
      w.count > 3 ? t("detail.win.top3", { p: Math.round((100 * top3) / (w.namedSecs + w.otherSecs)) }) : "",
      rest >= 60 ? t("detail.win.noTitle", { dur: dur(rest) }) : "",
    ]
      .filter(Boolean)
      .join(" · "),
  ];
});

// ------------------------------------------------------------------ categories
const cats = computed(() => {
  void state.dark; // colours are theme-normalised
  return catList("app").filter((c) => c.id !== 0);
});
const own = computed(() => cats.value.find((c) => c.id === props.category));
/** The entry that leaves a window with its app: the dot says where that is. */
const follow = computed<CatLook>(() => ({ id: 0, name: t("detail.win.follow"), color: own.value?.color ?? null }));
/** The category a window counts in when it is not the one of its app. */
const away = (r: WindowRow) => (r.catId === own.value?.id ? undefined : cats.value.find((c) => c.id === r.catId));
/** What the picker is open for, and where in the list. */
const picking = ref<{ r: WindowRow; x: number; y: number } | null>(null);
const ruling = ref<WindowRow | null>(null);
async function pick(id: number | null) {
  const r = picking.value?.r;
  picking.value = null;
  const to = id === NEW_CATEGORY ? await createCategory("app") : id;
  if (!r || to === null || to === (r.catId ?? 0)) return;
  try {
    await api.setWindowCategory(props.appId, r.name, to || null);
    toast(to ? t("detail.win.counted", { window: brief(r.name), cat: categoryOf(to).name }) : t("detail.win.counted.app"));
    await loadWindowRules();
    emit("changed");
  } catch (e) {
    fail(e);
  }
}
function onRuled(changed: boolean) {
  ruling.value = null;
  if (changed) emit("changed");
}

const brief = (s: string) => (s.length > 80 ? s.slice(0, 79) + "…" : s);
function hover(e: MouseEvent, r: WindowRow, old: boolean) {
  showTip(
    e,
    tip(
      tipTitle(r.name),
      tipRow(null, t(old ? "detail.win.usedAll" : "detail.used.app"), dur(r.secs), { strong: true }),
      tipRow(null, t("detail.win.last"), t("detail.pages.lastAt", { date: md(r.last.slice(0, 10)), time: hour(r.last) })),
      r.catId !== null && r.rule !== null && tipSub(t("detail.win.in", { cat: categoryOf(r.catId).name, rule: brief(r.rule) })),
    ),
  );
}
async function remove(r: WindowRow) {
  const p = { window: brief(r.name), app: props.name };
  const ask = away(r) ? t("detail.win.delete.askBack", { ...p, cat: own.value?.name ?? t("cat.uncategorized") }) : t("detail.win.delete.ask", p);
  if (!(await confirm(t("detail.win.delete"), ask, { ok: t("common.delete"), danger: true }))) return;
  try {
    await api.deleteWindow(props.appId, r.name);
    toast(t("common.deleted"));
    emit("changed");
  } catch (e) {
    fail(e);
  }
}
function menu(e: MouseEvent, r: WindowRow) {
  e.preventDefault();
  hideTip();
  const row = e.currentTarget as HTMLElement;
  const list = row.parentElement!.getBoundingClientRect();
  const at = { r, x: e.clientX - list.left, y: row.getBoundingClientRect().top - list.top };
  openMenu(e, [
    { label: t("detail.win.category"), icon: "tag", run: () => (picking.value = at) },
    { label: t("detail.win.byTitle"), icon: "filter", run: () => (ruling.value = r) },
    "-",
    { label: t("apps.page.copyTitle"), icon: "copy", run: () => copyText(r.name).then(() => toast(t("common.copied"))) },
    { label: t("detail.win.delete"), icon: "trash", danger: true, run: () => remove(r) },
  ]);
}
</script>

<template>
  <DCard :desc="t('detail.win.desc')" :foot="foot" :busy="busy">
    <template #title>{{ t("detail.win.title") }}</template>
    <template #tools>
      <SearchInput v-if="searchable" v-model="q" size="sm" :width="narrow ? 104 : 132" :placeholder="t('detail.win.search')" />
      <slot name="tools" />
    </template>
    <template #default="{ h }">
      <div v-if="!items.length" class="none">{{ needle ? t("detail.win.notFound") : t("detail.win.none", { period: periodWithin(sel) }) }}</div>
      <template v-else>
        <div class="row th">
          <span class="nm">{{ t("detail.win.window") }}</span><span class="num">{{ t("common.duration") }}</span><span class="num">{{ t("detail.win.last") }}</span>
        </div>
        <div ref="scroller" class="list scroll-thin" :style="{ height: h - HEAD + 'px' }" @scroll.passive="top = ($event.target as HTMLElement).scrollTop">
          <div v-if="onlyOlder" class="none sm">{{ t("detail.win.noneBelow", { period: periodWithin(sel) }) }}</div>
          <div class="inner" :style="{ height: items.length * ROW + 'px' }">
            <template v-for="{ it, top: y } in visible(h - HEAD)" :key="keyOf(it)">
              <div v-if="it.k === 'h'" class="row sub" :style="{ top: y + 'px' }">
                <span class="nm">{{ t("detail.win.older", { n: it.n }) }}</span>
              </div>
              <div v-else-if="it.k === 'x'" class="row old" :style="{ top: y + 'px' }">
                <span class="nm">{{ t("rs.otherWindows") }}</span><span class="num"><b>{{ dur(windows.otherSecs) }}</b></span>
              </div>
              <div
                v-else
                class="row win"
                :class="{ old: it.k === 'o' }"
                :style="{ top: y + 'px' }"
                @mousemove="hover($event, it.r, it.k === 'o')"
                @mouseleave="hideTip"
                @click="menu($event, it.r)"
                @contextmenu="menu($event, it.r)"
              >
                <span class="nm"><span v-if="away(it.r)" class="tg"><i :style="{ background: away(it.r)!.color ?? undefined }" />{{ away(it.r)!.name }}</span>{{ it.r.name }}</span>
                <span class="num"><b>{{ dur(it.r.secs) }}</b></span>
                <span class="num lt">{{ lastText(it.r, it.k === "o") }}</span>
              </div>
            </template>
            <Popover v-if="picking" :open="true" class="at" :style="{ left: picking.x + 'px', top: picking.y + 'px' }" @update:open="picking = null">
              <CatPicker :cats="cats" :follow="follow" :current="picking.r.catId ?? 0" check create @pick="pick" />
            </Popover>
          </div>
        </div>
      </template>
      <WindowRuleDialog v-if="ruling" :app-id="appId" :name="name" :row="ruling" :cats="cats" :follow="follow" @close="onRuled" />
    </template>
  </DCard>
</template>

<style scoped>
.list {
  overflow-y: auto;
  overflow-x: hidden;
}
.inner {
  position: relative;
}
.inner .row {
  position: absolute;
  left: 0;
  right: 0;
}
/* what the picker hangs on: the row that was clicked */
.at {
  position: absolute;
  height: 26px;
  pointer-events: none;
}
.tg {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 16px;
  margin-right: 6px;
  padding: 0 5px;
  border-radius: 4px;
  box-shadow: inset 0 0 0 1px var(--border);
  font-size: 10.5px;
  vertical-align: middle;
  color: var(--muted-foreground);
}
.tg i {
  width: 6px;
  height: 6px;
  border-radius: 50%;
}
.row {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 58px 64px;
  align-items: center;
  gap: 6px;
  height: 26px;
  font-size: 12px;
  border-bottom: 1px solid var(--border-soft);
}
.row.win {
  cursor: pointer;
}
.row.win:hover {
  background: var(--hover);
}
.row.th {
  height: 24px;
  font-size: 11px;
  color: var(--muted-foreground);
  border-bottom: 1px solid var(--border);
}
.row.sub {
  grid-template-columns: minmax(0, 1fr);
  align-items: end;
  padding-bottom: 3px;
  font-size: 11px;
  color: var(--muted-foreground);
  border-bottom: 1px solid var(--border);
}
.nm {
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.num {
  text-align: right;
  white-space: nowrap;
  font-variant-numeric: tabular-nums;
}
.num b {
  font-weight: 600;
}
.num.lt {
  color: var(--muted-foreground);
}
.old .nm {
  color: var(--muted-foreground);
}
.old .num b {
  font-weight: 500;
}
.none {
  padding: 18px 0;
  text-align: center;
  font-size: 12px;
  color: var(--subtle-foreground);
}
.none.sm {
  padding: 8px 0;
  font-size: 11.5px;
}
@media (max-width: 1199px) {
  .row {
    grid-template-columns: minmax(0, 1fr) 52px 56px;
    font-size: 11.5px;
  }
}
</style>
