<script setup lang="ts">
// Create / edit dialog for app and web categories (built on ui/Dialog). A second step in the same dialog (现在归类)
// moves what the rules catch and has no category yet.
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from "vue";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { t, tn } from "../i18n";
import { api, emojiIconFile, iconUrl, EMOJI_COUNT, type Category, type RulePreview, type WebCategory } from "../lib/api";
import { fail, loadCategories, state, toast, toastUndo } from "../lib/store";
import { displayName } from "../lib/actions";
import { shortName } from "../lib/catalog";
import { confirmDeleteCategory } from "../lib/deleteCategory";
import { normalizeColor, parseRgb, resolveColor } from "../lib/charts";
import { oklch } from "../lib/palette";
import AppIcon from "./AppIcon.vue";
import Icon from "./Icon.vue";
import StringList from "./StringList.vue";
import VirtualList from "./categories/VirtualList.vue";
import { Button, Checkbox, Dialog, IconButton, Input, Switch } from "./ui";

const props = defineProps<{ kind: "app" | "web"; value: Category | WebCategory | null }>();
/** `id` = the saved category's id (new or edited); absent after a delete or cancel. */
const emit = defineEmits<{ close: [saved: boolean, id?: number] }>();

/** Fixed hue swatches (stored values, not chrome): 12 saturated OKLCH hues 30° apart (chroma 0.17, never pastel —
 *  design/12 §2) plus a neutral, generated once so a category can keep a stable colour across palette rolls. The
 *  display layer (lib/charts normalizeColor) evens out lightness for both themes. The live palette row (below) is
 *  listed first and is the default for a new category. */
const HUES = ["red", "orange", "amber", "yellow", "lime", "green", "teal", "cyan", "blue", "indigo", "purple", "magenta"] as const;
const SWATCHES = [
  ...HUES.map((n, i) => ({ c: oklch(0.64, 0.17, 25 + i * 30), n: `color.${n}` as const })),
  { c: oklch(0.55, 0.012, 286), n: "color.gray" as const },
];
/** The 8 chart colours of the current (random) palette, resolved to hex so they can be stored in the DB. */
const toHex = (css: string) => {
  const [r, g, b] = parseRgb(resolveColor(css));
  return "#" + [r, g, b].map((x) => Math.round(x).toString(16).padStart(2, "0")).join("");
};
const paletteSwatches = ref<{ c: string; n: number }[]>([]);
const readPalette = () =>
  (paletteSwatches.value = [1, 2, 3, 4, 5, 6, 7, 8].map((i) => ({ c: toHex(`var(--chart-${i})`), n: i })));
/** colours already used by the other categories of this kind (web categories must be unique) */
const used = () =>
  new Set(
    (props.kind === "app" ? state.categories : state.webCategories)
      .filter((c) => c.id !== props.value?.id)
      .map((c) => c.color.toLowerCase()),
  );
onMounted(() => {
  readPalette();
  // a new category defaults to the first palette colour no other category uses
  if (!editing) {
    const u = used();
    const pick = paletteSwatches.value.find((s) => !u.has(s.c)) ?? SWATCHES.find((s) => !u.has(s.c));
    if (pick) form.color = pick.c;
  }
  window.addEventListener("tai:palette", readPalette);
});
onBeforeUnmount(() => window.removeEventListener("tai:palette", readPalette));

const v = props.value as Partial<Category> | null;
const editing = !!v?.id;
const form = reactive({
  id: v?.id ?? 0,
  name: v?.name ?? "",
  iconFile: v?.iconFile || emojiIconFile(1 + ((Math.random() * EMOJI_COUNT) | 0)),
  color: v?.color || SWATCHES[(Math.random() * HUES.length) | 0].c,
  isDirectoryMatch: v?.isDirectoryMatch ?? false,
  directories: [...(v?.directories ?? [])],
});

const open = ref(true);
const saving = ref(false);
const pickingIcon = ref(false);
const invalid = ref(false);
let saved = false;
let savedId: number | undefined;
let suspended = false;

const isPreset = computed(() => [...SWATCHES, ...paletteSwatches.value].some((s) => s.c === form.color.toLowerCase()));
/** what the rest of the app will display (DB colour through lib/charts normalizeColor) */
const shown = computed(() => (/^#[0-9a-f]{6}$/i.test(form.color) ? normalizeColor(form.color) : form.color));
const kind = props.kind === "app" ? "app" : "site";
const step = ref<"edit" | "sort">("edit");
const title = computed(() => t(step.value === "sort" ? "catEdit.sortNow" : editing ? "catEdit.title.edit" : "catEdit.title.new"));
const description = computed(() =>
  step.value === "sort" ? t(`catEdit.sortDesc.${kind}`, { name: form.name.trim() }) : editing ? undefined : t(`catEdit.desc.${kind}`),
);

// ------------------------------------------------------------------ rules
const ruleList = ref<InstanceType<typeof StringList>>();
const rules = ref<string[]>([]);
/** The stored rules are here: only then may saving replace them. */
let rulesLoaded = !editing;
if (editing)
  api.categoryRules(kind, form.id).then((r) => {
    rules.value = [...r, ...rules.value.filter((x) => !r.includes(x))];
    rulesLoaded = true;
  }, fail);
const folders = computed(() => (kind === "app" && form.isDirectoryMatch ? form.directories : []));

// Windows that count here by their title. They are added in the window list of an app; here they can only be taken out.
const dropped = ref(new Set<number>());
const windowRules = computed(() => (kind === "app" && editing ? state.windowRules.filter((r) => r.categoryId === form.id && !dropped.value.has(r.id)) : []));
const processKey = (s: string) => s.trim().toLowerCase().replace(/\.exe$/, "");
const appNames = ref(new Map<string, string>());
if (windowRules.value.length) api.allApps().then((all) => (appNames.value = new Map(all.map((a) => [processKey(a.name), shortName(displayName(a))]))), fail);
const windowRule = (r: { process: string; pattern: string }) => `${appNames.value.get(processKey(r.process)) ?? r.process} · ${r.pattern}`;

const preview = ref<RulePreview | null>(null);
let asked = 0;
let timer: ReturnType<typeof setTimeout> | undefined;
async function look() {
  clearTimeout(timer);
  const n = ++asked;
  try {
    const p = rules.value.length || folders.value.length ? await api.rulePreview(kind, form.id, rules.value, folders.value) : null;
    if (n === asked) preview.value = p;
  } catch (e) {
    if (n === asked) fail(e);
  }
}
watch(
  [rules, folders],
  () => {
    clearTimeout(timer);
    timer = setTimeout(look, 250);
  },
  { deep: true },
);
onBeforeUnmount(() => clearTimeout(timer));
const caught = computed(() => {
  const p = preview.value;
  if (!p) return "";
  if (!p.matched) return t(`catEdit.match.none.${kind}`);
  return p.hits.length ? tn(`catEdit.match.some.${kind}`, p.matched, { m: p.hits.length }) : tn(`catEdit.match.sorted.${kind}`, p.matched);
});

const picked = ref(new Set<number>());
const allOn = computed(() => picked.value.size === preview.value?.hits.length);
const all = () => new Set(preview.value?.hits.map((h) => h.id));
function toggle(id: number) {
  if (!picked.value.delete(id)) picked.value.add(id);
}
async function sortNow() {
  ruleList.value?.flush();
  if (!named()) return;
  await look();
  if (!preview.value?.hits.length) return;
  picked.value = all();
  step.value = "sort";
}

function onClosed() {
  if (suspended) return;
  // let the leave transition play before the parent unmounts us
  setTimeout(() => emit("close", saved, savedId), 140);
}

function pickEmoji(i: number) {
  form.iconFile = emojiIconFile(i);
  pickingIcon.value = false;
}

async function addDir() {
  try {
    const d = await openDialog({ directory: true, multiple: false, title: t("catEdit.pickFolder") });
    if (typeof d === "string" && d && !form.directories.includes(d)) form.directories.push(d);
  } catch (e) {
    fail(e);
  }
}

function named(): boolean {
  if (form.name.trim()) return true;
  invalid.value = true;
  toast(t("catEdit.needName"), "error");
  return false;
}

/** `apply`: what to move into the category. */
async function save(apply: number[] = []) {
  ruleList.value?.flush();
  if (!named()) return;
  const name = form.name.trim();
  const base = { id: form.id, name, iconFile: form.iconFile, color: form.color };
  const list = rulesLoaded ? rules.value : null;
  saving.value = true;
  try {
    const { id, moved } =
      kind === "app"
        ? await api.saveCategory({ ...base, isDirectoryMatch: form.isDirectoryMatch, directories: form.directories }, list, apply)
        : await api.saveWebCategory(base, list, apply);
    savedId = id;
    for (const rule of dropped.value) await api.deleteWindowRule(rule);
    await loadCategories();
    if (moved.length)
      toastUndo(tn(`catEdit.sorted.${kind}`, moved.length, { name }), async () => {
        await api.setCategory(kind, moved, 0);
        toast(t("common.undone"));
      });
    else toast(editing ? t("common.saved") : t("catEdit.created", { name }));
    saved = true;
    open.value = false;
  } catch (e) {
    // whatever is wrong (the name, a rule) is in the first step
    step.value = "edit";
    fail(e);
  } finally {
    saving.value = false;
  }
}

async function remove() {
  // The imperative confirm dialog is mounted before us and would render underneath; hide ourselves meanwhile.
  suspended = true;
  open.value = false;
  const ok = await confirmDeleteCategory(kind, form.id, v?.name ?? form.name).catch((e) => (fail(e), false));
  if (!ok) {
    open.value = true;
    await nextTick();
    suspended = false;
    return;
  }
  suspended = false;
  try {
    savedId = undefined;
    if (props.kind === "app") await api.deleteCategory(form.id);
    else await api.deleteWebCategory(form.id);
    await loadCategories();
    toast(t("common.deleted"));
    saved = true;
  } catch (e) {
    fail(e);
  }
  onClosed();
}
</script>

<template>
  <Dialog
    v-model:open="open"
    :title="title"
    :description="description"
    :width="400"
    :busy="saving"
    :close-on-mask="step === 'edit'"
    :close-on-esc="step === 'edit'"
    @close="onClosed"
  >
    <div v-if="step === 'sort' && preview" class="sort">
      <Checkbox class="pick" :model-value="allOn" :indeterminate="picked.size > 0 && !allOn" :label="t('apps.selectAll')" @change="picked = allOn ? new Set() : all()" />
      <VirtualList :items="preview.hits" :row-height="28" :item-key="(h) => h.id" :style="{ height: Math.min(10, preview.hits.length) * 28 + 'px' }">
        <template #default="{ item: h }">
          <Checkbox class="pick" :model-value="picked.has(h.id)" @change="toggle(h.id)">
            <AppIcon :file="h.iconFile" :name="h.name" :size="16" />
            <span class="pn truncate" :title="h.name">{{ h.name }}</span>
            <span class="pr mono truncate" :title="h.rule">{{ h.rule }}</span>
          </Checkbox>
        </template>
      </VirtualList>
    </div>
    <div v-else class="form">
      <!-- name + icon -->
      <div class="fr">
        <label class="fl">{{ t('catEdit.name') }}</label>
        <div class="fc row-6">
          <button
            type="button"
            class="emo-btn"
            :class="{ on: pickingIcon }"
            :style="{ '--c': shown }"
            :title="t('catEdit.pickIcon')"
            @click="pickingIcon = !pickingIcon"
          >
            <img v-if="iconUrl(form.iconFile)" :src="iconUrl(form.iconFile)" alt="" />
            <Icon v-else name="tag" :size="14" />
            <i class="csq" />
          </button>
          <Input
            v-model="form.name"
            class="grow"
            :placeholder="t('catEdit.namePlaceholder')"
            :maxlength="20"
            :invalid="invalid"
            autofocus
            @update:model-value="invalid = false"
            @enter="save()"
          >
            <template #suffix><span class="cnt tnum">{{ form.name.length }}/20</span></template>
          </Input>
        </div>
      </div>

      <!-- emoji grid (inline: a Popover would render under the dialog mask) -->
      <Transition name="grid">
        <div v-if="pickingIcon" class="emojis" role="listbox" :aria-label="t('catEdit.icon')">
          <button
            v-for="i in EMOJI_COUNT"
            :key="i"
            type="button"
            class="em"
            :class="{ on: form.iconFile === emojiIconFile(i) }"
            :aria-selected="form.iconFile === emojiIconFile(i)"
            @click="pickEmoji(i)"
          >
            <img :src="`/emoji/${i}.png`" alt="" loading="lazy" />
          </button>
        </div>
      </Transition>

      <!-- colour -->
      <div class="fr top">
        <label class="fl">{{ t('catEdit.color') }}</label>
        <div class="fc">
          <div v-if="paletteSwatches.length" class="swatches">
            <span class="pl">{{ t('catEdit.palette') }}</span>
            <button
              v-for="s in paletteSwatches"
              :key="s.n"
              type="button"
              class="sw"
              :class="{ on: form.color.toLowerCase() === s.c }"
              :style="{ background: s.c }"
              :title="t('catEdit.paletteN', { n: s.n })"
              @click="form.color = s.c"
            />
          </div>
          <div class="swatches more">
            <span class="pl">{{ t('common.more') }}</span>
            <button
              v-for="s in SWATCHES"
              :key="s.c"
              type="button"
              class="sw"
              :class="{ on: form.color.toLowerCase() === s.c }"
              :style="{ background: s.c }"
              :title="t(s.n)"
              @click="form.color = s.c"
            />
            <label class="sw custom" :class="{ on: !isPreset }" :style="!isPreset ? { background: shown } : undefined" :title="t('catEdit.customColor')">
              <Icon v-if="isPreset" name="plus" :size="10" :stroke="2.5" />
              <input v-model="form.color" type="color" />
            </label>
          </div>
        </div>
      </div>

      <!-- rules -->
      <div class="fr top">
        <label class="fl">{{ t('catEdit.rules') }}</label>
        <StringList
          ref="ruleList"
          v-model="rules"
          class="fc"
          :regex="false"
          :placeholder="t(`catEdit.rulePh.${kind}`)"
          :hint="t(`catEdit.ruleHint.${kind}`)"
          :empty-text="t('catEdit.noRules')"
          :max-height="92"
        />
      </div>

      <!-- windows of apps, by title -->
      <div v-if="windowRules.length" class="fr top">
        <label class="fl">{{ t('catEdit.windows') }}</label>
        <div class="fc wrs scroll-thin">
          <span v-for="r in windowRules" :key="r.id" class="wr" :title="windowRule(r)">
            <span class="truncate">{{ windowRule(r) }}</span>
            <button type="button" :title="t('common.remove')" @click="dropped.add(r.id)"><Icon name="close" :size="9" :stroke="2.4" /></button>
          </span>
        </div>
      </div>

      <!-- directory match (apps only) -->
      <template v-if="kind === 'app'">
        <div class="fr">
          <label class="fl">{{ t('catEdit.folders') }}</label>
          <div class="fc row">
            <span class="hint">{{ t('catEdit.foldersHint') }}</span>
            <Switch v-model="form.isDirectoryMatch" size="sm" class="ml-auto" />
          </div>
        </div>
        <div v-if="form.isDirectoryMatch" class="dirs">
          <div v-for="(d, i) in form.directories" :key="d" class="dir">
            <Icon name="folder" :size="12" class="dic" />
            <span class="mono truncate" :title="d">{{ d }}</span>
            <IconButton icon="x" size="sm" :title="t('common.remove')" danger @click="form.directories.splice(i, 1)" />
          </div>
          <div v-if="!form.directories.length" class="dempty">{{ t('catEdit.noFolders') }}</div>
          <Button size="sm" icon="folderopen" class="add-dir" @click="addDir">{{ t('catEdit.addFolder') }}</Button>
        </div>
      </template>

      <!-- what the rules and folders catch now -->
      <div v-if="caught" class="caught">
        <span>{{ caught }}</span>
        <Button v-if="preview?.hits.length" size="sm" @click="sortNow">{{ t('catEdit.sortNow') }}</Button>
      </div>
    </div>

    <template v-if="step === 'sort'" #footer>
      <Button :disabled="saving" @click="step = 'edit'">{{ t('catEdit.back') }}</Button>
      <Button variant="primary" :loading="saving" :disabled="!picked.size" @click="save([...picked])">{{ t('catEdit.saveAndSort', { n: picked.size }) }}</Button>
    </template>
    <template v-else #footer>
      <Button v-if="editing" variant="ghost" icon="trash" class="del" :disabled="saving" @click="remove">{{ t('common.delete') }}</Button>
      <Button :disabled="saving" @click="open = false">{{ t('common.cancel') }}</Button>
      <Button variant="primary" :loading="saving" @click="save()">{{ t(editing ? 'common.save' : 'common.create') }}</Button>
    </template>
  </Dialog>
</template>

<style scoped>
.form {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.fr {
  display: flex;
  align-items: center;
  min-height: 36px;
  gap: 10px;
}
.fl {
  width: 56px;
  flex: none;
  font-size: 12px;
  font-weight: 500;
  color: var(--foreground);
}
.fc {
  flex: 1;
  min-width: 0;
}
.grow {
  flex: 1;
  min-width: 0;
}
.cnt {
  font-size: var(--fs-xs);
  color: var(--subtle-foreground);
  margin-left: 6px;
}
.emo-btn {
  position: relative;
  width: 30px;
  height: 30px;
  flex: none;
  border-radius: 6px;
  display: grid;
  place-items: center;
  border: 1px solid var(--input);
  background: var(--card);
  transition: border-color var(--dur-1), background var(--dur-1);
}
.emo-btn:hover {
  background: var(--muted);
}
.emo-btn.on {
  border-color: var(--foreground);
}
/* the chosen colour: a small square in the corner */
.csq {
  position: absolute;
  right: -3px;
  bottom: -3px;
  width: 8px;
  height: 8px;
  border-radius: 2px;
  background: var(--c);
  box-shadow: 0 0 0 2px var(--card);
}
.emo-btn img {
  width: 16px;
  height: 16px;
}
.emojis {
  display: grid;
  grid-template-columns: repeat(auto-fill, 28px);
  justify-content: space-between;
  gap: 2px;
  padding: 6px;
  margin-left: 66px;
  border-radius: 8px;
  border: 1px solid var(--border);
  background: var(--muted);
  overflow: hidden;
}
.em {
  width: 28px;
  height: 28px;
  border-radius: var(--radius-sm);
  display: grid;
  place-items: center;
  transition: background var(--dur-1);
}
.em:hover {
  background: var(--hover-strong);
}
.em.on {
  background: var(--card);
  outline: 1px solid var(--foreground);
  outline-offset: -1px;
}
.em img {
  width: 18px;
  height: 18px;
}
.grid-enter-active,
.grid-leave-active {
  transition: opacity var(--dur-3) var(--ease-out);
}
.grid-enter-from,
.grid-leave-to {
  opacity: 0;
}
@media (max-width: 460px) {
  .emojis {
    margin-left: 0;
  }
}
.fr.top {
  align-items: flex-start;
  padding-top: 6px;
}
.fr.top .fl {
  line-height: 18px;
}
.swatches {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}
.swatches.more {
  margin-top: 8px;
  padding-top: 8px;
  border-top: 1px solid var(--border);
}
.pl {
  width: 48px;
  flex: none;
  font-size: 12px;
  color: var(--muted-foreground);
}
.sw {
  position: relative;
  width: 18px;
  height: 18px;
  border-radius: 4px;
  flex: none;
  cursor: pointer;
  outline: 1.5px solid transparent;
  outline-offset: 2px;
  transition: outline-color var(--dur-1), opacity var(--dur-1);
}
.sw:hover {
  opacity: 0.85;
}
.sw.on {
  outline-color: var(--foreground);
}
/* custom colour: neutral dashed swatch */
.sw.custom {
  display: grid;
  place-items: center;
  overflow: hidden;
  color: var(--muted-foreground);
  background: var(--muted);
  border: 1px dashed var(--input-strong, var(--border));
}
.sw.custom.on {
  border-style: solid;
  border-color: transparent;
}
.sw.custom input {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  opacity: 0;
  cursor: pointer;
}
.hint {
  font-size: 12px;
  color: var(--muted-foreground);
}
.wrs {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
  max-height: 92px;
  overflow-y: auto;
}
.wr {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  max-width: 100%;
  height: 20px;
  padding: 0 3px 0 7px;
  border: 1px solid var(--border);
  border-radius: 5px;
  font-size: 11px;
}
.wr button {
  flex: none;
  display: grid;
  place-items: center;
  width: 14px;
  height: 14px;
  border-radius: 3px;
  color: var(--muted-foreground);
}
.wr button:hover {
  background: var(--hover-strong);
  color: var(--foreground);
}
.dirs {
  display: flex;
  flex-direction: column;
  gap: 4px;
  margin-left: 66px;
  align-items: stretch;
}
.dir {
  display: flex;
  align-items: center;
  gap: 6px;
  height: 30px;
  padding: 0 2px 0 8px;
  border-radius: 6px;
  border: 1px solid var(--border);
  font-size: var(--fs-xs);
  min-width: 0;
}
.dir .truncate {
  flex: 1;
}
.dic {
  color: var(--muted-foreground);
  flex: none;
}
.dempty {
  font-size: var(--fs-xs);
  color: var(--subtle-foreground);
  padding: 2px 0;
}
.add-dir {
  align-self: flex-start;
  margin-top: 2px;
}
.caught {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  min-height: 28px;
  margin-left: 66px;
  font-size: 12px;
  color: var(--muted-foreground);
}
.sort {
  display: flex;
  flex-direction: column;
}
.pick {
  display: flex;
  height: 28px;
  padding: 0 4px;
  border-radius: 6px;
}
.pick:hover {
  background: var(--hover);
}
.pick :deep(.lb) {
  display: flex;
  align-items: center;
  gap: 7px;
  flex: 1;
  min-width: 0;
  font-size: 12px;
}
.pn {
  flex: 1;
}
.pr {
  max-width: 45%;
  font-size: 11px;
  color: var(--muted-foreground);
}
.del {
  margin-right: auto;
  color: var(--destructive);
}
.del:hover {
  background: var(--destructive-soft);
  color: var(--destructive);
}
</style>
