<script setup lang="ts">
// Dev gallery: every chart with hardcoded sample data (route '#/_gallery' or charts/gallery.html, ?dark).
// 11-shadcn-bento: the first block mirrors ui.shadcn.com/charts (Card + header + chart + "Trending up" footer) with the
// new primitives (BarChart / AreaChart / LineChart / DonutChart / RadialBarChart, Card, KpiCard, Badge delta).
// Header toggle flips light / dark so every chart can be checked in both themes. Not linked from the UI.
// 09-shadcn: zinc chrome, colour in data. The palette is fixed (logo colours; random palettes were removed).
import { computed, ref } from "vue";
import Chart from "../Chart.vue";
import {
  Sparkline, MiniBars, YearCalendar, Histogram, ScreenTimeBars,
  AreaChart, BarList, RadarChart, RadialBar, BarChart, LineChart, DonutChart, RadialBarChart,
  HeatGrid, CalendarHeatmap, MeterBar, MeterTable, ScatterChart,
  type MeterRow, type ScatterPoint, type CalendarDatum,
  type AreaSeries, type BarListItem, type RadarSeries, type RadialItem, type DonutDatum,
} from "./index";
import { Badge, Card, KpiCard, Segmented } from "../ui";
import type { App, AppUsage, Bucket, CategoryBucket } from "../../lib/api";
import type { DurationBucket, PunchCell } from "../../lib/insights";
import {
  durShort, heatRamp, normalizeColor, palette, periodBarOption, periodCallout, tokens,
  type CatMeta, type ChartRow, type ChartSeries,
} from "../../lib/charts";
import { state } from "../../lib/store";
import { addDays, today, weekStart, ymd } from "../../lib/time";
import { weekdays } from "../../i18n/fmt";

const WEEK_SHORT = weekdays("narrow");

// deterministic pseudo-random
let seed = 7;
const rnd = () => ((seed = (seed * 16807) % 2147483647) / 2147483647);

const cats = computed<CatMeta[]>(() => {
  const p = palette();
  return [
    { id: 1, name: "开发", color: p[0] },
    { id: 2, name: "办公", color: p[1] },
    { id: 3, name: "娱乐", color: p[2] },
    { id: 4, name: "沟通", color: p[3] },
    { id: 5, name: "设计", color: p[4] },
    { id: 0, name: "未分类", color: tokens().uncategorized },
  ];
});

const mkApp = (id: number, name: string, categoryId: number): App => ({
  id, name, alias: "", description: name, file: "", categoryId, iconFile: "", totalTime: 0,
});
const apps = [
  mkApp(1, "Visual Studio Code", 1), mkApp(2, "Windows Terminal", 1), mkApp(3, "Rider", 1),
  mkApp(4, "Word", 2), mkApp(5, "Excel", 2), mkApp(6, "Bilibili", 3), mkApp(7, "Steam", 3),
  mkApp(8, "微信", 4), mkApp(9, "飞书", 4), mkApp(10, "Figma", 5), mkApp(11, "记事本", 0),
];

const tdy = today();
const tdyStr = ymd(tdy);
const ws = weekStart(tdy);
const weekDays = Array.from({ length: 7 }, (_, i) => ymd(addDays(ws, i)));

// hourly profile with a work-day shape
const shape = (h: number) => (h < 1 ? 0.3 : h < 7 ? 0 : h < 9 ? 0.4 : h < 12 ? 0.95 : h < 14 ? 0.5 : h < 18 ? 0.9 : h < 20 ? 0.4 : 0.7);
const hourValues = Array.from({ length: 24 }, (_, h) => Math.round(shape(h) * 3600 * (0.6 + 0.4 * rnd())));
const todayHours = hourValues.map((v) => Math.round(v * (0.5 + rnd() * 0.5)));

const weekBuckets: CategoryBucket[] = weekDays.map((d, i) => ({
  time: `${d} 00:00:00`,
  values: ([[1, 14000 + i * 1200], [2, 8000 - i * 500], [3, i >= 5 ? 9000 : 2000], [4, 3000], [5, 1500], [0, 800]] as [number, number][]),
}));
const dayBars: Bucket[] = weekDays.map((d, i) => ({ time: `${d} 00:00:00`, seconds: 18000 + i * 2400 - (i % 3) * 3000 }));
const barOpt = computed(() => periodBarOption({ buckets: dayBars, kind: "day", period: "week", avg: true }));
const barCallout = computed(() => periodCallout(dayBars, "day"));
// legacy DB colours, to eyeball the Morandi normaliser
const legacyColors = ["#000000", "#0000A0", "#800000", "#FF0000", "#00FF00", "#FFCC00", "#FA114F", "#1EEAEF", "#FFFFFF"];
const selBar = ref<number | null>(weekDays.indexOf(tdyStr));

const punch: PunchCell[] = [];
for (let w = 0; w < 7; w++)
  for (let h = 0; h < 24; h++) punch.push({ weekday: w, hour: h, seconds: Math.round(shape(h) * (w >= 5 ? 0.4 : 1) * 3000 * rnd()) });

const year = tdy.getFullYear();
const yearBuckets: Bucket[] = [];
for (let d = new Date(year, 0, 1); d.getFullYear() === year; d = addDays(d, 1)) {
  const wk = (d.getDay() + 6) % 7;
  yearBuckets.push({ time: `${ymd(d)} 00:00:00`, seconds: rnd() < 0.15 ? 0 : Math.round((wk >= 5 ? 9000 : 22000) * rnd()) });
}

const links: { categoryId: number; app: App; seconds: number }[] = [
  { categoryId: 1, app: apps[0], seconds: 52000 }, { categoryId: 1, app: apps[1], seconds: 21000 }, { categoryId: 1, app: apps[2], seconds: 9000 },
  { categoryId: 2, app: apps[3], seconds: 18000 }, { categoryId: 2, app: apps[4], seconds: 12000 },
  { categoryId: 3, app: apps[5], seconds: 15000 }, { categoryId: 3, app: apps[6], seconds: 7000 },
  { categoryId: 4, app: apps[7], seconds: 11000 }, { categoryId: 4, app: apps[8], seconds: 6000 },
  { categoryId: 5, app: apps[9], seconds: 8000 }, { categoryId: 0, app: apps[10], seconds: 2000 },
];
const usage: AppUsage[] = links.map((l) => ({ app: l.app, seconds: l.seconds }));


const hist: DurationBucket[] = [
  { label: "<10s", minSec: 0, maxSec: 10, count: 420, seconds: 2100 },
  { label: "10-30s", minSec: 10, maxSec: 30, count: 310, seconds: 6200 },
  { label: "30s-1m", minSec: 30, maxSec: 60, count: 190, seconds: 8500 },
  { label: "1-3m", minSec: 60, maxSec: 180, count: 160, seconds: 17000 },
  { label: "3-10m", minSec: 180, maxSec: 600, count: 70, seconds: 25000 },
  { label: "10-30m", minSec: 600, maxSec: 1800, count: 22, seconds: 21000 },
  { label: ">=30m", minSec: 1800, maxSec: null, count: 6, seconds: 16000 },
];
const metric = ref<"count" | "seconds">("count");



const last = ref("—");
const log = (name: string, v: unknown) => (last.value = `${name}: ${JSON.stringify(v, (_k, x) => (x instanceof Event ? "[event]" : x))?.slice(0, 160)}`);
const sparkVals = [3, 5, 4, 8, 6, 9, 12, 10, 14, 11, 15, 18];

// ---------------------------------------------------------------- 07-bento samples
const bigVal = ref(6.65 * 3600);
const bigCount = ref(1172);
const reroll = () => {
  bigVal.value = Math.round(rnd() * 12 * 3600);
  bigCount.value = Math.round(rnd() * 3000);
};
const isDark = ref(state.dark);
function setDark(v: boolean) {
  isDark.value = v;
  state.dark = v;
  document.documentElement.classList.toggle("dark", v);
}




// ---------------------------------------------------------------- 09-shadcn samples
const monthLabels = Array.from({ length: 30 }, (_, i) => String(addDays(tdy, i - 29).getDate()));
const monthTitles = Array.from({ length: 30 }, (_, i) => ymd(addDays(tdy, i - 29)));
const areaApps = Array.from({ length: 30 }, (_, i) => Math.round((i % 7 >= 5 ? 14000 : 24000) * (0.6 + rnd() * 0.6)));
const areaWeb = areaApps.map((v) => Math.round(v * (0.25 + rnd() * 0.25)));
const areaSeries = computed<AreaSeries[]>(() => [
  { key: "app", name: "应用", values: areaApps, color: "var(--primary)" },
  { key: "web", name: "网页", values: areaWeb, color: "var(--web, var(--chart-2))" },
]);
const areaPrev = computed<AreaSeries[]>(() => [
  { key: "cur", name: "本期", values: areaApps },
  { key: "prev", name: "上期", values: areaApps.map((v) => Math.round(v * (0.7 + rnd() * 0.5))), dashed: true, color: "var(--muted-foreground)" },
]);
const areaStack = computed<AreaSeries[]>(() =>
  [1, 2, 3, 4].map((id, k) => ({
    key: id,
    name: cats.value.find((c) => c.id === id)!.name,
    color: cats.value.find((c) => c.id === id)!.color,
    values: areaApps.map((v) => Math.round(v * [0.45, 0.25, 0.18, 0.12][k] * (0.7 + rnd() * 0.6))),
  })),
);
const selArea = ref<number | null>(null);
const barListItems = computed<BarListItem[]>(() => [
  ...usage.map((u) => ({ id: u.app.id, name: u.app.name, value: u.seconds, sub: cats.value.find((c) => c.id === u.app.categoryId)?.name })),
  ...Array.from({ length: 6 }, (_, i) => ({ id: 200 + i, name: `长尾 ${i}`, value: 900 - i * 100 })),
]);
const barListCat = computed<BarListItem[]>(() =>
  cats.value.filter((c) => c.id).map((c, i) => ({ id: c.id, name: c.name, value: [52000, 30000, 22000, 17000, 8000][i] ?? 1000, color: c.color })),
);
const selBl = ref<number | string | null>(null);
const radarWeek = computed<RadarSeries[]>(() => [
  { key: "cur", name: "本周", values: weekBuckets.map((b) => b.values.reduce((s, [, v]) => s + v, 0)), color: "var(--primary)" },
  { key: "avg", name: "日均（近 4 周）", values: weekBuckets.map((b, i) => b.values.reduce((s, [, v]) => s + v, 0) * (0.8 + (i % 3) * 0.1)), dashed: true, color: "var(--chart-3)" },
]);
const radarCats = computed<RadarSeries[]>(() => [
  { name: "工作日", values: [52000, 30000, 8000, 17000, 9000, 4000] },
  { name: "周末", values: [12000, 5000, 31000, 9000, 6000, 15000] },
]);
const radialItems = computed<RadialItem[]>(() =>
  cats.value.filter((c) => c.id).slice(0, 4).map((c, i) => ({ id: c.id, name: c.name, value: [52000, 21000, 15000, 11000][i], color: c.color })),
);
const radialOne = computed<RadialItem[]>(() => [{ id: 1, name: "应用 vs 网页", value: 26000 }]);
const kpiWeek = dayBars.map((b) => b.seconds);

// ---------------------------------------------------------------- 11 shadcn samples (ChartRow + ChartSeries config)
const hourRows: ChartRow[] = hourValues.map((v, h) => ({ hour: String(h), app: v, web: Math.round(v * 0.3) }));
const hourCfg: ChartSeries[] = [{ key: "app", label: "应用", color: "var(--chart-1)" }];
const appWebCfg: ChartSeries[] = [
  { key: "app", label: "应用", color: "var(--chart-1)" },
  { key: "web", label: "网页", color: "var(--chart-2)" },
];
const kpiKey = ref<"app" | "web">("app");
const kpiOpts = [
  { value: "app", label: "应用" },
  { value: "web", label: "网页" },
];
const monthRows: ChartRow[] = Array.from({ length: 30 }, (_, i) => ({ day: monthLabels[i], app: areaApps[i], web: areaWeb[i] }));
const weekRows: ChartRow[] = WEEK_SHORT.map((w, i) => ({ d: w, cur: dayBars[i].seconds, prev: Math.round(dayBars[i].seconds * (0.7 + rnd() * 0.5)) }));
const weekCfg: ChartSeries[] = [
  { key: "cur", label: "本周", color: "var(--chart-1)" },
  { key: "prev", label: "上周", color: "var(--chart-2)" },
];
const appRows: ChartRow[] = usage.slice(0, 6).map((u) => ({ name: u.app.name, sec: u.seconds }));
const appCfg: ChartSeries[] = [{ key: "sec", label: "时长", color: "var(--chart-1)" }];
const negRows: ChartRow[] = WEEK_SHORT.map((w, i) => ({ d: w, diff: [3600, -1800, 2400, -900, 5400, -3000, 1200][i] }));
const donutData = computed<DonutDatum[]>(() => [
  { key: 0, label: "未分类", value: 61000, color: "var(--chart-uncategorized)" },
  ...cats.value.filter((c) => c.id).map((c, i) => ({ key: c.id, label: c.name, value: [22000, 12000, 8000, 5000, 3000][i] ?? 1000 })),
]);
const donutTotal = computed(() => donutData.value.reduce((a, d) => a + d.value, 0));
const radialData = computed(() => [{ key: "cov", label: "浏览器覆盖", value: 86 }]);
const selBar11 = ref<number | null>(null);

// ---------------------------------------------------------------- 12-dense-varied samples (every shared primitive, small cards)
const dense = computed(() => {
  void palette();
  const catCfg: ChartSeries[] = [
    { key: "c1", label: "开发", color: "var(--chart-1)" },
    { key: "c2", label: "办公", color: "var(--chart-2)" },
    { key: "c3", label: "娱乐", color: "var(--chart-3)" },
    { key: "c4", label: "沟通", color: "var(--chart-4)" },
    { key: "c0", label: "未分类", color: "var(--chart-uncategorized)" },
  ];
  return { catCfg };
});
const stackRows: ChartRow[] = hourValues.map((v, h) => ({
  h: String(h), c1: Math.round(v * 0.3), c2: Math.round(v * 0.15), c3: Math.round(v * 0.1), c4: Math.round(v * 0.05), c0: Math.round(v * 0.4),
}));
const trendRows: ChartRow[] = Array.from({ length: 30 }, (_, i) => ({
  d: monthLabels[i], c1: 6000 + rnd() * 9000, c2: 3000 + rnd() * 5000, c3: 1500 + rnd() * 6000, c4: 1000 + rnd() * 3000, c0: 12000 + rnd() * 9000,
}));
const wkRows: ChartRow[] = WEEK_SHORT.map((w, i) => ({ d: w, cur: i < 5 ? dayBars[i].seconds : null, prev: Math.round(dayBars[i].seconds * (0.7 + rnd() * 0.5)) }));
const wkCfg: ChartSeries[] = [
  { key: "cur", label: "本周", color: "var(--chart-1)" },
  { key: "prev", label: "上周", color: "var(--muted-foreground)", dashed: true },
];
const heatRows = Array.from({ length: 7 }, (_, r) => ymd(addDays(tdy, r - 6)).slice(5).replace("-", "/"));
const heatVals = heatRows.map((_, r) => Array.from({ length: 24 }, (_, h) => Math.round(shape(h) * 3600 * rnd() * (r === 6 ? 0.6 : 1))));
const calData: CalendarDatum[] = Array.from({ length: 371 }, (_, i) => {
  const d = addDays(tdy, -i);
  const wk = (d.getDay() + 6) % 7;
  return { date: ymd(d), value: i > 300 && i < 330 ? 0 : Math.round((wk >= 5 ? 0.4 : 1) * 36000 * rnd()) };
});
const meterRows = computed<MeterRow[]>(() =>
  usage.map((u, i) => ({
    id: u.app.id, name: u.app.name, value: u.seconds, icon: "", color: `var(--chart-${(u.app.categoryId % 8) + 1})`,
    delta: [12, -8, null, 30, -2, 5, 0, -40, 3, 9, 1][i], spark: Array.from({ length: 14 }, () => rnd() * 10),
  })),
);
const siteRows: MeterRow[] = ["github.com", "bilibili.com", "zhihu.com", "google.com", "chatgpt.com", "docs.rs", "v2ex.com", "taobao.com"].map(
  (n, i) => ({ id: n, name: n, value: 4000 - i * 420, icon: "", kind: "site", color: "var(--web)" }),
);
const scatterPts: ScatterPoint[] = usage.map((u, i) => ({ id: u.app.id, name: u.app.name, x: 3 + Math.round(rnd() * 27), y: u.seconds / 30, size: u.seconds, color: `var(--chart-${(i % 8) + 1})` }));
const radarAxes = ["一", "二", "三", "四", "五", "六", "日"];
const radarDense = computed<RadarSeries[]>(() => [
  { name: "近 4 周日均", values: weekBuckets.map((b) => b.values.reduce((a, [, v]) => a + v, 0)), color: "var(--chart-6)" },
]);
const kpis = [
  { label: "首次 → 最后活跃", value: "8–24", unit: "点", color: "var(--chart-1)", d: 4 },
  { label: "深夜 0–5 点", value: "40m", color: "var(--chart-6)", d: 39 },
  { label: "用过的应用", value: "23", unit: "个", color: "var(--chart-7)", d: -12 },
  { label: "网页时长", value: "34m", color: "var(--web)", d: -85 },
];
const kpiSpark = (k: number) => Array.from({ length: 14 }, (_, i) => 2 + Math.sin(i / 2 + k) * 1.5 + rnd());
const calRef = ref<{ total: number; activeDays: number } | null>(null);
</script>

<template>
  <div class="gal">
    <header class="gal-head">
      <h1>图表组件库</h1>
      <button class="mini" :class="{ on: !isDark }" @click="setDark(false)">浅色</button>
      <button class="mini" :class="{ on: isDark }" @click="setDark(true)">深色</button>
      <button class="mini" @click="reroll">随机数字</button>
      <span class="sw12"><i v-for="i in 8" :key="i" :style="{ background: `var(--chart-${i})` }" /></span>
      <span class="muted">最近事件 {{ last }}</span>
    </header>

    <!-- 12-dense-varied: every shared primitive in small (≈150px) cards, dense tokens -->
    <div class="d12">
      <Card class="k" title="屏幕时间 · AreaChart stacked" description="24 小时 · 按分类" fill padding="md">
        <AreaChart :data="stackRows" index="h" :config="dense.catCfg" stacked height="100%" @pick="(i) => log('area', i)" />
      </Card>
      <Card class="k" title="分类 · DonutChart" description="右侧图例 value + %" fill>
        <DonutChart :data="donutData" legend="right" legend-value="both" center-label="今天" height="100%" @select="(k) => log('donut', k)" />
      </Card>
      <div class="k kcol">
        <KpiCard v-for="(k, i) in kpis" :key="k.label" :label="k.label" :value="k.value" :unit="k.unit" :delta="k.d" :color="k.color" size="md" fill>
          <template #spark><Sparkline :values="kpiSpark(i)" :color="k.color" fill :dot="false" :stroke-width="1.5" /></template>
        </KpiCard>
      </div>
      <Card class="k" title="应用排行 · MeterTable" description="meter + Δ + sparkline" fill>
        <MeterTable :rows="meterRows" share @select="(id) => log('meter', id)" />
      </Card>
      <Card class="k" title="时段热力 · HeatGrid 7×24" description="hover / pick (row, col)" fill>
        <HeatGrid :rows="heatRows" :values="heatVals" :highlight-row="6" legend @pick="(e) => log('heat', [e.row, e.col, e.value])" />
      </Card>
      <Card class="k" title="本周 vs 上周 · LineChart" description="dashed comparison" fill>
        <LineChart :data="wkRows" index="d" :config="wkCfg" dots area height="100%" />
      </Card>
      <Card class="k" title="网页覆盖 · RadialBarChart" description="percent 单弧" fill>
        <RadialBarChart :percent="34" color="var(--web)" center-label="网页" :thickness="16" />
      </Card>
      <Card class="k" title="网站 · MeterTable" description="web 颜色" fill>
        <MeterTable :rows="siteRows" color="var(--web)" :meter-height="5" />
      </Card>
      <Card class="k" title="近一年 · CalendarHeatmap" description="53 周 · 少 → 多" fill>
        <CalendarHeatmap ref="calRef" :data="calData" @pick="(e) => log('cal', [e.date, e.value])">
          <template #footer-left>共 {{ calRef?.activeDays ?? 0 }} 天有记录</template>
        </CalendarHeatmap>
      </Card>
      <Card class="k" title="作息节律 · RadarChart" description="星期日均" fill>
        <RadarChart :axes="radarAxes" :series="radarDense" height="100%" :dots="false" />
      </Card>
      <Card class="k" title="分类趋势 · AreaChart percent" description="30 天 100% 堆叠" fill>
        <AreaChart :data="trendRows" index="d" :config="dense.catCfg" percent :legend="false" height="100%" />
      </Card>
      <Card class="k" title="ScatterChart" description="天数 × 日均（气泡 = 总时长）" fill>
        <ScatterChart :points="scatterPts" x-label="使用天数" y-label="日均" :x-format="(v) => v + '天'" median @select="(id) => log('scatter', id)" />
      </Card>
      <Card class="k" title="BarChart · 少量使用" description="vertical / MeterBar" fill>
        <BarChart :data="weekRows" index="d" :config="weekCfg" height="100%" />
        <MeterBar :value="62" color="var(--chart-5)" :height="8" label="62%" />
      </Card>
    </div>

    <div class="g">
      <!-- 11-shadcn-bento: shadcn chart cards -->
      <section class="s12 sc">
        <KpiCard label="屏幕时间" value="11h 18m" :delta="12.5" trend="比昨天多 2h 31m" note="近 4 周日均 9h 4m" />
        <KpiCard label="深夜 0–5 点" value="42m" :delta="-20" trend="比上周少 18m" note="本周 3 天有深夜使用" />
        <KpiCard label="用过的应用" value="23" unit="个" :delta="4.5" trend="新增 2 个" note="近 30 天 61 个" />
        <KpiCard label="网页时长" value="3h 2m" :delta="null" trend="浏览器覆盖 86%" trend-dir="none" note="其中 GitHub 最多">
          <template #spark><Sparkline :values="sparkVals" :height="28" :dot="false" /></template>
        </KpiCard>
      </section>
      <Card class="s8" title="屏幕时间" description="今天每小时 · 应用与网页" trend="比昨天多 2h 31m" note="近 4 周日均 9h 4m">
        <template #action><Segmented v-model="kpiKey" :options="kpiOpts" size="sm" /></template>
        <div style="height: 220px">
          <BarChart
            :data="hourRows"
            index="hour"
            :config="kpiKey === 'app' ? hourCfg : [appWebCfg[1]]"
            ticks="hour"
            :active="selBar11"
            :titles="hourRows.map((r) => r.hour + ':00')"
            @select="(i) => (selBar11 = selBar11 === i ? null : i)"
          />
        </div>
      </Card>
      <Card class="s4" title="分类" description="今天" trend="未分类 55%" trend-dir="none" note="共 5 个分类有记录" footer-center>
        <div style="height: 220px">
          <DonutChart :data="donutData" :center-value="durShort(donutTotal)" center-label="今天" legend="right" />
        </div>
      </Card>
      <Card class="s4" title="Bar Chart – Multiple" description="本周 vs 上周" trend="比上周多 5.2%" note="周一至周日">
        <div style="height: 180px"><BarChart :data="weekRows" index="d" :config="weekCfg" /></div>
      </Card>
      <Card class="s4" title="Bar Chart – Stacked + Legend" description="应用 + 网页" trend="网页占 23%" trend-dir="none" note="今天每小时">
        <div style="height: 180px"><BarChart :data="hourRows" index="hour" :config="appWebCfg" stacked ticks="hour" /></div>
      </Card>
      <Card class="s4" title="Bar Chart – Label" description="本周每天" trend="周五最多" trend-dir="none" note="单位：小时">
        <div style="height: 180px"><BarChart :data="weekRows" index="d" :config="[weekCfg[0]]" labels="outside" /></div>
      </Card>
      <Card class="s4" title="Bar Chart – Custom Label" description="应用排行（名称在内，时长在外）" trend="VS Code 最多" trend-dir="none" note="今天">
        <div style="height: 200px"><BarChart :data="appRows" index="name" :config="appCfg" layout="horizontal" labels="inside" /></div>
      </Card>
      <Card class="s4" title="Bar Chart – Horizontal" description="应用排行 · 图标槽" trend="Top 6" trend-dir="none" note="今天">
        <div style="height: 200px">
          <BarChart :data="appRows" index="name" :config="appCfg" layout="horizontal" labels="outside">
            <template #label="{ row }"><span class="gico" />{{ row.name }}</template>
          </BarChart>
        </div>
      </Card>
      <Card class="s4" title="Bar Chart – Negative" description="本周 vs 上周 每天差值" trend="比上周少 2h" trend-dir="down" note="周一至周日">
        <div style="height: 200px"><BarChart :data="negRows" index="d" :config="[{ key: 'diff', label: '差值' }]" labels="outside" /></div>
      </Card>
      <Card class="s6" title="Area Chart – Stacked" description="近 30 天 · 应用 + 网页" trend="比上月多 5.2%" note="近 30 天">
        <AreaChart :data="monthRows" index="day" :config="appWebCfg" stacked :y-axis="false" :height="200" />
      </Card>
      <Card class="s3" title="Line Chart" description="近 30 天应用" trend="Trending up" note="近 30 天">
        <LineChart :data="monthRows" index="day" :config="[appWebCfg[0]]" :height="180" />
      </Card>
      <Card class="s3" title="Radial Chart – Text" description="浏览器覆盖" trend="覆盖 86%" trend-dir="none" note="其余为无法识别的标签页" footer-center>
        <div style="height: 180px"><RadialBarChart :data="radialData" :total="100" center-value="86%" center-label="覆盖" /></div>
      </Card>
      <section class="s12 row">
        <Badge variant="delta" :delta="12.5" /><Badge variant="delta" :delta="-20" /><Badge variant="delta" :delta="0" /><Badge variant="delta" :delta="null" />
        <Badge variant="default">默认</Badge><Badge variant="outline">outline</Badge><Badge variant="secondary">secondary</Badge>
      </section>
      <!-- 09-shadcn: new components -->
      
      <section class="c s6">
        <h2>AreaChart · 应用 + 网页（30 天，平均线）</h2>
        <AreaChart :labels="monthLabels" :titles="monthTitles" :series="areaSeries" avg :selected="selArea" :height="200" @pick="(i) => { selArea = selArea === i ? null : i; log('area', i); }" />
      </section>
      <section class="c s3">
        <h2>RadialBar · 分类 / 单弧 270°</h2>
        <div style="height: 132px"><RadialBar :items="radialItems" legend @select="log('radial', $event)" /></div>
        <div class="row" style="margin-top: 6px">
          <RadialBar :items="radialOne" :total="36000" :size="96" :sweep="270" center-label="应用占比" />
          <RadialBar :items="[]" :size="72" />
        </div>
      </section>
      <section class="c s4">
        <h2>AreaChart · 堆叠 + 点</h2>
        <AreaChart :labels="monthLabels" :series="areaStack" stacked dots :height="190" />
      </section>
      <section class="c s4">
        <h2>AreaChart · line 本期 vs 上期</h2>
        <AreaChart :labels="monthLabels" :series="areaPrev" variant="line" dots :height="190" />
      </section>
      <section class="c s4">
        <h2>RadarChart · 星期</h2>
        <RadarChart :axes="WEEK_SHORT" :titles="['周一','周二','周三','周四','周五','周六','周日']" :series="radarWeek" :height="190" @pick="log('radar', $event)" />
      </section>
      <section class="c s4">
        <h2>BarList · 应用（图标槽 + 占比）</h2>
        <BarList :items="barListItems" share :selected="selBl" @select="(id) => { selBl = selBl === id ? null : id; log('barlist', id); }" />
      </section>
      <section class="c s4">
        <h2>BarList · 分类颜色 solid</h2>
        <BarList :items="barListCat" fill="solid" :row-height="22" />
        <h2 style="margin-top: 10px">BarList · 空</h2>
        <BarList :items="[]" />
      </section>
      <section class="c s4">
        <h2>RadarChart · 分类 circle / 空</h2>
        <RadarChart :axes="['开发','办公','娱乐','沟通','设计','学习']" :series="radarCats" shape="circle" :height="160" />
        <RadarChart :axes="WEEK_SHORT" :series="[]" :height="60" />
      </section>
      <section class="c s12">
        <h2>分类颜色归一化（旧 DB 颜色 → 对比度安全，保留饱和度）</h2>
        <div class="row">
          <span v-for="c in legacyColors" :key="c" class="swatch">
            <i :style="{ background: c }" /><i :style="{ background: normalizeColor(c) }" /><code>{{ c }}</code>
          </span>
        </div>
        <div class="row">
          <span v-for="(c, i) in palette()" :key="i" class="swatch"><i :style="{ background: c }" /><code>chart-{{ i + 1 }}</code></span>
          <span class="swatch"><i v-for="(c, i) in heatRamp('move')" :key="'h' + i" :style="{ background: c }" /><code>heat</code></span>
          <span class="swatch"><i v-for="(c, i) in heatRamp('stand')" :key="'w' + i" :style="{ background: c }" /><code>heat web</code></span>
        </div>
      </section>
      <section class="c s4">
        <h2>ScreenTimeBars · 30 天 / 无 y 轴 / 空</h2>
        <div style="height: 120px">
          <ScreenTimeBars
            :labels="yearBuckets.slice(0, 30).map((b) => String(Number(b.time.slice(8, 10))))"
            :values="yearBuckets.slice(0, 30).map((b) => b.seconds)"
            color="var(--web, var(--stand))"
            series-name="网页"
            :avg="12000"
            unit="day"
          />
        </div>
        <div style="height: 70px"><ScreenTimeBars :labels="WEEK_SHORT" :values="kpiWeek" unit="day" :y-axis="false" /></div>
        <div style="height: 60px"><ScreenTimeBars :labels="WEEK_SHORT" :stacks="[]" unit="day" /></div>
      </section>
      
      



      

      
      
      <section class="c s3">
        <h2>Sparkline</h2>
        <div class="row"><Sparkline :values="sparkVals" :width="88" :height="30" /><Sparkline :values="sparkVals.slice().reverse()" color="var(--web, var(--stand))" :width="70" :height="18" :area="false" /><Sparkline :values="[0, 0, 0]" :width="70" :height="18" /></div>
        <Sparkline :values="sparkVals" :height="36" />
      </section>

      


      
      

      
      

      <section class="c s12">
        <h2>YearCalendar</h2>
        <YearCalendar :buckets="yearBuckets" :year="year" @pick="log('cal', $event)" />
      </section>



      <section class="c s6">
        <h2>
          Histogram
          <button class="mini" @click="metric = metric === 'count' ? 'seconds' : 'count'">{{ metric === "count" ? "按次数" : "按时长" }}</button>
        </h2>
        <Histogram :buckets="hist" :metric="metric" @pick="log('hist', $event)" />
      </section>

      
      <section class="c s4">
        <h2>MiniBars</h2>
        <MiniBars
          :values="[7200, 9000, 8100, 10800, 6000, 2400, 1800]"
          :labels="WEEK_SHORT"
          :highlight="(new Date().getDay() + 6) % 7"
          :titles="WEEK_SHORT.map((w) => '周' + w)"
          @pick="log('mini', $event)"
        />
        <MiniBars :values="todayHours" :labels="todayHours.map((_, i) => (i % 6 ? '' : String(i)))" :height="90" />
      </section>
      <section class="c s4">
        <h2>periodBarOption（Chart）</h2>
        <Chart :option="barOpt" :height="200" :callout="barCallout" :selected="selBar" axis-click @axisclick="(i: number) => { selBar = i; log('axis', i); }" />
      </section>

      
    </div>
  </div>
</template>

<style scoped>
.sc {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 12px;
}
.s8 { grid-column: span 8; }
.gico {
  display: inline-block;
  width: 14px;
  height: 14px;
  border-radius: 3px;
  background: var(--muted);
  border: 1px solid var(--border);
  flex: none;
}
.gal {
  background: var(--background);
  min-height: 100%;
  max-width: 1440px;
  margin: 0 auto;
  padding: 12px 20px 40px;
}
.gal-head {
  display: flex;
  align-items: baseline;
  gap: 12px;
  height: 36px;
}
h1 {
  font-size: 15px;
  font-weight: 600;
  margin: 0;
}
.d12 {
  display: grid;
  grid-template-columns: repeat(12, minmax(0, 1fr));
  grid-auto-rows: 168px;
  gap: 8px;
  margin-bottom: 16px;
}
.d12 > .k {
  grid-column: span 3;
  min-width: 0;
  min-height: 0;
}
.d12 > .k:first-child {
  grid-column: span 6;
}
.d12 > .kcol {
  grid-row: span 2;
  display: grid;
  grid-template-rows: repeat(4, minmax(0, 1fr));
  gap: 8px;
}
.sw12 {
  display: inline-flex;
  gap: 2px;
}
.sw12 i {
  width: 12px;
  height: 12px;
  border-radius: 2px;
}
.mini.on {
  background: var(--foreground);
  color: var(--background);
}
.mbento {
  display: grid;
  grid-template-columns: repeat(12, minmax(0, 1fr));
  grid-template-rows: repeat(3, 150px);
  gap: 10px;
  margin-bottom: 2px;
}
.mt {
  display: flex;
  flex-direction: column;
  gap: 4px;
  min-width: 0;
  min-height: 0;
  padding: 12px 14px;
  background: var(--card);
  border: 1px solid var(--border);
  border-radius: 12px;
}
.mt-label {
  font-size: 11px;
  color: var(--muted-foreground);
}
.hero { grid-column: 1 / span 6; grid-row: 1 / span 2; }
.hours { grid-column: 7 / span 6; grid-row: 1; }
.wk { grid-column: 7 / span 3; grid-row: 2; }
.web { grid-column: 10 / span 3; grid-row: 2; }
.cats { grid-column: 1 / span 6; grid-row: 3; gap: 10px; }
.s1 { grid-column: 7 / span 3; grid-row: 3; }
.s2 { grid-column: 10 / span 3; grid-row: 3; }
.hero-chart {
  flex: 1;
  min-height: 0;
  margin-top: 4px;
}
.swatch {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  font-size: 10.5px;
  color: var(--muted-foreground);
}
.swatch i {
  width: 16px;
  height: 16px;
  border-radius: 3px;
  border: 1px solid var(--border);
}
.swatch code {
  margin-left: 4px;
}
.muted {
  font-size: 11px;
  color: var(--muted-foreground);
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}
.g {
  display: grid;
  grid-template-columns: repeat(12, minmax(0, 1fr));
  gap: 12px;
}
.c {
  background: var(--card);
  border: 1px solid var(--border);
  border-radius: 12px;
  padding: 14px 16px;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.s3 { grid-column: span 3; }
.s4 { grid-column: span 4; }
.s6 { grid-column: span 6; }
.s12 { grid-column: span 12; }
h2 {
  font-size: 12.5px;
  font-weight: 600;
  margin: 0;
  display: flex;
  align-items: center;
  gap: 8px;
}
.row {
  display: flex;
  align-items: center;
  gap: 12px;
  flex-wrap: wrap;
}
.mini {
  font: inherit;
  font-size: 11px;
  font-weight: 400;
  height: 20px;
  padding: 0 6px;
  border: 1px solid var(--border);
  border-radius: 4px;
  background: var(--card);
  color: var(--foreground);
  cursor: pointer;
}
.empties {
  display: grid;
  grid-template-columns: repeat(6, minmax(0, 1fr));
  gap: 12px;
}
.empties > * {
  border: 1px dashed var(--border);
  border-radius: 6px;
}
</style>
