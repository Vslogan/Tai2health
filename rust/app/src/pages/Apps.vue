<script setup lang="ts">
// 明细 — design 14 (round 4b, approved; §13 merged the old 网站 page in as the list's 网站 tab): the list on the LEFT
// (full height) + 4 chart cards on the right. /web redirects here with ?tab=sites.
//   top bar : "明细 · <period>" in #tb-title (hidden < 1200), PeriodNav 日/周/月/年/自定义 in #tb-period
//   ≥ 1200  : grid "t r a" / "t s s" / "t l l" — list 45 % (53 % ≥ 1800); ridgeline : arcs = 57.5 : 42.5;
//             right rows 33.5 % / 23.5 % / rest
//   < 1200  : grid "t r" / "t l" — list 50 %; two TabbedCards (一天里几点用 | 常一起用的, 从哪天开始用的 | 零碎程序有多少)
// State: period in the URL (p, d | s, e); the list owns tab / q / scope / cat / sort / dir (URL + localStorage);
// the page shares `tab` and the ⋯ 显示后台程序 switch between the list and the charts.
import { computed, ref, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import { t as tx } from "../i18n";
import { dateRange, dateText } from "../i18n/fmt";
import { rangeOf, rangeShort, sameSelQuery, selFromQuery, selToQuery, today, weekStart, ymd, type Period, type Sel } from "../lib/time";
import { loadPrefs, readListState, tabKind, type CatalogTab } from "../lib/catalog";
import { hideTip } from "../lib/charts";
import PeriodNav from "../components/PeriodNav.vue";
import CatalogList from "../components/apps/CatalogList.vue";
import RidgeCard from "../components/apps/RidgeCard.vue";
import CoUseCard from "../components/apps/CoUseCard.vue";
import SwarmCard from "../components/apps/SwarmCard.vue";
import LifelineCard from "../components/apps/LifelineCard.vue";
import TabbedCard from "../components/apps/TabbedCard.vue";
import { useWindowWidth } from "../components/apps/useWindowWidth";

const route = useRoute();
const router = useRouter();
const myPath = route.path;

// ------------------------------------------------------------------ period (URL ?p=&d= · ?p=custom&s=&e=)
const PERIODS: Period[] = ["day", "week", "month", "year", "custom"];
const readQuery = () => selFromQuery(route.query, "p", PERIODS, "day");
const init = readQuery();
const period = ref<Period>(init.period);
const anchor = ref<Date>(init.anchor);
/** custom: last day (inclusive); fixed periods: null */
const endD = ref<Date | null>(init.end);
const sel = computed<Sel>(() => ({ period: period.value, anchor: anchor.value, end: period.value === "custom" ? endD.value : null }));

watch(sel, (s) => {
  if (route.path !== myPath) return;
  const q = selToQuery(s, "p", "day", route.query);
  if (sameSelQuery(q, route.query, "p")) return;
  router.replace({ query: q });
});
watch(
  () => [route.query.p, route.query.d, route.query.s, route.query.e],
  () => {
    if (route.path !== myPath) return;
    const q = readQuery();
    if (q.period !== period.value) period.value = q.period;
    if (ymd(q.anchor) !== ymd(anchor.value)) anchor.value = q.anchor;
    const e = q.end ? ymd(q.end) : null;
    if (e !== (endD.value ? ymd(endD.value) : null)) endD.value = q.end;
  },
);

/** Top-bar title (mock wording): `明细 · 12月14日 周一` · `明细 · 今天 12月16日` · `明细 · 本周` · `明细 · 11月` · `明细 · 2025年`. */
const title = computed(() => {
  const s = sel.value;
  const a = s.anchor;
  const t = today();
  const thisYear = a.getFullYear() === t.getFullYear();
  switch (s.period) {
    case "day":
      return dateText(ymd(a) === ymd(t) ? "date.todayMd" : thisYear ? "date.mdw" : "date.ymdw", a);
    case "week": {
      const r = rangeOf("week", a);
      return ymd(r.start) === ymd(weekStart(t)) ? tx("period.name.thisWeek") : tx("period.weekRange", { range: dateRange(r.start, r.end, "days") });
    }
    case "month":
      return dateText(thisYear ? "date.m" : "date.ym", a);
    case "year":
      return dateText("date.y", a);
    case "custom":
      return rangeShort(rangeOf("custom", a, s.end));
  }
  return "";
});

// ------------------------------------------------------------------ shared list ↔ charts state
// start from what the list will restore (URL / localStorage), so the charts do not first load the other tab
const tab = ref<CatalogTab>(readListState(route.query).tab);
const kind = computed(() => tabKind(tab.value));
const showBg = ref(loadPrefs(tab.value).showHidden);
const listStats = ref<{ total: number; stale: number } | null>(null);
// the charts redraw for another tab / period: drop a tooltip that points at the old drawing
watch([kind, sel], hideTip);

// ------------------------------------------------------------------ layout tier
const ww = useWindowWidth();
const narrow = computed(() => ww.value < 1200);
const wide = computed(() => ww.value >= 1800);
</script>

<template>
  <div class="apps-root">
    <Teleport to="#tb-title" defer>
      <span class="tb-t" :title="tx('apps.title', { period: title })">{{ tx("apps.title", { period: title }) }}</span>
    </Teleport>
    <Teleport to="#tb-period" defer>
      <PeriodNav v-model:period="period" v-model:anchor="anchor" v-model:end="endD" :periods="PERIODS" hotkeys size="sm" />
    </Teleport>

    <div class="ag" :class="{ narrow, wide }">
      <CatalogList v-model:tab="tab" v-model:show-background="showBg" :sel="sel" @stats="listStats = $event" />

      <template v-if="!narrow">
        <div class="cell r"><RidgeCard :kind="kind" :sel="sel" :show-background="showBg" /></div>
        <div class="cell a"><CoUseCard :kind="kind" :sel="sel" :show-background="showBg" /></div>
        <div class="cell s"><SwarmCard :kind="kind" :sel="sel" :show-background="showBg" /></div>
        <div class="cell l">
          <LifelineCard :kind="kind" :sel="sel" :show-background="showBg" :list-total="listStats?.total" :list-stale="listStats?.stale" />
        </div>
      </template>
      <template v-else>
        <div class="cell r">
          <TabbedCard :labels="[tx('apps.ridge.title'), tx('apps.co.title')]" :cell="0">
            <template #a><RidgeCard :kind="kind" :sel="sel" :show-background="showBg" /></template>
            <template #b><CoUseCard :kind="kind" :sel="sel" :show-background="showBg" /></template>
          </TabbedCard>
        </div>
        <div class="cell l">
          <TabbedCard :labels="[tx('apps.life.title'), tx(`apps.swarm.title.${kind}`)]" :cell="1">
            <template #a>
              <LifelineCard :kind="kind" :sel="sel" :show-background="showBg" :list-total="listStats?.total" :list-stale="listStats?.stale" />
            </template>
            <template #b><SwarmCard :kind="kind" :sel="sel" :show-background="showBg" /></template>
          </TabbedCard>
        </div>
      </template>
    </div>
  </div>
</template>

<style scoped>
.apps-root {
  height: 100%;
  min-height: 0;
  background: var(--background);
}
/* page padding 12, gap 8, no page scroll (14 §1) */
.ag {
  max-width: var(--page-max);
  margin: 0 auto;
  height: 100%;
  min-height: 460px;
  box-sizing: border-box;
  padding: 12px;
  display: grid;
  gap: 8px;
  /* list = 45 % of (usable − gap); the rest splits ridgeline : arcs = 57.5 : 42.5 (fr = what is left after the gaps) */
  grid-template-columns: calc((100% - 8px) * 0.45) minmax(0, 57.5fr) minmax(0, 42.5fr);
  grid-template-rows: minmax(0, 33.5fr) minmax(0, 23.5fr) minmax(0, 43fr);
  grid-template-areas:
    "t r a"
    "t s s"
    "t l l";
}
.ag.wide {
  grid-template-columns: calc((100% - 8px) * 0.53) minmax(0, 57.5fr) minmax(0, 42.5fr);
}
.ag.narrow {
  grid-template-columns: calc((100% - 8px) * 0.5) minmax(0, 1fr);
  grid-template-rows: minmax(0, 46fr) minmax(0, 54fr);
  grid-template-areas:
    "t r"
    "t l";
}
.cell {
  min-width: 0;
  min-height: 0;
}
.cell.r { grid-area: r; }
.cell.a { grid-area: a; }
.cell.s { grid-area: s; }
.cell.l { grid-area: l; }

/* ---------------- top bar title ---------------- */
.tb-t {
  font-size: 12px;
  font-weight: 500;
  color: var(--muted-foreground);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
/* < 1200: the breadcrumb collided with the nav capsule, and PeriodNav already shows the date (14 §1.3) */
@media (max-width: 1199px) {
  .tb-t {
    display: none;
  }
}
@media (max-width: 1439px) {
  html:not(:lang(zh)) .tb-t {
    display: none;
  }
}
</style>
