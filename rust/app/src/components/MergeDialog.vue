<script setup lang="ts">
// 合并到其他应用 (#440): pick the app that stays, see what comes out, merge. Mounted in App.vue while lib/mergeApps.ts
// `mergeReq` is set. Both apps often have the same name: the process name and the days it was used tell them apart.
import { computed, nextTick, onMounted, ref, shallowRef } from "vue";
import { useRoute, useRouter } from "vue-router";
import { t as tx, tn } from "../i18n";
import { displayName } from "../lib/actions";
import { api, type App, type AppMerge } from "../lib/api";
import { catalogRange, loadCatalog, normText, type CatalogItem } from "../lib/catalog";
import { mergeReq, sameNamed } from "../lib/mergeApps";
import { categoryOf, fail, toast } from "../lib/store";
import { dur, parseYmd, rangeShort, today } from "../lib/time";
import AppIcon from "./AppIcon.vue";
import Icon from "./Icon.vue";
import { Button, Dialog, SearchInput } from "./ui";

interface Row {
  app: App;
  name: string;
  /** Process name · first and last day. */
  sub: string;
  total: number;
  text: string;
}
const route = useRoute();
const router = useRouter();
const source = mergeReq.value!;
const open = ref(true);
const busy = ref(false);

function row(app: App, it?: CatalogItem): Row {
  const name = displayName(app);
  const days = it?.firstDay ? rangeShort({ start: parseYmd(it.firstDay), end: parseYmd(it.lastDay) }) : "";
  return { app, name, sub: [app.name, days].filter(Boolean).join(" · "), total: it?.total ?? 0, text: normText(`${name} ${app.name}`) };
}

// ------------------------------------------------------------------ picker
const MAX_ROWS = 50;
const q = ref("");
const rows = shallowRef<Row[]>([]);
const from = shallowRef(row(source));
const loading = ref(true);
const search = ref<InstanceType<typeof SearchInput>>();
const found = computed(() => {
  const k = normText(q.value);
  return k ? rows.value.filter((r) => r.text.includes(k)) : rows.value;
});
const shown = computed(() => found.value.slice(0, MAX_ROWS));
onMounted(async () => {
  try {
    const all = (await loadCatalog("app", catalogRange({ period: "day", anchor: today(), end: null }))).filter((x) => x.app);
    const own = all.find((x) => x.id === source.id);
    if (own) from.value = row(own.app!, own);
    const near = sameNamed(source);
    rows.value = all
      .filter((x) => x.id !== source.id && !x.ignored)
      .sort((a, b) => Number(near(b.app!)) - Number(near(a.app!)) || b.total - a.total)
      .map((x) => row(x.app!, x));
  } catch (e) {
    fail(e);
  } finally {
    loading.value = false;
  }
});

// ------------------------------------------------------------------ preview
const target = shallowRef<Row | null>(null);
const preview = shallowRef<AppMerge | null>(null);
const cut = computed(() => (preview.value ? preview.value.source + preview.value.target - preview.value.total : 0));
const box = ref<HTMLElement>();
async function pick(r: Row | undefined) {
  if (!r) return;
  target.value = r;
  preview.value = null;
  // Not to 合并: an Enter still held down would merge at once.
  void nextTick(() => box.value?.focus());
  try {
    const p = await api.appMergePreview(source.id, r.app.id);
    if (target.value === r) preview.value = p;
  } catch (e) {
    if (target.value !== r) return;
    fail(e);
    other();
  }
}
function other() {
  target.value = null;
  void nextTick(() => search.value?.focus());
}

// ------------------------------------------------------------------ merge
async function merge() {
  const to = target.value;
  if (!to || !preview.value || busy.value) return;
  busy.value = true;
  try {
    await api.mergeApp(source.id, to.app.id);
    toast(tx("toast.merged", { name: to.name }));
    // The page of the app that is gone. Not `push`: Back would end there.
    if (route.path === `/app/${source.id}`) void router.replace({ path: `/app/${to.app.id}`, query: route.query });
    open.value = false;
  } catch (e) {
    fail(e);
  } finally {
    busy.value = false;
  }
}
function onClosed() {
  // let the leave transition play before App.vue unmounts us
  setTimeout(() => (mergeReq.value = null), 140);
}
</script>

<template>
  <Dialog v-model:open="open" :title="tx('merge.title')" :width="360" :busy="busy" @close="onClosed">
    <div class="ap">
      <AppIcon :file="from.app.iconFile" :name="from.name" :size="22" />
      <div class="tx">
        <span class="nm truncate" :title="from.name">{{ from.name }}</span>
        <span class="sb truncate" :title="from.sub">{{ from.sub }}</span>
      </div>
      <span v-if="!loading" class="tt">{{ dur(preview?.source ?? from.total) }}</span>
    </div>
    <template v-if="target">
      <Icon class="ar" name="arrow-down" :size="13" />
      <div ref="box" class="pv" tabindex="-1">
        <div class="ap">
          <AppIcon :file="preview?.iconFile || target.app.iconFile" :name="target.name" :size="22" />
          <div class="tx">
            <span class="nm truncate" :title="target.name">{{ target.name }}</span>
            <span class="sb truncate" :title="target.sub">{{ target.sub }}</span>
          </div>
          <Button size="sm" variant="ghost" :disabled="busy" @click="other">{{ tx("remind.change") }}</Button>
          <span class="tt">{{ dur(preview?.target ?? target.total) }}</span>
        </div>
        <dl class="kv">
          <dt>{{ tx("merge.total") }}</dt>
          <dd>{{ preview ? dur(preview.total) : "…" }}</dd>
          <dt>{{ tx("common.category") }}</dt>
          <dd class="truncate">{{ preview ? categoryOf(preview.categoryId).name : "…" }}</dd>
        </dl>
        <p v-if="preview && preview.titles > 0">{{ tn("merge.titles", preview.titles) }}</p>
        <p v-if="cut > 0">{{ tx("merge.cut", { dur: dur(cut) }) }}</p>
        <p>{{ tx("merge.note") }}</p>
        <p>{{ tx("merge.back") }}</p>
      </div>
    </template>
    <template v-else>
      <SearchInput ref="search" v-model="q" width="100%" :placeholder="tx('remind.search')" @enter="pick(found[0])" />
      <div class="list">
        <button v-for="r in shown" :key="r.app.id" type="button" class="ap it" @click="pick(r)">
          <AppIcon :file="r.app.iconFile" :name="r.name" :size="22" />
          <span class="tx">
            <span class="nm truncate" :title="r.name">{{ r.name }}</span>
            <span class="sb truncate" :title="r.sub">{{ r.sub }}</span>
          </span>
          <span class="tt">{{ dur(r.total) }}</span>
        </button>
        <div v-if="!shown.length" class="none">{{ tx(loading ? "common.loading" : q.trim() ? "common.noMatch" : "remind.noChoice") }}</div>
        <div v-else-if="found.length > MAX_ROWS" class="none">{{ tx("remind.more", { n: found.length - MAX_ROWS }) }}</div>
      </div>
    </template>
    <template #footer>
      <Button :disabled="busy" @click="open = false">{{ tx("common.cancel") }}</Button>
      <Button v-if="target" variant="primary" :loading="busy" :disabled="!preview" @click="merge">{{ tx("merge.button") }}</Button>
    </template>
  </Dialog>
</template>

<style scoped>
.ap {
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
.none,
.pv p,
.kv dt {
  font-size: 11px;
  color: var(--muted-foreground);
}
.tt {
  flex: none;
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}
.list {
  height: 252px;
  overflow-y: auto;
}
.it {
  width: 100%;
  height: 40px;
  padding: 0 8px;
  border-radius: var(--radius-sm);
  text-align: left;
}
.it:hover,
.it:focus-visible {
  background: var(--muted);
}
.none {
  padding: 8px;
}
.ar {
  margin-left: 4px;
  color: var(--muted-foreground);
}
.pv {
  display: flex;
  flex-direction: column;
  gap: 8px;
  outline: none;
}
.kv {
  display: grid;
  grid-template-columns: auto 1fr;
  gap: 6px 12px;
  margin: 4px 0;
  padding-top: 12px;
  border-top: 1px solid var(--border);
  font-size: 12px;
}
.kv dd {
  margin: 0;
  text-align: right;
  font-variant-numeric: tabular-nums;
}
</style>
