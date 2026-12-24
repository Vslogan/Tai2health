// Colour skins (#434): variant metadata, config resolution and thumbnail swatches (pure module, no DOM).
// General.ThemeSkin: "" = Tai default, else a family id in SKIN_VARIANTS.
// General.DarkThemeSkin: "" = pair with ThemeSkin's dark variant, "default" = Tai default dark, else a family id.
// Unknown values fall back to default / "". Light/dark mode itself stays in General.Theme and <html>.dark.

type SkinFamily = "catppuccin" | "github" | "one" | "tokyonight" | "everforest";

export interface SkinPreview {
  bg: string;
  card: string;
  line: string;
  fg: string;
  primary: string;
  c2: string;
  c3: string;
}

interface SkinVariant {
  family: SkinFamily;
  dark: boolean;
  familyName: string;
  variantName: string;
  fullName: string;
  /** Fixed swatches from this variant's palette (never the live global CSS vars). */
  preview: SkinPreview;
}

/** Swatches of the built-in Tai default palette (mirrors style.css :root / html.dark). */
export const DEFAULT_SKIN_PREVIEW: Record<"light" | "dark", SkinPreview> = {
  light: { bg: "#fafafa", card: "#ffffff", line: "#e4e4e7", fg: "#09090b", primary: "#ff6a2b", c2: "#3b3f8f", c3: "#e8123a" },
  dark: { bg: "#09090b", card: "#09090b", line: "#27272a", fg: "#fafafa", primary: "#ff7a3d", c2: "#7b80e6", c3: "#ff4d6a" },
};

/** Light + dark variants per family; array order = card order in the picker (Tai default is prepended). */
export const SKIN_VARIANTS: SkinVariant[] = [
  {
    family: "github", dark: false, familyName: "GitHub", variantName: "Light", fullName: "GitHub Light",
    preview: { bg: "#f6f8fa", card: "#ffffff", line: "#d1d9e0", fg: "#1f2328", primary: "#0969da", c2: "#e16f24", c3: "#bf3989" },
  },
  {
    family: "github", dark: true, familyName: "GitHub", variantName: "Dark", fullName: "GitHub Dark",
    preview: { bg: "#0d1117", card: "#151b23", line: "#3d444d", fg: "#f0f6fc", primary: "#4493f8", c2: "#f0883e", c3: "#db61a2" },
  },
  {
    family: "one", dark: false, familyName: "One", variantName: "Light", fullName: "One Light",
    preview: { bg: "#eaeaeb", card: "#ffffff", line: "#dbdbdc", fg: "#383a42", primary: "#4078f2", c2: "#e45649", c3: "#50a14f" },
  },
  {
    family: "one", dark: true, familyName: "One", variantName: "Dark", fullName: "One Dark",
    preview: { bg: "#21252b", card: "#282c34", line: "#3c4049", fg: "#abb2bf", primary: "#61afef", c2: "#d19a66", c3: "#c678dd" },
  },
  {
    family: "catppuccin", dark: false, familyName: "Catppuccin", variantName: "Latte", fullName: "Catppuccin Latte",
    preview: { bg: "#e6e9ef", card: "#eff1f5", line: "#ccd0da", fg: "#4c4f69", primary: "#8839ef", c2: "#fe640b", c3: "#179299" },
  },
  {
    family: "catppuccin", dark: true, familyName: "Catppuccin", variantName: "Mocha", fullName: "Catppuccin Mocha",
    preview: { bg: "#181825", card: "#1e1e2e", line: "#313244", fg: "#cdd6f4", primary: "#cba6f7", c2: "#fab387", c3: "#94e2d5" },
  },
  {
    family: "tokyonight", dark: false, familyName: "Tokyo Night", variantName: "Day", fullName: "Tokyo Night Day",
    preview: { bg: "#d0d5e3", card: "#e1e2e7", line: "#c4c8da", fg: "#253560", primary: "#2c74d9", c2: "#b15c00", c3: "#007197" },
  },
  {
    family: "tokyonight", dark: true, familyName: "Tokyo Night", variantName: "Night", fullName: "Tokyo Night Night",
    preview: { bg: "#16161e", card: "#1a1b26", line: "#292e42", fg: "#c0caf5", primary: "#7aa2f7", c2: "#e0af68", c3: "#9d7cd8" },
  },
  {
    family: "everforest", dark: false, familyName: "Everforest", variantName: "Light", fullName: "Everforest Light",
    preview: { bg: "#efebd4", card: "#fdf6e3", line: "#e6e2cc", fg: "#424e54", primary: "#6c7b1c", c2: "#f85552", c3: "#3181af" },
  },
  {
    family: "everforest", dark: true, familyName: "Everforest", variantName: "Dark", fullName: "Everforest Dark",
    preview: { bg: "#232a2e", card: "#2d353b", line: "#3d484d", fg: "#d3c6aa", primary: "#a7c080", c2: "#d699b6", c3: "#83c092" },
  },
];

/** Known family ids, derived from SKIN_VARIANTS (single source of truth). */
const FAMILY_IDS: ReadonlySet<string> = new Set(SKIN_VARIANTS.map((s) => s.family));

function normSkinFamily(v: string | undefined | null): string {
  return v != null && FAMILY_IDS.has(v) ? v : "";
}

function normDarkSkinOverride(v: string | undefined | null): string {
  return v === "default" || normSkinFamily(v) ? (v as string) : "";
}

/** Effective family for the active mode: "" = Tai default, else a family id. */
export function effectiveSkin(light: string | undefined, darkOverride: string | undefined, dark: boolean): string {
  const l = normSkinFamily(light);
  if (!dark) return l;
  const ov = normDarkSkinOverride(darkOverride);
  return ov === "default" ? "" : ov || l;
}

/** Official full name (e.g. "Catppuccin Latte"); "" for Tai default or unknown. */
export function skinFullName(family: string, dark: boolean): string {
  const v = SKIN_VARIANTS.find((s) => s.family === family && s.dark === dark);
  return v ? v.fullName : "";
}
