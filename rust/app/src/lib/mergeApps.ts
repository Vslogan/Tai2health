// Merging one app into another one (#440): 合并到其他应用… in the app menus opens the one MergeDialog mounted in App.vue.
// tai-core `app_merge.rs` does it; afterwards the source is gone and its process name leads to the target.
import { ref } from "vue";
import { t } from "../i18n";
import type { App } from "./api";
import type { MenuItem } from "./ui";

/** The app to merge away while the dialog is open. */
export const mergeReq = ref<App | null>(null);
export const mergeItem = (a: App): MenuItem => ({ label: t("menu.merge"), icon: "transfer", run: () => (mergeReq.value = a) });

const plain = (s: string | null | undefined) =>
  (s ?? "")
    .normalize("NFKC")
    .toLowerCase()
    .replace(/\.exe$/, "")
    .replace(/[\s-]+/g, "");
const names = (a: App) => [a.name, a.alias, a.description].map(plain).filter(Boolean);
/** Does a name of one app also belong to the other? Upper case, spaces, hyphens and `.exe` make no difference. */
export function sameNamed(a: App): (b: App) => boolean {
  const own = new Set(names(a));
  return (b) => names(b).some((n) => own.has(n));
}
