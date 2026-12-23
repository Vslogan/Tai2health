<script setup lang="ts">
// 设置 · shadcn, dense + colourful (12-dense-varied §6: keep the layout, apply §3 density and §2 colour). The page keeps
// its three-column layout —
//   [sticky index: brand card + shadcn sidebar nav] [shadcn cards = header + content + grouped rows + footer] [一览 ≥1360px]
// Every section has an accent (a palette var, SECTION_ACCENT) that colours its title square, its row icon tiles and its
// index icon, so every card carries colour. Chart types on the page: area (数据 › 记录概况 by month, export / clear
// ranges as dashed bands), radial bar (记录覆盖), radar (一览 › 每周节律), sparklines (一览 KPI cards), horizontal
// stacked bars (行为 › 规则概况) and tiny daily bars (range previews). 外观 = theme only (配色/主题色 removed).
// All colours are CSS vars / chart tokens, so a palette roll re-themes the page live.
// Every change auto-saves (debounced). A header search filters rows across all groups.
import { computed, nextTick, onBeforeUnmount, onMounted, provide, reactive, ref, watch } from "vue";
import { useRoute } from "vue-router";
import { open } from "@tauri-apps/plugin-dialog";
import { api, type AppInfo, type Config } from "../lib/api";
import { state, fail, saveConfig, toast } from "../lib/store";
import { confirm, copyText } from "../lib/ui";
import { openLegacyImport } from "../lib/legacy";
import { ymd, today, addDays, dur } from "../lib/time";
import { Button, EmptyState, IconButton, SearchInput, Select, Skeleton, Switch, type SelectOption } from "../components/ui";
import { durShort } from "../lib/charts";
import { change } from "../lib/time";
import Icon from "../components/Icon.vue";
import LogoMark from "../components/LogoMark.vue";
import StringList from "../components/StringList.vue";
import SettingSection from "../components/settings/SettingSection.vue";
import SettingRow from "../components/settings/SettingRow.vue";
import ThemePicker from "../components/settings/ThemePicker.vue";
import DateRange from "../components/settings/DateRange.vue";
import LinkGroups from "../components/settings/LinkGroups.vue";
import PresenceDialog from "../components/settings/PresenceDialog.vue";
import ReminderDialog from "../components/settings/ReminderDialog.vue";
import AlarmDialog from "../components/settings/AlarmDialog.vue";
import SettingsGlance from "../components/settings/SettingsGlance.vue";
import RuleStats from "../components/settings/RuleStats.vue";
import UsageHistory from "../components/settings/UsageHistory.vue";
import RangeBars from "../components/settings/RangeBars.vue";
import CardTrend from "../components/settings/CardTrend.vue";
import { reloadUsage, sliceDays, useUsage } from "../components/settings/usage";
import { QUERY_KEY, VIS_KEY } from "../components/settings/context";
import { useWindowWidth } from "../components/apps/useWindowWidth";

const route = useRoute();
const usage = useUsage();
const clone = (c: Config): Config => JSON.parse(JSON.stringify(c));

const cfg = ref<Config | null>(state.config ? clone(state.config) : null);
const info = ref<AppInfo | null>(null);
const infoBusy = ref(false);

// ------------------------------------------------------------------ auto-save
const saving = ref(false);
const savedFlash = ref(false);
let timer: number | undefined;
let flashTimer: number | undefined;
let pending: Config | null = null;
let syncing = false; // true while cfg is replaced from outside (do not echo back a save)

async function doSave() {
  clearTimeout(timer);
  timer = undefined;
  const c = pending;
  pending = null;
  if (!c) return;
  saving.value = true;
  try {
    await saveConfig(c);
    savedFlash.value = true;
    clearTimeout(flashTimer);
    flashTimer = window.setTimeout(() => (savedFlash.value = false), 1200);
    refreshInfo();
  } catch (e) {
    fail(e);
  } finally {
    saving.value = false;
  }
}
function schedule(c: Config, delay = 300) {
  pending = clone(c);
  clearTimeout(timer);
  timer = window.setTimeout(doSave, delay);
}
watch(
  cfg,
  (c, old) => {
    if (!c || !old || syncing) return;
    // Theme should feel instant.
    const g = state.config?.General;
    const themeChanged = !!g && g.Theme !== c.General.Theme;
    schedule(c, themeChanged ? 60 : 300);
  },
  { deep: true },
);
// Config edited elsewhere (context menu ignore / whitelist / link actions) → pull it in when nothing is pending.
watch(
  () => state.config,
  (sc) => {
    if (!sc || pending || saving.value) return;
    if (cfg.value && JSON.stringify(sc) === JSON.stringify(cfg.value)) return;
    syncing = true;
    cfg.value = clone(sc);
    nextTick(() => (syncing = false));
  },
);

async function refreshInfo(manual = false) {
  infoBusy.value = true;
  try {
    info.value = await api.info(manual);
    if (manual) toast(info.value.webServerRunning ? "网站统计服务运行中" : "服务仍未启动", info.value.webServerRunning ? "info" : "error");
  } catch (e) {
    if (manual) fail(e);
  } finally {
    infoBusy.value = false;
  }
}

// ------------------------------------------------------------------ options
const PAGES: SelectOption<number>[] = [
  { value: 0, label: "概览", icon: "home" },
  { value: 1, label: "应用", icon: "app" },
  { value: 2, label: "网站", icon: "globe" },
  { value: 3, label: "分类", icon: "tag" },
];
const range = (n: number): SelectOption<number>[] => Array.from({ length: n }, (_, i) => ({ value: i, label: String(i + 1) }));
const FREQ = range(10); // C# GeneralModel Options "1..10" (stored as index 0–9)
const MORE = range(30);
const THEME_NAMES = ["浅色", "深色", "跟随系统"];

// ------------------------------------------------------------------ search
const query = ref("");
// ≥900px the search box sits in the sticky left index, between the Tai card and the section list (owner: "搜索应该放到
//红框这里，而不是右侧"); narrower the index collapses into a chip row, so the search stays in the header row.
const ww = useWindowWidth();
const idxSearch = computed(() => ww.value >= 900);
provide(QUERY_KEY, query);
const vis = reactive(new Map<string, boolean>());
provide(VIS_KEY, vis);
const hidden = computed(() => new Set(SECTIONS.filter((s) => vis.get(s.id) === false).map((s) => s.id as string)));
const noMatch = computed(() => !!query.value.trim() && hidden.value.size === SECTIONS.length);

// ------------------------------------------------------------------ index (left)
const SECTIONS = [
  { id: "general", label: "常规", icon: "settings" },
  { id: "appearance", label: "外观", icon: "sun" },
  { id: "startup", label: "启动", icon: "power" },
  { id: "overview", label: "概览", icon: "home" },
  { id: "web", label: "网站统计", icon: "globe" },
  { id: "behavior", label: "行为", icon: "eyeoff" },
  { id: "reminders", label: "健康提醒", icon: "heart" },
  { id: "alarms", label: "定时闹钟", icon: "clock" },
  { id: "links", label: "关联", icon: "link" },
  { id: "data", label: "数据", icon: "database" },
  { id: "about", label: "关于", icon: "info" },
] as const satisfies readonly { id: string; label: string; icon: string }[];
type SectionId = (typeof SECTIONS)[number]["id"];
/** Section accent colours (palette vars → live re-theme). */
const SECTION_ACCENT: Record<SectionId, string> = {
  general: "var(--chart-7)",
  appearance: "var(--chart-6)",
  startup: "var(--chart-5)",
  overview: "var(--chart-1)",
  web: "var(--web)",
  behavior: "var(--chart-3)",
  reminders: "var(--chart-2)",
  alarms: "var(--chart-8)",
  links: "var(--chart-4)",
  data: "var(--chart-2)",
  about: "var(--chart-8)",
};

/** Small right-aligned status per index item (iOS sidebar "detail"). */
const indexDetail = computed<Partial<Record<SectionId, { t: string; c?: string; dot?: boolean }>>>(() => {
  const c = cfg.value;
  if (!c) return {};
  const b = c.Behavior;
  const live = c.Links.filter((l) => l.ProcessList.length >= 2).length;
  return {
    appearance: { t: THEME_NAMES[c.General.Theme] ?? "跟随系统" },
    startup: { t: c.General.IsStartatboot ? "自启" : "关" },
    web: !c.General.IsWebEnabled
      ? { t: "关" }
      : info.value
        ? info.value.webServerRunning
          ? { t: "运行中", c: "var(--success)", dot: true }
          : info.value.sandbox
            ? { t: "测试实例" }
            : { t: "未启动", c: "var(--destructive)", dot: true }
        : { t: "…" },
    behavior: { t: String(b.IgnoreProcessList.length + b.IgnoreURLList.length) },
    links: { t: c.Links.length ? `${live}/${c.Links.length}` : "0" },
    about: { t: info.value ? `v${info.value.version}` : "" },
  };
});

// ------------------------------------------------------------------ 摄像头在座检测（2.0.1）
const reminderDialog = ref(false);
const alarmDialog = ref(false);
/** 闹钟一句话总结：几条开着、最近的下次在什么时候。 */
const alarmSummary = computed(() => {
  const al = cfg.value?.Alarm;
  if (!al) return "";
  if (!al.IsEnabled) return "已关闭";
  const on = al.Items.filter((i) => i.IsEnabled).length;
  if (!on) return "还没配 cron";
  const manual = al.Items.filter((i) => i.IsEnabled && i.Action === "manual").length;
  return `${on} 条${manual ? ` · ${manual} 条必须手动关` : ""}`;
});
/** 健康提醒一句话总结（规则开着几条、什么形式、几段勿扰）：不查后端，纯看当前配置。 */
const reminderSummary = computed(() => {
  const r = cfg.value?.Reminders;
  if (!r) return "";
  if (!r.IsEnabled) return "已关闭";
  const on = Object.values(r.Rules).filter((x) => x.IsEnabled).length;
  const form = { banner: "横幅", card: "卡片", sheet: "遮罩", os: "系统通知" }[r.Style.Form] ?? r.Style.Form;
  const where = { center: "屏幕正中", mouse: "跟随鼠标", custom: "自定义位置" }[r.Style.Anchor] ?? r.Style.Anchor;
  return `${on} 条规则 · ${form} · ${where}${r.Quiet.Dnd.length ? ` · 勿扰 ${r.Quiet.Dnd.length} 段` : ""}`;
});

const presenceDialog = ref(false);
const presenceState = ref<string>("");
const presenceError = ref("");
let presenceTimer: number | undefined;
async function refreshPresence() {
  if (!cfg.value?.Presence.IsEnabled) {
    presenceState.value = "";
    presenceError.value = "";
    return;
  }
  try {
    const s = await api.presenceState();
    presenceError.value = s.error ?? "";
    presenceState.value = s.guess
      ? `${s.guess === "present" ? "有人" : s.guess === "absent" ? "无人" : "判不出来"} · 占比 ${(s.score * 100).toFixed(0)}% · 已抓 ${s.frames} 帧${s.cameraOn ? " · 摄像头开着" : ""}`
      : s.cameraOn
        ? "摄像头已开，等待第一帧"
        : "空闲到点后才开摄像头";
  } catch (e) {
    presenceError.value = typeof e === "string" ? e : String(e);
  }
}
watch(
  () => [state.tick, state.status.state, cfg.value?.Presence.IsEnabled] as const,
  () => {
    window.clearTimeout(presenceTimer);
    presenceTimer = window.setTimeout(refreshPresence, 1200);
  },
);

const STATUS_TEXT: Record<string, string> = { tracking: "正在记录", idle: "空闲", away: "离开中", locked: "已锁屏", paused: "已暂停记录", error: "记录出错" };
const statusText = computed(() => STATUS_TEXT[state.status.state] ?? "空闲");

// ------------------------------------------------------------------ scroll spy
const active = ref<SectionId>("general");
const root = ref<HTMLElement>();
let scroller: HTMLElement | null = null;
let lockUntil = 0;
let raf = 0;

function sectionEl(id: string) {
  return document.getElementById(`s-${id}`);
}
function go(id: string, smooth = true) {
  if (!SECTIONS.some((s) => s.id === id)) return;
  if (hidden.value.has(id)) query.value = "";
  nextTick(() => {
    const el = sectionEl(id);
    if (!el) return;
    active.value = id as SectionId;
    lockUntil = Date.now() + (smooth ? 700 : 0);
    el.scrollIntoView({ behavior: smooth ? "smooth" : "auto", block: "start" });
    // Update the URL without a router navigation (App keys pages by path; a navigation would remount).
    history.replaceState(history.state, "", `#/settings#${id}`);
  });
}
function onScroll() {
  if (raf) return;
  raf = requestAnimationFrame(() => {
    raf = 0;
    if (!scroller || Date.now() < lockUntil) return;
    const top = scroller.getBoundingClientRect().top + 60;
    let cur: SectionId = SECTIONS[0].id;
    for (const s of SECTIONS) {
      const el = sectionEl(s.id);
      if (el && !hidden.value.has(s.id) && el.getBoundingClientRect().top <= top) cur = s.id;
    }
    if (scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 4) cur = SECTIONS[SECTIONS.length - 1].id;
    active.value = cur;
  });
}
function findScroller(el: HTMLElement | null): HTMLElement | null {
  for (let p = el?.parentElement; p; p = p.parentElement) {
    const o = getComputedStyle(p).overflowY;
    if (o === "auto" || o === "scroll") return p;
  }
  return null;
}
function attachScroll() {
  if (scroller) return;
  scroller = findScroller(root.value ?? null);
  scroller?.addEventListener("scroll", onScroll, { passive: true });
}
async function jumpToHash() {
  const h = (route.hash || "").replace(/^#/, "");
  if (!h || !SECTIONS.some((s) => s.id === h)) return;
  await nextTick();
  requestAnimationFrame(() => go(h, false));
}

onMounted(async () => {
  attachScroll();
  refreshInfo();
  if (!cfg.value) {
    try {
      const c = await api.config();
      syncing = true;
      cfg.value = c;
      await nextTick();
      syncing = false;
    } catch (e) {
      fail(e);
    }
  }
  jumpToHash();
});
onBeforeUnmount(() => {
  scroller?.removeEventListener("scroll", onScroll);
  cancelAnimationFrame(raf);
  clearTimeout(flashTimer);
  if (pending) doSave(); // flush a change made <300ms before leaving
});

// ------------------------------------------------------------------ data
const t0 = today();
const expStart = ref(ymd(new Date(t0.getFullYear(), t0.getMonth(), 1)));
const expEnd = ref(ymd(t0));
const clearStart = ref(ymd(addDays(t0, -30)));
const clearEnd = ref(ymd(t0));
const exporting = ref(false);
const clearing = ref(false);

/** Inclusive day count of a yyyy-MM-dd range (0 when invalid). */
function days(s: string, e: string): number {
  if (!s || !e || s > e) return 0;
  return Math.round((new Date(e + "T00:00:00").getTime() - new Date(s + "T00:00:00").getTime()) / 86400000) + 1;
}
const expDays = computed(() => days(expStart.value, expEnd.value));
const clearDays = computed(() => days(clearStart.value, clearEnd.value));

async function exportData() {
  if (expStart.value > expEnd.value) return toast("开始日期不能晚于结束日期", "error");
  const dir = await open({ directory: true, title: "选择导出位置" });
  if (typeof dir !== "string") return;
  exporting.value = true;
  try {
    const files = await api.exportData(dir, expStart.value, expEnd.value);
    toast(`已导出 ${files.length} 个文件`);
    api.openPath(dir).catch(() => {});
  } catch (e) {
    fail(e);
  } finally {
    exporting.value = false;
  }
}
async function clearData() {
  if (clearStart.value > clearEnd.value) return toast("开始日期不能晚于结束日期", "error");
  const ok = await confirm(
    "清空数据",
    `确定清空 ${clearStart.value} 至 ${clearEnd.value}（${clearDays.value} 天）的全部应用与网页统计吗？此操作无法撤销。`,
    { ok: "清空", danger: true },
  );
  if (!ok) return;
  clearing.value = true;
  try {
    await api.clearRange(clearStart.value, clearEnd.value);
    state.tick++;
    reloadUsage();
    toast("已清空");
  } catch (e) {
    fail(e);
  } finally {
    clearing.value = false;
  }
}
async function copyDir() {
  if (!info.value) return;
  try {
    await copyText(info.value.dataDir);
    toast("已复制路径");
  } catch (e) {
    fail(e);
  }
}
function openDir() {
  if (info.value) api.openPath(info.value.dataDir).catch(fail);
}
/** `<data root>\Log` (the data dir is the root: Data/, Log/, AppIcons/ ... sit side by side). */
const logDir = computed(() => (info.value ? `${info.value.dataDir.replace(/[\\/]+$/, "")}\\Log` : ""));
function openLogDir() {
  if (logDir.value) api.openPath(logDir.value).catch(fail);
}
const copyingDiag = ref(false);
async function copyDiagnostics() {
  copyingDiag.value = true;
  try {
    await copyText(await api.diagnosticsText());
    toast("已复制，贴到 issue 前请看一眼（含应用名、网站域名和文件路径）");
  } catch (e) {
    fail(e);
  } finally {
    copyingDiag.value = false;
  }
}
const openUrl = (u: string) => api.openUrl(u).catch(fail);
/** Extension install pages (#294 #388): Chrome / Edge = the store links of the 1.x discussion, Firefox = the repo folder. */
const EXT_CHROME = "https://github.com/Planshit/Tai/discussions/279";
const EXT_FIREFOX = "https://github.com/woijfwefw/Tai/tree/master/WebExtensions/Firefox";

// ------------------------------------------------------------------ 清空已忽略应用的记录 (#383)
const clearingIgnored = ref(false);
const ignoreRules = computed(() => {
  const b = cfg.value?.Behavior;
  return !!b && [...b.IgnoreProcessList, ...b.IgnoreURLList].some((s) => s.trim());
});
async function clearIgnored() {
  if (pending) await doSave(); // the backend matches the saved lists
  clearingIgnored.value = true;
  try {
    const d = await api.ignoredData();
    const parts = [
      ...(d.apps ? [`${d.apps} 个应用（共 ${dur(d.appSeconds)}）`] : []),
      ...(d.sites ? [`${d.sites} 个网站（共 ${dur(d.siteSeconds)}）`] : []),
    ];
    if (!parts.length) {
      toast("已忽略的应用和网址没有记录");
      return;
    }
    const ok = await confirm(
      "清空已忽略应用的记录",
      `忽略名单匹配到 ${parts.join("、")}，将删除它们的全部记录。应用和网站本身会保留。此操作无法撤销。`,
      { ok: "清空", danger: true },
    );
    if (!ok) return;
    const r = await api.clearIgnored();
    state.tick++;
    reloadUsage();
    toast(`已清空 ${r.apps + r.sites} 项的记录`);
  } catch (e) {
    fail(e);
  } finally {
    clearingIgnored.value = false;
  }
}

const expRows = computed(() => sliceDays(usage.days.value, expStart.value, expEnd.value));
const clearRows = computed(() => sliceDays(usage.days.value, clearStart.value, clearEnd.value));
const ranges = computed(() => [
  ...(expDays.value ? [{ start: expStart.value, end: expEnd.value, tone: "primary" as const, label: "导出" }] : []),
  ...(clearDays.value ? [{ start: clearStart.value, end: clearEnd.value, tone: "danger" as const, label: "清空" }] : []),
]);
const ruleRows = computed(() => {
  const b = cfg.value?.Behavior;
  if (!b) return [];
  return [
    { key: "ignore-app", label: "忽略应用", list: b.IgnoreProcessList },
    { key: "ignore-url", label: "忽略网址", list: b.IgnoreURLList },
    { key: "whitelist", label: "白名单", list: b.ProcessWhiteList, off: !b.IsWhiteList },
  ];
});
function pickRule(key: string) {
  const el = document.querySelector(`[data-rule="${key}"]`);
  el?.scrollIntoView({ behavior: "smooth", block: "center" });
}

/** 数据 card footer: last 30 days vs the 30 before (apps + web). */
const dataTrend = computed(() => {
  if (usage.loading.value) return { text: "载入中…", dir: "flat" as const };
  const { cur, prev } = usage.window(30);
  const tot = (rows: { app: number; web: number }[]) => rows.reduce((s, r) => s + r.app + r.web, 0);
  const c = tot(cur);
  const p = tot(prev);
  const d = change(c, p);
  if (d === null) return { text: `近 30 天记录 ${durShort(c)}`, dir: "flat" as const };
  if (d === 0) return { text: "近 30 天与前 30 天持平", dir: "flat" as const };
  return { text: `近 30 天比前 30 天${d > 0 ? "多" : "少"} ${Math.abs(d)}%`, dir: d > 0 ? ("up" as const) : ("down" as const) };
});

const saveText = computed(() => (saving.value ? "保存中…" : savedFlash.value ? "已保存" : "更改会自动保存"));
const REGEX_FOOT = "条目包含 ^ $ . * + ? ( ) [ ] { } | \\ 等字符时按正则表达式匹配，如 ^steam.*、C:\\\\Games\\\\.*；双击条目可编辑，可导入/导出 JSON。";
</script>

<template>
  <div ref="root" class="page st-page">
    <div class="page-header">
      <h1 class="page-title">设置</h1>
      <span class="save" :class="{ saving, saved: savedFlash && !saving }">
        <span v-if="saving" class="spin" />
        <Icon v-else-if="savedFlash" name="check" :size="12" />
        {{ saveText }}
      </span>
      <!-- ≥900px the search lives in the left index under the Tai card; narrower here -->
      <div v-if="!idxSearch" class="hd-r">
        <SearchInput v-model="query" size="sm" :width="200" placeholder="搜索设置" hotkey />
      </div>
    </div>

    <div class="layout">
      <!-- ============================== index -->
      <nav class="idx" aria-label="设置分区">
        <button type="button" class="brand" @click="go('about')">
          <LogoMark :size="30" :paused="state.status.state === 'paused'" />
          <span class="b-t">
            <span class="b-n">Tai</span>
            <span class="b-s">
              <span class="b-dot" :class="state.status.state" />{{ statusText }}<template v-if="info"> · v{{ info.version }}</template>
            </span>
          </span>
        </button>
        <SearchInput v-if="idxSearch" v-model="query" class="idx-search" width="100%" placeholder="搜索设置" hotkey />
        <div class="ilist">
          <button
            v-for="s in SECTIONS"
            :key="s.id"
            type="button"
            class="ni"
            :class="{ on: active === s.id, off: hidden.has(s.id) }"
            :aria-current="active === s.id ? 'true' : undefined"
            @click="go(s.id)"
          >
            <Icon :name="s.icon" :size="14" class="ni-i" :style="{ color: SECTION_ACCENT[s.id] }" />
            <span class="ni-l">{{ s.label }}</span>
            <span
              v-if="indexDetail[s.id]?.t"
              class="ni-d tnum"
              :style="indexDetail[s.id]?.c ? { color: indexDetail[s.id]?.c } : undefined"
            >
              <span v-if="indexDetail[s.id]?.dot" class="ni-dot" />{{ indexDetail[s.id]?.t }}
            </span>
          </button>
        </div>
      </nav>

      <!-- ============================== groups -->
      <div v-if="!cfg" class="col">
        <div v-for="g in 3" :key="g" class="sk-g">
          <Skeleton :width="56" :height="10" />
          <div class="sk-grp">
            <div v-for="i in 3" :key="i" class="sk-row">
              <Skeleton :width="22" :height="22" :radius="5" />
              <div class="sk-l"><Skeleton :width="110" :height="11" /><Skeleton :width="200" :height="9" /></div>
              <Skeleton :width="28" :height="16" :radius="4" />
            </div>
          </div>
        </div>
      </div>

      <div v-else class="col">
        <EmptyState v-if="noMatch" size="sm" icon="search" :title="`没有与「${query.trim()}」匹配的设置`" />

        <!-- 常规 -->
        <SettingSection id="general" :accent="SECTION_ACCENT.general" title="常规" description="启动页与窗口">
          <SettingRow icon="home" label="默认页面" description="启动后打开的页面" keywords="启动页 首页">
            <template #control>
              <Select v-model="cfg.General.StartPage" :options="PAGES" size="sm" :width="104" placement="bottom-end" />
            </template>
          </SettingRow>
          <SettingRow icon="max" label="记住窗口大小" description="下次打开时恢复上次的窗口尺寸" keywords="窗口 尺寸">
            <template #control><Switch v-model="cfg.General.IsSaveWindowSize" size="sm" /></template>
          </SettingRow>
        </SettingSection>

        <!-- 外观 -->
        <SettingSection
          id="appearance"
          :accent="SECTION_ACCENT.appearance"
          title="外观"
          description="深浅色主题"
          footer="配色取自 Tai 的 logo（橙 · 藏青 · 红 · 琥珀）；应用和网站的图表颜色取自各自图标。顶栏的太阳 / 月亮按钮也能切换主题。"
        >
          <SettingRow icon="moon" label="主题" :description="`当前：${THEME_NAMES[cfg.General.Theme] ?? '跟随系统'}${cfg.General.Theme === 2 ? '，随 Windows 深浅色自动切换' : ''}`" keywords="深色 浅色 暗色 夜间 跟随系统 外观">
            <template #control><ThemePicker v-model="cfg.General.Theme" /></template>
          </SettingRow>
        </SettingSection>

        <!-- 启动 -->
        <SettingSection id="startup" :accent="SECTION_ACCENT.startup" title="启动" description="开机自启与托盘" footer="关闭窗口只会隐藏到托盘，统计不会中断。">
          <SettingRow icon="power" label="开机自启动" description="登录 Windows 后在后台启动" keywords="自启 开机">
            <template #control><Switch v-model="cfg.General.IsStartatboot" size="sm" /></template>
          </SettingRow>
          <SettingRow icon="app" label="启动时显示主界面" description="关闭后，开机自启时只在托盘中运行" keywords="托盘 窗口" :disabled="!cfg.General.IsStartatboot">
            <template #control><Switch v-model="cfg.General.IsStartupShowMainWindow" size="sm" /></template>
          </SettingRow>
        </SettingSection>

        <!-- 概览 -->
        <SettingSection id="overview" :accent="SECTION_ACCENT.overview" title="概览" description="概览页显示的条目数" footer="控制概览页「常用应用」图标条与应用排行显示的条目数。">
          <SettingRow icon="grid" label="常用应用数量" description="概览页顶部图标条显示的应用数" keywords="常用">
            <template #control>
              <Select v-model="cfg.General.IndexPageFrequentUseNum" :options="FREQ" size="sm" :width="64" placement="bottom-end" />
            </template>
          </SettingRow>
          <SettingRow icon="list" label="排行显示数量" description="概览页应用排行的行数" keywords="排行 排名">
            <template #control>
              <Select v-model="cfg.General.IndexPageMoreNum" :options="MORE" size="sm" :width="64" placement="bottom-end" />
            </template>
          </SettingRow>
        </SettingSection>

        <!-- 网站统计 -->
        <SettingSection id="web" :accent="SECTION_ACCENT.web" title="网站统计" description="浏览器扩展与本机服务" footer="浏览器扩展通过本机端口 8908 与 Tai 通信，数据只保存在本机。">
          <SettingRow icon="globe" label="启用网站浏览统计" keywords="浏览器 扩展 插件 网页 安装 chrome edge firefox 火狐">
            <template #description>
              需要安装浏览器扩展：<button type="button" class="lnk" @click="openUrl(EXT_CHROME)">Chrome / Edge</button> ·
              <button type="button" class="lnk" @click="openUrl(EXT_FIREFOX)">Firefox</button>
            </template>
            <template #control><Switch v-model="cfg.General.IsWebEnabled" size="sm" /></template>
          </SettingRow>
          <SettingRow
            v-if="cfg.General.IsWebEnabled"
            icon="activity"
            :tone="info && !info.webServerRunning && !info.sandbox ? 'danger' : 'neutral'"
            label="服务状态"
            keywords="端口 8908 websocket 服务"
          >
            <template #description>
              <span v-if="!info" class="stt muted"><span class="sd idle" />检测中…</span>
              <span v-else-if="info.webServerRunning" class="stt ok"><span class="sd" />运行中 · <span class="mono">ws://127.0.0.1:8908</span></span>
              <span v-else-if="info.sandbox" class="stt muted"><span class="sd idle" />测试实例不启动服务</span>
              <span v-else-if="info.webError === 'inUse'" class="stt bad"><span class="sd" />未启动 · 端口 8908 被其他程序占用，关掉后点刷新</span>
              <span v-else-if="info.webError === 'reserved'" class="stt bad"><span class="sd" />未启动 · 端口 8908 被系统保留或无权限（常见于开了 WSL / Hyper-V），详情见日志</span>
              <span v-else class="stt bad"><span class="sd" />未启动 · 详情见日志</span>
            </template>
            <template #control>
              <Button size="sm" variant="ghost" icon="refresh" :loading="infoBusy" @click="refreshInfo(true)">刷新</Button>
            </template>
          </SettingRow>
        </SettingSection>

        <!-- 行为 -->
        <SettingSection id="behavior" :accent="SECTION_ACCENT.behavior" title="行为" description="离开检测与过滤规则" :footer="REGEX_FOOT">
          <template #chart><RuleStats :rows="ruleRows" @pick="pickRule" /></template>
          <SettingRow icon="coffee" label="离开时停止计时" description="5 分钟无键鼠操作且没有声音播放时视为离开；锁屏、睡眠时始终停止计时" keywords="离开 空闲 睡眠 锁屏">
            <template #control><Switch v-model="cfg.Behavior.IsSleepWatch" size="sm" /></template>
          </SettingRow>
          <SettingRow
            icon="camera"
            label="摄像头在座检测"
            :description="cfg.Presence.IsEnabled ? '键鼠只空闲一会儿就后台看一眼摄像头，标定区域里没人立刻算离座' : '默认关闭：开启后会在你短暂离开时打开摄像头一帧（不保存画面、不联网）'"
            keywords="摄像头 在座 离座 空闲 专注 presence 标定 人体"
            :detail="presenceState"
            :stack="cfg.Presence.IsEnabled"
            @click="cfg.Presence.IsEnabled && (presenceDialog = true)"
          >
            <template #control><Switch v-model="cfg.Presence.IsEnabled" size="sm" /></template>
            <template v-if="cfg.Presence.IsEnabled" #default>
              <div class="pv">
                <span v-if="presenceError" class="pv-err">{{ presenceError }}</span>
                <Button size="sm" icon="camera" @click="presenceDialog = true">标定区域与参数…</Button>
                <span class="pv-hint">
                  区域 {{ (cfg.Presence.Roi.W * 100).toFixed(0) }}×{{ (cfg.Presence.Roi.H * 100).toFixed(0) }}% ·
                  空闲 {{ cfg.Presence.IdleSecs }}s 后看 · 连续 {{ cfg.Presence.Confirm }} 次无人即离座 ·
                  参考值 {{ cfg.Presence.Reference ? (cfg.Presence.Reference * 100).toFixed(0) + "%" : "未标定" }}
                </span>
              </div>
            </template>
          </SettingRow>
          <SettingRow icon="filter" label="统计里不算已忽略的应用" description="概览、排行、图表和分类总时长里去掉忽略名单中的应用；明细页仍可显示" keywords="忽略 统计 排行 总时长">
            <template #control><Switch v-model="cfg.General.HideIgnoredInStats" size="sm" /></template>
          </SettingRow>
          <SettingRow data-rule="ignore-app" icon="eyeoff" label="忽略应用" description="匹配进程名或完整路径，支持正则表达式" :keywords="`忽略 进程 正则 ${cfg.Behavior.IgnoreProcessList.join(' ')}`" stack>
            <StringList
              v-model="cfg.Behavior.IgnoreProcessList"
              placeholder="进程名，如 notepad，或正则表达式"
              file-name="ignore-process.json"
              empty-text="没有忽略的应用"
              io
            />
          </SettingRow>
          <SettingRow data-rule="ignore-url" icon="globe" label="忽略网址" description="匹配域名或网址，支持正则表达式" :keywords="`忽略 网址 域名 正则 ${cfg.Behavior.IgnoreURLList.join(' ')}`" stack>
            <StringList
              v-model="cfg.Behavior.IgnoreURLList"
              placeholder="域名，如 example.com，或正则表达式"
              file-name="ignore-url.json"
              empty-text="没有忽略的网址"
              io
            />
          </SettingRow>
          <SettingRow
            icon="trash"
            tone="danger"
            label="清空已忽略应用的记录"
            :description="cfg.Behavior.IgnoreURLList.some((s) => s.trim()) ? '删除忽略名单匹配到的应用和网址的全部记录' : '删除忽略名单匹配到的应用的全部记录'"
            keywords="忽略 清空 删除 记录 清除"
          >
            <template #control>
              <Button size="sm" variant="destructive" icon="trash" :loading="clearingIgnored" :disabled="!ignoreRules" @click="clearIgnored">清空…</Button>
            </template>
          </SettingRow>
          <SettingRow
            data-rule="whitelist"
            icon="shield"
            label="白名单模式"
            description="开启后只统计白名单中的应用"
            :keywords="`白名单 ${cfg.Behavior.ProcessWhiteList.join(' ')}`"
            :stack="cfg.Behavior.IsWhiteList"
          >
            <template #control><Switch v-model="cfg.Behavior.IsWhiteList" size="sm" /></template>
            <StringList
              v-if="cfg.Behavior.IsWhiteList"
              v-model="cfg.Behavior.ProcessWhiteList"
              placeholder="进程名或正则表达式"
              file-name="whitelist.json"
              empty-text="白名单为空时不统计任何应用"
              io
            />
          </SettingRow>
        </SettingSection>

        <!-- 健康提醒 -->
        <SettingSection
          id="reminders"
          :accent="SECTION_ACCENT.reminders"
          title="健康提醒"
          description="久坐、眼睛、手腕、喝水与夜深"
          footer="提醒只在界面上停留，不记录任何输入内容；今天说过什么只存在内存里，重启即清，不进数据库。"
        >
          <SettingRow
            icon="heart"
            label="健康提醒"
            description="到点弹一条横幅、卡片或遮罩；横幅和卡片都不抢焦点，正在打字的手不会被打断"
            keywords="提醒 久坐 起身 眼睛 远眺 手腕 打字 喝水 夜深 遮罩 横幅 勿扰 snooze reminder"
            :detail="reminderSummary"
            :stack="cfg.Reminders.IsEnabled"
            @click="cfg.Reminders.IsEnabled && (reminderDialog = true)"
          >
            <template #control><Switch v-model="cfg.Reminders.IsEnabled" size="sm" /></template>
            <template v-if="cfg.Reminders.IsEnabled" #default>
              <div class="pv">
                <Button size="sm" icon="bell" @click="reminderDialog = true">规则、样式与勿扰…</Button>
                <span class="pv-hint">{{ reminderSummary }} · 改动随设置自动保存</span>
              </div>
            </template>
          </SettingRow>
        </SettingSection>

        <!-- 定时闹钟 -->
        <SettingSection
          id="alarms"
          :accent="SECTION_ACCENT.alarms"
          title="定时闹钟"
          description="按 cron 到点弹一条，可提前挂倒计时"
          footer="闹钟与健康提醒各自独立（配置里的 Alarm 节），只是共用同一个弹层窗口。cron 按本机时间算，标准五段：分 时 日 月 周，支持 * , - / 和英文名（mon、jan…），不支持秒和年。"
        >
          <SettingRow
            icon="clock"
            label="定时闹钟"
            description="到点弹卡片、横幅或遮罩；也可以提前几分钟挂一个倒计时，时间到必须点掉才走"
            keywords="闹钟 cron 定时 倒计时 提醒 交表 休息 每小时"
            :detail="alarmSummary"
            :stack="cfg.Alarm.IsEnabled && cfg.Alarm.Items.length > 0"
            @click="cfg.Alarm.IsEnabled && (alarmDialog = true)"
          >
            <template #control><Switch v-model="cfg.Alarm.IsEnabled" size="sm" /></template>
            <template v-if="cfg.Alarm.IsEnabled" #default>
              <div class="pv">
                <Button size="sm" icon="plus" @click="alarmDialog = true">闹钟与样式…</Button>
                <span class="pv-hint">{{ alarmSummary }} · 每条旁边会显示「下次」是几点</span>
              </div>
            </template>
          </SettingRow>
        </SettingSection>

        <!-- 关联 -->
        <SettingSection id="links" :accent="SECTION_ACCENT.links" title="关联" :description="`${cfg.Links.length} 组 · ${cfg.Links.filter((l) => l.ProcessList.length >= 2).length} 组生效`" footer="关联中的任一应用在前台计时时，同组其他正在运行的应用也会同步计时，例如写代码时同时统计终端。同步计的时间只显示在该应用的详情里，不算进总时长。每组至少需要两个进程名才会生效。">
          <LinkGroups v-model="cfg.Links" />
        </SettingSection>

        <!-- 数据 -->
        <SettingSection id="data" :accent="SECTION_ACCENT.data" title="数据" description="记录概况、导入、导出与清空">
          <template #chart>
            <UsageHistory
              :months="usage.months.value"
              :loading="usage.loading.value"
              :recorded="usage.recorded.value"
              :first="usage.first.value"
              :totals="usage.totals.value"
              :ranges="ranges"
            />
          </template>
          <SettingRow icon="download" label="导出数据" keywords="导出 csv excel 备份">
            <template #description>
              <span class="tnum">{{ expDays ? `${expDays} 天` : "日期范围无效" }}</span>
            </template>
            <template #control>
              <DateRange v-model:start="expStart" v-model:end="expEnd">
                <Button size="sm" variant="primary" icon="download" :loading="exporting" :disabled="expStart > expEnd" @click="exportData">导出</Button>
              </DateRange>
            </template>
            <RangeBars v-if="expDays" :rows="expRows" :loading="usage.loading.value" />
          </SettingRow>
          <SettingRow icon="trash" tone="danger" label="清空数据" keywords="删除 清除 清空">
            <template #description>
              <span class="tnum">{{ clearDays ? `${clearDays} 天的应用与网页统计` : "日期范围无效" }}</span>
            </template>
            <template #control>
              <DateRange v-model:start="clearStart" v-model:end="clearEnd">
                <Button size="sm" variant="destructive" icon="trash" :loading="clearing" :disabled="clearStart > clearEnd" @click="clearData">清空</Button>
              </DateRange>
            </template>
            <RangeBars v-if="clearDays" :rows="clearRows" :loading="usage.loading.value" tone="danger" />
          </SettingRow>
          <SettingRow icon="upload" label="从 1.x 导入" description="复制旧版的记录、图标和设置，旧版文件不会改动" keywords="导入 旧版 1.x 迁移 升级">
            <template #control>
              <Button size="sm" icon="upload" @click="openLegacyImport">导入…</Button>
            </template>
          </SettingRow>
          <SettingRow icon="folder" label="数据目录" :keywords="`目录 路径 文件夹 ${info?.dataDir ?? ''}`">
            <template #description>
              <span class="mono path ellipsis" :title="info?.dataDir">{{ info?.dataDir ?? "…" }}</span>
            </template>
            <template #control>
              <IconButton icon="copy" title="复制路径" size="sm" :disabled="!info" @click="copyDir" />
              <Button size="sm" icon="folderopen" :disabled="!info" @click="openDir">打开</Button>
            </template>
          </SettingRow>
          <template #footer>
            <CardTrend
              :text="dataTrend.text"
              :dir="dataTrend.dir"
              sub="导出为 CSV（每日、时段、网页三个文件）；清空无法撤销，建议先导出备份。图中虚线框为当前选择的范围。"
            />
          </template>
        </SettingSection>

        <!-- 关于 -->
        <SettingSection id="about" :accent="SECTION_ACCENT.about" title="关于" description="版本与反馈" footer="关闭窗口只会隐藏到托盘；退出后将停止统计。">
          <SettingRow keywords="tai 版本 关于 rust tauri" class="about-row">
            <template #label>
              <span class="about">
                <LogoMark :size="40" />
                <span class="ab-t">
                  <span class="ab-n">Tai</span>
                  <span class="ab-d">在 Windows 上统计软件使用时长和网站浏览时长</span>
                  <span class="ab-v tnum">版本 {{ info?.version ?? "…" }} · Rust + Tauri</span>
                </span>
              </span>
            </template>
          </SettingRow>
          <SettingRow icon="code" label="项目主页" description="github.com/woijfwefw/Tai" keywords="github 主页" clickable external @click="openUrl('https://github.com/woijfwefw/Tai')" />
          <SettingRow icon="message" label="问题反馈" description="提交 Bug 或功能建议" keywords="issues bug 反馈" clickable external @click="openUrl('https://github.com/woijfwefw/Tai/issues')" />
          <SettingRow icon="file" label="日志" description="每天一个文件，保留 30 天" keywords="日志 log 排查 诊断">
            <template #control>
              <Button size="sm" icon="folderopen" :disabled="!info" @click="openLogDir">打开日志目录</Button>
            </template>
          </SettingRow>
          <SettingRow icon="copy" label="诊断信息" description="版本、系统、开关状态和最近 200 行日志，反馈问题时附上" keywords="诊断 日志 反馈 issue 排查">
            <template #control>
              <Button size="sm" icon="copy" :disabled="copyingDiag" @click="copyDiagnostics">复制诊断信息</Button>
            </template>
          </SettingRow>
          <SettingRow icon="power" tone="danger" label="退出 Tai" description="退出后将停止统计" keywords="退出 关闭">
            <template #control>
              <Button size="sm" variant="destructive" icon="power" @click="api.quit()">退出</Button>
            </template>
          </SettingRow>
        </SettingSection>
        <div class="tail" />
      </div>

      <!-- 摄像头标定窗口（2.0.1）：只有开着功能才会挂上 -->
      <PresenceDialog v-if="cfg" v-model:open="presenceDialog" :presence="cfg.Presence" />
      <ReminderDialog v-if="cfg" v-model:open="reminderDialog" :reminders="cfg.Reminders" />
      <AlarmDialog v-if="cfg" v-model:open="alarmDialog" :alarm="cfg.Alarm" />

      <!-- ============================== glance (wide) -->
      <div class="side">
        <SettingsGlance v-if="cfg" :cfg="cfg" :info="info" @go="go" />
        <div v-else class="sk-grp sk-side"><Skeleton :count="8" :height="10" /></div>
      </div>
    </div>
  </div>
</template>

<style scoped>
/* ---------------------------------------------------------------- header */
.save {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: var(--fs-sm);
  color: var(--subtle-foreground);
  transition: color var(--dur-2);
}
.save.saving {
  color: var(--muted-foreground);
}
.save.saved {
  color: var(--success);
}
.spin {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--primary);
  animation: pulse 1.2s ease-in-out infinite;
}
@keyframes pulse {
  50% {
    opacity: 0.3;
  }
}
.hd-r {
  margin-left: auto;
  display: flex;
  align-items: center;
  gap: 6px;
}

/* ---------------------------------------------------------------- layout */
.layout {
  display: grid;
  grid-template-columns: 184px minmax(0, 760px) 280px;
  justify-content: center;
  gap: 12px;
  align-items: start;
}
.col {
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-width: 0;
  padding-top: 4px;
}
.side {
  position: sticky;
  top: calc(var(--subheader-h) + 8px);
  padding-top: 4px;
  min-width: 0;
}
/* search: full index width, between the Tai card and the section list; sticks with the index. 34px — a real
   control next to the 50px Tai card, not a thin 28px strip */
.idx .idx-search {
  flex: none;
  height: 34px;
}
/* content scrolls under the sticky header through a short fade, never as a half-cut line of text */
.st-page > .page-header::after {
  content: "";
  position: absolute;
  left: 0;
  right: 0;
  top: 100%;
  height: 12px;
  background: linear-gradient(var(--background), color-mix(in oklab, var(--background) 0%, transparent));
  pointer-events: none;
}
.tail {
  height: 40vh; /* lets the last sections scroll to the top so the index can highlight them */
}

/* ---------------------------------------------------------------- index */
.idx {
  position: sticky;
  top: calc(var(--subheader-h) + 8px);
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding-top: 4px;
  min-width: 0;
}
.brand {
  display: flex;
  align-items: center;
  gap: 9px;
  padding: 8px 10px;
  border: 1px solid var(--card-border, var(--border));
  border-radius: var(--card-radius);
  background: var(--card);
  text-align: left;
  transition: border-color var(--dur-1);
}
.brand:hover {
  border-color: color-mix(in oklab, var(--border) 60%, var(--muted-foreground));
}
.b-t {
  display: flex;
  flex-direction: column;
  min-width: 0;
}
.b-n {
  font-size: 13px;
  font-weight: 600;
  line-height: 18px;
}
.b-s {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 11px;
  color: var(--muted-foreground);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.b-dot {
  flex: none;
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--subtle-foreground);
}
.b-dot.tracking {
  background: var(--success);
}
.b-dot.away {
  background: var(--warning);
}
.b-dot.paused {
  background: var(--negative);
}
.b-dot.error {
  background: var(--destructive);
}
.ilist {
  display: flex;
  flex-direction: column;
  gap: 1px;
}
/* shadcn sidebar menu button */
.ni {
  display: flex;
  align-items: center;
  gap: 8px;
  height: 28px;
  padding: 0 8px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  font-size: 12px;
  color: var(--foreground);
  text-align: left;
  transition: background var(--dur-1), color var(--dur-1), opacity var(--dur-2);
}
.ni:hover {
  background: var(--muted);
}
.ni.on {
  background: var(--muted);
  font-weight: 500;
}
.ni-i {
  flex: none;
  transition: color 200ms;
}
.ni.off {
  opacity: 0.35;
}
.ni-l {
  flex: 1;
  min-width: 0;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.ni-d {
  flex: none;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  max-width: 76px;
  overflow: hidden;
  font-size: 11px;
  color: var(--muted-foreground);
  white-space: nowrap;
}
.ni-dot {
  width: 5px;
  height: 5px;
  border-radius: 50%;
  background: currentColor;
}

/* ---------------------------------------------------------------- rows */
.stt {
  display: inline-flex;
  align-items: center;
  gap: 5px;
}
.stt.ok {
  color: var(--muted-foreground);
}
.stt.ok .sd {
  background: var(--success);
}
.stt.bad {
  color: var(--destructive);
}
.sd {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: currentColor;
}
.sd.idle {
  background: var(--subtle-foreground);
}
.stt.muted {
  color: var(--muted-foreground);
}
.pv {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  padding: 2px 0 8px;
}
.pv-hint {
  font-size: var(--fs-xs);
  color: var(--muted-foreground);
  line-height: 15px;
}
.pv-err {
  font-size: var(--fs-xs);
  color: var(--destructive);
}
/* inline text link inside a row description */
.lnk {
  padding: 0;
  border: 0;
  background: none;
  font: inherit;
  color: var(--primary);
  cursor: pointer;
}
.lnk:hover {
  text-decoration: underline;
}
.path {
  display: block;
  max-width: 380px;
  font-size: 11px;
  color: var(--muted-foreground);
  user-select: text;
}
.about-row :deep(.main) {
  padding: 10px 0;
}
.about {
  display: flex;
  align-items: center;
  gap: 12px;
  min-width: 0;
}
.ab-t {
  display: flex;
  flex-direction: column;
  min-width: 0;
}
.ab-n {
  font-size: 16px;
  font-weight: 700;
  line-height: 22px;
  letter-spacing: -0.01em;
}
.ab-d {
  font-size: 11px;
  color: var(--muted-foreground);
}
.ab-v {
  margin-top: 1px;
  font-size: 11px;
  color: var(--muted-foreground);
}

/* ---------------------------------------------------------------- skeleton */
.sk-g {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding-left: 12px;
}
.sk-grp {
  margin-left: -12px;
  border: 1px solid var(--card-border, var(--border));
  border-radius: var(--card-radius);
  background: var(--card);
  padding: 0 14px;
}
.sk-side {
  margin-left: 0;
  padding: 10px 12px;
}
.sk-row {
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 36px;
  border-bottom: 1px solid var(--border);
}
.sk-row:last-child {
  border-bottom: 0;
}
.sk-l {
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 4px;
}

/* ---------------------------------------------------------------- responsive */
@media (max-width: 1359px) {
  /* no right column: the cards take the rest of the width, so no empty gutter left of the index */
  .layout {
    grid-template-columns: 176px minmax(0, 1fr);
  }
  .side {
    display: none;
  }
}
@media (max-width: 899px) {
  .layout {
    grid-template-columns: minmax(0, 1fr);
    gap: 8px;
  }
  .idx {
    top: var(--subheader-h);
    z-index: 5;
    padding: 4px 0 6px;
    background: var(--background);
  }
  .brand {
    display: none;
  }
  .ilist {
    flex-direction: row;
    gap: 4px;
    overflow-x: auto;
    scrollbar-width: none;
  }
  .ni {
    flex: none;
    height: 28px;
    padding: 0 10px 0 8px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--card);
    font-size: 12px;
  }
  .ni.on {
    background: var(--muted);
  }
  .ni-d {
    display: none;
  }
}
</style>
