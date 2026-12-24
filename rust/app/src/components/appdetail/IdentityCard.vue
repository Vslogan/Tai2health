<script setup lang="ts">
// Left column, top (vA gen.py ident()): icon + name (pencil = 设别名) + process, the exe path (click = copy), one action
// row (改分类 select · 打开所在文件夹 · 忽略 · ⋯ with 启动 / 复制 / 窗口标题 / 白名单 / 清空统计), then 全部记录 — plain key/value rows
// that ignore the period. Rows that do not fit the card are dropped from the end; spare room stretches them (≤ 30 px).
import { computed, ref } from "vue";
import { lang, t } from "../../i18n";
import { api, type App, type DetailFacts, type IgnoreState } from "../../lib/api";
import { clearAppData, clearEntries, displayName, editAppAlias, toggleAppTitles, toggleIgnoreApp, toggleWhiteApp } from "../../lib/actions";
import { appCats } from "../../lib/charts";
import { fail, state, toast } from "../../lib/store";
import { NEW_CATEGORY, createCategory } from "../../lib/newCategory";
import { mergeItem } from "../../lib/mergeApps";
import { appTarget, reminderItem } from "../../lib/reminders";
import type { Sel } from "../../lib/time";
import { copyText, openMenu } from "../../lib/ui";
import AppIcon from "../AppIcon.vue";
import Icon from "../Icon.vue";
import { useSize } from "../overview/useSize";
import { Select, type SelectOption } from "../ui";
import { identityFacts } from "./facts";
import { narrow, wide } from "./geo";

const props = defineProps<{
  app: App;
  facts: DetailFacts;
  /** All-time 关联计时 seconds (0 = none). */
  linked?: number;
  ig: IgnoreState | null;
  /** The page period, for 清空所选时段统计. */
  sel: Sel;
  /** It has window titles. */
  titled?: boolean;
}>();
const emit = defineEmits<{ changed: []; cleared: [] }>();

const name = computed(() => displayName(props.app));
const UNCAT = "var(--chart-uncategorized)";
const catOptions = computed<SelectOption<number>[]>(() => {
  const cats = appCats();
  return [
    { value: 0, label: t("cat.uncategorized"), color: UNCAT },
    ...state.categories.map((c) => ({ value: c.id, label: c.name, color: cats.find((x) => x.id === c.id)?.color ?? UNCAT })),
    { value: NEW_CATEGORY, label: t("menu.newCategory"), icon: "plus" },
  ];
});
const catValue = computed(() => (state.categories.some((c) => c.id === props.app.categoryId) ? props.app.categoryId : 0));
const titlesOff = computed(() => props.ig?.titles === "off");
const whiteOn = computed(() => !!state.config?.Behavior.IsWhiteList);

async function setCategory(v: string | number | null) {
  let cid = Number(v ?? 0);
  if (cid === NEW_CATEGORY) {
    const id = await createCategory("app");
    if (id === null) return;
    cid = id;
  }
  if (cid === catValue.value) return;
  try {
    await api.setAppCategory([props.app.id], cid);
    toast(t("detail.id.categorySet"));
    emit("changed");
  } catch (e) {
    fail(e);
  }
}
async function alias() {
  if (await editAppAlias(props.app)) emit("changed");
}
async function copyPath() {
  if (!props.app.file) return;
  await copyText(props.app.file).catch(fail);
  toast(t("set.dir.copied"));
}
function reveal() {
  if (props.app.file) api.revealInFolder(props.app.file).catch(fail);
}
async function toggleIgnore() {
  await toggleIgnoreApp(props.app, !props.ig?.ignored);
  emit("changed");
}
function more(ev: MouseEvent) {
  const a = props.app;
  openMenu(ev, [
    { label: t("menu.launch"), icon: "play", disabled: !a.file, run: () => api.openPath(a.file).catch(fail) },
    { label: t("menu.list.alias"), icon: "edit", run: alias },
    reminderItem(appTarget(a)),
    ...(props.ig && !props.ig.ignored ? [mergeItem(a)] : []),
    { label: t("menu.list.copyProcess"), icon: "copy", run: () => copyText(a.name).then(() => toast(t("common.copied"))) },
    { label: t("menu.copyAppPath"), icon: "copy", disabled: !a.file, run: () => copyText(a.file).then(() => toast(t("common.copied"))) },
    ...(props.ig && props.ig.titles !== "never"
      ? [
          {
            label: t(titlesOff.value ? "menu.titlesOn" : "menu.titlesOff"),
            icon: titlesOff.value ? "eye" : "eyeoff",
            run: () => toggleAppTitles(a, titlesOff.value, props.titled ? () => emit("changed") : undefined),
          },
        ]
      : []),
    ...(whiteOn.value
      ? [
          {
            label: t(props.ig?.whiteListed ? "menu.whiteRemove" : "menu.whiteAdd"),
            icon: "shield",
            run: async () => {
              await toggleWhiteApp(a, !props.ig?.whiteListed);
              emit("changed");
            },
          },
        ]
      : []),
    "-",
    ...clearEntries(props.sel, (s) => clearAppData(a, s), () => emit("cleared")),
  ]);
}

/** no room for the words 打开所在文件夹 */
const iconOnly = computed(() => narrow.value || (!wide.value && !lang.value.startsWith("zh")));
const facts = computed(() => identityFacts(props.facts, narrow.value, props.linked ?? 0));
const box = ref<HTMLElement>();
const { h } = useSize(box);
const ROWH = computed(() => (narrow.value ? 21 : 24));
const shown = computed(() => facts.value.slice(0, Math.max(1, Math.floor((h.value || 999) / ROWH.value))));
const rowH = computed(() => (h.value ? Math.min(30, h.value / Math.max(1, shown.value.length)) : ROWH.value));
</script>

<template>
  <section class="idc" :class="{ nar: narrow }">
    <div class="idh">
      <AppIcon :file="app.iconFile" :name="name" :size="30" />
      <div class="idt">
        <div class="nmx">
          <span class="truncate" :title="name">{{ name }}</span>
          <button type="button" class="pen" :title="t('menu.alias')" @click="alias"><Icon name="edit" :size="12" /></button>
          <span v-if="ig?.ignored" class="badge">{{ t(ig.byRegex ? "detail.id.byRule" : "apps.ignored") }}</span>
          <span v-if="whiteOn && ig?.whiteListed" class="badge">{{ t("set.white.short") }}</span>
        </div>
        <div class="sub mono truncate">{{ app.name }}</div>
      </div>
    </div>
    <button type="button" class="path" :disabled="!app.file" :title="app.file ? app.file + '\n' + t('detail.id.copyPath') : t('detail.id.noPath')" @click="copyPath">
      <span class="mono">{{ app.file || t("detail.id.noPath") }}</span>
      <Icon v-if="app.file" name="copy" :size="11" />
    </button>
    <div class="acts">
      <div class="cat"><Select :model-value="catValue" :options="catOptions" size="sm" width="100%" searchable @update:model-value="setCategory" /></div>
      <button type="button" class="btn" :class="{ ic1: iconOnly }" :disabled="!app.file" :title="t('menu.list.folder')" @click="reveal">
        <Icon name="folder" :size="12" /><span v-if="!iconOnly">{{ t("menu.list.folder") }}</span>
      </button>
      <button
        v-if="!ig?.byRegex"
        type="button"
        class="btn ic1"
        :title="t(ig?.ignored ? 'detail.id.unignore' : 'detail.id.ignore.app')"
        @click="toggleIgnore"
      >
        <Icon :name="ig?.ignored ? 'eye' : 'eyeoff'" :size="12" />
      </button>
      <button type="button" class="btn ic1" :title="t('common.more')" @click="more"><Icon name="more" :size="12" /></button>
    </div>
    <div class="fh"><span>{{ t("detail.allRecords") }}</span><span class="m">{{ t("detail.id.fixed") }}</span></div>
    <div ref="box" class="facts">
      <div v-for="r in shown" :key="r.k" class="fr" :style="{ height: rowH + 'px' }">
        <span class="k">{{ r.k }}</span>
        <span class="v" v-html="r.v" />
      </div>
    </div>
  </section>
</template>

<style scoped>
.idc {
  min-height: 0;
  height: 100%;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  padding: 14px 14px 8px;
  background: var(--card);
  border: 1px solid var(--card-border);
  border-radius: 8px;
  box-shadow: var(--shadow-card);
}
.idh {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
}
.idt {
  min-width: 0;
  flex: 1;
}
.nmx {
  font-size: 17px;
  font-weight: 650;
  line-height: 22px;
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  white-space: nowrap;
}
.nar .nmx {
  font-size: 16px;
}
.pen {
  flex: none;
  color: var(--subtle-foreground);
  display: grid;
  place-items: center;
  border-radius: 4px;
  padding: 2px;
}
.pen:hover {
  color: var(--foreground);
  background: var(--hover);
}
.badge {
  flex: none;
  font-size: 10.5px;
  font-weight: 500;
  padding: 0 6px;
  height: 17px;
  display: inline-flex;
  align-items: center;
  border-radius: 4px;
  box-shadow: inset 0 0 0 1px var(--border);
  color: var(--muted-foreground);
}
.sub {
  margin-top: 1px;
  color: var(--muted-foreground);
}
.mono {
  font-family: var(--font-mono);
  font-size: 11px;
}
.path {
  margin-top: 10px;
  display: flex;
  align-items: center;
  gap: 6px;
  width: 100%;
  min-width: 0;
  color: var(--subtle-foreground);
  background: var(--muted);
  border-radius: 6px;
  padding: 4px 8px;
  text-align: left;
}
.path:not(:disabled):hover {
  color: var(--foreground);
}
.path .mono {
  flex: 1;
  min-width: 0;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  direction: rtl;
  text-align: left;
  font-size: 10.5px;
  color: var(--muted-foreground);
}
.acts {
  display: flex;
  gap: 6px;
  margin-top: 10px;
  min-width: 0;
}
.cat {
  flex: 1 1 auto;
  min-width: 0;
}
.cat :deep(.ui-pop-trigger) {
  max-width: 100%;
}
.btn {
  flex: none;
  height: 26px;
  padding: 0 8px;
  border-radius: 6px;
  box-shadow: inset 0 0 0 1px var(--border);
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 11.5px;
  white-space: nowrap;
  color: var(--foreground);
}
.btn:hover:not(:disabled) {
  background: var(--hover);
}
.btn:disabled {
  opacity: 0.5;
}
.btn :deep(svg) {
  color: var(--muted-foreground);
}
.btn.ic1 {
  width: 26px;
  padding: 0;
  justify-content: center;
}
.fh {
  flex: none;
  display: flex;
  justify-content: space-between;
  align-items: baseline;
  margin-top: 16px;
  padding-bottom: 6px;
  border-bottom: 1px solid var(--border);
  font-size: 12px;
  font-weight: 600;
}
.nar .fh {
  margin-top: 12px;
}
.fh .m {
  font-weight: 400;
  font-size: 10.5px;
  color: var(--subtle-foreground);
}
.facts {
  flex: 1;
  min-height: 0;
  margin-top: 2px;
  overflow: hidden;
}
.fr {
  display: flex;
  justify-content: space-between;
  align-items: center;
  font-size: 12px;
  border-bottom: 1px solid var(--border-soft);
  gap: 8px;
  white-space: nowrap;
}
.nar .fr {
  font-size: 11.5px;
}
.fr:last-child {
  border-bottom: 0;
}
.fr .k {
  flex: none;
  color: var(--muted-foreground);
}
.fr .v {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  font-variant-numeric: tabular-nums;
}
.fr .v :deep(b) {
  font-weight: 600;
}
.fr .v :deep(.m) {
  color: var(--muted-foreground);
}
</style>
