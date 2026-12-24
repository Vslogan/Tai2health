<script setup lang="ts">
// 数据 › 记录概况 (12-dense-varied §3 density, §2 colour, §6 ≥3 chart types on the page):
//   KPI header row (记录天数 / 应用 / 网站 / 应用日均: colour square + 11px label, 18px number, 11px muted line),
//   then [area chart of the whole history by month | radial "记录覆盖" share].
// Area: apps = --primary, web = --web, overlaid (NOT stacked: web time is spent inside a browser app, so the two are not
// disjoint), 2px monotone lines with a flat light fill, dashed grid, muted 10px ticks, shadcn tooltip card.
// `ranges` (the export / clear pickers) are drawn as dashed month bands so the user sees what they are about to touch.
// Radial: days with any record / days since the first record (a share, not a goal).
// Colours are read through tokens() (themeTick) → the chart re-themes live on every palette roll.
import { computed } from "vue";
import type { EChartsCoreOption } from "echarts/core";
import { t as tx, tn } from "../../i18n";
import { dateText, num } from "../../i18n/fmt";
import Chart from "../Chart.vue";
import RadialBarChart from "../charts/RadialBarChart.vue";
import { Skeleton } from "../ui";
import {
  ANIM, alpha, appleValueAxis, areaFill, durAxis, durShort, sparseInterval, tip, tipRow, tipTitle, tokens,
} from "../../lib/charts";
import { dur, today } from "../../lib/time";
import type { MonthRow } from "./usage";

const props = withDefaults(
  defineProps<{
    months: MonthRow[];
    loading?: boolean;
    recorded: number;
    first: string | null;
    totals: { app: number; web: number };
    /** Highlighted date ranges (yyyy-MM-dd), drawn as month bands. */
    ranges?: { start: string; end: string; tone: "primary" | "danger"; label: string }[];
    height?: number;
  }>(),
  { loading: false, ranges: () => [], height: 132 },
);

const empty = computed(() => !props.months.some((m) => m.app > 0 || m.web > 0));
const avg = computed(() => (props.recorded ? props.totals.app / props.recorded : 0));
const hasWeb = computed(() => props.totals.web > 0);

/** Inclusive days from the first record through today. */
const span = computed(() => {
  if (!props.first) return 0;
  const t = today();
  const f = new Date(props.first + "T00:00:00");
  return Math.max(1, Math.round((t.getTime() - f.getTime()) / 86400000) + 1);
});
const coverage = computed(() => (span.value ? Math.min(100, Math.round((props.recorded / span.value) * 100)) : 0));
const radial = computed(() => [{ key: "rec", label: tx("set.hist.recorded"), value: props.recorded, color: "var(--chart-2)" }]);

const label = (m: string) => dateText("date.ymShort", m);
const title = (m: string) => dateText("date.ym", m);

const option = computed<EChartsCoreOption>(() => {
  const t = tokens();
  const ms = props.months;
  const app = t.app.color;
  const web = t.web.color;
  const max = Math.max(0, ...ms.map((m) => Math.max(m.app, m.web)));
  const idx = (d: string) => ms.findIndex((m) => m.month === d.slice(0, 7));
  const bands = props.ranges
    .map((r) => {
      let a = idx(r.start);
      let b = idx(r.end);
      if (a < 0 && ms.length && r.start.slice(0, 7) < ms[0].month) a = 0;
      if (b < 0 && ms.length && r.end.slice(0, 7) > ms[ms.length - 1].month) b = ms.length - 1;
      if (a < 0 || b < 0 || a > b) return null;
      const c = r.tone === "danger" ? t.negative : t.primary;
      return [
        { xAxis: label(ms[a].month), itemStyle: { color: alpha(c, 0.08), borderColor: alpha(c, 0.45), borderWidth: 1, borderType: "dashed" }, name: r.label },
        { xAxis: label(ms[b].month) },
      ];
    })
    .filter(Boolean);
  const line = (id: string, name: string, color: string, data: number[], z: number, fill: number) => ({
    id,
    name,
    type: "line",
    smooth: true,
    smoothMonotone: "x",
    symbol: "circle",
    symbolSize: 5,
    showSymbol: false,
    lineStyle: { width: 2, color, cap: "round", join: "round" },
    itemStyle: { color, borderColor: t.card, borderWidth: 1 },
    areaStyle: { opacity: 1, color: areaFill(color, fill) },
    emphasis: { focus: "none", scale: 1.4 },
    data,
    z,
    animationDuration: ANIM.enter,
    animationEasing: ANIM.easing,
  });
  return {
    grid: { left: 2, right: 6, top: 8, bottom: 2, containLabel: true },
    xAxis: {
      type: "category",
      boundaryGap: false,
      data: ms.map((m) => label(m.month)),
      axisLabel: { fontSize: 10, interval: sparseInterval(ms.length, "auto", 7) },
    },
    yAxis: appleValueAxis({ ...durAxis(Math.max(60, max)), splitNumber: 3 }),
    tooltip: {
      trigger: "axis",
      axisPointer: { type: "line", lineStyle: { color: t.rule, width: 1 } },
      formatter: (ps: any) => {
        const p = Array.isArray(ps) ? ps[0] : ps;
        const m = ms[p?.dataIndex];
        if (!m) return "";
        return tip(
          tipTitle(title(m.month)),
          tipRow(app, tx("common.apps"), dur(m.app, true)),
          hasWeb.value && tipRow(web, tx("common.sites"), dur(m.web, true)),
        );
      },
    },
    series: [
      {
        ...line("app", tx("common.apps"), app, ms.map((m) => m.app), 2, 0.22),
        markArea: bands.length ? { silent: true, label: { show: false }, data: bands } : undefined,
      },
      ...(hasWeb.value ? [line("web", tx("common.sites"), web, ms.map((m) => m.web), 3, 0.3)] : []),
    ],
  };
});
</script>

<template>
  <div class="uh">
    <div class="kpis">
      <div class="k">
        <span class="kl"><i class="sq" style="background: var(--chart-2)" />{{ tx("set.hist.days") }}</span>
        <Skeleton v-if="loading" :width="44" :height="18" />
        <span v-else class="kv tnum">{{ num(recorded) }}<small>{{ tn("set.hist.unitDays", recorded) }}</small></span>
        <span class="ks tnum">{{ first ? tx("set.hist.since", { date: dateText("date.iso", first) }) : "—" }}</span>
      </div>
      <div class="k">
        <span class="kl"><i class="sq" style="background: var(--primary)" />{{ tx("common.apps") }}</span>
        <Skeleton v-if="loading" :width="52" :height="18" />
        <span v-else class="kv tnum">{{ num(Math.round(totals.app / 3600)) }}<small>{{ tx("set.hist.unitHours") }}</small></span>
        <span class="ks tnum">{{ tx("set.hist.appTotal") }}</span>
      </div>
      <div class="k">
        <span class="kl"><i class="sq" style="background: var(--web)" />{{ tx("common.sites") }}</span>
        <Skeleton v-if="loading" :width="52" :height="18" />
        <span v-else class="kv tnum">{{ num(Math.round(totals.web / 3600)) }}<small>{{ tx("set.hist.unitHours") }}</small></span>
        <span class="ks tnum">{{ tx("set.hist.siteTotal") }}</span>
      </div>
      <div class="k">
        <span class="kl"><i class="sq" style="background: var(--chart-4)" />{{ tx("set.hist.appAvg") }}</span>
        <Skeleton v-if="loading" :width="52" :height="18" />
        <span v-else class="kv tnum">{{ durShort(avg) }}</span>
        <span class="ks">{{ tx("set.hist.avgNote") }}</span>
      </div>
    </div>
    <div class="body">
      <div class="plot">
        <div class="ph">
          <span class="pt">{{ tx("set.hist.byMonth") }}</span>
          <span class="lg">
            <span><i style="background: var(--primary)" />{{ tx("common.apps") }}</span>
            <span v-if="hasWeb"><i style="background: var(--web)" />{{ tx("common.sites") }}</span>
          </span>
        </div>
        <Skeleton v-if="loading" :height="height" />
        <Chart v-else :option="option" :height="height" :empty="empty" :empty-text="tx('common.noneYet')" />
      </div>
      <div class="cov">
        <span class="pt">{{ tx("set.hist.coverage") }}</span>
        <div class="rad">
          <Skeleton v-if="loading" circle :height="96" />
          <RadialBarChart
            v-else
            :data="radial"
            :total="Math.max(1, span)"
            :thickness="16"
            :size="104"
            :center-value="`${coverage}%`"
            :center-label="tx('set.hist.recorded')"
            :format="(v: number) => tn('common.nDays', v)"
          />
        </div>
        <span class="cs tnum">{{ loading ? "" : `${recorded} / ${tn("common.nDays", span)}` }}</span>
      </div>
    </div>
  </div>
</template>

<style scoped>
.uh {
  display: flex;
  flex-direction: column;
  min-width: 0;
  margin: 0 -14px -10px;
}
.kpis {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  border-top: 1px solid var(--border);
  border-bottom: 1px solid var(--border);
}
.k {
  display: flex;
  flex-direction: column;
  gap: 1px;
  min-width: 0;
  padding: 7px 14px 8px;
}
.k + .k {
  border-left: 1px solid var(--border);
}
.kl {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 11px;
  color: var(--muted-foreground);
  white-space: nowrap;
}
.sq,
.lg i {
  flex: none;
  width: 8px;
  height: 8px;
  border-radius: 2px;
  transition: background-color 200ms;
}
.kv {
  font-size: 18px;
  font-weight: 700;
  line-height: 24px;
  letter-spacing: -0.02em;
  color: var(--foreground);
  white-space: nowrap;
}
.kv small {
  margin-left: 3px;
  font-size: 11px;
  font-weight: 500;
  letter-spacing: 0;
  color: var(--muted-foreground);
}
.ks {
  font-size: 11px;
  color: var(--muted-foreground);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.body {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 132px;
  min-width: 0;
}
.plot {
  min-width: 0;
  padding: 8px 14px 10px;
}
.ph {
  display: flex;
  align-items: center;
  justify-content: space-between;
  height: 16px;
  margin-bottom: 2px;
}
.pt {
  font-size: 11px;
  font-weight: 500;
  color: var(--muted-foreground);
}
.lg {
  display: inline-flex;
  gap: 10px;
  font-size: 11px;
  color: var(--muted-foreground);
}
.lg span {
  display: inline-flex;
  align-items: center;
  gap: 5px;
}
.cov {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 2px;
  padding: 8px 10px 10px;
  border-left: 1px solid var(--border);
}
.cov .pt {
  align-self: flex-start;
}
.rad {
  flex: 1;
  display: grid;
  place-items: center;
  min-height: 104px;
}
.cs {
  font-size: 11px;
  color: var(--muted-foreground);
}
@media (max-width: 640px) {
  .kpis {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .k:nth-child(3) {
    border-left: 0;
  }
  .k:nth-child(n + 3) {
    border-top: 1px solid var(--border);
  }
  .body {
    grid-template-columns: minmax(0, 1fr);
  }
  .cov {
    display: none;
  }
}
</style>
