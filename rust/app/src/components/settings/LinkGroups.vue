<script setup lang="ts">
// Link groups editor, rendered as grouped rows inside a SettingSection: one row per group (name field, member
// count, delete) with its process list underneath, then a quiet「新建关联」row. Each group carries a palette colour
// square (var(--chart-N), re-themed live) and a flat member bar (11-shadcn-bento horizontal bar, 4px radius).
// Mutates the bound array in place (deep-watched by Settings).
import { t, tn } from "../../i18n";
import type { Link } from "../../lib/api";
import { confirm } from "../../lib/ui";
import { IconButton, Input } from "../ui";
import Icon from "../Icon.vue";
import StringList from "../StringList.vue";
import SettingRow from "./SettingRow.vue";

const chartVar = (i: number) => `var(--chart-${(i % 8) + 1})`;
const maxMembers = () => Math.max(2, ...links.value.map((l) => l.ProcessList.length));

const links = defineModel<Link[]>({ required: true });

function nextName(): string {
  let n = 1;
  while (links.value.some((l) => l.Name === t("set.links.newName", { n }))) n++;
  return t("set.links.newName", { n });
}
function add() {
  links.value.push({ Name: nextName(), ProcessList: [] });
}
async function remove(i: number) {
  const l = links.value[i];
  if (await confirm(t("set.links.delete"), t("set.links.deleteAsk", { name: l.Name }), { ok: t("common.delete"), danger: true })) links.value.splice(i, 1);
}
function dupName(i: number): boolean {
  const n = links.value[i].Name.trim();
  return !n || links.value.some((l, j) => j !== i && l.Name.trim() === n);
}
function state(l: Link): { text: string; cls: string } {
  const n = l.ProcessList.length;
  if (n >= 2) return { text: tn("set.links.active", n), cls: "ok" };
  if (n === 1) return { text: t("set.links.one"), cls: "warn" };
  return { text: t("set.links.zero"), cls: "warn" };
}
</script>

<template>
  <SettingRow
    v-for="(l, i) in links"
    :key="i"
    icon="link"
    :keywords="`${t('set.links.kw')} ${l.Name} ${l.ProcessList.join(' ')}`"
    stack
  >
    <template #label>
      <i class="gsq" :style="{ background: chartVar(i) }" />
      <Input v-model="l.Name" size="sm" class="name" :maxlength="20" :invalid="dupName(i)" :placeholder="t('set.links.name')" />
      <span v-if="dupName(i)" class="err">{{ l.Name.trim() ? t("set.links.nameTaken") : t("set.links.nameEmpty") }}</span>
    </template>
    <template #control>
      <span class="mt" :title="tn('common.nApps', l.ProcessList.length)">
        <i :style="{ width: (l.ProcessList.length / maxMembers()) * 100 + '%', background: l.ProcessList.length >= 2 ? chartVar(i) : 'var(--warning)' }" />
      </span>
      <span class="st tnum" :class="state(l).cls">{{ state(l).text }}</span>
      <IconButton icon="trash" :title="t('set.links.delete')" size="sm" danger @click="remove(i)" />
    </template>
    <StringList v-model="l.ProcessList" :placeholder="t('set.links.placeholder')" :regex="false" :empty-text="t('set.links.empty')" :max-height="88" />
  </SettingRow>
  <SettingRow v-if="!links.length" icon="link" :label="t('set.links.none')" :description="t('set.links.none.d')" />
  <SettingRow :keywords="t('set.links.kwAdd')" clickable class="add" @click="add">
    <template #label><span class="add-l"><Icon name="plus" :size="14" />{{ t("set.links.add") }}</span></template>
  </SettingRow>
</template>

<style scoped>
.gsq {
  flex: none;
  width: 10px;
  height: 10px;
  border-radius: 3px;
  transition: background-color 200ms;
}
.mt {
  display: block;
  width: 56px;
  height: 8px;
  border-radius: 4px;
  overflow: hidden;
  background: var(--muted);
}
.mt i {
  display: block;
  height: 100%;
  border-radius: 4px;
  transition: width 300ms ease-out, background-color 200ms;
}
.name {
  width: 168px;
  font-weight: var(--fw-semibold);
}
.err {
  font-size: var(--fs-xs);
  color: var(--destructive);
  white-space: nowrap;
}
.st {
  font-size: 12px;
  white-space: nowrap;
}
.st {
  color: var(--muted-foreground);
}
.st.warn {
  color: var(--warning);
}
.add-l {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  color: var(--foreground);
  font-weight: 500;
}
.add :deep(.chev) {
  display: none;
}
</style>
