<script setup lang="ts">
// 成员页左上 · 身份 + 事实 (design 16 §8.1, mock cat_rd2/combo gen.py facts_card): category emoji 30 · name (16/600) +
// colour dot · muted "应用分类 · 颜色 #f34971" · 编辑 (CategoryEditor) · ⋯ (设提醒… / 删除分类 / 新建分类); then 8 key/value
// rows of 30 px (sites: 7, no 目录匹配). Period words come from lib/categories catWords (§9).
import { computed } from "vue";
import { t } from "../../i18n";
import { iconUrl, type CatalogKind, type Category } from "../../lib/api";
import { codeSite, codeTitle, nMembers, type AnyCategory, type CatInfo, type CatWords } from "../../lib/categories";
import { categoryTarget, kindLabel, reminderItem } from "../../lib/reminders";
import { openMenu } from "../../lib/ui";
import Icon from "../Icon.vue";
import { Button, IconButton } from "../ui";
import { narrow } from "../appdetail/geo";
import { durBig, durx, ymdText, type MRow } from "./members";

const props = defineProps<{
  kind: CatalogKind;
  info: CatInfo;
  /** The stored category (null = 未分类). */
  cat: AnyCategory | null;
  rows: MRow[];
  words: CatWords;
  /** Seconds of every app / site in the period (the 占比 denominator). */
  allPeriod: number;
}>();
const emit = defineEmits<{ edit: []; remove: []; create: [] }>();

const records = computed(() => props.rows.reduce((s, r) => s + r.ids.length, 0));
/** Websites counted in this app category. */
const sites = computed(() => props.rows.reduce((s, r) => s + (codeSite(r.ids[0]) !== null ? r.ids.length : 0), 0));
/** Other apps with windows counted in it. */
const windows = computed(() => props.rows.reduce((s, r) => s + (codeTitle(r.ids[0]) !== null ? r.ids.length : 0), 0));
const used = computed(() => props.rows.filter((r) => r.period > 0).length);
const period = computed(() => props.rows.reduce((s, r) => s + r.period, 0));
const prev = computed(() => props.rows.reduce((s, r) => s + r.prev, 0));
const total = computed(() => props.rows.reduce((s, r) => s + r.total, 0));
const first = computed(() => props.rows.reduce((m, r) => (r.firstDay && (!m || r.firstDay < m) ? r.firstDay : m), ""));
const top = computed(() => props.rows.find((r) => r.period > 0) ?? null);
const dirMatch = computed(() => (props.kind === "app" && props.cat ? !!(props.cat as Category).isDirectoryMatch : false));

interface Fact { k: string; v: string; b?: boolean; up?: string; m?: string }
const facts = computed<Fact[]>(() => {
  const w = props.words;
  const p = period.value;
  const q = prev.value;
  const within = w.within;
  const out: Fact[] = [
    {
      k: t("members.title"),
      v: sites.value + windows.value
        ? t("members.fact.countSites", { what: nMembers(props.kind, records.value - sites.value - windows.value, sites.value, windows.value), used: used.value, period: within })
        : t("members.fact.count", { n: records.value, used: used.value, period: within }),
    },
    p > 0 ? { k: w.pw, v: durx(p), b: true } : { k: w.pw, v: "", m: t("members.fact.none") },
    q > 0
      ? { k: w.prev, v: durx(q), up: p >= 1.5 * q ? ` · ${t("members.fact.times", { n: (p / q).toFixed(1) })}` : undefined }
      : { k: w.prev, v: "", m: t("members.fact.none") },
    { k: t(`members.fact.share.${props.kind}`, { period: within }), v: props.allPeriod > 0 ? `${Math.round((100 * p) / props.allPeriod)}%` : "—" },
    { k: t("apps.col.ever"), v: total.value > 0 ? durBig(total.value) : "0" },
    { k: t("members.fact.first"), v: ymdText(first.value) },
    { k: t("cats.most", { period: within }), ...(top.value ? { v: `${top.value.short} ${durx(top.value.period)}` } : { v: "", m: "—" }) },
  ];
  if (props.kind === "app" && props.cat) out.push({ k: t("catEdit.folders"), ...(dirMatch.value ? { v: t("members.fact.on") } : { v: "", m: t("members.fact.off") }) });
  return out;
});

const emoji = computed(() => iconUrl(props.info.iconFile));
const colorText = computed(() => (props.cat?.color ? props.cat.color.toLowerCase() : ""));
function more(ev: MouseEvent) {
  openMenu(ev, [
    ...(props.cat ? [reminderItem(categoryTarget(props.kind, props.info))] : []),
    { label: t("catEdit.delete.title"), icon: "trash", danger: true, disabled: !props.cat, run: () => emit("remove") },
    { label: t("catEdit.title.new"), icon: "plus", run: () => emit("create") },
  ]);
}
</script>

<template>
  <section class="fc" :class="{ nar: narrow }">
    <div class="idh">
      <img v-if="emoji" class="emo" :src="emoji" width="30" height="30" alt="" />
      <span v-else class="emo none"><Icon :name="cat ? 'tag' : 'inbox'" :size="16" /></span>
      <div class="idt">
        <div class="idn">
          <span class="truncate" :title="info.name">{{ info.name }}</span>
          <i class="dot" :style="{ background: info.color }" />
        </div>
        <div class="sub truncate">
          {{ kindLabel(kind === "app" ? "category" : "siteCategory") }}<template v-if="colorText"> · {{ t("members.color", { hex: colorText }) }}</template>
          <template v-if="!cat"> · {{ t("members.uncNote") }}</template>
        </div>
      </div>
      <template v-if="cat">
        <Button size="sm" icon="edit" :title="narrow ? t('catEdit.title.edit') : undefined" @click="emit('edit')">{{ narrow ? "" : t("common.edit") }}</Button>
        <IconButton icon="more" size="sm" variant="outline" :title="t('common.more')" @click="more" />
      </template>
    </div>
    <div class="facts">
      <div v-for="f in facts" :key="f.k" class="fr">
        <span class="k">{{ f.k }}</span>
        <span class="v" :title="f.v + (f.up ?? '') + (f.m ?? '')">
          <b v-if="f.b">{{ f.v }}</b><template v-else>{{ f.v }}</template><span v-if="f.up" class="up">{{ f.up }}</span><span v-if="f.m" class="m">{{ f.m }}</span>
        </span>
      </div>
    </div>
  </section>
</template>

<style scoped>
.fc {
  height: 100%;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  background: var(--card);
  color: var(--card-foreground);
  border: 1px solid var(--card-border);
  border-radius: 8px;
  box-shadow: var(--shadow-card);
}
.idh {
  flex: none;
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 14px 14px 10px;
  min-width: 0;
}
.emo {
  flex: none;
  width: 30px;
  height: 30px;
  display: block;
}
.emo.none {
  display: grid;
  place-items: center;
  border-radius: 50%;
  border: 1.3px dashed var(--muted-foreground);
  color: var(--muted-foreground);
}
.idt {
  flex: 1;
  min-width: 0;
}
.idn {
  font-size: 16px;
  font-weight: 600;
  line-height: 21px;
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  white-space: nowrap;
}
.dot {
  flex: none;
  width: 11px;
  height: 11px;
  border-radius: 50%;
}
.sub {
  font-size: 11px;
  line-height: 15px;
  color: var(--muted-foreground);
  font-variant-numeric: tabular-nums;
}
.facts {
  flex: 1;
  min-height: 0;
  padding: 2px 14px 6px;
  overflow: hidden;
}
.fr {
  height: 30px;
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 10px;
  font-size: 12px;
  white-space: nowrap;
  border-bottom: 1px solid var(--border-soft);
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
.fr .v b {
  font-weight: 600;
}
.fr .up {
  color: var(--primary-text);
  font-size: 11px;
}
.fr .m {
  color: var(--muted-foreground);
}
</style>
