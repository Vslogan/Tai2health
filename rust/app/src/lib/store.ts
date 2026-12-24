// Small global store: config, categories, tracker status, live refresh tick, toasts.
import { reactive, ref, watch } from "vue";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { applyCorners } from "./corners";
import { api, dataGen, isTauri, type BackupStatus, type Category, type Config, type Live, type Status, type TitleRule, type Update, type WebCategory } from "./api";
import { backupWarning } from "./backup";
import { errText } from "./err";
import { logError } from "./errlog";
import { refreshDay, today, ymd } from "./time";
import { SKIN_VARIANTS, effectiveSkin } from "./skins";
import { langs, setLang, t as tx } from "../i18n";

export const state = reactive({
  config: null as Config | null,
  categories: [] as Category[],
  webCategories: [] as WebCategory[],
  /** Website -> the app category it is counted in. */
  siteAppCats: new Map<number, number>(),
  /** Windows that count in another category than their app, by their title. */
  windowRules: [] as TitleRule[],
  status: { state: "idle", process: null } as Status,
  /** Bumped whenever the tracker writes data; pages re-query on change. */
  tick: 0,
  dark: false,
  /** A newer version of Tai (null = none known): its dialog and the dot on 设置 (lib/update.ts). */
  update: null as Update | null,
  backup: null as BackupStatus | null,
});

export const toasts = ref<{ id: number; text: string; kind: "info" | "error" }[]>([]);
let toastId = 0;
export function toast(text: string, kind: "info" | "error" = "info") {
  const id = ++toastId;
  toasts.value.push({ id, text, kind });
  setTimeout(() => (toasts.value = toasts.value.filter((t) => t.id !== id)), kind === "error" ? 5000 : 2500);
}
/** Undo toast (design 16 §8.6): dark, with an 撤销 button, 8 s. `at` = fixed viewport box to sit in (the card the
 *  move came from: its left / width and the y of its bottom edge); absent = the global toast spot. One at a time. */
export interface UndoToast {
  id: number;
  text: string;
  /** What the button does. */
  undo: () => Promise<void> | void;
  /** Another text on the button than 撤销. */
  label?: string;
  /** It stays until it is closed: a notice or a question, not something that was done. */
  sticky?: boolean;
  at?: { left: number; bottom: number; width: number };
}
export const undoToast = ref<UndoToast | null>(null);
let undoTimer: ReturnType<typeof setTimeout> | undefined;
function showUndo(t: Omit<UndoToast, "id">, ms?: number) {
  const id = ++toastId;
  undoToast.value = { id, ...t };
  clearTimeout(undoTimer);
  if (!ms) return;
  undoTimer = setTimeout(() => {
    if (undoToast.value?.id === id) undoToast.value = null;
  }, ms);
}
export function toastUndo(text: string, undo: () => Promise<void>, at?: UndoToast["at"]) {
  showUndo({ text, undo, at }, 8000);
}
/** The same bar with a button of its own; `sticky`: it stays until it is closed. */
export function toastAction(text: string, label: string, run: UndoToast["undo"], sticky = false) {
  showUndo({ text, label, undo: run, sticky }, sticky ? undefined : 8000);
}
/** Run what the button of the current undo toast does (the toast closes first, errors go to `fail`). */
export async function runUndo() {
  const t = undoToast.value;
  undoToast.value = null;
  if (!t) return;
  try {
    await t.undo();
  } catch (e) {
    fail(e);
  }
}
export function fail(e: unknown) {
  toast(errText(e), "error");
}

export async function loadSiteAppCats() {
  state.siteAppCats = new Map(await api.siteAppCategories());
}
export async function loadWindowRules() {
  state.windowRules = await api.windowRules();
}
export async function loadCategories() {
  [state.categories, state.webCategories] = await Promise.all([api.categories(), api.webCategories(), loadSiteAppCats(), loadWindowRules()]);
  // Deleting a category also deletes its reminders: pick that up, or the next save would bring them back.
  if (state.config?.Reminders.length) state.config = await api.config();
}

export function categoryOf(id: number): { name: string; color: string; iconFile: string } {
  const c = state.categories.find((c) => c.id === id);
  return c ?? { name: tx("cat.uncategorized"), color: "#a1a1aa", iconFile: "" };
}
export function webCategoryOf(id: number): { name: string; color: string; iconFile: string } {
  const c = state.webCategories.find((c) => c.id === id);
  return c ?? { name: tx("cat.uncategorized"), color: "#a1a1aa", iconFile: "" };
}

export async function saveConfig(c: Config) {
  const before = state.config;
  await api.saveConfig(c);
  const saved: Config = JSON.parse(JSON.stringify(c));
  // `c` can be older than the notice about window titles; the shell keeps it as well.
  if (before?.Behavior.IsTitleNoticeShown) saved.Behavior.IsTitleNoticeShown = true;
  // the shell takes these from `setLive` and `setUpdateCheck` only
  if (state.config) {
    saved.Live = state.config.Live;
    saved.General.CheckUpdateOnStart = state.config.General.CheckUpdateOnStart;
  }
  state.config = saved;
  if (c.General.Language !== before?.General.Language) await loadLanguage();
}

/** Switches of the live displays; the tray and their own menus change them too (`tai://live`). */
export async function setLive(patch: Partial<Live>) {
  try {
    const live = await api.setLive(patch);
    if (state.config) state.config.Live = live;
  } catch (e) {
    fail(e);
  }
}

/** Speak the language the shell has settled on. */
async function loadLanguage() {
  try {
    const l = await api.uiLanguage();
    langs.value = l.list;
    await setLang(l.code);
  } catch (e) {
    logError("language", e);
  }
}

// ------------------------------------------------------------------ theme

const media = window.matchMedia("(prefers-color-scheme: dark)");

/** ThemeColor values (compared case-insensitively) that mean "unset" → the random palette engine (lib/palette.ts)
 *  decides the primary: the C# app's defaults #2B20D9 / #5B4BFF, the Fitness default pink #FA114F and the Morandi
 *  default sage #5E8C7F. */
export const LEGACY_ACCENTS = ["#2b20d9", "#5b4bff", "#fa114f", "#5e8c7f"];
/** Value Settings writes for the 「跟随配色」 (default) swatch. Keeps the C# app happy (valid color) while meaning "unset". */
export const DEFAULT_ACCENT_VALUE = "#2b20d9";
export function isCustomAccent(c: string | undefined | null): boolean {
  if (!c) return false;
  const v = c.trim().toLowerCase();
  return /^#[0-9a-f]{6}$/.test(v) && !LEGACY_ACCENTS.includes(v);
}

let themeApplied = false;
let fadeTimer: ReturnType<typeof setTimeout> | undefined;
function applyTheme() {
  const g = state.config?.General;
  const mode = g?.Theme ?? 2;
  const dark = mode === 1 || (mode === 2 && media.matches);
  const root = document.documentElement;
  // cross-fade colours (not layout) when light/dark flips after startup — same class lib/palette.ts uses
  if (themeApplied && dark !== root.classList.contains("dark") && !window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
    root.classList.add("tai-palette-fade");
    clearTimeout(fadeTimer);
    fadeTimer = setTimeout(() => root.classList.remove("tai-palette-fade"), 260);
  }
  themeApplied = true;
  state.dark = dark;
  root.classList.toggle("dark", state.dark);
  // 主题色 setting removed (owner, 2026-12-16): the primary always comes from the logo palette; a ThemeColor saved by
  // the C# app or older builds is kept in the config file but ignored here.
  root.classList.remove("custom-accent");
  root.style.removeProperty("--user-accent");
  root.style.removeProperty("--accent"); // old code set it inline; it would shadow the alias
  applySkin();
}

const SKIN_CLASSES = [...new Set(SKIN_VARIANTS.map((s) => `skin-${s.family}`))];
/** Apply `skin-<family>` on <html> for the effective light/dark skin (charts.ts MutationObserver re-reads tokens). */
export function applySkin(light?: string, darkOverride?: string, dark?: boolean) {
  const g = state.config?.General;
  const fam = effectiveSkin(light ?? g?.ThemeSkin, darkOverride ?? g?.DarkThemeSkin, dark ?? state.dark);
  const root = document.documentElement;
  const next = fam ? `skin-${fam}` : "";
  for (const cls of SKIN_CLASSES) {
    if (cls !== next && root.classList.contains(cls)) root.classList.remove(cls);
  }
  if (next && !root.classList.contains(next)) root.classList.add(next);
}

media.addEventListener("change", applyTheme);
watch(() => state.config?.General.Theme, applyTheme);
watch([() => state.config?.General.ThemeSkin, () => state.config?.General.DarkThemeSkin], () => applySkin());

// ------------------------------------------------------------------ font (#296)

/** General.FontFamily for 跟随系统. */
export const SYSTEM_FONT = "system-ui";
/** Only --font: what uses --font-display (hero numbers) or --font-mono (paths, code) keeps its own. */
function applyFont() {
  const name = (state.config?.General.FontFamily ?? "").replace(/["\\]/g, "").trim();
  const root = document.documentElement;
  if (!name) root.style.removeProperty("--font");
  else root.style.setProperty("--font", name === SYSTEM_FONT ? `system-ui, "Microsoft YaHei UI", sans-serif` : `"${name}", var(--font-base)`);
}
watch(() => state.config?.General.FontFamily, applyFont);

// Two sources, not one array: that would be new after every save and put back what the slider in 设置 shows already.
watch([() => state.config?.General.CornerSize, () => state.config?.General.IsSquircle], () => applyCorners(state.config?.General));

// ------------------------------------------------------------------ window shown / hidden to the tray (#335)

let shown = true;
/** The window is on the screen, not only running in the tray. */
export const onScreen = ref(false);
let poll: ReturnType<typeof setInterval> | undefined;
async function loadStatus() {
  try {
    state.status = await api.status();
  } catch {
    /* ignore */
  }
}
/** Pages re-query; the day first, so that they already ask for the new one after midnight. */
function refresh() {
  refreshDay();
  // a new sub-domain joins the category of its main domain while recording
  if (state.siteAppCats.size) loadSiteAppCats().catch((e) => logError("site categories", e));
  state.tick++;
}
function setPolling(on: boolean) {
  clearInterval(poll);
  poll = on
    ? setInterval(() => {
        loadStatus();
        if (refreshDay()) state.tick++;
      }, 3000)
    : undefined;
}
/** At most once a day. */
let warnedOn = "";
function warnBackup() {
  const text = backupWarning(state.backup, state.config);
  const day = ymd(today());
  if (!text || warnedOn === day) return;
  warnedOn = day;
  toast(text, "error");
}
/** Hidden: no status polling and no re-queries. Shown again: catch up with one refresh. */
function setShown(v: boolean) {
  if (v === shown) return;
  shown = v;
  onScreen.value = v;
  setPolling(v);
  if (!v) return;
  loadStatus();
  refresh();
  warnBackup();
}

// ------------------------------------------------------------------ boot

export async function boot() {
  applyTheme();
  if (!isTauri) return;
  await loadLanguage();
  // Before anything is read. Sent after a merge of apps or an import, also when another page asked for it: this one may
  // have been loaded in the middle of it, and would save the old settings later.
  await listen("tai://changed", async () => {
    try {
      state.config = await api.config();
      await loadCategories();
    } catch (e) {
      logError("changed", e);
    }
    dataGen.value++;
  });
  state.config = await api.config();
  applyTheme();
  applyFont();
  applyCorners(state.config.General);
  await loadCategories();
  state.status = await api.status();
  // Pushed on every tracker status change (incl. pause/resume from the tray); the poll below is a fallback.
  await listen<Status>("tai://status", (e) => {
    state.status = e.payload;
  });
  await listen<Live>("tai://live", (e) => {
    if (state.config) state.config.Live = e.payload;
  });
  let pending = false;
  await listen("tai://updated", () => {
    // Coalesce bursts (one write per segment) into one refresh.
    if (pending || !shown) return;
    pending = true;
    setTimeout(() => {
      pending = false;
      if (shown) refresh();
    }, 800);
  });
  // The check after starting comes ~30 s later; what an earlier one found is known at once.
  await listen<Update>("tai://update", (e) => (state.update = e.payload));
  state.update = await api.knownUpdate();
  await listen<BackupStatus>("tai://backup", (e) => (state.backup = e.payload));
  state.backup = await api.backupStatus();
  setPolling(true);
  // Sent by the shell when the window is hidden to the tray or shown again; an autostart begins hidden.
  let told = false;
  await listen<boolean>("tai://visible", (e) => {
    told = true;
    setShown(e.payload);
  });
  const visible = await getCurrentWindow().isVisible();
  if (!told) setShown(visible);
  onScreen.value = shown;
  if (shown) warnBackup();
}
