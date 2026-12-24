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
import { open, save } from "@tauri-apps/plugin-dialog";
import { langs, t, tn } from "../i18n";
import T from "../i18n/T";
import { dateText } from "../i18n/fmt";
import { api, type AppInfo, type CategoryImport, type Config } from "../lib/api";
import { state, applySkin, fail, loadCategories, saveConfig, setLive, SYSTEM_FONT, toast } from "../lib/store";
import { applyCorners, canSquircle, CORNER } from "../lib/corners";
import { effectiveSkin, skinFullName } from "../lib/skins";
import { confirm, copyText } from "../lib/ui";
import { openLegacyImport } from "../lib/legacy";
import { backupLine, everyText, fileSize } from "../lib/backup";
import { ymd, today, addDays, dur } from "../lib/time";
import { Button, EmptyState, IconButton, Input, SearchInput, Segmented, Select, Skeleton, Slider, Switch, type SegOption, type SelectOption } from "../components/ui";
import { durShort } from "../lib/charts";
import { change } from "../lib/time";
import Icon from "../components/Icon.vue";
import LogoMark from "../components/LogoMark.vue";
import StringList from "../components/StringList.vue";
import SettingSection from "../components/settings/SettingSection.vue";
import SettingRow from "../components/settings/SettingRow.vue";
import CornerSample from "../components/settings/CornerSample.vue";
import SkinPicker from "../components/settings/SkinPicker.vue";
import DateRange from "../components/settings/DateRange.vue";
import LinkGroups from "../components/settings/LinkGroups.vue";
import PresenceDialog from "../components/settings/PresenceDialog.vue";
import HealthDialog from "../components/settings/HealthDialog.vue";
import AlarmDialog from "../components/settings/AlarmDialog.vue";
import SettingsGlance from "../components/settings/SettingsGlance.vue";
import ReminderRules from "../components/settings/ReminderRules.vue";
import RuleStats from "../components/settings/RuleStats.vue";
import UsageHistory from "../components/settings/UsageHistory.vue";
import RangeBars from "../components/settings/RangeBars.vue";
import CardTrend from "../components/settings/CardTrend.vue";
import { START_PAGES, statusName, themeName } from "../components/settings/names";
import { reloadUsage, sliceDays, useUsage } from "../components/settings/usage";
import { checkNow, openUpdate, setUpdateCheck, updateNews } from "../lib/update";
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
    // Theme and language should feel instant.
    const g = state.config?.General;
    const instant =
      !!g &&
      (g.Theme !== c.General.Theme ||
        g.ThemeSkin !== c.General.ThemeSkin ||
        g.DarkThemeSkin !== c.General.DarkThemeSkin ||
        g.Language !== c.General.Language);
    schedule(c, instant ? 60 : 300);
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

// ------------------------------------------------------------------ 1.x still starts with Windows
const oldAutostart = ref(false);
const oldBusy = ref(false);
onMounted(async () => {
  oldAutostart.value = await api.legacyAutostart().catch(() => false);
});
async function stopOldAutostart() {
  oldBusy.value = true;
  try {
    const r = await api.legacyDisableAutostart();
    if (r === "off") oldAutostart.value = false;
    toast(t(r === "off" ? "legacy.autostartOff" : r === "declined" ? "legacy.autostartDeclined" : "legacy.autostartFailed"), r === "off" ? "info" : "error");
  } catch (e) {
    fail(e);
  } finally {
    oldBusy.value = false;
  }
}

async function refreshInfo(manual = false) {
  infoBusy.value = true;
  try {
    info.value = await api.info(manual);
    if (manual) toast(t(info.value.webServerRunning ? "set.srv.toastOn" : "set.srv.toastOff"), info.value.webServerRunning ? "info" : "error");
  } catch (e) {
    if (manual) fail(e);
  } finally {
    infoBusy.value = false;
  }
}

// ------------------------------------------------------------------ options
const pages = computed<SelectOption<number>[]>(() => START_PAGES.map((p, i) => ({ value: i, label: t(p.label), icon: p.icon })));
const languages = computed<SelectOption<string>[]>(() => [
  { value: "", label: t("set.lang.system") },
  ...langs.value.map((l) => ({ value: l.code, label: l.name })),
]);
/** A code this version does not know counts as "follow Windows". */
const language = computed({
  get: () => languages.value.find((o) => o.value === cfg.value?.General.Language)?.value ?? "",
  set: (v) => (cfg.value!.General.Language = v),
});
const range = (n: number): SelectOption<number>[] => Array.from({ length: n }, (_, i) => ({ value: i, label: String(i + 1) }));
const FREQ = range(10); // C# GeneralModel Options "1..10" (stored as index 0–9)
const MORE = range(30);
const awayMinutes = computed<SelectOption<number>[]>(() => [1, 3, 5, 10, 15, 30].map((n) => ({ value: n, label: t("common.nMin", { n }) })));

const ZOOMS: SegOption<number>[] = [100, 110, 125].map((v) => ({ value: v, label: `${v}%` }));
const themes = computed<SegOption<number>[]>(() => [0, 1, 2].map((v) => ({ value: v, label: themeName(v) })));
/** Dark flag from cfg.Theme (not lagging state.dark) so a card click right after a theme click hits the right slot. */
const pickerDark = computed(() => {
  const m = cfg.value?.General.Theme ?? 2;
  return m === 1 || (m === 2 && state.dark);
});
/** True only when both light and dark slots resolve to Tai default (the logo palette). */
const defaultSkinActive = computed(() => {
  const g = cfg.value?.General;
  return effectiveSkin(g?.ThemeSkin, g?.DarkThemeSkin, false) === "" && effectiveSkin(g?.ThemeSkin, g?.DarkThemeSkin, true) === "";
});
/** SkinPicker model for the active light/dark slot. */
const skinSlot = computed<string>({
  get: () => {
    const g = cfg.value?.General;
    return effectiveSkin(g?.ThemeSkin, g?.DarkThemeSkin, pickerDark.value);
  },
  set: (v) => {
    if (!cfg.value) return;
    // Preview immediately; persistence runs through the cfg watcher above (60ms instant branch).
    if (pickerDark.value) cfg.value.General.DarkThemeSkin = v || "default";
    else cfg.value.General.ThemeSkin = v;
    applySkin(cfg.value.General.ThemeSkin, cfg.value.General.DarkThemeSkin, pickerDark.value);
  },
});
const colorSchemeDesc = computed(() => {
  const g = cfg.value?.General;
  const lf = effectiveSkin(g?.ThemeSkin, g?.DarkThemeSkin, false);
  const df = effectiveSkin(g?.ThemeSkin, g?.DarkThemeSkin, true);
  const light = skinFullName(lf, false) || t("set.colorScheme.default");
  const dark = skinFullName(df, true) || t("set.colorScheme.default");
  return t("set.colorScheme.d", { light, dark });
});

// ------------------------------------------------------------------ corners (外观)
const cornerShapes = computed<SegOption[]>(() => (["round", "squircle"] as const).map((v) => ({ value: v, label: t(`set.corner.${v}`) })));
const cornerShape = computed({
  get: () => (cfg.value?.General.IsSquircle ? "squircle" : "round"),
  set: (v) => (cfg.value!.General.IsSquircle = v === "squircle"),
});
const cornerChanged = computed(() => {
  const g = cfg.value?.General;
  return !!g && (g.CornerSize !== CORNER.default || g.IsSquircle);
});
function resetCorners() {
  Object.assign(cfg.value!.General, { CornerSize: CORNER.default, IsSquircle: false });
}
// While dragging, not only once it is saved. Also after a save: that one may be older than what the slider shows.
watch(
  () => [cfg.value?.General, state.config?.General].map((g) => `${g?.CornerSize} ${g?.IsSquircle}`).join(),
  () => cfg.value && applyCorners(cfg.value.General),
);

// ------------------------------------------------------------------ live display
/** Not a part of `cfg`: the tray and the display's own menu change it too. */
const live = computed(() => state.config?.Live);
const liveLines = computed<SelectOption<number>[]>(() => [
  { value: 0, label: t("set.live.line.app") },
  { value: 1, label: t("set.live.line.screen") },
]);

// ------------------------------------------------------------------ font (外观)
const fonts = computed<SegOption[]>(() => (["default", "system", "custom"] as const).map((v) => ({ value: v, label: t(`set.font.${v}`) })));
/** 自定义 picked: stays so while the name is still empty (saved as 默认). */
const customFont = ref(false);
let lastFont = ""; // the name comes back after a look at the other two
const fontMode = computed({
  get: () => {
    const f = cfg.value?.General.FontFamily.trim() ?? "";
    return customFont.value ? "custom" : !f ? "default" : f === SYSTEM_FONT ? "system" : "custom";
  },
  set: (m) => {
    const g = cfg.value!.General;
    if (fontMode.value === "custom") lastFont = g.FontFamily;
    customFont.value = m === "custom";
    g.FontFamily = m === "custom" ? lastFont : m === "system" ? SYSTEM_FONT : "";
  },
});
const fontName = computed({
  get: () => cfg.value?.General.FontFamily ?? "",
  set: (v: string | number) => {
    customFont.value = true;
    cfg.value!.General.FontFamily = String(v);
  },
});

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
  { id: "general", icon: "settings" },
  { id: "appearance", icon: "sun" },
  { id: "startup", icon: "power" },
  { id: "live", icon: "monitor" },
  { id: "overview", icon: "home" },
  { id: "web", icon: "globe" },
  { id: "behavior", icon: "eyeoff" },
  { id: "reminders", icon: "bell" },
  // 我们自己的两节：健康提醒 + 定时闹钟（主仓库的 `reminders` 是使用时长提醒，别混）
  { id: "health", icon: "heart" },
  { id: "alarms", icon: "clock" },
  { id: "links", icon: "link" },
  { id: "data", icon: "database" },
  { id: "about", icon: "info" },
] as const satisfies readonly { id: string; icon: string }[];
type SectionId = (typeof SECTIONS)[number]["id"];
/** Section accent colours (palette vars → live re-theme). */
const SECTION_ACCENT: Record<SectionId, string> = {
  general: "var(--chart-7)",
  appearance: "var(--chart-6)",
  startup: "var(--chart-5)",
  live: "var(--chart-7)",
  overview: "var(--chart-1)",
  web: "var(--web)",
  behavior: "var(--chart-3)",
  reminders: "var(--chart-6)",
  health: "var(--chart-2)",
  alarms: "var(--chart-8)",
  links: "var(--chart-4)",
  data: "var(--chart-2)",
  about: "var(--chart-8)",
};

/** Groups with at least two apps: the others do nothing. */
const liveLinks = computed(() => cfg.value?.Links.filter((l) => l.ProcessList.length >= 2).length ?? 0);
/** Small right-aligned status per index item (iOS sidebar "detail"). */
const indexDetail = computed<Partial<Record<SectionId, { t: string; c?: string; dot?: boolean }>>>(() => {
  const c = cfg.value;
  if (!c) return {};
  const b = c.Behavior;
  return {
    appearance: { t: themeName(c.General.Theme) },
    startup: { t: t(c.General.IsStartatboot ? "set.idx.autostart" : "set.idx.off") },
    live: { t: t(live.value?.Strip || live.value?.Panel ? "set.idx.on" : "set.idx.off") },
    web: !c.General.IsWebEnabled
      ? { t: t("set.idx.off") }
      : info.value
        ? info.value.webServerRunning
          ? { t: t("set.srv.on"), c: "var(--success)", dot: true }
          : info.value.sandbox
            ? { t: t("set.srv.test") }
            : { t: t("set.srv.off"), c: "var(--destructive)", dot: true }
        : { t: "…" },
    behavior: { t: String(b.IgnoreProcessList.length + b.IgnoreURLList.length) },
    reminders: { t: String(c.Reminders.filter((r) => r.Enabled).length) },
    links: { t: c.Links.length ? `${liveLinks.value}/${c.Links.length}` : "0" },
    data: c.Backup.IsEnabled && state.backup?.error ? { t: t("set.idx.backupFailed"), c: "var(--destructive)", dot: true } : undefined,
    about: updateNews.value ? { t: t("set.idx.update"), c: "var(--primary-text)", dot: true } : { t: info.value ? `v${info.value.version}` : "" },
  };
});

// ------------------------------------------------------------------ 我们自己的三件事：摄像头在座 / 健康提醒 / 定时闹钟
const healthDialog = ref(false);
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
const healthSummary = computed(() => {
  const r = cfg.value?.Health;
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
  // One row, not a section: from the notice about window titles.
  if (h === "titles") {
    query.value = "";
    await nextTick();
    return void requestAnimationFrame(() => pickRule("titles", "auto"));
  }
  if (!h || !SECTIONS.some((s) => s.id === h)) return;
  await nextTick();
  requestAnimationFrame(() => go(h, false));
}

// The notice can be clicked while this page is open.
watch(() => route.hash, jumpToHash);
onMounted(async () => {
  attachScroll();
  refreshInfo();
  countTitles();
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
  if (expStart.value > expEnd.value) return toast(t("set.range.wrong"), "error");
  const dir = await open({ directory: true, title: t("set.export.pick") });
  if (typeof dir !== "string") return;
  exporting.value = true;
  try {
    const files = await api.exportData(dir, expStart.value, expEnd.value);
    toast(tn("set.export.done", files.length));
    api.openPath(dir).catch(() => {});
  } catch (e) {
    fail(e);
  } finally {
    exporting.value = false;
  }
}
/** 复制为表格 (#183): the export range as tab-separated text. */
const tableDaily = ref(false);
const copyingTable = ref(false);
async function copyTable() {
  copyingTable.value = true;
  try {
    const text = await api.usageTable(expStart.value, expEnd.value, tableDaily.value);
    const rows = text.split("\n").length - 1; // the first line is the header
    if (!rows) return toast(t("common.noRecords"));
    await copyText(text);
    toast(tn("set.table.done", rows));
  } catch (e) {
    fail(e);
  } finally {
    copyingTable.value = false;
  }
}
async function clearData() {
  if (clearStart.value > clearEnd.value) return toast(t("set.range.wrong"), "error");
  const ok = await confirm(
    t("set.clear"),
    tn("set.clear.ask", clearDays.value, { a: dateText("date.iso", clearStart.value), b: dateText("date.iso", clearEnd.value) }),
    { ok: t("common.clear"), danger: true },
  );
  if (!ok) return;
  clearing.value = true;
  try {
    await api.clearRange(clearStart.value, clearEnd.value);
    countTitles();
    state.tick++;
    reloadUsage();
    toast(t("common.cleared"));
  } catch (e) {
    fail(e);
  } finally {
    clearing.value = false;
  }
}
/** Window titles: how many are recorded, and deleting them all. */
const titles = ref(0);
const clearingTitles = ref(false);
const countTitles = () => api.titleCount().then((n) => (titles.value = n), fail);
async function clearTitles() {
  if (!(await confirm(t("set.clearTitles"), t("set.clearTitles.ask"), { ok: t("common.clear"), danger: true }))) return;
  clearingTitles.value = true;
  try {
    await api.clearTitles();
    await countTitles();
    state.tick++;
    toast(t("common.cleared"));
  } catch (e) {
    fail(e);
  } finally {
    clearingTitles.value = false;
  }
}
/** Who switches it on here knows about it. */
function setTitles(on: boolean) {
  const b = cfg.value!.Behavior;
  b.IsWindowTitleEnabled = on;
  if (on) b.IsTitleNoticeShown = true;
}
/** Category files (#207). */
const JSON_FILES = [{ name: "JSON", extensions: ["json"] }];
const catBusy = ref<"" | "in" | "out">("");
const hasCats = computed(() => state.categories.length + state.webCategories.length > 0);
async function exportCats() {
  try {
    const path = await save({ filters: JSON_FILES, defaultPath: "tai-categories.json" });
    if (!path) return;
    catBusy.value = "out";
    await api.exportCategories(path);
    toast(t("set.cats.exported"));
  } catch (e) {
    fail(e);
  } finally {
    catBusy.value = "";
  }
}
function catsText(r: CategoryImport): string {
  const items = [r.apps ? tn("common.nApps", r.apps) : "", r.sites ? tn("common.nSites", r.sites) : ""].filter(Boolean);
  return [
    r.categories && tn("set.cats.new", r.categories),
    r.rules && tn("set.cats.rules", r.rules),
    items.length && t("set.cats.sort", { what: items.length > 1 ? t("set.cats.both", { a: items[0], b: items[1] }) : items[0] }),
    r.mappedSites && tn("set.cats.mapped", r.mappedSites),
    r.kept && tn("set.cats.kept", r.kept),
    r.skippedRules && tn("set.cats.skipped", r.skippedRules),
  ]
    .filter(Boolean)
    .join("\n");
}
async function importCats() {
  try {
    const path = await open({ filters: JSON_FILES, multiple: false });
    if (typeof path !== "string") return;
    catBusy.value = "in";
    const r = await api.importCategories(path, true);
    if (!(r.categories || r.rules || r.apps || r.sites || r.mappedSites)) return toast(t("set.cats.nothing"));
    if (!(await confirm(t("set.cats.ask"), catsText(r), { ok: t("common.import") }))) return;
    await api.importCategories(path, false);
    await loadCategories();
    state.tick++;
    toast(t("set.cats.imported"));
  } catch (e) {
    fail(e);
  } finally {
    catBusy.value = "";
  }
}
async function copyDir() {
  if (!info.value) return;
  try {
    await copyText(info.value.dataDir);
    toast(t("set.dir.copied"));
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
    toast(t("set.diag.done"));
  } catch (e) {
    fail(e);
  } finally {
    copyingDiag.value = false;
  }
}
const openUrl = (u: string) => api.openUrl(u).catch(fail);

// ------------------------------------------------------------------ 自动备份 (#221)
const backingUp = ref(false);
const backupInfo = computed(() => backupLine(state.backup, !!cfg.value?.Backup.IsEnabled));
/** The usual values, and the present one when it was set in the file. */
const withOwn = (list: number[], own: number) => (list.includes(own) ? list : [...list, own].sort((a, b) => a - b));
const everyOptions = computed<SelectOption<number>[]>(() => withOwn([1, 7], cfg.value?.Backup.EveryDays ?? 1).map((n) => ({ value: n, label: everyText(n) })));
const keepOptions = computed<SelectOption<number>[]>(() => withOwn([3, 7, 14, 30], cfg.value?.Backup.KeepCount ?? 7).map((n) => ({ value: n, label: tn("set.backup.copies", n) })));
/** False = cancelled. */
async function pickBackupFolder(): Promise<boolean> {
  const b = cfg.value!.Backup;
  const dir = await open({ directory: true, title: t("set.backup.pick"), defaultPath: b.Folder || undefined });
  if (typeof dir !== "string") return false;
  b.Folder = dir;
  return true;
}
async function setBackup(on: boolean) {
  const b = cfg.value!.Backup;
  if (on && !b.Folder && !(await pickBackupFolder())) return;
  b.IsEnabled = on;
}
async function backupNow() {
  if (!cfg.value!.Backup.Folder && !(await pickBackupFolder())) return;
  backingUp.value = true;
  try {
    await nextTick(); // a folder picked just now is pending only after the watcher ran
    if (pending) await doSave(); // the backend uses the saved settings
    const s = await api.backupNow();
    state.backup = s;
    toast(t("set.backup.done", { size: fileSize(s.lastBytes ?? s.dbBytes) }));
  } catch (e) {
    fail(e);
  } finally {
    backingUp.value = false;
  }
}

// ------------------------------------------------------------------ 检查更新 (#294)
const checking = ref(false);
const checked = ref<"latest" | "failed" | null>(null);
const updateText = computed(() => {
  if (checking.value) return t("set.update.checking");
  if (checked.value === "failed") return t("set.update.failed");
  if (state.update) return t("set.update.found", { v: state.update.version });
  return t(checked.value === "latest" ? "set.update.latest" : "set.update.hint");
});
async function checkUpdate() {
  checking.value = true;
  try {
    checked.value = (await checkNow()) ? null : "latest";
  } catch {
    checked.value = "failed"; // logged by the backend
  } finally {
    checking.value = false;
  }
}
/** Extension install pages (#294 #388): Chrome / Edge = the zip attached to the release, Firefox = the signed community add-on. */
const EXT_CHROME = "https://github.com/woijfwefw/Tai/releases/latest";
const EXT_FIREFOX = "https://addons.mozilla.org/firefox/addon/tai-sentry/";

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
    const apps = d.apps ? tn("set.clearIgnored.apps", d.apps, { dur: dur(d.appSeconds) }) : "";
    const sites = d.sites ? tn("set.clearIgnored.sites", d.sites, { dur: dur(d.siteSeconds) }) : "";
    if (!apps && !sites) {
      toast(t("set.clearIgnored.nothing"));
      return;
    }
    const ok = await confirm(
      t("set.clearIgnored"),
      t("set.clearIgnored.ask", { what: apps && sites ? t("set.clearIgnored.both", { apps, sites }) : apps || sites }),
      { ok: t("common.clear"), danger: true },
    );
    if (!ok) return;
    const r = await api.clearIgnored();
    state.tick++;
    reloadUsage();
    toast(tn("set.clearIgnored.done", r.apps + r.sites));
  } catch (e) {
    fail(e);
  } finally {
    clearingIgnored.value = false;
  }
}

const expRows = computed(() => sliceDays(usage.days.value, expStart.value, expEnd.value));
const clearRows = computed(() => sliceDays(usage.days.value, clearStart.value, clearEnd.value));
const ranges = computed(() => [
  ...(expDays.value ? [{ start: expStart.value, end: expEnd.value, tone: "primary" as const, label: t("common.export") }] : []),
  ...(clearDays.value ? [{ start: clearStart.value, end: clearEnd.value, tone: "danger" as const, label: t("common.clear") }] : []),
]);
const ruleRows = computed(() => {
  const b = cfg.value?.Behavior;
  if (!b) return [];
  return [
    { key: "ignore-app", label: t("set.ignoreApp"), list: b.IgnoreProcessList },
    { key: "ignore-url", label: t("set.ignoreUrl"), list: b.IgnoreURLList, urls: true },
    { key: "whitelist", label: t("set.white.short"), list: b.ProcessWhiteList, off: !b.IsWhiteList },
    { key: "url-whitelist", label: t("set.urlWhite.short"), list: b.URLWhiteList, urls: true, off: !b.IsURLWhiteList },
  ];
});
function pickRule(key: string, behavior: ScrollBehavior = "smooth") {
  const el = document.querySelector(`[data-rule="${key}"]`);
  el?.scrollIntoView({ behavior, block: "center" });
}

/** 数据 card footer: last 30 days vs the 30 before (apps + web). */
const dataTrend = computed(() => {
  if (usage.loading.value) return { text: t("common.loading"), dir: "flat" as const };
  const { cur, prev } = usage.window(30);
  const tot = (rows: { app: number; web: number }[]) => rows.reduce((s, r) => s + r.app + r.web, 0);
  const c = tot(cur);
  const p = tot(prev);
  const d = change(c, p);
  if (d === null) return { text: t("set.trend.only", { dur: durShort(c) }), dir: "flat" as const };
  if (d === 0) return { text: t("set.trend.same"), dir: "flat" as const };
  return { text: t(d > 0 ? "set.trend.more" : "set.trend.less", { p: Math.abs(d) }), dir: d > 0 ? ("up" as const) : ("down" as const) };
});

const saveText = computed(() => t(saving.value ? "set.saving" : savedFlash.value ? "common.saved" : "set.autosave"));
</script>

<template>
  <div ref="root" class="page st-page">
    <div class="page-header">
      <h1 class="page-title">{{ t("nav.settings") }}</h1>
      <span class="save" :class="{ saving, saved: savedFlash && !saving }">
        <span v-if="saving" class="spin" />
        <Icon v-else-if="savedFlash" name="check" :size="12" />
        {{ saveText }}
      </span>
      <!-- ≥900px the search lives in the left index under the Tai card; narrower here -->
      <div v-if="!idxSearch" class="hd-r">
        <SearchInput v-model="query" size="sm" :width="200" :placeholder="t('set.search')" hotkey />
      </div>
    </div>

    <div class="layout">
      <!-- ============================== index -->
      <nav class="idx" :aria-label="t('set.sections')">
        <button type="button" class="brand" @click="go('about')">
          <LogoMark :size="30" :paused="state.status.state === 'paused'" />
          <span class="b-t">
            <span class="b-n">Tai</span>
            <span class="b-s">
              <span class="b-dot" :class="state.status.state" />{{ statusName(state.status.state) }}<template v-if="info"> · v{{ info.version }}</template>
            </span>
          </span>
        </button>
        <SearchInput v-if="idxSearch" v-model="query" class="idx-search" width="100%" :placeholder="t('set.search')" hotkey />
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
            <span class="ni-l">{{ t(`set.sec.${s.id}`) }}</span>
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
        <EmptyState v-if="noMatch" size="sm" icon="search" :title="t('set.noMatch', { q: query.trim() })" />

        <!-- 常规 -->
        <SettingSection id="general" :accent="SECTION_ACCENT.general" :title="t('set.sec.general')" :description="t('set.desc.general')">
          <SettingRow icon="languages" :label="t('set.lang')" :description="t('set.lang.d')" :keywords="t('set.lang.kw')">
            <template #control><Select v-model="language" :options="languages" size="sm" placement="bottom-end" /></template>
          </SettingRow>
          <SettingRow icon="home" :label="t('set.startPage')" :description="t('set.startPage.d')" :keywords="t('set.startPage.kw')">
            <template #control>
              <Select v-model="cfg.General.StartPage" :options="pages" size="sm" placement="bottom-end" />
            </template>
          </SettingRow>
          <SettingRow icon="max" :label="t('set.winSize')" :description="t('set.winSize.d')" :keywords="t('set.winSize.kw')">
            <template #control><Switch v-model="cfg.General.IsSaveWindowSize" size="sm" /></template>
          </SettingRow>
        </SettingSection>

        <!-- 外观 -->
        <SettingSection
          id="appearance"
          :accent="SECTION_ACCENT.appearance"
          :title="t('set.sec.appearance')"
          :description="t('set.desc.appearance')"
          :footer="t(defaultSkinActive ? 'set.foot.appearance' : 'set.foot.appearanceSkin')"
        >
          <SettingRow
            icon="moon"
            :label="t('set.theme')"
            :description="cfg.General.Theme === 2 ? t('set.theme.dSystem') : t('set.theme.d', { theme: themeName(cfg.General.Theme) })"
            :keywords="t('set.theme.kw')"
          >
            <template #control><Segmented v-model="cfg.General.Theme" :options="themes" size="sm" /></template>
          </SettingRow>
          <SettingRow
            icon="palette"
            align-top
            :label="t('set.colorScheme')"
            :description="colorSchemeDesc"
            :keywords="t('set.colorScheme.kw')"
          >
            <template #control><SkinPicker v-model="skinSlot" :dark="pickerDark" /></template>
          </SettingRow>
          <SettingRow icon="monitor" :label="t('set.zoom')" :description="t('set.zoom.d')" :keywords="t('set.zoom.kw')">
            <template #control><Segmented v-model="cfg.General.UiZoom" :options="ZOOMS" size="sm" /></template>
          </SettingRow>
          <SettingRow
            icon="type"
            :label="t('set.font')"
            :description="t(fontMode === 'custom' ? 'set.font.dCustom' : 'set.font.d')"
            :keywords="t('set.font.kw')"
          >
            <template #control>
              <Input v-if="fontMode === 'custom'" v-model="fontName" size="sm" class="font-in" :placeholder="t('set.font.placeholder')" :maxlength="64" />
              <Segmented v-model="fontMode" :options="fonts" size="sm" />
            </template>
          </SettingRow>
          <SettingRow icon="corner" :label="t('set.corner')" :description="t('set.corner.d')" :keywords="t('set.corner.kw')">
            <template #control>
              <Button v-if="cornerChanged" size="sm" variant="ghost" @click="resetCorners">{{ t("set.corner.reset") }}</Button>
              <Slider v-model="cfg.General.CornerSize" :min="CORNER.min" :max="CORNER.max" :mark="CORNER.default" :label="t('set.corner')" />
              <span class="corner-n tnum">{{ cfg.General.CornerSize }}</span>
              <Segmented v-if="canSquircle" v-model="cornerShape" :options="cornerShapes" size="sm" />
            </template>
            <CornerSample />
          </SettingRow>
        </SettingSection>

        <!-- 启动 -->
        <SettingSection id="startup" :accent="SECTION_ACCENT.startup" :title="t('set.sec.startup')" :description="t('set.desc.startup')" :footer="t('set.foot.startup')">
          <SettingRow icon="power" :label="t('set.autostart')" :description="t('set.autostart.d')" :keywords="t('set.autostart.kw')">
            <template #control><Switch v-model="cfg.General.IsStartatboot" size="sm" /></template>
          </SettingRow>
          <SettingRow v-if="oldAutostart" icon="alert" tone="danger" :label="t('set.oldAutostart')" :description="t('set.oldAutostart.d')" :keywords="t('set.autostart.kw')">
            <template #control><Button size="sm" icon="shield" :loading="oldBusy" @click="stopOldAutostart">{{ t("legacy.disable") }}</Button></template>
          </SettingRow>
          <SettingRow icon="app" :label="t('set.showOnStart')" :description="t('set.showOnStart.d')" :keywords="t('set.showOnStart.kw')">
            <template #control><Switch v-model="cfg.General.IsStartupShowMainWindow" size="sm" /></template>
          </SettingRow>
          <SettingRow icon="eye" :label="t('set.tray')" :description="t('set.tray.d')" :keywords="t('set.tray.kw')">
            <template #control><Switch v-model="cfg.General.ShowTrayIcon" size="sm" /></template>
          </SettingRow>
        </SettingSection>

        <!-- 实时显示 -->
        <SettingSection v-if="live" id="live" :accent="SECTION_ACCENT.live" :title="t('set.sec.live')" :description="t('set.desc.live')" :footer="t('set.foot.live')">
          <SettingRow icon="timer" :label="t('set.live.strip')" :description="t('set.live.strip.d')" :keywords="t('set.live.strip.kw')">
            <template #control><Switch :model-value="live.Strip" size="sm" @update:model-value="(v) => setLive({ Strip: v })" /></template>
          </SettingRow>
          <SettingRow v-if="live.Strip" icon="list" :label="t('set.live.line')" :keywords="t('set.live.strip.kw')">
            <template #control>
              <Select :model-value="live.ScreenLine ? 1 : 0" :options="liveLines" size="sm" placement="bottom-end" @update:model-value="(v) => setLive({ ScreenLine: v === 1 })" />
            </template>
          </SettingRow>
          <SettingRow icon="monitor" :label="t('set.live.panel')" :description="t('set.live.panel.d')" :keywords="t('set.live.panel.kw')">
            <template #control><Switch :model-value="live.Panel" size="sm" @update:model-value="(v) => setLive({ Panel: v })" /></template>
          </SettingRow>
          <SettingRow v-if="live.Strip || live.Panel" icon="lock" :label="t('set.live.lock')" :description="t('set.live.lock.d')" :keywords="t('set.live.strip.kw')">
            <template #control><Switch :model-value="live.Locked" size="sm" @update:model-value="(v) => setLive({ Locked: v })" /></template>
          </SettingRow>
        </SettingSection>

        <!-- 概览 -->
        <SettingSection id="overview" :accent="SECTION_ACCENT.overview" :title="t('set.sec.overview')" :description="t('set.desc.overview')" :footer="t('set.foot.overview')">
          <SettingRow icon="grid" :label="t('set.frequent')" :description="t('set.frequent.d')" :keywords="t('set.frequent.kw')">
            <template #control>
              <Select v-model="cfg.General.IndexPageFrequentUseNum" :options="FREQ" size="sm" :width="64" placement="bottom-end" />
            </template>
          </SettingRow>
          <SettingRow icon="list" :label="t('set.topApps')" :description="t('set.topApps.d')" :keywords="t('set.topApps.kw')">
            <template #control>
              <Select v-model="cfg.General.IndexPageMoreNum" :options="MORE" size="sm" :width="64" placement="bottom-end" />
            </template>
          </SettingRow>
        </SettingSection>

        <!-- 网站统计 -->
        <SettingSection id="web" :accent="SECTION_ACCENT.web" :title="t('set.sec.web')" :description="t('set.desc.web')" :footer="t('set.foot.web')">
          <SettingRow icon="globe" :label="t('set.web')" :keywords="t('set.web.kw')">
            <template #description>
              <T k="set.web.d">
                <template #chrome><button type="button" class="lnk" @click="openUrl(EXT_CHROME)">Chrome / Edge</button></template>
                <template #firefox><button type="button" class="lnk" :title="t('set.web.store')" @click="openUrl(EXT_FIREFOX)">Firefox</button></template>
              </T>
            </template>
            <template #control><Switch v-model="cfg.General.IsWebEnabled" size="sm" /></template>
          </SettingRow>
          <SettingRow
            v-if="cfg.General.IsWebEnabled"
            icon="activity"
            :tone="info && !info.webServerRunning && !info.sandbox ? 'danger' : 'neutral'"
            :label="t('set.srv')"
            :keywords="t('set.srv.kw')"
          >
            <template #description>
              <span v-if="!info" class="stt muted"><span class="sd idle" />{{ t("set.srv.checking") }}</span>
              <span v-else-if="info.webServerRunning" class="stt ok"><span class="sd" />{{ t("set.srv.on") }} · <span class="mono">ws://127.0.0.1:8908</span></span>
              <span v-else-if="info.sandbox" class="stt muted"><span class="sd idle" />{{ t("set.srv.testLong") }}</span>
              <span v-else-if="info.webError === 'inUse'" class="stt bad"><span class="sd" />{{ t("set.srv.inUse") }}</span>
              <span v-else-if="info.webError === 'reserved'" class="stt bad"><span class="sd" />{{ t("set.srv.reserved") }}</span>
              <span v-else class="stt bad"><span class="sd" />{{ t("set.srv.other") }}</span>
            </template>
            <template #control>
              <Button size="sm" variant="ghost" icon="refresh" :loading="infoBusy" @click="refreshInfo(true)">{{ t("set.srv.refresh") }}</Button>
            </template>
          </SettingRow>
        </SettingSection>

        <!-- 行为 -->
        <SettingSection id="behavior" :accent="SECTION_ACCENT.behavior" :title="t('set.sec.behavior')" :description="t('set.desc.behavior')" :footer="t('set.foot.behavior')">
          <template #chart><RuleStats :rows="ruleRows" @pick="pickRule" /></template>
          <SettingRow
            icon="coffee"
            :label="t('set.away')"
            :description="tn('set.away.d', cfg.Behavior.AwayMinutes)"
            :keywords="t('set.away.kw')"
          >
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
          <SettingRow v-if="cfg.Behavior.IsSleepWatch" icon="timer" :label="t('set.awayAfter')" :description="t('set.awayAfter.d')" :keywords="t('set.awayAfter.kw')">
            <template #control>
              <Select v-model="cfg.Behavior.AwayMinutes" :options="awayMinutes" size="sm" :width="88" placement="bottom-end" />
            </template>
          </SettingRow>
          <SettingRow icon="filter" :label="t('set.hideIgnored')" :description="t('set.hideIgnored.d')" :keywords="t('set.hideIgnored.kw')">
            <template #control><Switch v-model="cfg.General.HideIgnoredInStats" size="sm" /></template>
          </SettingRow>
          <SettingRow
            data-rule="ignore-app"
            icon="eyeoff"
            :label="t('set.ignoreApp')"
            :description="t('set.ignoreApp.d')"
            :keywords="`${t('set.ignoreApp.kw')} ${cfg.Behavior.IgnoreProcessList.join(' ')}`"
            stack
          >
            <StringList
              v-model="cfg.Behavior.IgnoreProcessList"
              :placeholder="t('set.ignoreApp.placeholder')"
              file-name="ignore-process.json"
              :empty-text="t('set.ignoreApp.empty')"
              io
            />
          </SettingRow>
          <SettingRow
            data-rule="ignore-url"
            icon="globe"
            :label="t('set.ignoreUrl')"
            :description="t('set.ignoreUrl.d')"
            :keywords="`${t('set.ignoreUrl.kw')} ${cfg.Behavior.IgnoreURLList.join(' ')}`"
            stack
          >
            <StringList
              v-model="cfg.Behavior.IgnoreURLList"
              :placeholder="t('set.ignoreUrl.placeholder')"
              file-name="ignore-url.json"
              :empty-text="t('set.ignoreUrl.empty')"
              urls
              io
            />
          </SettingRow>
          <SettingRow
            icon="trash"
            tone="danger"
            :label="t('set.clearIgnored')"
            :description="t(cfg.Behavior.IgnoreURLList.some((s) => s.trim()) ? 'set.clearIgnored.dBoth' : 'set.clearIgnored.d')"
            :keywords="t('set.clearIgnored.kw')"
          >
            <template #control>
              <Button size="sm" variant="destructive" icon="trash" :loading="clearingIgnored" :disabled="!ignoreRules" @click="clearIgnored">{{ t("set.clearIgnored.button") }}</Button>
            </template>
          </SettingRow>
          <SettingRow
            icon="layers"
            :label="t('set.overlay')"
            :description="t('set.overlay.d')"
            :keywords="`${t('set.overlay.kw')} ${cfg.Behavior.OverlayProcessList.join(' ')}`"
            stack
          >
            <StringList
              v-model="cfg.Behavior.OverlayProcessList"
              :placeholder="t('set.overlay.placeholder')"
              :empty-text="t('set.overlay.empty')"
              :regex="false"
            />
          </SettingRow>
          <SettingRow data-rule="titles" icon="app" :label="t('set.titles')" :description="t('set.titles.d')" :keywords="t('set.titles.kw')">
            <template #control><Switch :model-value="cfg.Behavior.IsWindowTitleEnabled" size="sm" @update:model-value="setTitles" /></template>
          </SettingRow>
          <SettingRow
            v-if="cfg.Behavior.IsWindowTitleEnabled"
            icon="shield"
            :label="t('set.noTitles')"
            :description="t('set.noTitles.d')"
            :keywords="`${t('set.titles.kw')} ${cfg.Behavior.TitleIgnoreProcessList.join(' ')}`"
            stack
          >
            <StringList
              v-model="cfg.Behavior.TitleIgnoreProcessList"
              :placeholder="t('set.noTitles.placeholder')"
              file-name="title-ignore.json"
              :empty-text="t('set.overlay.empty')"
              :regex="false"
              io
            />
          </SettingRow>
          <SettingRow
            data-rule="whitelist"
            icon="shield"
            :label="t('set.white')"
            :description="t('set.white.d')"
            :keywords="`${t('set.white.kw')} ${cfg.Behavior.ProcessWhiteList.join(' ')}`"
            :stack="cfg.Behavior.IsWhiteList"
          >
            <template #control><Switch v-model="cfg.Behavior.IsWhiteList" size="sm" /></template>
            <StringList
              v-if="cfg.Behavior.IsWhiteList"
              v-model="cfg.Behavior.ProcessWhiteList"
              :placeholder="t('set.white.placeholder')"
              file-name="whitelist.json"
              :empty-text="t('set.white.empty')"
              io
            />
          </SettingRow>
          <SettingRow
            data-rule="url-whitelist"
            icon="shield"
            :label="t('set.urlWhite')"
            :description="t('set.urlWhite.d')"
            :keywords="`${t('set.urlWhite.kw')} ${cfg.Behavior.URLWhiteList.join(' ')}`"
            :stack="cfg.Behavior.IsURLWhiteList"
          >
            <template #control><Switch v-model="cfg.Behavior.IsURLWhiteList" size="sm" /></template>
            <StringList
              v-if="cfg.Behavior.IsURLWhiteList"
              v-model="cfg.Behavior.URLWhiteList"
              :placeholder="t('set.urlWhite.placeholder')"
              file-name="url-whitelist.json"
              :empty-text="t('set.urlWhite.empty')"
              urls
              io
            />
          </SettingRow>
        </SettingSection>

        <!-- 健康提醒（我们的：久坐 / 眼睛 / 手腕 …；主仓库的「提醒」节在它前面，管的是应用使用时长） -->
        <SettingSection
          id="health"
          :accent="SECTION_ACCENT.health"
          title="健康提醒"
          description="久坐、眼睛、手腕、喝水与夜深"
          footer="提醒只在界面上停留，不记录任何输入内容；今天说过什么只存在内存里，重启即清，不进数据库。"
        >
          <SettingRow
            icon="heart"
            label="健康提醒"
            description="到点弹一条横幅、卡片或遮罩；横幅和卡片都不抢焦点，正在打字的手不会被打断"
            keywords="提醒 久坐 起身 眼睛 远眺 手腕 打字 喝水 夜深 遮罩 横幅 勿扰 snooze reminder"
            :detail="healthSummary"
            :stack="cfg.Health.IsEnabled"
            @click="cfg.Health.IsEnabled && (healthDialog = true)"
          >
            <template #control><Switch v-model="cfg.Health.IsEnabled" size="sm" /></template>
            <template v-if="cfg.Health.IsEnabled" #default>
              <div class="pv">
                <Button size="sm" icon="bell" @click="healthDialog = true">规则、样式与勿扰…</Button>
                <span class="pv-hint">{{ healthSummary }} · 改动随设置自动保存</span>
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

        <!-- 提醒（主仓库 2.6.0：应用 / 网站 / 分类用到多久说一次） -->
        <SettingSection
          id="reminders"
          :accent="SECTION_ACCENT.reminders"
          :title="t('set.sec.reminders')"
          :description="t('set.desc.reminders')"
          :footer="t('set.foot.reminders')"
        >
          <ReminderRules v-model="cfg.Reminders" :web-on="cfg.General.IsWebEnabled" />
        </SettingSection>

        <!-- 关联 -->
        <SettingSection
          id="links"
          :accent="SECTION_ACCENT.links"
          :title="t('set.sec.links')"
          :description="tn('set.desc.links', cfg.Links.length, { live: liveLinks })"
          :footer="t('set.foot.links')"
        >
          <LinkGroups v-model="cfg.Links" />
        </SettingSection>

        <!-- 数据 -->
        <SettingSection id="data" :accent="SECTION_ACCENT.data" :title="t('set.sec.data')" :description="t('set.desc.data')">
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
          <SettingRow icon="download" :label="t('set.export')" :keywords="t('set.export.kw')">
            <template #description>
              <span class="tnum">{{ expDays ? tn("set.export.d", expDays) : t("set.range.invalid") }}</span>
            </template>
            <template #control>
              <DateRange v-model:start="expStart" v-model:end="expEnd">
                <Button size="sm" variant="primary" icon="download" :loading="exporting" :disabled="expStart > expEnd" @click="exportData">{{ t("common.export") }}</Button>
              </DateRange>
            </template>
            <RangeBars v-if="expDays" :rows="expRows" :loading="usage.loading.value" />
          </SettingRow>
          <SettingRow
            icon="copy"
            :label="t('set.table')"
            :description="expDays ? t('set.table.d', { a: dateText('date.iso', expStart), b: dateText('date.iso', expEnd) }) : t('set.range.invalid')"
            :keywords="t('set.table.kw')"
          >
            <template #control>
              <Switch v-model="tableDaily" size="sm">{{ t("set.table.daily") }}</Switch>
              <Button size="sm" icon="copy" :loading="copyingTable" :disabled="!expDays" @click="copyTable">{{ t("common.copy") }}</Button>
            </template>
          </SettingRow>
          <SettingRow icon="trash" tone="danger" :label="t('set.clear')" :keywords="t('set.clear.kw')">
            <template #description>
              <span class="tnum">{{ clearDays ? tn("set.clear.d", clearDays) : t("set.range.invalid") }}</span>
            </template>
            <template #control>
              <DateRange v-model:start="clearStart" v-model:end="clearEnd">
                <Button size="sm" variant="destructive" icon="trash" :loading="clearing" :disabled="clearStart > clearEnd" @click="clearData">{{ t("common.clear") }}</Button>
              </DateRange>
            </template>
            <RangeBars v-if="clearDays" :rows="clearRows" :loading="usage.loading.value" tone="danger" />
          </SettingRow>
          <SettingRow v-if="titles" icon="app" tone="danger" :label="t('set.clearTitles')" :description="t('set.clearTitles.d')" :keywords="t('set.titles.kw')">
            <template #control>
              <Button size="sm" variant="destructive" icon="trash" :loading="clearingTitles" @click="clearTitles">{{ t("common.clear") }}</Button>
            </template>
          </SettingRow>
          <SettingRow icon="history" :label="t('set.backup')" :keywords="t('set.backup.kw')">
            <template #description>
              <span class="tnum" :class="{ bad: backupInfo.bad }">{{ backupInfo.text }}</span>
            </template>
            <template #control>
              <Button size="sm" :loading="backingUp || state.backup?.running" @click="backupNow">{{ t("set.backup.now") }}</Button>
              <Switch :model-value="cfg.Backup.IsEnabled" size="sm" @update:model-value="setBackup" />
            </template>
          </SettingRow>
          <SettingRow v-if="cfg.Backup.Folder" icon="folder" :label="t('set.backup.to')" :keywords="t('set.backup.kw')">
            <template #description>
              <span class="mono path ellipsis" :title="cfg.Backup.Folder">{{ cfg.Backup.Folder }}</span>
            </template>
            <template #control>
              <Button size="sm" @click="pickBackupFolder">{{ t("set.backup.change") }}</Button>
            </template>
          </SettingRow>
          <SettingRow
            v-if="cfg.Backup.IsEnabled"
            icon="calendar"
            :label="t('set.backup.often')"
            :description="tn('set.backup.often.d', cfg.Backup.KeepCount, { size: fileSize(state.backup?.lastBytes ?? state.backup?.dbBytes ?? 0) })"
            :keywords="t('set.backup.kw')"
          >
            <template #control>
              <Select v-model="cfg.Backup.EveryDays" :options="everyOptions" size="sm" :width="88" />
              <Select v-model="cfg.Backup.KeepCount" :options="keepOptions" size="sm" :width="96" />
            </template>
          </SettingRow>
          <SettingRow icon="upload" :label="t('legacy.title.manual')" :description="t('set.import.d')" :keywords="t('set.import.kw')">
            <template #control>
              <Button size="sm" icon="upload" @click="openLegacyImport">{{ t("set.import.button") }}</Button>
            </template>
          </SettingRow>
          <SettingRow icon="layers" :label="t('set.cats')" :description="t('set.cats.d')" :keywords="t('set.cats.kw')">
            <template #control>
              <Button size="sm" :loading="catBusy === 'out'" :disabled="!hasCats || !!catBusy" @click="exportCats">{{ t("common.export") }}</Button>
              <Button size="sm" :loading="catBusy === 'in'" :disabled="!!catBusy" @click="importCats">{{ t("common.import") }}</Button>
            </template>
          </SettingRow>
          <SettingRow icon="folder" :label="t('set.dir')" :keywords="`${t('set.dir.kw')} ${info?.dataDir ?? ''}`">
            <template #description>
              <span class="mono path ellipsis" :title="info?.dataDir">{{ info?.dataDir ?? "…" }}</span>
            </template>
            <template #control>
              <IconButton icon="copy" :title="t('set.dir.copy')" size="sm" :disabled="!info" @click="copyDir" />
              <Button size="sm" icon="folderopen" :disabled="!info" @click="openDir">{{ t("common.open") }}</Button>
            </template>
          </SettingRow>
          <template #footer>
            <CardTrend :text="dataTrend.text" :dir="dataTrend.dir" :sub="t('set.foot.data')" />
          </template>
        </SettingSection>

        <!-- 关于 -->
        <SettingSection id="about" :accent="SECTION_ACCENT.about" :title="t('set.sec.about')" :description="t('set.desc.about')" :footer="t('set.foot.about')">
          <SettingRow :keywords="t('set.about.kw')" class="about-row">
            <template #label>
              <span class="about">
                <LogoMark :size="40" />
                <span class="ab-t">
                  <span class="ab-n">Tai</span>
                  <span class="ab-d">{{ t("set.about.d") }}</span>
                  <span class="ab-v tnum">{{ t("set.about.version", { v: info?.version ?? "…" }) }} · Rust + Tauri</span>
                </span>
              </span>
            </template>
          </SettingRow>
          <SettingRow icon="refresh" :label="t('set.update')" :description="updateText" :keywords="t('set.update.kw')">
            <template #control>
              <Button v-if="state.update" size="sm" variant="primary" @click="openUpdate(state.update)">{{ t("set.update.notes") }}</Button>
              <Button size="sm" :loading="checking" @click="checkUpdate">{{ t("set.update") }}</Button>
            </template>
          </SettingRow>
          <SettingRow icon="clock" :label="t('set.updateOnStart')" :description="t('set.updateOnStart.d')" :keywords="t('set.updateOnStart.kw')">
            <template #control><Switch :model-value="!!state.config?.General.CheckUpdateOnStart" size="sm" @update:model-value="(v) => setUpdateCheck(v).catch(fail)" /></template>
          </SettingRow>
          <SettingRow icon="code" :label="t('set.home')" description="github.com/woijfwefw/Tai" :keywords="t('set.home.kw')" clickable external @click="openUrl('https://github.com/woijfwefw/Tai')" />
          <SettingRow icon="message" :label="t('set.feedback')" :description="t('set.feedback.d')" :keywords="t('set.feedback.kw')" clickable external @click="openUrl('https://github.com/woijfwefw/Tai/issues')" />
          <SettingRow icon="file" :label="t('set.log')" :description="t('set.log.d')" :keywords="t('set.log.kw')">
            <template #control>
              <Button size="sm" icon="folderopen" :disabled="!info" @click="openLogDir">{{ t("set.log.open") }}</Button>
            </template>
          </SettingRow>
          <SettingRow icon="copy" :label="t('set.diag')" :description="t('set.diag.d')" :keywords="t('set.diag.kw')">
            <template #control>
              <Button size="sm" icon="copy" :disabled="copyingDiag" @click="copyDiagnostics">{{ t("set.diag.copy") }}</Button>
            </template>
          </SettingRow>
          <SettingRow icon="power" tone="danger" :label="t('set.quit')" :description="t('set.quit.d')" :keywords="t('set.quit.kw')">
            <template #control>
              <Button size="sm" variant="destructive" icon="power" @click="api.quit()">{{ t("set.quit.button") }}</Button>
            </template>
          </SettingRow>
        </SettingSection>
        <div class="tail" />
      </div>

      <!-- 摄像头标定窗口（2.0.1）：只有开着功能才会挂上 -->
      <PresenceDialog v-if="cfg" v-model:open="presenceDialog" :presence="cfg.Presence" />
      <HealthDialog v-if="cfg" v-model:open="healthDialog" :health="cfg.Health" />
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

.corner-n {
  width: 18px;
  font-size: var(--fs-base);
  text-align: right;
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
.tnum.bad {
  color: var(--destructive);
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
.font-in {
  width: 132px;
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
  html:not(:lang(zh)) .ni {
    padding: 0 8px;
  }
  html:not(:lang(zh)) .ni-i {
    display: none;
  }
}
</style>
