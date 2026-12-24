// Names that both the settings page and its overview card show.
import { t } from "../../i18n";
import type { Status } from "../../lib/api";

/** General.Theme: 0 light, 1 dark, 2 as in Windows. */
export const themeName = (v: number): string => t(v === 0 ? "theme.light" : v === 1 ? "theme.dark" : "theme.system");

/** General.StartPage, by its value. */
export const START_PAGES = [
  { label: "nav.overview", icon: "home" },
  { label: "common.apps", icon: "app" },
  { label: "common.sites", icon: "globe" },
  { label: "nav.categories", icon: "tag" },
] as const;

export const statusName = (s: Status["state"]): string => t(`set.status.${s}`);
