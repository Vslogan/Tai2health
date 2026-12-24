<script setup lang="ts">
// 设置 › 提醒 (#416): one row per rule (target icon + name, today's time, minutes, switch, delete), then「添加提醒」.
// Switch and delete edit the bound array in place (deep-watched by Settings); the minutes and new rules go through the
// shared dialog (lib/reminders.ts).
import { onBeforeUnmount, onMounted, ref, watch } from "vue";
import { t } from "../../i18n";
import { api, type Reminder, type ReminderInfo } from "../../lib/api";
import { fail, state } from "../../lib/store";
import { kindLabel, openReminder } from "../../lib/reminders";
import { dur } from "../../lib/time";
import { confirm } from "../../lib/ui";
import { Button, IconButton, Switch } from "../ui";
import Icon from "../Icon.vue";
import TargetIcon from "../TargetIcon.vue";
import SettingRow from "./SettingRow.vue";

const props = defineProps<{ webOn: boolean }>();
const rules = defineModel<Reminder[]>({ required: true });

const infos = ref(new Map<number, ReminderInfo>());
/** Windows shows no notifications. */
const blocked = ref(false);
async function load() {
  try {
    const s = await api.reminderState(rules.value);
    infos.value = new Map(s.rules.map((i) => [i.id, i]));
    blocked.value = s.blocked;
  } catch {
    /* logged by the backend; the rows fall back to the stored name */
  }
}
watch(() => [rules.value.map((r) => r.Id).join(), state.tick, state.config?.Behavior.IgnoreProcessList.join("\n")], load, { immediate: true });
// back from the Windows settings
onMounted(() => window.addEventListener("focus", load));
onBeforeUnmount(() => window.removeEventListener("focus", load));

const nameOf = (r: Reminder) => infos.value.get(r.Id)?.name || r.Name;
function about(r: Reminder): string {
  const kind = kindLabel(r.Kind);
  const i = infos.value.get(r.Id);
  if (!i) return kind;
  if (i.missing) return t(`set.remind.missing.${r.Kind}`);
  if (i.ignored) return t("set.remind.ignored", { kind });
  if (!props.webOn && (r.Kind === "site" || r.Kind === "siteCategory")) return t("set.remind.webOff", { kind });
  return t(i.fired ? "set.remind.fired" : "set.remind.today", { kind, dur: dur(i.seconds) });
}
function edit(r: Reminder) {
  const i = infos.value.get(r.Id);
  openReminder({ kind: r.Kind, id: r.TargetId, name: nameOf(r), iconFile: i?.iconFile ?? "", color: i?.color }, true);
}
async function remove(r: Reminder) {
  if (await confirm(t("set.remind.delete"), t("set.remind.deleteAsk", { name: nameOf(r) }), { ok: t("common.delete"), danger: true })) {
    rules.value = rules.value.filter((x) => x.Id !== r.Id);
  }
}
</script>

<template>
  <SettingRow v-if="blocked" icon="alert" tone="danger" :label="t('set.remind.blocked')" :description="t('set.remind.blocked.d')" :keywords="t('set.remind.kw')">
    <template #control><Button size="sm" @click="api.openPath('ms-settings:notifications').catch(fail)">{{ t("set.remind.openWin") }}</Button></template>
  </SettingRow>
  <SettingRow v-for="r in rules" :key="r.Id" :description="about(r)" :keywords="`${t('set.remind.kw')} ${nameOf(r)}`">
    <template #icon>
      <TargetIcon :id="r.TargetId" :kind="r.Kind" :name="nameOf(r)" :icon-file="infos.get(r.Id)?.iconFile ?? ''" :color="infos.get(r.Id)?.color" :size="22" />
    </template>
    <template #label><span class="truncate" :title="nameOf(r)">{{ nameOf(r) }}</span></template>
    <template #control>
      <Button size="sm" variant="ghost" :title="t('set.remind.edit')" :disabled="infos.get(r.Id)?.missing" @click="edit(r)">{{ t("set.remind.perDay", { n: r.Minutes }) }}</Button>
      <Switch v-model="r.Enabled" size="sm" />
      <IconButton icon="trash" :title="t('set.remind.delete')" size="sm" danger @click="remove(r)" />
    </template>
  </SettingRow>
  <SettingRow :keywords="t('set.remind.kwAdd')" clickable class="add" @click="openReminder()">
    <template #label><span class="add-l"><Icon name="plus" :size="14" />{{ t("remind.title.add") }}</span></template>
  </SettingRow>
</template>

<style scoped>
.add-l {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}
.add :deep(.chev) {
  display: none;
}
</style>
