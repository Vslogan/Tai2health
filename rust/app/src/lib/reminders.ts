// Usage reminders (#416, #276): 设提醒… in the app / site / category menus and 设置 › 提醒 open the one ReminderDialog
// mounted in App.vue. Rules live in the config (Reminders), one per target; tai-core checks them (reminders.rs).
import { ref } from "vue";
import { t as tx } from "../i18n";
import type { App, Reminder, ReminderKind, WebSite } from "./api";
import { displayName, siteName } from "./actions";
import type { MenuItem } from "./ui";

export interface ReminderTarget {
  kind: ReminderKind;
  id: number;
  name: string;
  iconFile: string;
  /** Category colour. */
  color?: string;
}

/** 应用 / 网站 / 应用分类 / 网站分类. */
export const kindLabel = (k: ReminderKind): string => tx(`remind.kind.${k}`);
/** Longest limit: a whole day (REMINDER_MINUTES_MAX in tai-core). */
export const MINUTES_MAX = 1440;

/** The open dialog; `target` null = pick one first. `keepOff`: a rule that is switched off stays off when saved (设置 ›
 *  提醒, where the switch is in sight); from a menu, saving always switches it on. */
export const reminderReq = ref<{ target: ReminderTarget | null; keepOff: boolean } | null>(null);
export function openReminder(target: ReminderTarget | null = null, keepOff = false) {
  reminderReq.value = { target, keepOff };
}

export const appTarget = (a: App): ReminderTarget => ({ kind: "app", id: a.id, name: displayName(a), iconFile: a.iconFile });
export const siteTarget = (s: WebSite): ReminderTarget => ({ kind: "site", id: s.id, name: siteName(s), iconFile: s.iconFile });
export const categoryTarget = (kind: "app" | "site", c: { id: number; name: string; iconFile: string; color: string }): ReminderTarget => ({
  kind: kind === "app" ? "category" : "siteCategory",
  id: c.id,
  name: c.name,
  iconFile: c.iconFile,
  color: c.color,
});

export const reminderItem = (t: ReminderTarget): MenuItem => ({ label: tx("menu.remind"), icon: "bell", run: () => openReminder(t) });

export const ruleFor = (rules: Reminder[], t: ReminderTarget) => rules.find((r) => r.Kind === t.kind && r.TargetId === t.id);
