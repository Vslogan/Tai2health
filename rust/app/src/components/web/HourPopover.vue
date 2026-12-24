<script setup lang="ts">
// Hour drill-down: Popover anchored at the click point listing api.siteUsageInHour (top 8). Meters in each site's
// favicon colour (13 §3).
import { computed, ref, watch } from "vue";
import { useRouter } from "vue-router";
import { t, tn } from "../../i18n";
import { api, type SiteUsage } from "../../lib/api";
import { fail } from "../../lib/store";
import { dur } from "../../lib/time";
import { siteMenu } from "../../lib/actions";
import { Avatar, Meter, Popover, Skeleton } from "../ui";
import { avatarName, hourSpan, siteLabel } from "./webUtil";
import { useItemColors } from "./itemColors";
import CatLabel from "../CatLabel.vue";
import { useWindowWidth } from "../apps/useWindowWidth";

const props = defineProps<{ hour: string; x: number; y: number }>();
const open = defineModel<boolean>("open", { default: false });
const emit = defineEmits<{ changed: [] }>();
const router = useRouter();

const rows = ref<SiteUsage[]>([]);
const loading = ref(false);
let seq = 0;

watch(
  () => [open.value, props.hour] as const,
  async ([o, h]) => {
    if (!o || !h) return;
    const s = ++seq;
    loading.value = true;
    rows.value = [];
    try {
      const r = await api.siteUsageInHour(h);
      if (s === seq) rows.value = r;
    } catch (e) {
      if (s === seq) fail(e);
    } finally {
      if (s === seq) loading.value = false;
    }
  },
);

const title = computed(() => (props.hour ? hourSpan(Number(props.hour.slice(11, 13))) : ""));
const top = computed(() => rows.value.slice(0, 8));
const total = computed(() => rows.value.reduce((a, r) => a + r.seconds, 0));
const max = computed(() => Math.max(1, ...top.value.map((r) => r.seconds)));
const colorOf = useItemColors();
// narrow window: the category is only a dot
const ww = useWindowWidth();
const compact = computed(() => ww.value < 1000);

function go(r: SiteUsage) {
  open.value = false;
  router.push(`/site/${r.site.id}`);
}
function menu(e: MouseEvent, r: SiteUsage) {
  siteMenu(e, r.site, router, () => emit("changed"));
}
</script>

<template>
  <div class="anchor" :style="{ left: x + 'px', top: y + 'px' }">
    <Popover v-model:open="open" :width="compact ? 276 : 340" padding="none" placement="bottom" align="center" :offset="6">
      <template #trigger><span class="pt" /></template>
      <div class="hp">
        <div class="hd">
          <span class="t tnum">{{ title }}</span>
          <span v-if="total" class="s tnum">{{ t("apps.swarm.sum", { dur: dur(total) }) }}</span>
        </div>
        <div v-if="loading" class="bd"><Skeleton :height="14" :count="4" /></div>
        <div v-else-if="!top.length" class="none">{{ t("web.hour.none") }}</div>
        <ul v-else class="bd">
          <li v-for="(r, i) in top" :key="r.site.id" @click="go(r)" @contextmenu.prevent="menu($event, r)">
            <Avatar kind="site" :file="r.site.iconFile" :name="avatarName(r.site.domain)" :size="16" />
            <span class="nm truncate" :title="r.site.domain">{{ siteLabel(r.site) }}</span>
            <CatLabel kind="site" :id="r.site.categoryId" :compact="compact" />
            <Meter class="mt" :value="r.seconds" :max="max" :height="3" :color="colorOf(r.site.iconFile, null, i)" />
            <span class="tm tnum">{{ dur(r.seconds, true) }}</span>
          </li>
        </ul>
        <div v-if="rows.length > 8" class="more">{{ tn("web.hour.more", rows.length - 8) }}</div>
      </div>
    </Popover>
  </div>
</template>

<style scoped>
.anchor {
  position: fixed;
  width: 0;
  height: 0;
  z-index: var(--z-popover);
  pointer-events: none;
}
.pt {
  display: block;
  width: 1px;
  height: 1px;
}
.hp {
  pointer-events: auto;
}
.hd {
  display: flex;
  align-items: baseline;
  gap: 8px;
  padding: 8px 10px 6px;
  border-bottom: 1px solid var(--border-soft);
}
.t {
  font-weight: 600;
  font-size: var(--fs-base);
}
.s {
  margin-left: auto;
  font-size: var(--fs-xs);
  color: var(--muted-foreground);
}
.bd {
  list-style: none;
  margin: 0;
  padding: 4px;
}
li {
  display: flex;
  align-items: center;
  gap: 8px;
  height: 26px;
  padding: 0 6px;
  border-radius: var(--radius-sm);
  cursor: pointer;
  font-size: 12px;
}
li:hover {
  background: var(--hover);
}
.nm {
  flex: 1;
}
.mt {
  width: 44px;
  flex: none;
}
.tm {
  width: 46px;
  text-align: right;
  color: var(--muted-foreground);
  flex: none;
}
.none {
  padding: 16px 10px;
  text-align: center;
  font-size: 12px;
  color: var(--muted-foreground);
}
.more {
  padding: 4px 10px 8px;
  font-size: var(--fs-xs);
  color: var(--muted-foreground);
}
</style>
