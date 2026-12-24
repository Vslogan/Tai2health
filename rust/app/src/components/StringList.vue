<script setup lang="ts">
// Editable list of strings: add / remove / double-click to edit, optional JSON import/export
// (C#-compatible `string[]`). File IO goes through backend commands (read_text_file / write_text_file)
// so no fs plugin or broad permissions are needed.
// shadcn styling (12-dense-varied §3 density): input + outline buttons row (24px), 20px outline-badge mono chips, a filter box once the list is long
// (>= 16 entries), regex badges, and a thin composition bar (普通 / 正则 / 无效) coloured from the live palette vars.
import { computed, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import { t, tn } from "../i18n";
import T from "../i18n/T";
import { fail, toast } from "../lib/store";
import { Button, IconButton, Input } from "./ui";
import Icon from "./Icon.vue";
import { RULE_COLORS, ruleKind, urlEntry, urlRuleKind } from "./settings/rules";

const props = withDefaults(
  defineProps<{
    placeholder?: string;
    hint?: string;
    /** Show JSON import/export buttons. */
    io?: boolean;
    /** Default file name for export. */
    fileName?: string;
    /** Flag entries that contain regex metacharacters with a「正则」badge. */
    regex?: boolean;
    /** A list of websites: a pasted address becomes its domain. */
    urls?: boolean;
    emptyText?: string;
    maxHeight?: number;
  }>(),
  { io: false, fileName: "list.json", regex: true, maxHeight: 132 },
);
const list = defineModel<string[]>({ required: true });
const emit = defineEmits<{ changed: [] }>();

const draft = ref("");
const filter = ref("");
const inputRef = ref<InstanceType<typeof Input>>();

function kind(v: string) {
  return props.urls ? urlRuleKind(v) : ruleKind(v, props.regex);
}
const items = computed(() => list.value.map((v, i) => ({ v, i, k: kind(v) })));
const showFilter = computed(() => list.value.length >= 16);
const shown = computed(() => {
  const k = showFilter.value ? filter.value.trim().toLowerCase() : "";
  return k ? items.value.filter((it) => it.v.toLowerCase().includes(k)) : items.value;
});
const counts = computed(() => {
  let rx = 0;
  let bad = 0;
  for (const it of items.value) {
    if (it.k === "regex") rx++;
    else if (it.k === "bad") bad++;
  }
  return { rx, bad, plain: items.value.length - rx - bad };
});
/** Composition bar segments (only when the list mixes kinds). */
const comp = computed(() => {
  const n = list.value.length;
  if (!n || !props.regex || (!counts.value.rx && !counts.value.bad)) return [];
  return (
    [
      { k: "plain", v: counts.value.plain, c: RULE_COLORS.plain, l: t("rule.plain") },
      { k: "regex", v: counts.value.rx, c: RULE_COLORS.regex, l: t("rule.regex") },
      { k: "bad", v: counts.value.bad, c: RULE_COLORS.bad, l: t("rule.bad") },
    ] as const
  )
    .filter((x) => x.v > 0)
    .map((x) => ({ ...x, w: (x.v / n) * 100 }));
});

function add() {
  const parts = draft.value
    .split(/[\r\n]+/)
    .map((s) => (props.urls ? urlEntry(s.trim()) : s.trim()))
    .filter(Boolean);
  if (!parts.length) return;
  const fresh = [...new Set(parts)].filter((p) => !list.value.includes(p));
  if (!fresh.length) {
    toast(t("ui.list.has"), "error");
    return;
  }
  list.value = [...list.value, ...fresh];
  draft.value = "";
  emit("changed");
}
/** Take over what is typed but not added yet (before the owner saves the list). */
function flush() {
  if (draft.value.split(/[\r\n]+/).every((s) => !s.trim() || list.value.includes(s.trim()))) draft.value = "";
  else add();
}
defineExpose({ flush });
function remove(i: number) {
  list.value = list.value.filter((_, j) => j !== i);
  emit("changed");
}
function edit(i: number) {
  if (draft.value.trim()) return toast(t("ui.list.boxFull"), "error");
  draft.value = list.value[i];
  remove(i);
  inputRef.value?.focus();
}

const readFile = (path: string) => invoke<string>("read_text_file", { path });
const writeFile = (path: string, content: string) => invoke<void>("write_text_file", { path, content });

async function importJson() {
  try {
    const path = await open({ filters: [{ name: "JSON", extensions: ["json"] }], multiple: false });
    if (typeof path !== "string") return;
    const text = await readFile(path);
    const arr = JSON.parse(text.replace(/^﻿/, ""));
    if (!Array.isArray(arr) || arr.some((x) => typeof x !== "string")) throw new Error(t("ui.list.badFile"));
    const merged = [...new Set([...list.value, ...arr.map((s: string) => s.trim()).filter(Boolean)])];
    const added = merged.length - list.value.length;
    list.value = merged;
    emit("changed");
    toast(added ? tn("ui.list.imported", added) : t("ui.list.nothingNew"));
  } catch (e) {
    fail(e);
  }
}
async function exportJson() {
  try {
    const path = await save({ filters: [{ name: "JSON", extensions: ["json"] }], defaultPath: props.fileName });
    if (!path) return;
    await writeFile(path, JSON.stringify(list.value, null, 2));
    toast(tn("ui.list.exported", list.value.length));
  } catch (e) {
    fail(e);
  }
}
</script>

<template>
  <div class="sl">
    <div class="add">
      <Input ref="inputRef" v-model="draft" class="inp" size="sm" icon="plus" :placeholder="placeholder" @enter="add" @escape="draft = ''" />
      <Button size="sm" variant="outline" :disabled="!draft.trim()" @click="add">{{ t('common.add') }}</Button>
      <template v-if="io">
        <IconButton icon="upload" size="sm" variant="outline" :title="t('ui.list.import')" @click="importJson" />
        <IconButton icon="download" size="sm" variant="outline" :title="t('ui.list.export')" :disabled="!list.length" @click="exportJson" />
      </template>
      <span class="meta tnum">
        <T k="ui.list.count" :n="list.length" /><template v-if="counts.rx"> · <span class="m-rx"><i class="kd" :style="{ background: RULE_COLORS.regex }" />{{ tn('ui.list.nRegex', counts.rx) }}</span></template
        ><template v-if="counts.bad"> · <span class="m-bad">{{ t('ui.list.nBad', { n: counts.bad }) }}</span></template>
      </span>
    </div>
    <div v-if="comp.length" class="comp" :title="comp.map((c) => `${c.l} ${c.v}`).join(' · ')">
      <span v-for="c in comp" :key="c.k" class="seg" :style="{ width: c.w + '%', background: c.c }" />
    </div>
    <div v-if="hint" class="hint">{{ hint }}</div>
    <div v-if="showFilter" class="flt">
      <Input v-model="filter" size="sm" icon="search" :placeholder="t('ui.list.filter')" class="flt-in" @escape="filter = ''" />
      <span v-if="filter.trim()" class="flt-n tnum">{{ shown.length }} / {{ list.length }}</span>
    </div>
    <div class="box" :style="{ maxHeight: maxHeight + 'px' }">
      <span
        v-for="it in shown"
        :key="it.v"
        class="chip"
        :class="{ bad: it.k === 'bad' }"
        :title="`${it.v}\n${t(it.k === 'bad' ? 'ui.list.badTip' : 'ui.list.editTip')}`"
        @dblclick="edit(it.i)"
      >
        <span class="tx">{{ it.v }}</span>
        <span v-if="it.k === 'regex'" class="rx"><i class="kd" :style="{ background: RULE_COLORS.regex }" />{{ t('rule.regex') }}</span>
        <span v-else-if="it.k === 'bad'" class="rx bad">{{ t('rule.bad') }}</span>
        <button type="button" class="x" :title="t('common.remove')" @click.stop="remove(it.i)"><Icon name="close" :size="9" :stroke="2.4" /></button>
      </span>
      <span v-if="!list.length" class="empty">{{ emptyText ?? t('ui.list.empty') }}</span>
      <span v-else-if="!shown.length" class="empty">{{ t('ui.list.noMatch') }}</span>
    </div>
  </div>
</template>

<style scoped>
.sl {
  min-width: 0;
  width: 100%;
}
.add {
  display: flex;
  align-items: center;
  gap: 4px;
  min-width: 0;
}
.inp {
  flex: 1;
  min-width: 0;
  max-width: 360px;
}
.meta {
  margin-left: auto;
  padding-left: 8px;
  font-size: 11px;
  color: var(--muted-foreground);
  white-space: nowrap;
}
.meta :deep(b) {
  font-weight: var(--fw-semibold);
  color: var(--foreground);
}
.m-rx {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  color: var(--muted-foreground);
}
.kd {
  flex: none;
  width: 6px;
  height: 6px;
  border-radius: 2px;
  transition: background-color 200ms;
}
.comp {
  display: flex;
  gap: 1px;
  height: 6px;
  max-width: 360px;
  margin-top: 6px;
  overflow: hidden;
  border-radius: 3px;
  background: var(--muted);
}
.seg {
  min-width: 2px;
  height: 100%;
  transition: width 300ms ease-out, background-color 200ms;
}
.m-bad {
  color: var(--destructive);
}
.hint {
  margin-top: 3px;
  font-size: var(--fs-xs);
  color: var(--subtle-foreground);
}
.flt {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-top: 6px;
}
.flt-in {
  width: 180px;
}
.flt-n {
  font-size: var(--fs-xs);
  color: var(--muted-foreground);
}
.box {
  display: flex;
  flex-wrap: wrap;
  align-content: flex-start;
  gap: 4px;
  margin-top: 6px;
  overflow-y: auto;
}
.chip {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  max-width: 100%;
  height: 20px;
  padding: 0 3px 0 7px;
  border: 1px solid var(--border);
  border-radius: 5px;
  background: var(--card);
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--foreground);
  cursor: default;
  user-select: text;
}
.chip:hover {
  background: var(--muted);
}
.chip.bad {
  border-color: color-mix(in oklab, var(--destructive) 55%, transparent);
  background: var(--destructive-soft);
}
.tx {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  min-width: 0;
  max-width: 320px;
}
.rx {
  flex: none;
  display: inline-flex;
  align-items: center;
  gap: 3px;
  height: 15px;
  padding: 0 4px;
  border-radius: 4px;
  font-family: var(--font);
  font-size: 10.5px;
  line-height: 13px;
  color: var(--muted-foreground);
  background: var(--muted);
}
.rx .kd {
  width: 5px;
  height: 5px;
}
.rx.bad {
  border-color: transparent;
  color: var(--destructive);
  background: var(--destructive-soft);
}
.x {
  flex: none;
  display: grid;
  place-items: center;
  width: 16px;
  height: 16px;
  padding: 0;
  border: 0;
  border-radius: 4px;
  background: transparent;
  color: var(--subtle-foreground);
  transition: background var(--dur-1), color var(--dur-1);
}
.x:hover {
  background: var(--destructive-soft);
  color: var(--destructive);
}
.empty {
  font-size: 11px;
  color: var(--muted-foreground);
  line-height: 20px;
}
</style>
