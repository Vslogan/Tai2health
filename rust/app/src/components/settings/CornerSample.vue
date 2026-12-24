<script setup lang="ts">
// The sample under 设置 › 外观 › 圆角: a small overview in real size, built from the real overview cards with made-up
// data, so it shows what the picked corners look like. Nothing in it can be clicked.
import { t, type Key } from "../../i18n";
import { dateText } from "../../i18n/fmt";
import { durShort } from "../../lib/charts";
import { TreemapChart } from "../charts";
import Icon from "../Icon.vue";
import LogoMark from "../LogoMark.vue";
import AppRank from "../overview/AppRank.vue";
import BCard from "../overview/BCard.vue";
import DeltaBadge from "../overview/DeltaBadge.vue";
import Fill from "../overview/Fill.vue";
import MonthBars from "../overview/MonthBars.vue";
import ScreenChart from "../overview/ScreenChart.vue";
import { Segmented } from "../ui";
import { computed } from "vue";

const NAV: Key[] = ["nav.overview", "nav.apps", "nav.categories", "nav.settings"];
const UNITS: Key[] = ["period.unit.day", "period.unit.week", "period.unit.month", "period.unit.year"];
const opts = (keys: Key[]) => keys.map((k, i) => ({ value: i, label: t(k) }));

const night = Array<number>(8).fill(0);
const secs = (minutes: number[]) => [...night, ...minutes].map((m) => m * 60);
const HOURS = secs([12, 41, 55, 38, 20, 33, 52, 47, 50, 28, 15, 36, 49, 44, 22, 5]);
const WEB = secs([5, 14, 18, 9, 8, 10, 12, 15, 11, 7, 5, 12, 10, 8, 4, 0]);
const CHAT = secs([2, 6, 9, 5, 7, 11, 4, 6, 12, 5, 3, 8, 6, 14, 10, 5]);
/** App on top in each hour from 8:00. */
const TOP = [1, 1, 0, 0, 2, 0, 0, 0, 0, 3, 2, 1, 4, 4, 1, 5];
const layers = [HOURS.map((s, h) => s - WEB[h] - CHAT[h]), WEB, CHAT].map((values, i) => ({ id: i + 1, name: "", color: `var(--chart-${i + 1})`, values }));
const total = HOURS.reduce((a, b) => a + b, 0);

const APPS: { name: Key; min: number; prev: number }[] = [
  { name: "set.corner.app.editor", min: 182, prev: 150 },
  { name: "set.corner.app.browser", min: 148, prev: 161 },
  { name: "set.corner.app.chat", min: 81, prev: 64 },
  { name: "set.corner.app.notes", min: 58, prev: 40 },
  { name: "set.corner.app.video", min: 46, prev: 74 },
  { name: "set.corner.app.music", min: 32, prev: 0 },
];
const apps = computed(() =>
  APPS.map((a, i) => ({ id: i + 1, name: t(a.name), icon: "", value: a.min * 60, prev: a.prev * 60, color: `var(--chart-${i + 1})`, cat: "" })),
);
const strip = computed(() => HOURS.map((s, h) => (s ? { ...apps.value[TOP[h - 8]], seconds: s } : null)));

const SITES: [string, number][] = [["docs.example", 52], ["news.example", 38], ["video.example", 27], ["mail.example", 19], ["wiki.example", 12]];
const sites = SITES.map(([name, min], i) => ({ id: i, name, value: min * 60, color: `var(--chart-${i + 1})`, icon: "", kind: "site" as const, label: durShort(min * 60) }));

const months = computed(() =>
  [6.1, 5.8, 7.2, 6.6, 7.9, 7.1, 6.4, 8.3, 7.6, 6.9, 8.1, 7.4].map((h, i, all) => {
    const key = `2025-${String(i + 1).padStart(2, "0")}-01`;
    return { key, label: dateText("date.m", key), avg: h * 3600, lastYear: null, hi: i === all.length - 1, partial: false };
  }),
);
</script>

<template>
  <div class="smp" role="img" :aria-label="t('set.corner.sample')">
    <div class="in" inert>
      <div class="bar">
        <span class="who"><LogoMark :size="16" />{{ t("set.corner.sample") }}</span>
        <Segmented :model-value="0" :options="opts(NAV)" size="sm" />
        <Segmented class="unit" :model-value="0" :options="opts(UNITS)" size="sm" />
      </div>
      <div class="grid">
        <BCard class="a" :title="t('ov.screen.title')" :foot="t('ov.screen.webDur', { dur: durShort(WEB.reduce((a, b) => a + b, 0)) })">
          <template #meta>
            <span class="tot tnum">{{ durShort(total) }}</span>
            <DeltaBadge dir="up" text="+12%" />
          </template>
          <Fill v-slot="{ h }"><ScreenChart hourly :labels="HOURS.map((_, i) => String(i))" :layers="layers" :strip="strip" :height="h" /></Fill>
        </BCard>
        <BCard class="d" :title="t('ov.rank.title')">
          <template #right><span class="more">{{ t("common.all") }}<Icon name="right" :size="11" /></span></template>
          <Fill><AppRank :rows="apps" :total="total" prev-label="" :app-count="apps.length" /></Fill>
        </BCard>
        <BCard class="f" :title="t('common.sites')">
          <Fill v-slot="{ h }"><TreemapChart :items="sites" :height="h" /></Fill>
        </BCard>
        <BCard class="m" :title="t('ov.months.title')">
          <Fill v-slot="{ h }"><MonthBars :bars="months" :height="h" /></Fill>
        </BCard>
      </div>
    </div>
  </div>
</template>

<style scoped>
.smp {
  overflow: hidden;
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  background: var(--background);
}
.bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  height: 36px;
  padding: 0 8px;
  border-bottom: 1px solid var(--border);
}
.who {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: var(--fs-sm);
  color: var(--muted-foreground);
}
.grid {
  display: grid;
  gap: 8px;
  padding: 8px;
  grid-template-columns: repeat(12, minmax(0, 1fr));
  grid-template-rows: 176px 150px;
  grid-template-areas:
    "a a a a a a a d d d d d"
    "f f f f m m m m m m m m";
}
.a { grid-area: a; }
.d { grid-area: d; }
.f { grid-area: f; }
.m { grid-area: m; }
.tot {
  font-family: var(--font-display);
  font-size: 18px;
  font-weight: 700;
  line-height: 18px;
  letter-spacing: -0.02em;
}
/* same as in pages/Overview.vue */
.more {
  display: inline-flex;
  align-items: center;
  gap: 1px;
  height: 20px;
  padding: 0 6px;
  border: 1px solid var(--card-border);
  border-radius: 5px;
  font-size: 11px;
  font-weight: 500;
}
</style>
