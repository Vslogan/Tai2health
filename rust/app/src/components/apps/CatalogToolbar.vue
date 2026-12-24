<script setup lang="ts">
// Row 1 of the Apps-page list (design 14 §2.2, mocks final.png / final_cat.png / final_sort.png / final_filter.png):
// tabs `应用 601 | 网站 7790` · search (fixed width) · spacer · 分类 ▾ (chip `分类：未分类 ×` when set) · 排序 最近使用 ▾ · ⋯ (slot).
// Ctrl F focuses the search (no hint shown). < 1200: 排序 shows a sort icon instead of the word; the chip just the name.
// English at the narrowest: no counts in the tabs, and sorting is the icon alone.
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { lang, t } from "../../i18n";
import { SORT_MENU, naturalDir, sortLabel, type CatalogTab, type SortState } from "../../lib/catalog";
import type { Sel } from "../../lib/time";
import Icon from "../Icon.vue";
import { Popover, SearchInput, Tabs } from "../ui";
import CatPicker from "./CatPicker.vue";
import type { CatLook } from "./listCols";

const props = defineProps<{
  /** null while that tab's catalogue is not loaded yet. */
  counts: { apps: number | null; sites: number | null };
  cats: CatLook[];
  /** 分类 menu counts (visible rows of this tab). */
  catCounts: Map<number, number>;
  allCount: number;
  sel: Sel;
  tier: "narrow" | "mid" | "wide";
}>();
const tab = defineModel<CatalogTab>("tab", { required: true });
const q = defineModel<string>("q", { required: true });
const cat = defineModel<number | null>("cat", { required: true });
const sort = defineModel<SortState>("sort", { required: true });

const tight = computed(() => props.tier === "narrow" && !lang.value.startsWith("zh"));
const tabOpts = computed(() => [
  { value: "apps" as const, label: t("common.apps"), count: tight.value ? undefined : (props.counts.apps ?? undefined) },
  { value: "sites" as const, label: t("common.sites"), count: tight.value ? undefined : (props.counts.sites ?? undefined) },
]);
const searchW = computed(() => (props.tier === "wide" ? 360 : props.tier === "narrow" ? 124 : 176));
/** an icon for the word 排序, only the name in the chip */
const short = computed(() => props.tier === "narrow" || (props.tier === "mid" && !lang.value.startsWith("zh")));
const catName = computed(() => (cat.value === null ? "" : (props.cats.find((c) => c.id === cat.value)?.name ?? t("cat.uncategorized"))));
const sortText = computed(() => sortLabel(sort.value.key, props.sel));

const catOpen = ref(false);
const sortOpen = ref(false);
function pickCat(id: number | null) {
  cat.value = id;
  catOpen.value = false;
}
function pickSort(k: SortState["key"]) {
  sort.value = { key: k, dir: naturalDir(k) };
  sortOpen.value = false;
}

const search = ref<InstanceType<typeof SearchInput>>();
function onKey(e: KeyboardEvent) {
  if (e.ctrlKey && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "f") {
    e.preventDefault();
    search.value?.focus();
  }
}
onMounted(() => window.addEventListener("keydown", onKey));
onBeforeUnmount(() => window.removeEventListener("keydown", onKey));
defineExpose({ focusSearch: () => search.value?.focus() });
</script>

<template>
  <div class="lh">
    <Tabs v-model="tab" :options="tabOpts" class="tb" />
    <SearchInput ref="search" v-model="q" :placeholder="t('apps.search')" size="sm" :width="searchW" class="srch" />
    <span class="sp" />

    <Popover v-model:open="catOpen" placement="bottom" align="start" :offset="4">
      <template #trigger="{ toggle }">
        <span v-if="cat !== null" class="dd on">
          <button type="button" class="ddl" :title="t('apps.cat.label') + catName" @click="toggle">
            <template v-if="!short">{{ t("apps.cat.label") }}</template><b>{{ catName }}</b>
          </button>
          <button type="button" class="x" :title="t('apps.cat.clear')" :aria-label="t('apps.cat.clear')" @click="cat = null"><Icon name="x" :size="10" :stroke="2.4" /></button>
        </span>
        <button v-else type="button" class="dd" :class="{ open: catOpen }" @click="toggle">{{ t("common.category") }}<Icon name="down" :size="10" :stroke="2.2" /></button>
      </template>
      <CatPicker :cats="cats" :current="cat" :counts="catCounts" all-entry :all-count="allCount" @pick="pickCat" />
    </Popover>

    <Popover v-model:open="sortOpen" placement="bottom" align="end" :offset="4">
      <template #trigger="{ toggle }">
        <button type="button" class="dd" :class="{ open: sortOpen }" :title="t('apps.sort.is', { sort: sortText })" @click="toggle">
          <svg v-if="short" class="si" width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" aria-hidden="true">
            <path d="M7 4v16M3 16l4 4 4-4M14 6h7M14 12h5M14 18h3" />
          </svg>
          <template v-else>{{ t("apps.sort.label") }} </template><b v-if="!tight">{{ sortText }}</b><Icon name="down" :size="10" :stroke="2.2" />
        </button>
      </template>
      <div class="sm" role="menu">
        <button
          v-for="k in SORT_MENU"
          :key="k"
          type="button"
          role="menuitemradio"
          class="ci"
          :aria-checked="sort.key === k"
          :class="{ act: sort.key === k }"
          @click="pickSort(k)"
        >
          <span class="ok"><Icon v-if="sort.key === k" name="check" :size="12" :stroke="2.4" /></span>{{ sortLabel(k, sel) }}
        </button>
      </div>
    </Popover>

    <slot name="more" />
  </div>
</template>

<style scoped>
.lh {
  height: 40px;
  flex: none;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 12px 0;
  min-width: 0;
}
.tb {
  flex: none;
}
.srch {
  margin-left: 8px;
  flex: 0 100 auto; /* gives way before the buttons */
  min-width: 72px;
  height: 26px;
}
.sp {
  flex: 1;
  min-width: 0;
}
.dd {
  flex: 0 1 auto;
  min-width: 0;
  height: 26px;
  padding: 0 7px 0 9px;
  border-radius: 6px;
  box-shadow: inset 0 0 0 1px var(--border);
  display: inline-flex;
  align-items: center;
  gap: 4px;
  color: var(--muted-foreground);
  font-size: 11.5px;
  white-space: nowrap;
  cursor: pointer;
  max-width: 220px;
}
.dd:hover,
.dd.open {
  background: var(--muted);
  color: var(--foreground);
}
.dd.open {
  box-shadow: none;
}
.dd b {
  color: var(--foreground);
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
}
.dd .si {
  color: var(--muted-foreground);
  margin-right: 1px;
  flex: none;
}
.dd.on {
  background: var(--muted);
  box-shadow: none;
  padding: 0 4px 0 9px;
  cursor: default;
}
.ddl {
  display: inline-flex;
  white-space: pre; /* the space after "Category:" */
  align-items: center;
  min-width: 0;
  color: var(--muted-foreground);
  font-size: 11.5px;
  cursor: pointer;
}
.x {
  display: grid;
  place-items: center;
  width: 16px;
  height: 16px;
  border-radius: 4px;
  color: var(--muted-foreground);
  flex: none;
  cursor: pointer;
}
.x:hover {
  background: var(--hover-strong);
  color: var(--foreground);
}
.sm {
  min-width: 160px;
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
.ci:hover,
.ci.act {
  background: var(--muted);
}
.ok {
  width: 12px;
  display: grid;
  place-items: center;
  flex: none;
}
</style>
