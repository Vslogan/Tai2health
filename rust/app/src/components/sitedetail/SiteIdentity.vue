<script setup lang="ts">
// Identity + 全部记录 card (mock vA left column, top). Favicon (bare, 30 px), name + 设别名 pencil, domain (click =
// copy), actions row: 分类 (its own, and the app category it is counted in) · 在浏览器打开 · 忽略 / 取消忽略 · ⋯ (复制域名 / 设置别名 / 白名单 / 清空统计), then the
// all-history fact rows. Rows that do not fit the card's height are dropped from the end (no inner scroll); when there
// is room the rows grow up to 30 px.
import { computed, ref } from "vue";
import { t } from "../../i18n";
import { useRouter } from "vue-router";
import { api, type IgnoreState, type WebSite } from "../../lib/api";
import { fail, state, toast } from "../../lib/store";
import { NEW_CATEGORY, createCategory } from "../../lib/newCategory";
import { clearEntries, clearSiteData, editSiteAlias, setSiteAppCategory, siteMenu, siteName, toggleIgnoreSite, whiteSiteEntries } from "../../lib/actions";
import { reminderItem, siteTarget } from "../../lib/reminders";
import type { Sel } from "../../lib/time";
import { copyText, openMenu } from "../../lib/ui";
import CatPicker from "../apps/CatPicker.vue";
import { catList } from "../apps/listCols";
import Icon from "../Icon.vue";
import { Avatar, Badge, IconButton, Popover, Skeleton } from "../ui";
import { avatarName } from "../web/webUtil";
import { useSize } from "../overview/useSize";
import type { FactRow } from "./facts";

const props = defineProps<{
  site: WebSite | null;
  ig: IgnoreState | null;
  rows: FactRow[];
  /** shown domain line (main domain of a grouped page) */
  domain: string;
  /** Every website the page counts: they go into an app category together. */
  group: number[];
  /** The page period, for 清空所选时段统计. */
  sel: Sel;
  loading?: boolean;
}>();
const emit = defineEmits<{ changed: []; cleared: [] }>();
const router = useRouter();

const name = computed(() => (props.site ? siteName(props.site) : ""));
const cats = computed(() => {
  void state.dark; // colours are theme-normalised
  return catList("site");
});
const appCats = computed(() => {
  void state.dark;
  return catList("app").filter((c) => c.id !== 0);
});
const cat = computed(() => cats.value.find((c) => c.id === props.site?.categoryId) ?? cats.value[cats.value.length - 1]);
const appCat = computed(() => appCats.value.find((c) => c.id === state.siteAppCats.get(props.site?.id ?? 0)) ?? null);
const catText = computed(() => {
  if (!appCat.value) return cat.value.name;
  return cat.value.id ? t("detail.id.catIn", { cat: cat.value.name, app: appCat.value.name }) : t("detail.id.onlyIn", { app: appCat.value.name });
});
const picking = ref(false);

async function setCategory(v: number | null) {
  picking.value = false;
  const s = props.site;
  let id = v ?? 0;
  if (s && id === NEW_CATEGORY) {
    const nid = await createCategory("web");
    if (nid === null) return;
    id = nid;
  }
  if (!s || id === s.categoryId) return;
  try {
    await api.setSiteCategory([s.id], id);
    toast(t("detail.id.categorySet"));
    emit("changed");
  } catch (e) {
    fail(e);
  }
}
async function setAppCategory(id: number) {
  picking.value = false;
  if (id !== (appCat.value?.id ?? 0) && (await setSiteAppCategory(props.group, id))) emit("changed");
}
async function editAlias() {
  if (props.site && (await editSiteAlias(props.site))) emit("changed");
}
function copyDomain() {
  if (props.site) copyText(props.site.domain).then(() => toast(t("common.copied")), fail);
}
function open() {
  if (props.site) api.openUrl(props.site.domain).catch(fail);
}
async function toggleIgnore() {
  if (!props.site) return;
  await toggleIgnoreSite(props.site, !props.ig?.ignored);
  emit("changed");
}
function moreMenu(e: MouseEvent) {
  const site = props.site;
  if (!site) return;
  openMenu(e, [
    { label: t("menu.copyDomain"), icon: "copy", run: copyDomain },
    { label: t("menu.alias"), icon: "edit", run: editAlias },
    reminderItem(siteTarget(site)),
    ...whiteSiteEntries(site, props.ig?.whiteListed, () => emit("changed")),
    "-",
    ...clearEntries(props.sel, (s) => clearSiteData(site, { group: true, sel: s }), () => emit("cleared")),
  ]);
}
function ctx(e: MouseEvent) {
  if (!props.site || (e.target as HTMLElement).closest("button, input")) return;
  e.preventDefault();
  siteMenu(e, props.site, router, () => emit("cleared"), { sel: props.sel, group: props.group }).catch(fail);
}

// Every row is always rendered (so the card's natural height never depends on its measured height — no feedback
// loop); rows grow from 24 up to 30 px when the card has room, and rows that do not fit are hidden, never half cut.
const box = ref<HTMLElement>();
const { h } = useSize(box);
const ROW = 24;
const fits = computed(() => (h.value > 0 ? Math.max(1, Math.floor(h.value / ROW)) : props.rows.length));
</script>

<template>
  <section class="idc" @contextmenu="ctx">
    <div class="idh">
      <Avatar v-if="site" kind="app" :file="site.iconFile" :name="avatarName(site.domain)" :size="30" />
      <Skeleton v-else :width="30" :height="30" :radius="6" />
      <div class="idt">
        <div class="nmx">
          <span v-if="site" class="nm" :title="name">{{ name }}</span>
          <Skeleton v-else :width="120" :height="18" />
          <button v-if="site" class="pen" type="button" :title="t('menu.alias')" @click="editAlias">
            <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M12 20h9M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4z" /></svg>
          </button>
          <Badge v-if="ig?.ignored" variant="warning" size="sm" dot>{{ t(ig.byRegex ? "detail.id.byRule" : "apps.ignored") }}</Badge>
          <Badge v-if="ig?.whiteListed && state.config?.Behavior.IsURLWhiteList" size="sm">{{ t("set.white.short") }}</Badge>
        </div>
        <button v-if="site" class="sub mono" type="button" :title="t('detail.id.copyDomain', { domain })" @click="copyDomain">{{ domain }}</button>
      </div>
    </div>
    <div class="acts">
      <Popover v-if="site" v-model:open="picking" class="cat">
        <template #trigger="{ toggle }">
          <button type="button" class="cbtn" :class="{ open: picking }" aria-haspopup="listbox" :aria-expanded="picking" :title="catText" @click="toggle">
            <i class="cdot" :class="{ none: cat.color === null }" :style="cat.color ? { background: cat.color } : undefined" />
            <span class="cl">{{ catText }}</span>
            <Icon name="down" :size="12" class="chev" />
          </button>
        </template>
        <CatPicker
          :cats="cats"
          :current="cat.id"
          check
          create
          :app-cats="appCats"
          :app-current="appCat?.id ?? 0"
          :app-none="!!appCat"
          @pick="setCategory"
          @pick-app="setAppCategory"
        />
      </Popover>
      <button v-if="site" class="btn" type="button" :title="t('detail.openBrowser')" @click="open">
        <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M14 4h6v6M20 4l-9 9M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5" /></svg>
        <span class="bl">{{ t("detail.openBrowser") }}</span>
      </button>
      <IconButton
        v-if="site && !ig?.byRegex"
        variant="outline"
        size="sm"
        :icon="ig?.ignored ? 'eye' : 'eyeoff'"
        :title="t(ig?.ignored ? 'menu.unignore' : 'detail.id.ignore.site')"
        @click="toggleIgnore"
      />
      <IconButton v-if="site" variant="outline" size="sm" icon="more" :title="t('common.more')" @click="moreMenu" />
    </div>
    <div class="fh"><span>{{ t("detail.allRecords") }}</span><span class="m">{{ t("detail.id.fixed") }}</span></div>
    <div ref="box" class="facts">
      <template v-if="!loading">
        <div v-for="(r, i) in rows" :key="r.k" class="fr" :class="{ off: i >= fits }" :title="r.tip">
          <span class="k">{{ r.k }}</span><span class="v" v-html="r.v" />
        </div>
      </template>
      <div v-else class="sk"><Skeleton v-for="i in 8" :key="i" :height="12" /></div>
    </div>
  </section>
</template>

<style scoped>
.idc {
  min-height: 0;
  display: flex;
  flex-direction: column;
  padding: 14px 14px 8px;
  background: var(--card);
  border: 1px solid var(--card-border);
  border-radius: 8px;
  box-shadow: var(--shadow-card);
  overflow: hidden;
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
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  line-height: 22px;
}
.nm {
  font-size: 17px;
  font-weight: 650;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  min-width: 0;
}
.pen {
  flex: none;
  color: var(--subtle-foreground);
  display: grid;
  place-items: center;
  width: 18px;
  height: 18px;
  border-radius: 4px;
}
.pen:hover {
  color: var(--foreground);
  background: var(--hover);
}
.sub {
  display: block;
  max-width: 100%;
  margin-top: 1px;
  font-size: 11px;
  color: var(--muted-foreground);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  text-align: left;
  cursor: copy;
  border-radius: 3px;
}
.sub:hover {
  color: var(--foreground);
}
.mono {
  font-family: "Cascadia Mono", Consolas, monospace;
}
.acts {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-top: 10px;
  min-width: 0;
}
.cat {
  flex: 1 1 0;
  min-width: 70px;
}
.cbtn {
  width: 100%;
  height: var(--h-sm);
  padding: 0 7px;
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  border: 1px solid var(--input);
  border-radius: var(--radius-md);
  background: var(--input-bg);
  box-shadow: var(--shadow-xs);
  font-size: var(--fs-base);
  text-align: left;
}
html.dark .cbtn {
  background: color-mix(in oklab, var(--input) 30%, transparent);
}
.cbtn:hover {
  border-color: var(--input-strong);
}
.cbtn.open,
.cbtn:focus-visible {
  outline: none;
  border-color: var(--ring);
  box-shadow: 0 0 0 3px var(--ring-soft);
}
.cl {
  flex: 1;
  min-width: 0;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.cdot {
  flex: none;
  width: 7px;
  height: 7px;
  border-radius: 50%;
}
.cdot.none {
  box-shadow: inset 0 0 0 1px var(--subtle-foreground);
}
.chev {
  flex: none;
  color: var(--muted-foreground);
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
.btn svg {
  color: var(--muted-foreground);
}
.btn:hover {
  background: var(--hover);
}
@media (max-width: 1299px) {
  .bl {
    display: none;
  }
  .btn {
    width: 26px;
    padding: 0;
    justify-content: center;
  }
}
.fh {
  flex: none;
  display: flex;
  justify-content: space-between;
  align-items: baseline;
  margin-top: 14px;
  padding-bottom: 6px;
  border-bottom: 1px solid var(--border);
  font-size: 12px;
  font-weight: 600;
}
.fh .m {
  font-weight: 400;
  font-size: 10.5px;
  color: var(--subtle-foreground);
}
.facts {
  flex: 1 1 auto;
  min-height: 0;
  margin-top: 2px;
  overflow: hidden;
  display: flex;
  flex-direction: column;
}
.fr {
  flex: 1 0 24px;
  max-height: 40px;
  display: flex;
  justify-content: space-between;
  align-items: center;
  font-size: 12px;
  border-bottom: 1px solid var(--border-soft);
  gap: 8px;
  white-space: nowrap;
}
.fr:last-child {
  border-bottom: 0;
}
.fr.off {
  visibility: hidden;
}
.fr .k {
  color: var(--muted-foreground);
  flex: none;
}
.fr .v {
  font-variant-numeric: tabular-nums;
  overflow: hidden;
  text-overflow: ellipsis;
  min-width: 0;
}
.fr .v :deep(b) {
  font-weight: 600;
}
.fr .v :deep(.m) {
  color: var(--muted-foreground);
}
.sk {
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding-top: 8px;
}
</style>
