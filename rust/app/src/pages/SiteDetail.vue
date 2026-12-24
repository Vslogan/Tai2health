<script setup lang="ts">
// 网站详情 — round-2 design A (owner pick 2026-12-19, mock tai_tools/detail_rd2/vA_site.png) with the top-left card
// replaced by vB's 新网页还是回头看. One screen, no page scroll, one backend call (api.siteDetail, tai-core detail.rs).
//   left column : identity + 全部记录 facts (SiteIdentity) · 同时在看的网站 (CoSites)
//   right grid  : t 「12/13 看了 2h 15m」+ 新网页还是回头看 (NewOldCard)  | c 几点在看 (GanttCard)
//                 p 看了哪些页面 (PagesCard, two rows tall)                | w 每个网页一共看了多久 (UrlFlowCard)
//                                                                         | h 每年累计 (YearLinesCard)
// Top bar: "‹ 明细 / <name> · <period>" in #tb-title (back = history back when we came from /apps, else
// /apps?tab=sites with the period — never to another site or the overview),
// PeriodNav 日/周/月/年/自定义 in #tb-period. Colour = the favicon's colour (lib/iconColor), black/white favicons →
// --chart-ink, else the category colour, else --web.
// Opened without ?d= on a period the site was not visited in: jumps once to the last visited day / week / month /
// year and says so in the t card's footer (「已跳到最近看过的一天 · 回到今天」).
import { computed, ref, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import { t } from "../i18n";
import { api, type IgnoreState, type SiteDetail, type WebSite } from "../lib/api";
import { fail, state, webCategoryOf } from "../lib/store";
import { parseYmd, rangeOf, selFromQuery, selToQuery, today, ymd, type Period, type Sel } from "../lib/time";
import { detailArgs, md, periodShort, periodWithin, windowWord } from "../lib/detail";
import { normalizeColor } from "../lib/charts";
import { useIconColor } from "../lib/iconColor";
import { siteName } from "../lib/actions";
import PeriodNav from "../components/PeriodNav.vue";
import { Button, EmptyState, IconButton, Skeleton } from "../components/ui";
import SiteIdentity from "../components/sitedetail/SiteIdentity.vue";
import CoSites from "../components/sitedetail/CoSites.vue";
import NewOldCard from "../components/sitedetail/NewOldCard.vue";
import GanttCard from "../components/sitedetail/GanttCard.vue";
import PagesCard from "../components/sitedetail/PagesCard.vue";
import UrlFlowCard from "../components/sitedetail/UrlFlowCard.vue";
import YearLinesCard from "../components/sitedetail/YearLinesCard.vue";
import { siteFactRows } from "../components/sitedetail/facts";
import { narrow } from "../components/appdetail/geo";

const route = useRoute();
const router = useRouter();
const myPath = route.path;
const id = Number(route.params.id);

// ------------------------------------------------------------------ period (?p=&d= · ?p=custom&s=&e=; default 周 like the list's links)
const PERIODS: Period[] = ["day", "week", "month", "year", "custom"];
const readSel = () => selFromQuery(route.query, "p", PERIODS, "week");
const init = readSel();
const period = ref<Period>(init.period);
const anchor = ref<Date>(init.anchor);
const end = ref<Date | null>(init.end);
const sel = computed<Sel>(() => ({ period: period.value, anchor: anchor.value, end: period.value === "custom" ? end.value : null }));
/** opened without an explicit date: may jump once to the last visited period */
let mayJump = typeof route.query.d !== "string" && init.period !== "custom";

watch(sel, (s) => {
  if (route.path !== myPath) return;
  const q = selToQuery(s, "p", "week", route.query);
  q.p = s.period;
  if (s.period !== "custom") q.d = ymd(s.anchor);
  if (["p", "d", "s", "e"].every((k) => q[k] === route.query[k])) return;
  router.replace({ query: q });
});
watch(
  () => [route.query.p, route.query.d, route.query.s, route.query.e],
  () => {
    if (route.path !== myPath) return;
    const q = readSel();
    if (q.period !== period.value) period.value = q.period;
    if (ymd(q.anchor) !== ymd(anchor.value)) anchor.value = q.anchor;
    if ((q.end ? ymd(q.end) : "") !== (end.value ? ymd(end.value) : "")) end.value = q.end;
  },
);

// ------------------------------------------------------------------ data
const site = ref<WebSite | null | undefined>(undefined); // undefined = loading, null = not found
const ig = ref<IgnoreState | null>(null);
const d = ref<SiteDetail | null>(null);
const busy = ref(false);
const loadErr = ref(false);

async function loadSite() {
  const s = await api.site(id);
  site.value = s;
  ig.value = s ? await api.urlIgnoreState(s.domain).catch(() => null) : null;
}

let seq = 0;
async function load(silent = false) {
  if (site.value === null) return;
  const my = ++seq;
  const args = detailArgs(sel.value);
  let dimT: ReturnType<typeof setTimeout> | undefined;
  if (!silent && d.value) dimT = setTimeout(() => my === seq && (busy.value = true), 150);
  try {
    const r = await api.siteDetail(id, args);
    if (my !== seq) return;
    if (mayJump && r.period.total <= 0 && r.facts.last) {
      mayJump = false;
      const last = parseYmd(r.facts.last.slice(0, 10));
      if (rangeOf(sel.value.period, sel.value.anchor).start > last) {
        jumped.value = true;
        anchor.value = last; // reloads through the sel watcher
        return;
      }
    }
    mayJump = false;
    d.value = r;
    loadErr.value = false;
  } catch (e) {
    if (my !== seq) return;
    if (site.value !== null) fail(e);
    if (!d.value) loadErr.value = true;
  } finally {
    clearTimeout(dimT);
    if (my === seq) busy.value = false;
  }
}
async function all() {
  await loadSite().catch(fail);
  await load();
}
all();
watch(sel, () => {
  if (jumped.value && !jumpedAnchor) jumpedAnchor = ymd(anchor.value);
  else if (jumpedAnchor && ymd(anchor.value) !== jumpedAnchor) jumped.value = false;
  load();
});
watch(
  () => state.tick,
  () => {
    loadSite().catch(fail);
    if (d.value?.period.live) load(true);
  },
);
watch(
  () => state.config?.Behavior,
  () => {
    if (site.value) api.urlIgnoreState(site.value.domain).then((v) => (ig.value = v), fail);
  },
  { deep: true },
);

// ------------------------------------------------------------------ the auto jump notice (t card footer)
const jumped = ref(false);
let jumpedAnchor = "";
const jump = computed(() => {
  if (!jumped.value || !d.value) return null;
  const webEnd = d.value.dataEnd.slice(0, 10);
  const stop = webEnd && webEnd < ymd(today()) ? `${t("detail.webEnd", { date: md(webEnd) })} · ` : "";
  return { text: stop + t(`detail.jumped.${period.value}.site`), back: t(`period.back.${period.value === "custom" ? "day" : period.value}`) };
});
function backToToday() {
  jumped.value = false;
  jumpedAnchor = "";
  anchor.value = today();
}

// ------------------------------------------------------------------ derived
const name = computed(() => (site.value ? siteName(site.value) : site.value === null ? t("detail.notFound") : "…"));
const ps = computed(() => periodShort(sel.value));
const within = computed(() => periodWithin(sel.value));
const catFallback = computed(() => {
  const cid = site.value?.categoryId ?? 0;
  const c = cid ? webCategoryOf(cid).color : "";
  return /^#[0-9a-f]{6}$/i.test(c) ? normalizeColor(c) : "var(--web)";
});
const color = useIconColor(computed(() => site.value?.iconFile ?? null), catFallback);
const facts = computed(() => (d.value ? siteFactRows(d.value, narrow.value) : []));
const domainLine = computed(() => (d.value?.grouped && d.value.members.length > 1 ? d.value.domain : site.value?.domain ?? ""));
/** Every website the page counts. */
const group = computed(() => [...new Set([id, ...(d.value?.grouped ? d.value.members.map((m) => m.id) : [])])]);
const navQuery = computed(() => selToQuery(sel.value, "p", "week"));
const coWin = computed(() => {
  const x = d.value;
  if (!x) return "";
  const r = rangeOf(sel.value.period, sel.value.anchor, sel.value.end);
  if (x.co.from === ymd(r.start) && x.co.to === x.period.pend) return ps.value;
  return windowWord(x.co.from, x.co.to, x.facts.first.slice(0, 10));
});
/** co card height cap: few partners → the identity card gets the room (mock vA LH1 rule) */
const coMax = computed(() => 44 + 24 + 8 + Math.max(3, d.value?.co.rows.length ?? 3) * 28);

function back() {
  const prev = String(window.history.state?.back ?? "");
  if (prev.startsWith("/apps")) router.back();
  else router.push({ path: "/apps", query: { ...selToQuery(sel.value, "p", "day"), tab: "sites" } });
}
function pickDay(day: string) {
  period.value = "day";
  anchor.value = parseYmd(day);
  end.value = null;
}
function pickMonth(ymKey: string) {
  const a = parseYmd(`${ymKey}-01`);
  if (a > today()) return;
  period.value = "month";
  anchor.value = a;
  end.value = null;
}
function afterChange() {
  loadSite().catch(fail);
  load(true);
}
</script>

<template>
  <div class="sdp" :style="{ '--sd-c': color }">
    <Teleport to="#tb-title" defer>
      <span class="tb-crumb">
        <IconButton icon="left" size="sm" :title="t('detail.back')" @click="back" />
        <button v-if="!narrow" type="button" class="crumb" @click="back">{{ t("nav.apps") }}</button>
        <span v-if="!narrow" class="crumb-sep">/</span>
        <span class="tb-nm truncate" :title="name">{{ name }}</span>
        <span v-if="site && !narrow" class="tb-p">· {{ ps }}</span>
      </span>
    </Teleport>
    <Teleport to="#tb-period" defer>
      <PeriodNav v-if="site !== null" v-model:period="period" v-model:anchor="anchor" v-model:end="end" :periods="PERIODS" size="sm" hotkeys />
    </Teleport>

    <EmptyState v-if="site === null" class="nf" icon="globe" :title="t('detail.missing.site')" :description="t('detail.missing.siteNote')">
      <template #action><Button size="sm" icon="left" @click="router.push({ path: '/apps', query: { tab: 'sites' } })">{{ t("detail.back") }}</Button></template>
    </EmptyState>

    <div v-else-if="loadErr && !d" class="nf">
      <EmptyState icon="alert" :title="t('common.loadFailed')" size="sm">
        <template #action><Button size="sm" icon="refresh" @click="all()">{{ t("common.retry") }}</Button></template>
      </EmptyState>
    </div>

    <div v-else class="sdg">
      <div class="lc">
        <SiteIdentity
          class="idc"
          :site="site ?? null"
          :ig="ig"
          :rows="facts"
          :domain="domainLine"
          :group="group"
          :sel="sel"
          :loading="!d"
          @changed="afterChange"
          @cleared="all()"
        />
        <CoSites v-if="d" class="cop" :style="{ height: coMax + 'px' }" :co="d.co" :sites="d.sites" :win="coWin" :query="navQuery" :busy="busy" />
        <div v-else class="cop sk"><Skeleton :height="14" :width="120" /><Skeleton v-for="i in 6" :key="i" :height="12" /></div>
      </div>
      <template v-if="d">
        <NewOldCard class="a-t" :d="d" :sel="sel" :color="color" :busy="busy" :jump="jump" @month="pickMonth" @back="backToToday" />
        <GanttCard class="a-c" :g="d.gantt" :sel="sel" :color="color" :live="d.period.live" :pend="d.period.pend" :busy="busy" @day="pickDay" />
        <PagesCard
          class="a-p"
          :pages="d.pages"
          :pages-all="d.pagesAll"
          :sections="d.sections"
          :sections-all="d.sectionsAll"
          :url-count="d.urlCount"
          :ps="within"
          :sel="sel"
          :busy="busy"
        />
        <UrlFlowCard class="a-w" :u="d.urlBins" :ps="within" :color="color" :busy="busy" />
        <YearLinesCard class="a-h" :day0="d.day0" :daily="d.daily" :stops="d.stops" :facts="d.facts" :sel="sel" :color="color" :busy="busy" />
      </template>
      <template v-else>
        <div v-for="a in ['a-t', 'a-c', 'a-p', 'a-w', 'a-h']" :key="a" class="sk" :class="a">
          <Skeleton :height="14" :width="160" />
          <Skeleton :height="11" :width="260" />
          <Skeleton class="grow" :radius="6" />
        </div>
      </template>
    </div>
  </div>
</template>

<style scoped>
.tb-crumb {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  min-width: 0;
  font-size: 12px;
}
.crumb {
  color: var(--muted-foreground);
  white-space: nowrap;
  border-radius: var(--radius-sm);
  padding: 1px 3px;
}
.crumb:hover {
  color: var(--foreground);
  background: var(--muted);
}
.crumb-sep {
  color: var(--subtle-foreground);
}
.tb-nm {
  max-width: 220px;
  font-weight: 600;
  color: var(--foreground);
}
.tb-p {
  color: var(--muted-foreground);
  white-space: nowrap;
}
@media (max-width: 1439px) {
  html:not(:lang(zh)) .tb-p,
  html:not(:lang(zh)) .crumb,
  html:not(:lang(zh)) .crumb-sep {
    display: none;
  }
}
.nf {
  margin-top: 60px;
}

/* colours the mocks use beyond the shadcn tokens */
.sdp {
  --sd-up: var(--skin-cmp-up, #c2410c);
  --sd-bar-q: var(--skin-bar-q, #d4d4d8);
  --sd-zone: var(--skin-zone, #f6f6f7);
  height: 100%;
  min-height: 0;
  background: var(--background);
}
html.dark .sdp {
  --sd-up: var(--skin-cmp-up, #fb923c);
  --sd-bar-q: var(--skin-bar-q, #52525b);
  --sd-zone: var(--skin-zone, #121214);
}

/* one screen: padding 12, gap 8; left column 296 (252 < 1200, 340 >= 1800); right A : B = 56 : 44 (mock vA) */
.sdg {
  height: 100%;
  min-height: 560px;
  box-sizing: border-box;
  padding: 12px;
  display: grid;
  gap: 8px;
  grid-template-columns: 296px minmax(0, 56fr) minmax(0, 44fr);
  grid-template-rows: minmax(0, 34fr) minmax(0, 31fr) minmax(0, 35fr);
  grid-template-areas:
    "l t c"
    "l p w"
    "l p h";
}
@media (min-width: 1800px) {
  .sdg {
    grid-template-columns: 340px minmax(0, 56fr) minmax(0, 44fr);
  }
}
@media (max-width: 1199px) {
  .sdg {
    grid-template-columns: 252px minmax(0, 56fr) minmax(0, 44fr);
  }
}
.lc {
  grid-area: l;
  min-height: 0;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
/* co-use asks for its rows (>= 3); the identity card takes the rest and is the one that shrinks (mock vA LH1 rule) */
.idc {
  flex: 1 1 auto;
  min-height: 0;
}
.cop {
  flex: 0 1000 auto;
  min-height: 150px;
}
.a-t { grid-area: t; }
.a-c { grid-area: c; }
.a-p { grid-area: p; }
.a-w { grid-area: w; }
.a-h { grid-area: h; }
.sk {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 12px;
  background: var(--card);
  border: 1px solid var(--card-border);
  border-radius: 8px;
  min-height: 0;
  overflow: hidden;
}
.sk .grow {
  flex: 1;
  height: auto !important;
}
</style>
