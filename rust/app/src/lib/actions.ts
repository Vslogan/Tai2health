// Context-menu actions shared by lists and detail pages.
import type { Router } from "vue-router";
import { t, tn } from "../i18n";
import { dateRange } from "../i18n/fmt";
import { api, type App, type ClearScope, type WebSite } from "./api";
import { periodShort } from "./detail";
import { state, toast, toastAction, fail, loadSiteAppCats, saveConfig } from "./store";
import { confirm, copyText, openMenu, prompt, type MenuEntry } from "./ui";
import { NEW_CATEGORY } from "./newCategory";
import { mergeItem } from "./mergeApps";
import { appTarget, reminderItem, siteTarget } from "./reminders";
import { dayShort, dur, rangeOf, ymd, type Sel } from "./time";

// blank / whitespace-only alias or description (seen in real data: " ") must not win over the process name
export const displayName = (a: App) => a.alias?.trim() || a.description?.trim() || a.name;
/** IPv4 / bracketed IPv6 / `localhost` / `*.localhost`, with or without a port. Same as tai-core `url::is_address_host`. */
export function isAddressHost(domain: string | null | undefined): boolean {
  const d = (domain ?? "").trim().toLowerCase();
  if (d.startsWith("[")) return true;
  const host = d.replace(/:\d*$/, "");
  return host === "localhost" || host.endsWith(".localhost") || /^(25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)(\.(25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)){3}$/.test(host);
}
/** Stored site titles that are not names: empty, or any title of an IP / localhost host — older builds derived
 *  "0 127" from 127.0.0.1:5173 (#220). Titles of real sites that start with a digit ("52pojie") are kept. Same rule as
 *  tai-core `site_display`. */
export function junkSiteTitle(t: string | null | undefined, domain: string | null | undefined): boolean {
  return !(t ?? "").trim() || isAddressHost(domain);
}
/** Site display name: alias, else the stored title unless it is junk (see `junkSiteTitle`), else the domain. */
export const siteName = (s: Pick<WebSite, "alias" | "title" | "domain">) =>
  s.alias?.trim() || (junkSiteTitle(s.title, s.domain) ? s.domain : s.title.trim());

export async function editAppAlias(a: App): Promise<boolean> {
  const v = await prompt(t("dlg.alias.title"), a.alias, { placeholder: displayName(a), maxLength: 15, message: t("dlg.alias.hint") });
  if (v === null) return false;
  await api.setAppAlias(a.id, v).catch(fail);
  toast(t("toast.aliasSaved"));
  return true;
}

export async function editSiteAlias(s: WebSite): Promise<boolean> {
  const v = await prompt(t("dlg.alias.title"), s.alias, { placeholder: siteName({ ...s, alias: "" }), maxLength: 15, message: t("dlg.alias.hint") });
  if (v === null) return false;
  await api.setSiteAlias(s.id, v).catch(fail);
  toast(t("toast.aliasSaved"));
  return true;
}

export async function toggleIgnoreApp(a: App, on: boolean) {
  await api.setListEntry("ignoreProcess", a.name, on).catch(fail);
  state.config = await api.config();
  toast(t(on ? "toast.ignored" : "toast.unignored", { name: a.name }));
}

export async function toggleWhiteApp(a: App, on: boolean) {
  await api.setListEntry("whiteList", a.name, on).catch(fail);
  state.config = await api.config();
  toast(t(on ? "toast.whiteAdded" : "toast.whiteRemoved"));
}

/** Record the window titles of an app or not. `after`: the titles it has were deleted; without it there are none. */
export async function toggleAppTitles(a: App, on: boolean, after?: () => void) {
  try {
    await api.setListEntry("titleIgnore", a.name, !on);
    state.config = await api.config();
  } catch (e) {
    return fail(e);
  }
  const text = t(on ? "toast.titlesOn" : "toast.titlesOff", { name: displayName(a) });
  if (on || !after) return toast(text);
  toastAction(text, t("toast.titlesOff.delete"), async () => {
    await api.clearTitles(a.id);
    toast(t("common.deleted"));
    after();
  });
}

export async function toggleIgnoreSite(s: WebSite, on: boolean) {
  await api.setListEntry("ignoreUrl", s.domain, on).catch(fail);
  state.config = await api.config();
  toast(t(on ? "toast.ignored" : "toast.unignored", { name: s.domain }));
}

export async function toggleWhiteSite(s: WebSite, on: boolean) {
  // an empty list does nothing: from its first entry on, other websites are no longer recorded
  const first = on && !state.config?.Behavior.URLWhiteList.some((u) => u.trim());
  await api.setListEntry("urlWhiteList", s.domain, on).catch(fail);
  state.config = await api.config();
  toast(t(first ? "toast.urlWhiteFirst" : on ? "toast.whiteAdded" : "toast.whiteRemoved"));
}

/** 加入白名单 / 移出白名单 of a website, while its allowlist is on. */
export function whiteSiteEntries(s: WebSite, listed: boolean | undefined, after?: () => void): MenuEntry[] {
  if (!state.config?.Behavior.IsURLWhiteList) return [];
  const run = async () => {
    await toggleWhiteSite(s, !listed);
    after?.();
  };
  return [{ label: t(listed ? "menu.whiteRemove" : "menu.whiteAdd"), icon: "shield", run }];
}

// ------------------------------------------------------------------ websites in app categories (#400)

/** Count websites in an app category (0 = in none) and say so. True when it is done. */
export async function setSiteAppCategory(siteIds: number[], categoryId: number): Promise<boolean> {
  try {
    await api.setAppCategoryMembers([], siteIds, categoryId);
    await loadSiteAppCats();
    const cat = state.categories.find((c) => c.id === categoryId)?.name;
    toast(cat === undefined ? t("toast.countsOut") : t("toast.countsIn", { cat }));
    return true;
  } catch (e) {
    fail(e);
    return false;
  }
}
/** 算进应用分类 › of one or more websites; nothing while there are no app categories. */
export function siteAppEntries(ev: MouseEvent, siteIds: number[], after?: () => void): MenuEntry[] {
  if (!state.categories.length || !siteIds.length) return [];
  const at = { clientX: ev.clientX, clientY: ev.clientY } as MouseEvent;
  const now = new Set(siteIds.map((id) => state.siteAppCats.get(id) ?? 0));
  const current = now.size === 1 ? [...now][0] : null;
  const pick = (id: number) => async () => {
    if (id !== current && (await setSiteAppCategory(siteIds, id))) after?.();
  };
  const choose = () =>
    openMenu(at, [
      ...state.categories.map((c) => ({ label: c.name, checked: c.id === current, run: pick(c.id) })),
      ...(current === 0 ? [] : ["-" as const, { label: t("apps.pick.none"), run: pick(0) }]),
    ]);
  return [{ label: t("menu.countIn"), icon: "layers", shortcut: "›", run: choose }];
}

// ------------------------------------------------------------------ 清空

const scopeOf = (sel?: Sel): ClearScope => {
  if (!sel) return { kind: "all" };
  const r = rangeOf(sel.period, sel.anchor, sel.end);
  return { kind: "range", start: ymd(r.start), end: ymd(r.end) };
};
/** Whole minutes, rounded like on the detail pages. */
const about = (s: number) => dur(s < 60 ? s : Math.round(s / 60) * 60);
/** Ask, saying how much goes. `more`: a sentence about what goes along. */
function askClear(name: string, scope: ClearScope, seconds: number, more: string): Promise<boolean> {
  const p = { name, dur: about(seconds) };
  const what =
    scope.kind === "all"
      ? t("dlg.clear.all", p)
      : t("dlg.clear.range", { ...p, range: scope.start === scope.end ? dayShort(scope.start) : dateRange(scope.start, scope.end, "num") });
  return confirm(t("dlg.clear.title"), more ? t("dlg.clear.askMore", { what, more }) : t("dlg.clear.ask", { what }), { ok: t("common.clear"), danger: true });
}

/** 清空统计 of an app: all of it, or the chosen period. True when something was deleted. */
export async function clearAppData(a: App, sel?: Sel): Promise<boolean> {
  try {
    const scope = scopeOf(sel);
    const p = await api.clearAppPreview(a.id, scope);
    if (!p.seconds && !p.linkSeconds) {
      toast(t("common.noRecords"));
      return false;
    }
    if (!(await askClear(displayName(a), scope, p.seconds, p.linkSeconds ? t("dlg.clear.linked", { dur: about(p.linkSeconds) }) : ""))) return false;
    const done = await api.clearApp(a.id, scope);
    toast(t("toast.cleared", { dur: about(done.seconds || done.linkSeconds) }));
    return true;
  } catch (e) {
    fail(e);
    return false;
  }
}

/** The same for a website. `group`: with its sub-domains, like its page counts. */
export async function clearSiteData(s: WebSite, o: { group?: boolean; sel?: Sel } = {}): Promise<boolean> {
  try {
    const scope = scopeOf(o.sel);
    const p = await api.clearSitePreview(s.id, !!o.group, scope);
    if (!p.seconds) {
      toast(t("common.noRecords"));
      return false;
    }
    if (!(await askClear(siteName(s), scope, p.seconds, p.subdomains ? tn("dlg.clear.subs", p.subdomains) : ""))) return false;
    const done = await api.clearSite(p.siteIds, scope);
    toast(t("toast.cleared", { dur: about(done.seconds) }));
    return true;
  } catch (e) {
    fail(e);
    return false;
  }
}

/** The two 清空 entries of a detail page: the period on show, and everything. */
export function clearEntries(sel: Sel, clear: (sel?: Sel) => Promise<boolean>, after?: () => void): MenuEntry[] {
  const run = (s?: Sel) => async () => {
    if (await clear(s)) after?.();
  };
  return [
    { label: t("detail.id.clearPeriod"), icon: "trash", danger: true, shortcut: periodShort(sel), run: run(sel) },
    { label: t("detail.id.clearAll"), icon: "trash", danger: true, run: run() },
  ];
}

function linkEntries(a: App): MenuEntry[] {
  const links = state.config?.Links ?? [];
  if (!links.length) return [];
  return [
    "-",
    ...links.map((l) => ({
      label: t("menu.linkTo", { name: l.Name }),
      icon: "link",
      checked: l.ProcessList.some((p) => p.toLowerCase() === a.name.toLowerCase()),
      run: async () => {
        await api.addToLink(l.Name, a.name).catch(fail);
        state.config = await api.config();
        toast(t("toast.linkSaved"));
      },
    })),
  ];
}

export async function appMenu(ev: MouseEvent, a: App, router: Router, after?: () => void) {
  const ig = await api.appIgnoreState(a.name, a.file);
  const cfg = state.config;
  openMenu(ev, [
    { label: t("menu.view"), icon: "chart", run: () => router.push(`/app/${a.id}`) },
    { label: t("menu.launch"), icon: "play", disabled: !a.file, run: () => api.openPath(a.file).catch(fail) },
    "-",
    { label: t("menu.alias"), icon: "edit", run: async () => (await editAppAlias(a)) && after?.() },
    reminderItem(appTarget(a)),
    ...(ig.ignored ? [] : [mergeItem(a)]),
    { label: t("menu.copyAppName"), icon: "copy", run: () => copyText(a.name).then(() => toast(t("common.copied"))) },
    { label: t("menu.copyAppPath"), icon: "copy", disabled: !a.file, run: () => copyText(a.file).then(() => toast(t("common.copied"))) },
    { label: t("menu.appFolder"), icon: "folder", disabled: !a.file, run: () => api.revealInFolder(a.file).catch(fail) },
    ...linkEntries(a),
    "-",
    ig.ignored && ig.byRegex
      ? { label: t("menu.byRule"), icon: "eyeoff", disabled: true, run: () => {} }
      : { label: t(ig.ignored ? "menu.unignore" : "menu.ignoreApp"), icon: ig.ignored ? "eye" : "eyeoff", run: () => toggleIgnoreApp(a, !ig.ignored) },
    ...(cfg?.Behavior.IsWhiteList
      ? [{ label: t(ig.whiteListed ? "menu.whiteRemove" : "menu.whiteAdd"), icon: "shield", run: () => toggleWhiteApp(a, !ig.whiteListed) }]
      : []),
    { label: t("menu.clear"), icon: "trash", danger: true, run: async () => (await clearAppData(a)) && after?.() },
  ]);
}

/** `own`: on the website's own page, with its period and every website the page counts. */
export async function siteMenu(ev: MouseEvent, s: WebSite, router: Router, after?: () => void, own?: { sel: Sel; group: number[] }) {
  const ig = await api.urlIgnoreState(s.domain);
  openMenu(ev, [
    { label: t("menu.view"), icon: "chart", run: () => router.push(`/site/${s.id}`) },
    { label: t("menu.openSite"), icon: "external", run: () => api.openUrl(s.domain).catch(fail) },
    "-",
    ...siteAppEntries(ev, own?.group ?? [s.id], after),
    { label: t("menu.alias"), icon: "edit", run: async () => (await editSiteAlias(s)) && after?.() },
    reminderItem(siteTarget(s)),
    { label: t("menu.copyDomain"), icon: "copy", run: () => copyText(s.domain).then(() => toast(t("common.copied"))) },
    "-",
    ig.byRegex
      ? { label: t("menu.byRule"), icon: "eyeoff", disabled: true, run: () => {} }
      : { label: t(ig.ignored ? "menu.unignore" : "menu.ignoreSite"), icon: ig.ignored ? "eye" : "eyeoff", run: () => toggleIgnoreSite(s, !ig.ignored) },
    ...whiteSiteEntries(s, ig.whiteListed),
    ...(own
      ? clearEntries(own.sel, (p) => clearSiteData(s, { group: true, sel: p }), after)
      : [{ label: t("menu.clear"), icon: "trash", danger: true, run: async () => (await clearSiteData(s)) && after?.() }]),
  ]);
}

// ------------------------------------------------------------------ Apps page list (design 14 §2.6)

/** What a list row's context menu needs from the list. */
export interface ListMenuCtx {
  /** 打开详情 (same as clicking the row). */
  open: () => void;
  /** 改分类 › choices, 未分类 (id 0) included. 新建分类… is added after them and passes NEW_CATEGORY to setCategory. */
  categories: { id: number; name: string }[];
  /** Current category id (0 = 未分类) — gets the check mark. */
  current: number;
  setCategory: (categoryId: number) => void | Promise<void>;
  /** Called after an alias / ignore / clear change so the list can reload. */
  after?: () => void;
}

/** Second-step menu at the same spot: the category list (the global menu has no submenus), then 新建分类… (#160),
 *  which calls `pick(NEW_CATEGORY)`: the caller creates the category and assigns it. */
function categoryMenuAt(x: number, y: number, cats: { id: number; name: string }[], current: number | null, pick: (id: number) => void) {
  openMenu({ clientX: x, clientY: y } as MouseEvent, [
    ...cats.map((c) => ({ label: c.name, checked: c.id === current, run: () => pick(c.id) })),
    "-",
    { label: t("menu.newCategory"), icon: "plus", run: () => pick(NEW_CATEGORY) },
  ]);
}

/** 应用 row: 打开详情 · 改分类 › · 设置别名… · 设提醒… · 合并到其他应用… · 打开所在文件夹 · 复制进程名 · ─ · 忽略这个应用 / 取消忽略 ·
 *  加入白名单 / 移出白名单 (white-list mode only) · 清空统计. */
export async function appListMenu(ev: MouseEvent, a: App, c: ListMenuCtx) {
  const { clientX: x, clientY: y } = ev;
  const ig = await api.appIgnoreState(a.name, a.file).catch(() => ({ ignored: false, byRegex: false, whiteListed: false }));
  const white = !!state.config?.Behavior.IsWhiteList;
  openMenu(ev, [
    { label: t("menu.list.open"), icon: "chart", shortcut: "Enter", run: c.open },
    { label: t("menu.list.category"), icon: "tag", shortcut: "›", run: () => categoryMenuAt(x, y, c.categories, c.current, (id) => void c.setCategory(id)) },
    { label: t("menu.list.alias"), icon: "edit", run: async () => (await editAppAlias(a)) && c.after?.() },
    reminderItem(appTarget(a)),
    ...(ig.ignored ? [] : [mergeItem(a)]),
    { label: t("menu.list.folder"), icon: "folder", disabled: !a.file, run: () => api.revealInFolder(a.file).catch(fail) },
    { label: t("menu.list.copyProcess"), icon: "copy", run: () => copyText(a.name).then(() => toast(t("common.copied"))) },
    "-",
    ig.ignored && ig.byRegex
      ? { label: t("menu.byRule"), icon: "eyeoff", disabled: true, run: () => {} }
      : {
          label: t(ig.ignored ? "menu.unignore" : "menu.list.ignoreApp"),
          icon: ig.ignored ? "eye" : "eyeoff",
          run: async () => {
            await toggleIgnoreApp(a, !ig.ignored);
            c.after?.();
          },
        },
    ...(white
      ? [
          {
            label: t(ig.whiteListed ? "menu.whiteRemove" : "menu.whiteAdd"),
            icon: "shield",
            run: async () => {
              await toggleWhiteApp(a, !ig.whiteListed);
              c.after?.();
            },
          },
        ]
      : []),
    { label: t("menu.clear"), icon: "trash", danger: true, run: async () => (await clearAppData(a)) && c.after?.() },
  ]);
}

/** 网站 row: 打开详情 · 改分类 › · 算进应用分类 › · 设置别名… · 设提醒… · 在浏览器里打开 · 复制域名 · ─ · 忽略这个网站 / 取消忽略 ·
 *  加入白名单 / 移出白名单 (with the website allowlist on). */
export async function siteListMenu(ev: MouseEvent, s: WebSite, c: ListMenuCtx) {
  const { clientX: x, clientY: y } = ev;
  const ig = await api.urlIgnoreState(s.domain).catch(() => ({ ignored: false, byRegex: false, whiteListed: false }));
  openMenu(ev, [
    { label: t("menu.list.open"), icon: "chart", shortcut: "Enter", run: c.open },
    { label: t("menu.list.category"), icon: "tag", shortcut: "›", run: () => categoryMenuAt(x, y, c.categories, c.current, (id) => void c.setCategory(id)) },
    ...siteAppEntries(ev, [s.id], c.after),
    { label: t("menu.list.alias"), icon: "edit", run: async () => (await editSiteAlias(s)) && c.after?.() },
    reminderItem(siteTarget(s)),
    { label: t("menu.list.browser"), icon: "external", run: () => api.openUrl(s.domain).catch(fail) },
    { label: t("menu.copyDomain"), icon: "copy", run: () => copyText(s.domain).then(() => toast(t("common.copied"))) },
    "-",
    ig.byRegex
      ? { label: t("menu.byRule"), icon: "eyeoff", disabled: true, run: () => {} }
      : {
          label: t(ig.ignored ? "menu.unignore" : "menu.list.ignoreSite"),
          icon: ig.ignored ? "eye" : "eyeoff",
          run: async () => {
            await toggleIgnoreSite(s, !ig.ignored);
            c.after?.();
          },
        },
    ...whiteSiteEntries(s, ig.whiteListed, c.after),
  ]);
}

/** Right-click on a selected row: the menu acts on the whole selection (改分类 › / 忽略; `more` between them). */
export function selectionMenu(
  ev: MouseEvent,
  n: number,
  categories: { id: number; name: string }[],
  setCategory: (id: number) => void,
  ignore: () => void,
  more: MenuEntry[] = [],
) {
  const { clientX: x, clientY: y } = ev;
  openMenu(ev, [
    { label: t("menu.list.categoryMany", { n }), icon: "tag", shortcut: "›", run: () => categoryMenuAt(x, y, categories, null, setCategory) },
    ...more,
    { label: tn("menu.list.ignoreMany", n), icon: "eyeoff", run: ignore },
  ]);
}

/** Batch 忽略 with a confirm dialog listing the names. `keys` = process names (apps) / domains (sites). True when done. */
export async function ignoreMany(kind: "app" | "site", names: string[], keys: string[]): Promise<boolean> {
  const n = names.length;
  const first = names.slice(0, 12).join(t("common.listSep"));
  const shown = n > 12 ? t("dlg.ignoreMany.more", { names: first, n }) : first;
  const ok = await confirm(tn(`dlg.ignoreMany.${kind}`, n), `${shown}\n\n${t("dlg.ignoreMany.note")}`, {
    ok: t("common.ignore"),
    danger: true,
  });
  if (!ok) return false;
  const list = kind === "app" ? "ignoreProcess" : "ignoreUrl";
  try {
    for (const k of [...new Set(keys.filter(Boolean))]) await api.setListEntry(list, k, true);
    state.config = await api.config();
    toast(tn(`toast.ignoredMany.${kind}`, n));
    return true;
  } catch (e) {
    fail(e);
    return false;
  }
}

export { saveConfig };
