<script setup lang="ts">
// 同时在看的网站 (mock vA partners): one row per site group that was open in the same clock hours — favicon, name,
// a meter (share of this site's hours, scaled to the top row, the site's icon colour), a thin 平时 tick (the share in
// the 90 days before), "N 时" and the multiplier vs 平时 (×1.4 / 新). Row count follows the card height (no scroll);
// click = that site's detail page (same period).
import { computed } from "vue";
import { t, tn } from "../../i18n";
import { useRouter } from "vue-router";
import type { CoList, WebSite } from "../../lib/api";
import { siteName } from "../../lib/actions";
import { esc, showTip, hideTip, tip, tipIconTitle, tipRow } from "../../lib/charts";
import { coMultiplier, coText } from "../../lib/detail";
import { itemColor } from "../../lib/iconColor";
import { webCategoryOf } from "../../lib/store";
import AppIcon from "../AppIcon.vue";
import DCard from "./DCard.vue";
import { tw } from "./draw";

const props = defineProps<{
  co: CoList;
  sites: WebSite[];
  /** the window in words: 近 90 天 / 12/13 / 本周 … */
  win: string;
  /** route query to carry to the partner's page */
  query: Record<string, string>;
  busy?: boolean;
}>();
/** minutes an hour counts from */
const MIN = 3;
const router = useRouter();

const rows = computed(() => {
  const n = Math.max(1, props.co.hours);
  const top = Math.max(0.01, ...props.co.rows.map((r) => r.hours / n));
  return props.co.rows
    .map((r, i) => {
      const s = props.sites.find((x) => x.id === r.id);
      if (!s) return null;
      const p = r.hours / n;
      return {
        id: r.id,
        site: s,
        name: siteName(s),
        p,
        hours: r.hours,
        base: r.base,
        bar: Math.max(2, (100 * p) / top),
        tick: r.base != null ? Math.min(100, (100 * r.base) / top) : null,
        mult: coMultiplier(p, r.base),
        color: itemColor(s.iconFile, webCategoryOf(s.categoryId).color, i, siteName(s)),
      };
    })
    .filter((r): r is NonNullable<typeof r> => !!r);
});
const desc = computed(() => (props.co.light ? t("detail.co.desc.light", { period: props.win }) : t("detail.co.desc.site", { period: props.win, m: MIN })));
const foot = computed(() => {
  const r = rows.value[0];
  return esc(r ? tn("detail.co.foot.of", props.co.hours, { p: Math.round(100 * r.p), name: r.name }) : tn("detail.co.foot.none", props.co.hours));
});

function fit(h: number) {
  const base = 26;
  const n = Math.max(1, Math.floor((h - 2) / base));
  const shown = rows.value.slice(0, n);
  const rh = shown.length >= 3 ? Math.min(32, (h - 4) / shown.length) : base;
  return { shown, rh };
}
const nameW = (w: number, list: { name: string }[]) => Math.min(140, w - 16 - 38 - 30 - 4 * 6 - 50, Math.max(40, ...list.map((r) => tw(r.name, 12))) + 4);

function hover(e: MouseEvent, r: (typeof rows.value)[number]) {
  showTip(
    e,
    tip(
      tipIconTitle(r.name, r.site.iconFile ?? "", "site"),
      tipRow(null, t("detail.co.hours.site"), t("detail.co.nh", { n: r.hours }), { strong: true }),
      tipRow(null, t("detail.co.ofIts"), `${Math.round(100 * r.p)}%`),
      r.base != null ? tipRow(null, t("detail.co.usual90"), `${Math.round(100 * r.base)}%`, { muted: true }) : null,
    ),
  );
}
function go(id: number) {
  hideTip();
  router.push({ path: `/site/${id}`, query: props.query });
}
</script>

<template>
  <DCard :title="t('detail.co.title.site')" :desc="desc" :foot="foot" :busy="busy">
    <template #default="{ w, h }">
      <div v-if="!rows.length" class="dc-empty">{{ t("detail.co.none.site") }}</div>
      <div v-else class="prs">
        <div
          v-for="r in fit(h).shown"
          :key="r.id"
          class="pr"
          :style="{ height: fit(h).rh + 'px', gridTemplateColumns: `16px ${nameW(w, fit(h).shown)}px minmax(0,1fr) 38px 30px` }"
          @mousemove="hover($event, r)"
          @mouseleave="hideTip"
          @click="go(r.id)"
        >
          <AppIcon :file="r.site.iconFile" :name="r.name" :size="16" />
          <span class="pn">{{ r.name }}</span>
          <span class="pb">
            <i :style="{ width: r.bar + '%', background: r.color }" />
            <b v-if="r.tick != null" class="tk" :style="{ left: r.tick + '%' }" />
          </span>
          <span class="pv"><b>{{ r.hours }}</b><span class="m"> {{ t("detail.co.h") }}</span></span>
          <span v-if="r.mult" class="mx" :class="{ up: r.mult === 'new' || r.mult === '×10+' || Number(r.mult.slice(1)) >= 1.5 }">{{ coText(r.mult) }}</span>
          <span v-else />
        </div>
      </div>
    </template>
  </DCard>
</template>

<style scoped>
.prs {
  display: flex;
  flex-direction: column;
  padding-top: 2px;
}
.pr {
  display: grid;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  cursor: pointer;
  border-radius: 4px;
  margin: 0 -4px;
  padding: 0 4px;
}
.pr:hover {
  background: var(--hover);
}
.pn {
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.pb {
  position: relative;
  height: 6px;
  border-radius: 3px;
  background: var(--muted);
}
.pb i {
  display: block;
  height: 100%;
  border-radius: 3px;
  opacity: 0.85;
}
.pb .tk {
  position: absolute;
  top: -3px;
  width: 1.5px;
  height: 12px;
  margin-left: -0.75px;
  background: var(--foreground);
  opacity: 0.55;
  border-radius: 1px;
}
.pv {
  text-align: right;
  white-space: nowrap;
  font-variant-numeric: tabular-nums;
}
.pv b {
  font-weight: 600;
}
.pv .m {
  font-size: 10.5px;
  color: var(--muted-foreground);
}
.mx {
  font-size: 10.5px;
  color: var(--muted-foreground);
  text-align: right;
  font-variant-numeric: tabular-nums;
}
.mx.up {
  color: var(--sd-up);
}
</style>
