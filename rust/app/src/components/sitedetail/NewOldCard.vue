<script setup lang="ts">
// Top-left card: the period headline (「12/13 看了 2h 15m」 + 平时 chip, rank on the right — mock vA) over the
// 新网页还是回头看 chart (mock vB w2card): one stacked column per month (+ the period itself last for 日/周/short
// custom, after a dashed divider). Height = time that month; dark part = URLs first opened inside the column, light =
// URLs seen before; the number above = the new share. Hover = details; click a month = open that month.
import { computed } from "vue";
import { t, tn } from "../../i18n";
import T from "../../i18n/T";
import { dateParams, dateRange, dateText } from "../../i18n/fmt";
import type { NewOldCol, SiteDetail } from "../../lib/api";
import { hideTip, showTip, tip, tipRow, tipSub, tipTitle } from "../../lib/charts";
import { corner } from "../../lib/corners";
import { compareText, dur, md, periodShort, periodWithin, rankText } from "../../lib/detail";
import { state } from "../../lib/store";
import { isLiveRange, rangeOf, type Sel } from "../../lib/time";
import DCard from "./DCard.vue";
import { durTicks, lead, mix } from "./draw";

const props = defineProps<{
  d: SiteDetail;
  sel: Sel;
  color: string;
  busy?: boolean;
  /** jump notice (the chosen period was empty) + the button label to go back */
  jump?: { text: string; back: string } | null;
}>();
const emit = defineEmits<{ month: [ym: string]; back: [] }>();

const cmp = computed(() => compareText(props.d.period, props.sel, "site"));
const rank = computed(() => rankText(props.d.period, "site"));
const cols = computed(() => props.d.newOld);
const tots = computed(() => cols.value.map((c) => c.newSecs + c.oldSecs));
const isYear = computed(() => props.sel.period === "year");

/** Name under a column; the period's own is short enough for one. */
const label = (c: NewOldCol) => {
  if (c.key !== "period") return dateText(c.key.endsWith("-01") && !isYear.value ? "date.ymTiny" : "date.m", c.key);
  const { period, anchor, end } = props.sel;
  if (period === "day") return md(props.d.period.pend);
  const r = rangeOf(period, anchor, end);
  return period === "week" && !isLiveRange(r) ? dateText("date.weekCol", r.start) : periodShort(props.sel);
};
/** The period inside a sentence; a day by its date, also today. */
const within = computed(() => (props.sel.period === "day" ? t("period.in.day", dateParams(props.d.period.pend)) : periodWithin(props.sel)));

function geo(pw: number, ph: number) {
  const n = Math.max(1, cols.value.length);
  const GLy = 32;
  const AXH = 26;
  const top = 16;
  const bot = ph - AXH;
  const gap = cols.value[n - 1]?.key === "period" ? 10 : 0;
  const plotW = pw - GLy - gap;
  const cw = plotW / n;
  const bw = cw * 0.62;
  const ax = durTicks(Math.max(600, ...tots.value));
  const yv = (v: number) => bot - ((bot - top) * v) / ax.ymax;
  const dark = state.dark;
  const bars = cols.value.map((c, i) => {
    const x = GLy + i * cw + (c.key === "period" ? gap : 0) + (cw - bw) / 2;
    const tot = tots.value[i];
    const hot = c.isPeriod || isYear.value;
    let hn = bot - yv(c.newSecs);
    let ho = bot - yv(c.oldSecs);
    const hh = Math.max(1.5, hn + ho);
    const sc = hh / Math.max(0.01, hn + ho);
    hn *= sc;
    ho *= sc;
    return {
      c,
      i,
      x,
      cx: x + bw / 2,
      tot,
      hn,
      ho,
      hh,
      hot,
      pct: tot >= 300 ? `${Math.round((100 * c.newSecs) / tot)}%` : "—",
      newFill: props.color,
      newOp: hot ? 1 : 0.8,
      oldFill: mix(props.color, dark ? 45 : 35),
      lab: label(c),
      sub: tot >= 30 ? dur(tot, true) : "—",
      hit: { x: GLy + i * cw + (c.key === "period" ? gap : 0), w: cw },
    };
  });
  const divX = gap ? GLy + (n - 1) * cw + gap / 2 : null;
  return { GLy, bot, top, pw, ax, yv, bars, bw, divX };
}

const foot = computed(() => {
  const cs = cols.value;
  if (!cs.length) return "";
  const out: string[] = [];
  const share = (period: string, list: NewOldCol[]) => {
    const sum = (f: (c: NewOldCol) => number) => list.reduce((s, c) => s + f(c), 0);
    const nw = sum((c) => c.newSecs);
    const all = nw + sum((c) => c.oldSecs);
    if (all > 0) out.push(t("detail.new.foot", { period, p: Math.round((100 * nw) / all), n: sum((c) => c.newUrls), m: sum((c) => c.oldUrls) }));
  };
  const pc = cs[cs.length - 1];
  if (pc.key === "period" && pc.newSecs + pc.oldSecs > 0) share(within.value, [pc]);
  else share(isYear.value ? t("period.in.year", dateParams(cs[0].key)) : tn("detail.new.lastMonths", cs.length), cs);
  if (!isYear.value) {
    const most = Math.max(...tots.value);
    const c = cs[tots.value.indexOf(most)];
    if (most > 0) out.push(c.key === "period" ? t("detail.new.most.period", { period: within.value, dur: dur(most) }) : t("detail.new.most.month", { month: label(c), dur: dur(most) }));
  }
  return out.join(" · ");
});

function hover(e: MouseEvent, b: ReturnType<typeof geo>["bars"][number]) {
  const c = b.c;
  const range = c.from === c.to ? md(c.from) : dateRange(c.from, c.to, "days");
  showTip(
    e,
    tip(
      tipTitle(c.key === "period" ? t("detail.new.tip.period", { name: b.lab, range }) : dateText("date.ymSp", c.key)),
      c.future
        ? tipSub(t("cat.dash.fut"))
        : tip(
            tipRow(null, t("apps.col.ever"), dur(b.tot), { strong: true }),
            tipRow(props.color, tn("detail.new.tip.new", c.newUrls), dur(c.newSecs)),
            tipRow(mix(props.color, 35), t("detail.new.tip.old", { n: c.oldUrls }), dur(c.oldSecs)),
            c.key !== "period" && !c.isPeriod ? tipSub(t("detail.click.month")) : null,
          ),
    ),
  );
}
function click(b: ReturnType<typeof geo>["bars"][number]) {
  if (b.c.key === "period" || b.c.future) return;
  hideTip();
  emit("month", b.c.key);
}
</script>

<template>
  <DCard :desc="t('detail.new.desc')" :foot="foot" :busy="busy">
    <template #title>
      <span class="tt">{{ t("detail.trend.title.site", { period: lead(periodWithin(sel)) }) }}</span><span class="hero">{{ dur(d.period.total) }}</span>
      <span v-if="cmp.text" class="chip" :class="{ up: cmp.tone === 'up' }">{{ cmp.text }}</span>
    </template>
    <template v-if="rank" #right>
      <div class="rk"><T k="detail.trend.rank.site" :p="{ n: d.period.rank ?? 0, total: d.period.ranked }" /><br /><span>{{ rank.share }}</span></div>
    </template>
    <template #default="{ w, h }">
      <svg :width="w" :height="h">
        <template v-for="g in [geo(w, h)]" :key="'g'">
          <template v-for="k in g.ax.list" :key="k.v">
            <line :x1="g.GLy" :x2="w" :y1="g.yv(k.v)" :y2="g.yv(k.v)" :class="k.v === 0 ? 'axl' : 'hgrid'" />
            <text class="ax" :x="g.GLy - 5" :y="g.yv(k.v) + 3.5" text-anchor="end">{{ k.label }}</text>
          </template>
          <line v-if="g.divX != null" :x1="g.divX" :x2="g.divX" :y1="g.top" :y2="g.bot + 26" class="axl" stroke-dasharray="2 3" />
          <g v-for="b in g.bars" :key="b.c.key">
            <rect
              class="hit"
              :class="{ click: b.c.key !== 'period' && !b.c.future }"
              :x="b.hit.x"
              :y="0"
              :width="b.hit.w"
              :height="h"
              :rx="corner(4)"
              @mousemove="hover($event, b)"
              @mouseleave="hideTip"
              @click="click(b)"
            />
            <template v-if="b.tot > 0">
              <rect v-if="b.hn > 0" :x="b.x" :y="g.bot - b.hn" :width="g.bw" :height="Math.max(1.5, b.hn)" :rx="corner(2)" :fill="b.newFill" :opacity="b.newOp" pointer-events="none" />
              <rect v-if="b.ho > 0.6" :x="b.x" :y="g.bot - b.hn - b.ho" :width="g.bw" :height="Math.max(1, b.ho - 1)" :rx="corner(2)" :fill="b.oldFill" pointer-events="none" />
              <text :class="b.c.isPeriod ? 'val' : 'ph'" :x="b.cx" :y="g.bot - b.hh - 4" text-anchor="middle">{{ b.pct }}</text>
            </template>
            <text v-else-if="!b.c.future" class="ax" :x="b.cx" :y="g.bot - 4" text-anchor="middle">—</text>
            <text :class="['ax', { b: b.c.isPeriod && sel.period !== 'year' }]" :x="b.cx" :y="g.bot + 12" text-anchor="middle">{{ b.lab }}</text>
            <text class="ax" :x="b.cx" :y="g.bot + 24" text-anchor="middle">{{ b.c.future ? "" : b.sub }}</text>
          </g>
        </template>
      </svg>
    </template>
    <template #foot>
      <span class="dc-fl" :title="foot">{{ foot }}</span>
      <span v-if="jump" class="jump">{{ jump.text }}<button type="button" @click="emit('back')">{{ jump.back }}</button></span>
    </template>
  </DCard>
</template>

<style scoped>
.tt {
  font-weight: 600;
}
.dc-fl {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}
.jump {
  flex: none;
  font-size: 11px;
  height: 20px;
  display: inline-flex;
  align-items: center;
  gap: 8px;
  padding: 0 3px 0 9px;
  border-radius: 6px;
  background: var(--muted);
  color: var(--muted-foreground);
  white-space: nowrap;
}
.jump button {
  font-weight: 500;
  color: var(--foreground);
  background: var(--popover);
  border-radius: 4px;
  padding: 1px 7px;
  box-shadow: 0 0 0 1px var(--border);
  font-size: 11px;
}
.jump button:hover {
  background: var(--hover-strong);
}
</style>
