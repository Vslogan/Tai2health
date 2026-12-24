// The question before a category is deleted (编辑分类, 分类 and 分类成员): says what goes with it.
import { t, tn } from "../i18n";
import { cap } from "../i18n/core";
import { api, type CatalogKind, type ReminderKind } from "./api";
import { state } from "./store";
import { confirm } from "./ui";

export async function confirmDeleteCategory(kind: CatalogKind, id: number, name: string): Promise<boolean> {
  const [members, rules] = await Promise.all([kind === "app" ? api.appsByCategory(id) : api.sitesByCategory(id), api.categoryRules(kind, id)]);
  const k: ReminderKind = kind === "app" ? "category" : "siteCategory";
  const reminder = !!state.config?.Reminders.some((r) => r.Kind === k && r.TargetId === id);
  const parts: string[] = [];
  if (members.length) parts.push(tn(`catDel.${kind}`, members.length));
  const sites = kind === "app" ? [...state.siteAppCats.values()].filter((c) => c === id).length : 0;
  if (sites) parts.push(tn("catDel.sitesOut", sites));
  if (kind === "app" && state.windowRules.some((r) => r.categoryId === id)) parts.push(t("catDel.titles"));
  if (rules.length || reminder) parts.push(t(`catDel.with.${rules.length ? (reminder ? "both" : "rules") : "reminder"}`));
  const last = parts.pop();
  const all = last && parts.length ? t("catDel.join", { a: parts.join(t("common.clauseSep")), b: last }) : last;
  return confirm(t("cats.delete.title", { name }), all && t("catDel.end", { s: cap(all) }), { ok: t("common.delete"), danger: true });
}
