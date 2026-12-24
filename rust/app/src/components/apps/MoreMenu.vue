<script setup lang="ts">
// ⋯ menu of the Apps-page list (design 14 §2.2 item 6, mock final_cols.png): the low-frequency settings.
//   显示哪些列 ›   submenu opening to the LEFT: 应用名称 (固定, checkbox at 40 %) · 分类 · 最近使用 · <period> 时长 · 比上期 ·
//                 一共 · 近 30 天 · 占比 · 第一次用 · 用过几天 · 常用时段 · 进程名 / 域名 · ─ · 恢复默认
//   显示后台程序 559 (网站: 显示本机地址 382)   switch
//   显示已忽略的                                 switch
// The submenu is a position:fixed child of the popover panel, so clicks in it count as "inside" for click-outside.
import { computed, nextTick, ref, watch } from "vue";
import { t } from "../../i18n";
import { ALL_COLUMNS, type CatalogPrefs, type CatalogTab, type ColumnKey } from "../../lib/catalog";
import Icon from "../Icon.vue";
import { IconButton, Popover, Switch } from "../ui";

const props = defineProps<{
  tab: CatalogTab;
  /** Header words for the period-dependent columns. */
  labels: { t: string; cmp: string; tr: string };
  /** Rows hidden by the 后台程序 / 本机地址 rule (whatever the switch). */
  hiddenTotal: number;
}>();
const columns = defineModel<ColumnKey[]>("columns", { required: true });
const prefs = defineModel<CatalogPrefs>("prefs", { required: true });
const emit = defineEmits<{ reset: [] }>();

const open = ref(false);
const subOpen = ref(false);
const rowEl = ref<HTMLElement>();
const subPos = ref({ left: 0, top: 0 });
const SUB_W = 206;

const names = computed<Record<ColumnKey, string>>(() => ({
  cat: t("common.category"),
  last: t("list.sort.last"),
  t: t("apps.col.t", { period: props.labels.t }),
  cmp: props.labels.cmp,
  ever: t("apps.col.ever"),
  tr: props.labels.tr,
  share: t("common.share"),
  first: t("list.sort.first"),
  nd: t("list.sort.nd"),
  pr: t("apps.col.pr"),
  sub: t(props.tab === "apps" ? "apps.col.process" : "apps.col.domain"),
}));

function placeSub() {
  const r = rowEl.value?.closest(".ui-pop")?.getBoundingClientRect();
  const row = rowEl.value?.getBoundingClientRect();
  if (!r || !row) return;
  const left = r.left - SUB_W - 4 >= 6 ? r.left - SUB_W - 4 : r.right + 4;
  subPos.value = { left, top: Math.max(6, Math.min(row.top - 4, window.innerHeight - 400)) };
}
async function showSub() {
  subOpen.value = true;
  await nextTick();
  placeSub();
}
watch(open, (v) => !v && (subOpen.value = false));

function toggleCol(k: ColumnKey) {
  const set = new Set(columns.value);
  if (set.has(k)) set.delete(k);
  else set.add(k);
  columns.value = ALL_COLUMNS.filter((x) => set.has(x));
}
function setHidden(v: boolean) {
  prefs.value = { ...prefs.value, showHidden: v };
}
function setIgnored(v: boolean) {
  prefs.value = { ...prefs.value, showIgnored: v };
}
</script>

<template>
  <Popover v-model:open="open" placement="bottom" align="end" :offset="4">
    <template #trigger="{ toggle }">
      <IconButton icon="more" :title="t('common.more')" size="sm" variant="outline" :active="open" class="more" @click="toggle" />
    </template>
    <div class="mm" role="menu" @keydown.esc="subOpen = false">
      <button
        ref="rowEl"
        type="button"
        class="ci"
        :class="{ act: subOpen }"
        role="menuitem"
        aria-haspopup="true"
        :aria-expanded="subOpen"
        @mouseenter="showSub"
        @click="showSub"
      >
        <Icon name="grid" :size="13" class="mic" />{{ t("apps.more.columns") }}<Icon name="right" :size="12" class="ar" />
      </button>
      <div class="sep" />
      <div class="ci sw" @mouseenter="subOpen = false" @click="setHidden(!prefs.showHidden)">
        <span>{{ t(tab === "apps" ? "apps.more.hidden.app" : "apps.more.hidden.site") }}</span>
        <span class="n tnum">{{ hiddenTotal }}</span>
        <Switch :model-value="prefs.showHidden" size="sm" class="swc" @click.stop @update:model-value="setHidden" />
      </div>
      <div class="ci sw" @mouseenter="subOpen = false" @click="setIgnored(!prefs.showIgnored)">
        <span>{{ t("apps.more.ignored") }}</span>
        <Switch :model-value="prefs.showIgnored" size="sm" class="swc" @click.stop @update:model-value="setIgnored" />
      </div>

      <div v-if="subOpen" class="sub" role="menu" :style="{ left: subPos.left + 'px', top: subPos.top + 'px', width: SUB_W + 'px' }">
        <div class="ci dis">
          <span class="box fx"><Icon name="check" :size="10" :stroke="2.6" /></span>{{ t(tab === "apps" ? "apps.col.name.app" : "apps.col.name.site") }}<span class="ar fxw">{{ t("apps.col.fixed") }}</span>
        </div>
        <button v-for="k in ALL_COLUMNS" :key="k" type="button" class="ci" role="menuitemcheckbox" :aria-checked="columns.includes(k)" @click="toggleCol(k)">
          <span class="box" :class="{ on: columns.includes(k) }"><Icon v-if="columns.includes(k)" name="check" :size="10" :stroke="2.6" /></span>{{ names[k] }}
        </button>
        <div class="sep" />
        <button type="button" class="ci mu" @click="emit('reset')">{{ t("apps.more.reset") }}</button>
      </div>
    </div>
  </Popover>
</template>

<style scoped>
.more {
  width: 26px;
  height: 26px;
}
.mm {
  min-width: 186px;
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
  white-space: nowrap;
  cursor: default;
}
button.ci:hover,
.ci.sw:hover,
.ci.act {
  background: var(--muted);
}
.mic {
  color: var(--muted-foreground);
  flex: none;
}
.ar {
  margin-left: auto;
  color: var(--muted-foreground);
}
.n {
  font-size: 11px;
  color: var(--subtle-foreground);
}
.swc {
  margin-left: auto;
}
.sep {
  height: 1px;
  background: var(--border);
  margin: 4px -4px;
}
.sub {
  position: fixed;
  z-index: 1;
  padding: 4px;
  border-radius: var(--radius-lg);
  background: var(--popover);
  border: 1px solid var(--border);
  box-shadow: var(--shadow-pop);
}
.sub .ci {
  height: 26px;
}
.ci.dis {
  color: var(--muted-foreground);
}
.ci.mu {
  color: var(--muted-foreground);
}
.fxw {
  font-size: 11px;
}
.box {
  display: grid;
  place-items: center;
  flex: none;
  width: 14px;
  height: 14px;
  border-radius: min(4px, 35%); /* never as round as a radio button */
  box-shadow: inset 0 0 0 1px var(--input-strong);
  color: var(--btn-primary-foreground);
}
.box.on,
.box.fx {
  background: var(--btn-primary);
  box-shadow: none;
}
.box.fx {
  opacity: 0.4;
}
</style>
