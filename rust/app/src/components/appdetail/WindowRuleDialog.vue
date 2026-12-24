<script setup lang="ts">
// 按窗口标题归类: a rule for the windows of an app, `*` = any text. Opened from the window list, with the title of a row or
// with the rule it follows already (then the rule is changed, or deleted).
import { nextTick, onBeforeUnmount, ref, watch } from "vue";
import { t, tn } from "../../i18n";
import { api, type WindowRow } from "../../lib/api";
import { dur } from "../../lib/detail";
import { createCategory } from "../../lib/newCategory";
import { fail, loadWindowRules, toast } from "../../lib/store";
import type { CatLook } from "../apps/listCols";
import Icon from "../Icon.vue";
import { Button, Dialog, Input } from "../ui";

const props = defineProps<{ appId: number; /** of the app */ name: string; row: WindowRow; cats: CatLook[]; /** 跟着应用算, id 0 */ follow: CatLook }>();
const emit = defineEmits<{ close: [changed: boolean] }>();

const open = ref(true);
const busy = ref(false);
const text = ref(props.row.rule ?? props.row.name);
/** null = nothing chosen yet */
const cat = ref<number | null>(props.row.ruleId === null ? null : (props.row.catId ?? 0));
let changed = false;
let suspended = false;

/** windows, seconds */
const hits = ref<[number, number] | null>(null);
let asked = 0;
let timer: ReturnType<typeof setTimeout> | undefined;
async function look() {
  const n = ++asked;
  try {
    const r = text.value.trim() ? await api.windowRulePreview(props.appId, text.value) : null;
    if (n === asked) hits.value = r;
  } catch (e) {
    if (n === asked) fail(e);
  }
}
look();
watch(text, () => {
  clearTimeout(timer);
  timer = setTimeout(look, 250);
});
onBeforeUnmount(() => clearTimeout(timer));

async function run(what: () => Promise<unknown>, done: string) {
  if (busy.value) return;
  busy.value = true;
  try {
    await what();
    changed = true;
    await loadWindowRules();
    toast(done);
    open.value = false;
  } catch (e) {
    fail(e);
  } finally {
    busy.value = false;
  }
}
async function save() {
  const to = cat.value;
  if (to !== null && text.value.trim()) await run(() => api.saveWindowRule(props.row.ruleId, props.appId, text.value, to), t("common.saved"));
}
async function remove() {
  const id = props.row.ruleId;
  if (id !== null) await run(() => api.deleteWindowRule(id), t("common.deleted"));
}
/** The editor is a dialog of its own: this one steps aside. */
async function create() {
  suspended = true;
  open.value = false;
  const id = await createCategory("app");
  if (id !== null) cat.value = id;
  open.value = true;
  await nextTick();
  suspended = false;
}
function onClosed() {
  if (suspended) return;
  // let the leave transition play before the parent unmounts us
  setTimeout(() => emit("close", changed), 140);
}
</script>

<template>
  <Dialog v-model:open="open" :title="t('winRule.title')" :description="t('winRule.desc')" :width="380" :busy="busy" @close="onClosed">
    <div>
      <Input v-model="text" class="tx" autofocus select-on-focus @enter="save" />
      <div class="st">{{ !hits ? "" : hits[0] ? tn("winRule.match", hits[0], { dur: dur(hits[1]) }) : t("winRule.none") }}</div>
    </div>
    <div>
      <div class="lb">{{ t("common.category") }}</div>
      <div class="cats scroll-thin" role="radiogroup" :aria-label="t('common.category')">
        <button v-for="c in [follow, ...cats]" :key="c.id" type="button" class="ct" role="radio" :aria-checked="cat === c.id" :class="{ on: cat === c.id }" @click="cat = c.id">
          <i class="dot" :class="{ none: c.color === null }" :style="c.color ? { background: c.color } : undefined" />
          <span class="truncate">{{ c.name }}</span>
        </button>
        <button type="button" class="ct new" @click="create"><Icon name="plus" :size="12" />{{ t("menu.newCategory") }}</button>
      </div>
    </div>
    <p class="nt">{{ t("winRule.note", { app: name }) }}</p>
    <template #footer>
      <Button v-if="row.ruleId !== null" variant="ghost" icon="trash" class="del" :disabled="busy" @click="remove">{{ t("common.delete") }}</Button>
      <Button :disabled="busy" @click="open = false">{{ t("common.cancel") }}</Button>
      <Button variant="primary" :loading="busy" :disabled="cat === null || !text.trim()" @click="save">{{ t("common.save") }}</Button>
    </template>
  </Dialog>
</template>

<style scoped>
.tx {
  width: 100%;
}
.st {
  min-height: 16px;
  margin-top: 5px;
  font-size: 11px;
  line-height: 16px;
  color: var(--muted-foreground);
}
.lb {
  margin-bottom: 6px;
  font-size: 12px;
  font-weight: 500;
}
.cats {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  max-height: 160px;
  overflow-y: auto;
}
.ct {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  max-width: 160px;
  height: 26px;
  padding: 0 9px;
  border: 1px solid var(--border);
  border-radius: 6px;
  font-size: 12px;
}
.ct:hover {
  background: var(--hover);
}
.ct.on {
  border-color: var(--foreground);
  background: var(--muted);
}
.ct.new {
  color: var(--muted-foreground);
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
.nt {
  font-size: 11px;
  line-height: 16px;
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
