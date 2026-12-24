<script setup lang="ts">
// 应用详情 — round-2 design A (owner pick 2026-12-19, mock tai_tools/detail_rd2/vA_app*.png) + a 热力图 card.
//   one screen, no page scroll:
//   left  (296 px; 252 < 1200; 340 ≥ 1800): IdentityCard (icon · name · path · 改分类 / 文件夹 / 忽略 / ⋯ · 全部记录)
//                                          over CoCard (常和它一起用的)
//   right grid, rows 34.5 % / 37.5 % / rest, top two rows split 55 : 45:
//     usual   "t f" / "c i" / bottom:  t TrendCard · f RunsCard · c SpansCard · i InsideCard (browsers) | ShareCard
//     light   "t f" / "c c" / bottom:  f GapsCard · c DotsCard          (少用应用: < 10 min a week lately)
//     An app with window titles has a switch on ShareCard / DotsCard: WindowsCard 用过哪些窗口 takes that place.
//     bottom row = HeatCard 热力图 (58 %) + YearLinesCard 每年累计 (42 %)
//   Top bar: "‹ 明细 / <name> · <period>" in #tb-title, PeriodNav 日/周/月/年/自定义 in #tb-period.
//   Data: api.appDetail(id, detailArgs(sel)) and api.appWindows per period (lib/detail.ts); colour = the app's icon colour.
import { computed, ref, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import { t } from "../i18n";
import { api, type AppDetail, type AppWindows, type IgnoreState } from "../lib/api";
import { displayName } from "../lib/actions";
import { appCats, colorForCategory } from "../lib/charts";
import { detailArgs, periodShort, periodWithin } from "../lib/detail";
import { useIconColor } from "../lib/iconColor";
import { fail, state } from "../lib/store";
import { isLiveRange, parseYmd, rangeOf, selFromQuery, selToQuery, today, ymd, type Period, type Sel } from "../lib/time";
import PeriodNav from "../components/PeriodNav.vue";
import { Button, EmptyState, IconButton, Segmented, Skeleton } from "../components/ui";
import { useSize } from "../components/overview/useSize";
import IdentityCard from "../components/appdetail/IdentityCard.vue";
import CoCard from "../components/appdetail/CoCard.vue";
import TrendCard from "../components/appdetail/TrendCard.vue";
import RunsCard from "../components/appdetail/RunsCard.vue";
import SpansCard from "../components/appdetail/SpansCard.vue";
import InsideCard from "../components/appdetail/InsideCard.vue";
import ShareCard from "../components/appdetail/ShareCard.vue";
import GapsCard from "../components/appdetail/GapsCard.vue";
import DotsCard from "../components/appdetail/DotsCard.vue";
import HeatCard from "../components/appdetail/HeatCard.vue";
import WindowsCard from "../components/appdetail/WindowsCard.vue";
import YearLinesCard from "../components/appdetail/YearLinesCard.vue";
import { identityFacts } from "../components/appdetail/facts";
import { narrow, wide, type Drill } from "../components/appdetail/geo";

const route = useRoute();
const router = useRouter();
const id = Number(route.params.id);
const myPath = route.path;

// ------------------------------------------------------------------ period (URL ?p=&d= · ?p=custom&s=&e=; default 周)
const PERIODS: Period[] = ["day", "week", "month", "year", "custom"];
const readSel = () => selFromQuery(route.query, "p", PERIODS, "week");
const init = readSel();
const period = ref<Period>(init.period);
const anchor = ref<Date>(init.anchor);
const end = ref<Date | null>(init.end);
const sel = computed<Sel>(() => ({ period: period.value, anchor: anchor.value, end: period.value === "custom" ? end.value : null }));
/** Opened without a pinned date: the page may move once to the latest period the app was used in. */
let autoAnchor = !/^\d{4}-\d{2}-\d{2}$/.test(String(route.query.d ?? "")) && init.period !== "custom";
/** the period the page was opened with, after it moved to the last used one */
const jumped = ref<Sel | null>(null);
/** set while the page moves itself to the last used period, so that move keeps the note */
let jumping = false;

watch(sel, (s) => {
  if (route.path !== myPath) return;
  const q = selToQuery(s, "p", "week", route.query);
  if (["p", "d", "s", "e"].every((k) => route.query[k] === q[k])) return;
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
const live = computed(() => isLiveRange(rangeOf(sel.value.period, sel.value.anchor, sel.value.end)));

// ------------------------------------------------------------------ data
const d = ref<AppDetail | null>(null);
const win = ref<AppWindows | null>(null);
const notFound = ref(false);
const busy = ref(false);
const ig = ref<IgnoreState | null>(null);
let seq = 0;
let lastLoad = 0;

async function load(silent = false) {
  const my = ++seq;
  const t = silent ? undefined : setTimeout(() => my === seq && (busy.value = true), 150);
  try {
    const q = detailArgs(sel.value);
    const [r, w] = await Promise.all([api.appDetail(id, q), api.appWindows(id, q.start, q.end).catch(() => null)]);
    if (my !== seq) return;
    lastLoad = Date.now();
    // unused in the opened period (e.g. not this week): show the latest period it was used in, once
    if (autoAnchor) {
      autoAnchor = false;
      const last = r.facts.last ? r.facts.last.slice(0, 10) : "";
      const rg = rangeOf(sel.value.period, sel.value.anchor, sel.value.end);
      if (last && parseYmd(last) < rg.start && r.period.total <= 0) {
        jumped.value = sel.value;
        jumping = true;
        anchor.value = parseYmd(last);
        return; // the sel watcher loads the new period
      }
    }
    d.value = r;
    win.value = w;
    notFound.value = false;
  } catch (e) {
    if (my !== seq) return;
    if (/no app/i.test(String(e))) notFound.value = true;
    else if (!silent) fail(e);
  } finally {
    clearTimeout(t);
    if (my === seq) busy.value = false;
  }
}
async function loadIgnore() {
  const a = d.value?.app;
  if (!a) return;
  ig.value = await api.appIgnoreState(a.name, a.file).catch(() => null);
}
load();
watch(sel, () => {
  if (!jumping) jumped.value = null;
  jumping = false;
  load();
});
watch(
  () => d.value?.app.id,
  () => loadIgnore(),
);
watch(
  () => state.tick,
  () => {
    // the whole page is loaded at once (~50–250 ms): live periods refresh at most once a minute (once more after they have
    // ended), others not at all
    if ((live.value || d.value?.period.live) && Date.now() - lastLoad >= 60_000) load(true);
  },
);
watch(
  () => state.config,
  () => loadIgnore(),
  { deep: true },
);
function onChanged() {
  load(true);
  loadIgnore();
}
function onCleared() {
  d.value = null;
  load();
}

// ------------------------------------------------------------------ derived
const app = computed(() => d.value?.app ?? null);
const name = computed(() => (app.value ? displayName(app.value) : ""));
const color = useIconColor(
  computed(() => app.value?.iconFile ?? null),
  computed(() => {
    const cid = app.value?.categoryId ?? 0;
    return cid && state.categories.some((x) => x.id === cid) ? colorForCategory(cid, appCats()) : "var(--chart-1)";
  }),
);
const light = computed(() => !!d.value?.light);

// 窗口 | 占比 (light apps: 时间): only for apps that have titles
const CARD_KEY = "tai.app.card";
const titled = computed(() => !!win.value && win.value.count + win.value.olderCount + win.value.otherSecs > 0);
/** what the user chose, or an address with ?card=win; nothing = the windows when the period has at least two */
const picked = ref(route.query.card === "win" ? "win" : localStorage.getItem(CARD_KEY));
const card = computed<"win" | "chart">({
  get: () => (titled.value && (picked.value ? picked.value === "win" : win.value!.count >= 2) ? "win" : "chart"),
  set: (v) => {
    picked.value = v;
    localStorage.setItem(CARD_KEY, v);
  },
});
const cardOpts = computed(() => [
  { value: "win", label: t("detail.win.window") },
  { value: "chart", label: t(light.value ? "detail.win.tab.dots" : "detail.win.tab.share") },
]);

// left column: the identity card is as tall as its facts need; the co-use list gets the rest (≥ 3 rows), and takes
// less when it has few rows (vA gen.py LH1 rules)
const left = ref<HTMLElement>();
const { h: leftH } = useSize(left);
const idH = computed(() => {
  const H = leftH.value;
  if (!H || !d.value) return undefined;
  const ROWH = narrow.value ? 21 : 24;
  const HD = narrow.value ? 40 : 44;
  const FT = narrow.value ? 22 : 24;
  const PRH = narrow.value ? 24 : 26;
  const head = 176 - (narrow.value ? 14 : 0);
  const nf = identityFacts(d.value.facts, false, d.value.linked?.total ?? 0).length;
  let h1 = head + nf * ROWH + 6;
  h1 = Math.min(h1, H - 8 - (HD + FT + 8 + 3 * PRH));
  h1 = Math.max(h1, H - 8 - (HD + FT + 8 + Math.max(1, d.value.co.rows.length) * (PRH + 4)));
  return Math.max(160, h1);
});

// ------------------------------------------------------------------ interactions
function back() {
  const prev = String(window.history.state?.back ?? "");
  if (prev.startsWith("/apps")) router.back();
  else router.push({ path: "/apps", query: { ...selToQuery(sel.value, "p", "day"), tab: "apps" } });
}
function drill(x: Drill) {
  const dt = parseYmd(x.date);
  if (dt > today()) return;
  period.value = x.period;
  anchor.value = dt;
  end.value = null;
}
function jumpBack() {
  jumped.value = null;
  anchor.value = today();
  end.value = null;
}
const jumpText = computed(() => (jumped.value ? t(`detail.jumped.${jumped.value.period}.app`, { period: periodWithin(jumped.value) }) : null));
const jumpWord = computed(() => t(`period.back.${period.value === "custom" ? "year" : period.value}`));
</script>

<template>
  <div class="ad" :class="{ nar: narrow, wide }">
    <Teleport to="#tb-title" defer>
      <span class="tb-crumb">
        <IconButton icon="left" size="sm" :title="t('detail.back')" @click="back" />
        <button v-if="!narrow" type="button" class="crumb" @click="back">{{ t("nav.apps") }}</button>
        <span v-if="!narrow" class="crumb-sep">/</span>
        <span class="tb-nm truncate" :title="name">{{ name || (notFound ? t("detail.notFound") : "…") }}</span>
        <span v-if="!notFound && !narrow" class="tb-p">· {{ periodShort(sel) }}</span>
      </span>
    </Teleport>
    <Teleport to="#tb-period" defer>
      <PeriodNav v-if="!notFound" v-model:period="period" v-model:anchor="anchor" v-model:end="end" :periods="PERIODS" size="sm" hotkeys />
    </Teleport>

    <div v-if="notFound" class="nf">
      <EmptyState icon="app" :title="t('detail.missing.app')" :description="t('detail.missing.appNote')">
        <template #action><Button variant="primary" size="sm" icon="left" @click="router.push('/apps')">{{ t("detail.toList") }}</Button></template>
      </EmptyState>
    </div>

    <div v-else class="pg">
      <div ref="left" class="lc">
        <template v-if="d">
          <div class="idw" :style="{ height: idH ? idH + 'px' : undefined }">
            <IdentityCard :app="d.app" :facts="d.facts" :linked="d.linked?.total ?? 0" :ig="ig" :sel="sel" :titled="titled" @changed="onChanged" @cleared="onCleared" />
          </div>
          <div class="cow">
            <CoCard :sel="sel" :co="d.co" :apps="d.apps" :busy="busy" />
          </div>
        </template>
        <template v-else>
          <Skeleton class="sk" :height="420" :radius="8" />
          <Skeleton class="sk" :height="260" :radius="8" />
        </template>
      </div>

      <div v-if="d" class="rg" :class="{ light }">
        <div class="cell t">
          <TrendCard
            :sel="sel"
            :color="color"
            :trend="d.trend"
            :period="d.period"
            :lanes="d.lanes"
            :lane-kind="d.laneKind"
            :apps="d.apps"
            :sites="d.sites"
            :jump="jumpText"
            :jump-back="jumpWord"
            :busy="busy"
            @drill="drill"
            @back="jumpBack"
          />
        </div>
        <div class="cell f">
          <GapsCard v-if="light" :sel="sel" :color="color" :day0="d.day0" :daily="d.daily" :busy="busy" />
          <RunsCard v-else :sel="sel" :color="color" :runs="d.runs" :first-day="d.day0" :busy="busy" />
        </div>
        <div class="cell c">
          <WindowsCard v-if="light && card === 'win'" :sel="sel" :app-id="id" :name="name" :category="d.app.categoryId" :windows="win!" :busy="busy" @changed="onChanged">
            <template #tools><Segmented v-model="card" size="sm" :options="cardOpts" /></template>
          </WindowsCard>
          <DotsCard v-else-if="light" :sel="sel" :color="color" :hours="d.hoursAll" :stops="d.stops" :day0="d.day0" :busy="busy" @drill="drill">
            <template v-if="titled" #tools><Segmented v-model="card" size="sm" :options="cardOpts" /></template>
          </DotsCard>
          <SpansCard v-else :sel="sel" :color="color" :gantt="d.gantt" :unit="d.trend.unit" :busy="busy" @drill="drill" />
        </div>
        <div v-if="!light" class="cell i">
          <InsideCard v-if="d.inside" :sel="sel" :color="color" :name="name" :inside="d.inside" :sites="d.sites" :busy="busy" />
          <WindowsCard v-else-if="card === 'win'" :sel="sel" :app-id="id" :name="name" :category="d.app.categoryId" :windows="win!" :busy="busy" @changed="onChanged">
            <template #tools><Segmented v-model="card" size="sm" :options="cardOpts" /></template>
          </WindowsCard>
          <ShareCard v-else :sel="sel" :color="color" :share="d.share" :monthly="d.trend.unit === 'month'" :busy="busy" @drill="drill">
            <template v-if="titled" #tools><Segmented v-model="card" size="sm" :options="cardOpts" /></template>
          </ShareCard>
        </div>
        <div class="bottom">
          <div class="cell hm">
            <HeatCard :sel="sel" :color="color" :day0="d.day0" :daily="d.daily" :heat="d.heat" :facts="d.facts" :busy="busy" @drill="drill" />
          </div>
          <div class="cell yl">
            <YearLinesCard
              :sel="sel"
              :color="color"
              :day0="d.day0"
              :daily="d.daily"
              :stops="d.stops"
              :facts="d.facts"
              :pend="d.period.pend"
              :busy="busy"
              @drill="drill"
            />
          </div>
        </div>
      </div>
      <div v-else class="rg">
        <Skeleton v-for="k in ['t', 'f', 'c', 'i']" :key="k" :class="['cell', k]" :radius="8" />
      </div>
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
  font-size: 12px;
  color: var(--muted-foreground);
  border-radius: var(--radius-sm);
  padding: 1px 3px;
  white-space: nowrap;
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
.ad {
  height: 100%;
  min-height: 0;
  background: var(--background);
}
.nf {
  padding-top: 60px;
}
/* page padding 12, gap 8, no page scroll */
.pg {
  height: 100%;
  min-height: 560px;
  box-sizing: border-box;
  padding: 12px;
  display: flex;
  gap: 8px;
}
.lc {
  flex: none;
  width: 296px;
  min-height: 0;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.nar .lc {
  width: 252px;
}
.wide .lc {
  width: 340px;
}
.idw {
  flex: none;
  min-height: 0;
}
.cow {
  flex: 1;
  min-height: 0;
}
.sk {
  flex: 1;
}
.rg {
  flex: 1;
  min-width: 0;
  min-height: 0;
  display: grid;
  gap: 8px;
  grid-template-columns: minmax(0, 55fr) minmax(0, 45fr);
  grid-template-rows: minmax(0, 34.5fr) minmax(0, 37.5fr) minmax(0, 28fr);
  grid-template-areas: "t f" "c i" "b b";
}
.rg.light {
  grid-template-areas: "t f" "c c" "b b";
}
.cell {
  min-width: 0;
  min-height: 0;
}
.t {
  grid-area: t;
}
.f {
  grid-area: f;
}
.c {
  grid-area: c;
}
.i {
  grid-area: i;
}
.bottom {
  grid-area: b;
  min-height: 0;
  display: grid;
  gap: 8px;
  grid-template-columns: minmax(0, 58fr) minmax(0, 42fr);
}
</style>
