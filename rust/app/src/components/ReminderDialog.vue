<script setup lang="ts">
// 设提醒 (#416): pick an app / site / category (skipped when opened from its menu), then the minutes per day. Mounted in
// App.vue while lib/reminders.ts `reminderReq` is set. One rule per target: saving again changes it.
import { computed, onMounted, ref, watch } from "vue";
import { t as tx, tn } from "../i18n";
import T from "../i18n/T";
import { api, type App, type Reminder, type WebSite } from "../lib/api";
import { normText } from "../lib/catalog";
import { fail, saveConfig, state, toast } from "../lib/store";
import { kindLabel, MINUTES_MAX, appTarget, categoryTarget, reminderReq, ruleFor, siteTarget, type ReminderTarget } from "../lib/reminders";
import TargetIcon from "./TargetIcon.vue";
import { Button, Dialog, Input, SearchInput, Segmented } from "./ui";

const preset = reminderReq.value?.target ?? null;
const keepOff = reminderReq.value?.keepOff ?? false;
const open = ref(true);
const busy = ref(false);
const target = ref<ReminderTarget | null>(preset);
const existing = computed(() => (target.value ? ruleFor(state.config?.Reminders ?? [], target.value) : undefined));
const minutes = ref<string | number>(60);
const invalid = ref(false);
watch(
  target,
  () => {
    minutes.value = existing.value?.Minutes ?? 60;
    invalid.value = false;
  },
  { immediate: true },
);

// ------------------------------------------------------------------ picker
type Tab = "app" | "site" | "category";
const tabs = computed(() => (["app", "site", "category"] as const).map((value) => ({ value, label: tx(`common.${value}`) })));
const MAX_ROWS = 50;
const tab = ref<Tab>("app");
const q = ref("");
const apps = ref<App[]>([]);
const sites = ref<WebSite[]>([]);
const loading = ref(!preset);
interface Choice {
  t: ReminderTarget;
  /** Second line: process name / domain / which kind of category. */
  sub: string;
  text: string;
}
const choice = (t: ReminderTarget, sub: string): Choice => ({ t, sub, text: normText(`${t.name} ${sub}`) });
const choices = computed<Choice[]>(() => {
  if (tab.value === "app") return apps.value.map((a) => choice(appTarget(a), a.name));
  if (tab.value === "site") return sites.value.map((s) => choice(siteTarget(s), s.domain));
  return [
    ...state.categories.map((c) => choice(categoryTarget("app", c), kindLabel("category"))),
    ...state.webCategories.map((c) => choice(categoryTarget("site", c), kindLabel("siteCategory"))),
  ];
});
const found = computed(() => {
  const k = normText(q.value);
  return k ? choices.value.filter((c) => c.text.includes(k)) : choices.value;
});
const shown = computed(() => found.value.slice(0, MAX_ROWS));
onMounted(async () => {
  if (preset) return;
  try {
    const [a, s] = await Promise.all([api.allApps(), api.allSites()]);
    apps.value = a.filter((x) => x.totalTime > 0).sort((x, y) => y.totalTime - x.totalTime);
    sites.value = s; // most used first already
  } catch (e) {
    fail(e);
  } finally {
    loading.value = false;
  }
});
function pickFirst() {
  if (found.value.length) target.value = found.value[0].t;
}

// ------------------------------------------------------------------ save
/** Change the saved rules, starting from the config the backend has now. */
async function store(change: (rules: Reminder[]) => Reminder[], done: string) {
  busy.value = true;
  try {
    const c = await api.config();
    await saveConfig({ ...c, Reminders: change(c.Reminders) });
    toast(done);
    open.value = false;
  } catch (e) {
    fail(e);
  } finally {
    busy.value = false;
  }
}
async function save() {
  const t = target.value;
  if (!t || busy.value) return;
  const m = Number(minutes.value);
  if (!Number.isInteger(m) || m < 1 || m > MINUTES_MAX) {
    invalid.value = true;
    toast(tx("remind.badNumber", { max: MINUTES_MAX }), "error");
    return;
  }
  const off = keepOff && existing.value?.Enabled === false;
  await store((rules) => {
    const old = ruleFor(rules, t);
    // Another limit is a new rule (new id), so it can still fire today after the old one did.
    const rule: Reminder = { Id: old?.Minutes === m ? old.Id : Date.now(), Kind: t.kind, TargetId: t.id, Name: t.name, Minutes: m, Enabled: !off };
    return old ? rules.map((r) => (r === old ? rule : r)) : [...rules, rule];
  }, tn(off ? "remind.changedOff" : "remind.set", m));
}
async function remove() {
  const t = target.value;
  if (t && !busy.value) await store((rules) => rules.filter((r) => r !== ruleFor(rules, t)), tx("remind.deleted"));
}
function onClosed() {
  // let the leave transition play before App.vue unmounts us
  setTimeout(() => (reminderReq.value = null), 140);
}
</script>

<template>
  <Dialog v-model:open="open" :title="tx(existing ? 'remind.title.edit' : target ? 'remind.title.set' : 'remind.title.add')" :width="360" :busy="busy" @close="onClosed">
    <template v-if="target">
      <div class="tg">
        <TargetIcon v-bind="target" :size="22" />
        <div class="tx">
          <span class="nm truncate" :title="target.name">{{ target.name }}</span>
          <span class="sb">{{ kindLabel(target.kind) }}</span>
        </div>
        <Button v-if="!preset" size="sm" variant="ghost" @click="target = null">{{ tx('remind.change') }}</Button>
      </div>
      <div class="fr">
        <T k="remind.sentence">
          <template #input>
            <Input v-model="minutes" type="number" class="min" :invalid="invalid" autofocus select-on-focus @update:model-value="invalid = false" @enter="save">
              <template #suffix>{{ tx("common.minutes") }}</template>
            </Input>
          </template>
        </T>
      </div>
    </template>
    <template v-else>
      <Segmented v-model="tab" :options="tabs" size="sm" block />
      <SearchInput v-model="q" width="100%" :placeholder="tx('remind.search')" @enter="pickFirst" />
      <div class="list">
        <button v-for="c in shown" :key="`${c.t.kind}${c.t.id}`" type="button" class="it" @click="target = c.t">
          <TargetIcon v-bind="c.t" />
          <span class="nm truncate">{{ c.t.name }}</span>
          <span class="sb truncate">{{ c.sub }}</span>
        </button>
        <div v-if="!shown.length" class="none">{{ tx(loading ? 'common.loading' : q.trim() ? 'common.noMatch' : 'remind.noChoice') }}</div>
        <div v-else-if="found.length > MAX_ROWS" class="none">{{ tx('remind.more', { n: found.length - MAX_ROWS }) }}</div>
      </div>
    </template>
    <template #footer>
      <Button v-if="existing" variant="ghost" icon="trash" class="del" :disabled="busy" @click="remove">{{ tx('common.delete') }}</Button>
      <Button :disabled="busy" @click="open = false">{{ tx('common.cancel') }}</Button>
      <Button variant="primary" :loading="busy" :disabled="!target" @click="save">{{ tx('common.save') }}</Button>
    </template>
  </Dialog>
</template>

<style scoped>
.tg,
.fr {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
}
.tx {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
}
.nm {
  font-size: 12px;
  font-weight: 500;
  color: var(--foreground);
}
.sb,
.fr :deep(.m) {
  font-size: 11px;
  color: var(--muted-foreground);
}
.fr :deep(b) {
  flex: none;
  font-size: 12px;
  font-weight: 500;
}
.min {
  width: 120px;
}
.list {
  height: 252px;
  overflow-y: auto;
}
.it {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  height: 28px;
  padding: 0 8px;
  border-radius: var(--radius-sm);
  text-align: left;
}
.it:hover,
.it:focus-visible {
  background: var(--muted);
}
.it .nm {
  flex: 0 1 auto;
}
.it .sb {
  flex: 1 1 0;
  text-align: right;
}
.none {
  padding: 8px;
  font-size: 11px;
  color: var(--muted-foreground);
}
.del {
  margin-right: auto;
  color: var(--destructive);
}
</style>
