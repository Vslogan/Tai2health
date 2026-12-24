# 01 — Design system: tokens, base styles, components/ui APIs, shell

Obeys `00-BASE.md`. Owner of everything here: **foundation** (style.css, App.vue, components/ui/**,
TopBar.vue, PeriodNav.vue, Overlay.vue, AppIcon.vue, Icon.vue, lib/ui.ts styling, lib/store.ts theme).
Page agents code against the APIs below **before they exist**. Do not deviate from prop names/types.

Conventions used by every component:
- `<script setup lang="ts">`, `defineModel` for v-model (`modelValue` unless named), `withDefaults(defineProps<…>())`.
- All sizes in px. `size` props are always `"sm" | "md" | "lg"` → heights 22 / 26 / 30 (`--h-sm/md/lg`).
- Icons are names from `components/Icon.vue` (string). Default icon size in controls = 14 (12 in `sm`).
- No component sets outer margin. Layout spacing is the parent's job (gap utilities).
- Colors only through tokens below. Never hard-code hex in pages except DB category colors.

---------------------------------------------------------------------------------------------------

## 1. Tokens (`src/style.css`)

### 1.1 Naming decision — read this
- `--primary` is the brand (teal). `--accent` is kept **as an alias of `--primary`** (legacy pages and
  "ThemeColor accent" both mean brand). It is NOT shadcn's hover surface.
- The neutral hover surface is `--hover` (and `--hover-strong` for pressed/selected). Both are
  translucent so they work over background, card and popover alike.
- `--muted` is a solid neutral fill (tracks, skeletons, inactive meter track, kbd).

### 1.2 `:root` (light) — paste verbatim

```css
:root {
  /* surfaces */
  --background: #f6f6f7;
  --foreground: #18181b;
  --card: #ffffff;
  --card-foreground: #18181b;
  --popover: #ffffff;
  --popover-foreground: #18181b;
  --muted: #f1f1f3;
  --muted-foreground: #71717a;
  --subtle-foreground: #a1a1aa;          /* 3rd-level text: axis ticks, placeholders, hints */
  --border: #e6e6e9;
  --border-soft: #efeff1;                /* row separators inside tables/lists */
  --input: #e0e0e4;                      /* input border */
  --input-strong: #d4d4d8;               /* checkbox/switch-off border/track */
  --input-bg: #ffffff;
  --hover: rgba(24, 24, 27, 0.045);
  --hover-strong: rgba(24, 24, 27, 0.08);
  --pill-bg: #ffffff;                    /* active pill in capsule nav / segmented */

  /* brand */
  --primary-base: #0d9488;               /* teal-600 */
  --primary: var(--primary-base);
  --primary-foreground: #ffffff;
  --primary-text: #0f766e;               /* brand-colored text on neutral bg (links, active labels) */
  --primary-hover: color-mix(in oklab, var(--primary) 88%, black);
  --primary-soft: color-mix(in oklab, var(--primary) 12%, transparent);
  --primary-softer: color-mix(in oklab, var(--primary) 6%, transparent);
  --ring: color-mix(in oklab, var(--primary) 60%, transparent);
  --ring-soft: color-mix(in oklab, var(--primary) 20%, transparent);
  --accent: var(--primary);              /* legacy alias = brand */

  /* neutrals for secondary buttons */
  --secondary: #f1f1f3;
  --secondary-foreground: #18181b;

  /* semantic */
  --destructive: #dc2626;
  --destructive-foreground: #ffffff;
  --destructive-soft: color-mix(in oklab, var(--destructive) 12%, transparent);
  --success: #16a34a;
  --success-soft: color-mix(in oklab, var(--success) 13%, transparent);
  --warning: #d97706;
  --warning-soft: color-mix(in oklab, var(--warning) 14%, transparent);
  --coral: #ff6b57;                      /* highlight: alerts, late-night, fallers. Sparingly. */
  --coral-text: #e5482f;                 /* coral used as text on light bg (contrast) */
  --coral-soft: color-mix(in oklab, var(--coral) 14%, transparent);

  /* charts: categorical (order fixed: teal, violet, amber, sky, rose, lime, orange, slate) */
  --chart-1: #0d9488;
  --chart-2: #8b5cf6;
  --chart-3: #f59e0b;
  --chart-4: #0ea5e9;
  --chart-5: #f43f5e;
  --chart-6: #84cc16;
  --chart-7: #f97316;
  --chart-8: #64748b;
  --chart-other: #d4d4d8;                /* "其他" bucket */
  --chart-uncategorized: #a1a1aa;        /* same as store.categoryOf fallback */
  --chart-axis: #a1a1aa;
  --chart-grid: #ececef;

  /* heat ramp (YearCalendar, Punchcard). 0 = no data */
  --heat-0: #f1f1f3;
  --heat-1: #ccfbf1;
  --heat-2: #5eead4;
  --heat-3: #14b8a6;
  --heat-4: #0f766e;

  /* radius */
  --radius-sm: 4px;                      /* menu items, badges, checkbox, kbd, skeleton */
  --radius-md: 6px;                      /* controls: button, input, select, segmented track */
  --radius-lg: 8px;                      /* cards, popover, context menu, toast */
  --radius-xl: 10px;                     /* dialog */
  --radius-full: 999px;

  /* shadows */
  --shadow-xs: 0 1px 2px rgba(24, 24, 27, 0.05);
  --shadow-sm: 0 1px 2px rgba(24, 24, 27, 0.04), 0 2px 8px -2px rgba(24, 24, 27, 0.07);
  --shadow-pop: 0 10px 32px -8px rgba(24, 24, 27, 0.22), 0 2px 6px -2px rgba(24, 24, 27, 0.08);
  --shadow-card: var(--shadow-xs);

  /* typography */
  --font: "Segoe UI Variable Text", "Segoe UI", "Microsoft YaHei UI", system-ui, sans-serif;
  --font-display: "Segoe UI Variable Display", "Segoe UI", "Microsoft YaHei UI", system-ui, sans-serif;
  --font-mono: "Cascadia Mono", Consolas, monospace;
  --fs-xs: 11px;      /* axis, badge, kbd, footnotes */
  --fs-sm: 11.5px;    /* labels, table header, descriptions */
  --fs-base: 12.5px;  /* body, controls, table cells */
  --fs-md: 13px;      /* emphasized body, brand text, lg buttons */
  --fs-lg: 15px;      /* page title, dialog title */
  --fs-xl: 20px;      /* secondary KPI numerals */
  --fs-2xl: 22px;     /* primary KPI numerals */
  --lh-tight: 1.15;   /* numerals */
  --lh-snug: 1.3;     /* titles, single-line controls */
  --lh-base: 1.5;     /* body / paragraphs */
  --fw-medium: 500;
  --fw-semibold: 600;

  /* spacing scale */
  --s-2: 2px; --s-4: 4px; --s-6: 6px; --s-8: 8px; --s-10: 10px; --s-12: 12px;
  --s-14: 14px; --s-16: 16px; --s-20: 20px; --s-24: 24px;

  /* controls */
  --h-sm: 22px;
  --h-md: 26px;
  --h-lg: 30px;
  --topbar-h: 44px;
  --subheader-h: 36px;
  --page-max: 1440px;
  --page-px: 20px;
  --grid-gap: 12px;
  --card-p: 12px 14px;

  /* z-index layers */
  --z-sticky: 10;     /* sticky table headers, sticky sub-header */
  --z-topbar: 20;
  --z-popover: 40;    /* Popover, Select panel */
  --z-menu: 50;       /* context menu */
  --z-dialog: 60;
  --z-toast: 70;
  --z-tooltip: 80;

  /* motion */
  --dur-1: 80ms;      /* hover color/bg */
  --dur-2: 140ms;     /* popover/menu/dialog enter, route fade */
  --dur-3: 220ms;     /* sliding indicators, switch thumb */
  --dur-4: 320ms;     /* meter widths, skeleton fade-out */
  --ease-out: cubic-bezier(0.2, 0.8, 0.2, 1);
  --ease-in-out: cubic-bezier(0.4, 0, 0.2, 1);
  --ease-spring: cubic-bezier(0.3, 1.2, 0.5, 1);   /* tiny overshoot, indicators only */

  /* legacy aliases (old pages/components until they are rewritten; do not use in new code) */
  --bg: var(--background);
  --panel: var(--card);
  --panel-2: var(--muted);
  --text: var(--foreground);
  --text-2: var(--muted-foreground);
  --text-3: var(--subtle-foreground);
  --accent-text: var(--primary-text);
  --accent-soft: var(--primary-soft);
  --accent-softer: var(--primary-softer);
  --danger: var(--destructive);
  --ok: var(--success);
  --shadow: var(--shadow-xs);
  --radius: var(--radius-lg);

  color-scheme: light;
}
```

### 1.3 `html.dark` — paste verbatim

```css
html.dark {
  --background: #0b0b0d;
  --foreground: #f4f4f5;
  --card: #131316;
  --card-foreground: #f4f4f5;
  --popover: #18181b;
  --popover-foreground: #f4f4f5;
  --muted: #1f1f23;
  --muted-foreground: #a1a1aa;
  --subtle-foreground: #71717a;
  --border: #26262b;
  --border-soft: #1e1e22;
  --input: #2e2e34;
  --input-strong: #3f3f46;
  --input-bg: rgba(255, 255, 255, 0.03);
  --hover: rgba(255, 255, 255, 0.055);
  --hover-strong: rgba(255, 255, 255, 0.09);
  --pill-bg: #2a2a30;

  --primary-base: #2dd4bf;               /* teal-400 */
  --primary-foreground: #042f2e;
  --primary-text: #2dd4bf;
  --primary-hover: color-mix(in oklab, var(--primary) 85%, white);
  --primary-soft: color-mix(in oklab, var(--primary) 16%, transparent);
  --primary-softer: color-mix(in oklab, var(--primary) 8%, transparent);
  --ring: color-mix(in oklab, var(--primary) 65%, transparent);
  --ring-soft: color-mix(in oklab, var(--primary) 25%, transparent);

  --secondary: #222226;
  --secondary-foreground: #f4f4f5;

  --destructive: #f87171;
  --destructive-foreground: #1c0a0a;
  --destructive-soft: color-mix(in oklab, var(--destructive) 16%, transparent);
  --success: #4ade80;
  --success-soft: color-mix(in oklab, var(--success) 15%, transparent);
  --warning: #fbbf24;
  --warning-soft: color-mix(in oklab, var(--warning) 15%, transparent);
  --coral: #ff7a66;
  --coral-text: #ff8a78;
  --coral-soft: color-mix(in oklab, var(--coral) 16%, transparent);

  --chart-1: #2dd4bf;
  --chart-2: #a78bfa;
  --chart-3: #fbbf24;
  --chart-4: #38bdf8;
  --chart-5: #fb7185;
  --chart-6: #a3e635;
  --chart-7: #fb923c;
  --chart-8: #94a3b8;
  --chart-other: #3f3f46;
  --chart-uncategorized: #71717a;
  --chart-axis: #71717a;
  --chart-grid: #222227;

  --heat-0: #1c1c20;
  --heat-1: #113f3b;
  --heat-2: #115e59;
  --heat-3: #0d9488;
  --heat-4: #2dd4bf;

  --shadow-xs: 0 1px 2px rgba(0, 0, 0, 0.4);
  --shadow-sm: 0 1px 2px rgba(0, 0, 0, 0.35), 0 2px 8px -2px rgba(0, 0, 0, 0.4);
  --shadow-pop: 0 16px 40px -8px rgba(0, 0, 0, 0.7), 0 0 0 1px rgba(255, 255, 255, 0.04);
  --shadow-card: none;                   /* dark cards = border only */

  color-scheme: dark;
}
```

### 1.4 Accent override from config ThemeColor

Rule (00-BASE): `config.General.ThemeColor` overrides primary unless it is a legacy default
`#2b20d9` / `#5b4bff` (case-insensitive) or not a valid `#rrggbb` → treat as unset (teal).

`lib/store.ts` `applyTheme()` (foundation, theme part only; keep all existing exports):

```ts
export const LEGACY_ACCENTS = ["#2b20d9", "#5b4bff"];
/** Value Settings writes for the "默认（青绿）" swatch. Keeps the C# app happy (valid color) while meaning "unset". */
export const DEFAULT_ACCENT_VALUE = "#2b20d9";
export function isCustomAccent(c: string | undefined | null): boolean {
  return !!c && /^#[0-9a-f]{6}$/i.test(c) && !LEGACY_ACCENTS.includes(c.toLowerCase());
}
function applyTheme() {
  const g = state.config?.General;
  const mode = g?.Theme ?? 2;
  state.dark = mode === 1 || (mode === 2 && media.matches);
  const root = document.documentElement;
  root.classList.toggle("dark", state.dark);
  const custom = isCustomAccent(g?.ThemeColor);
  root.classList.toggle("custom-accent", custom);
  if (custom) root.style.setProperty("--user-accent", g!.ThemeColor);
  else root.style.removeProperty("--user-accent");
  root.style.removeProperty("--accent"); // old code set it inline; it would shadow the alias
}
```

CSS (after the two blocks above). Every derived token (`--primary-soft`, `--ring`, `--primary-hover`,
`--accent`) is written in terms of `var(--primary)` on the same element, so overriding `--primary` alone
re-derives all of them automatically:

```css
html.custom-accent {
  --primary: var(--user-accent);
  --primary-foreground: #ffffff;
  --primary-text: color-mix(in oklab, var(--user-accent) 85%, black);
  --chart-1: var(--primary);
  --heat-1: color-mix(in oklab, var(--primary) 22%, var(--heat-0));
  --heat-2: color-mix(in oklab, var(--primary) 45%, var(--heat-0));
  --heat-3: color-mix(in oklab, var(--primary) 72%, var(--heat-0));
  --heat-4: var(--primary-text);
}
html.dark.custom-accent {
  --primary: color-mix(in oklab, var(--user-accent) 72%, white);   /* lift for dark bg */
  --primary-foreground: #0b0b0d;
  --primary-text: var(--primary);
  --heat-4: var(--primary);
}
```

Settings page note (page-settings): swatch list should start with a teal "默认" swatch that writes
`DEFAULT_ACCENT_VALUE`; selected state = `!isCustomAccent(cfg.General.ThemeColor)`. Other swatches:
`#3b82f6 #6366f1 #8b5cf6 #ec4899 #f97316 #10b981` + native color input.

### 1.5 Reading tokens from JS (ECharts, canvas)
`getComputedStyle(root).getPropertyValue("--x")` returns the *unresolved* text for `color-mix(...)`
tokens (and in custom-accent mode the heat/primary tokens are color-mix). Canvas needs a concrete color.
Resolve with a probe element (helper owned by charts in `lib/charts.ts`, see 02-charts):
`probe.style.color = "var(--heat-2)"; getComputedStyle(probe).color` → `rgb(...)`. Re-resolve when
`state.dark` or `state.config.General.ThemeColor` changes.

---------------------------------------------------------------------------------------------------

## 2. Global base styles (`src/style.css`, after tokens)

```css
*, *::before, *::after { box-sizing: border-box; }
html, body, #app { margin: 0; height: 100%; overflow: hidden; }
body {
  font-family: var(--font); font-size: var(--fs-base); line-height: var(--lh-base);
  color: var(--foreground); background: var(--background);
  -webkit-font-smoothing: antialiased; text-rendering: optimizeLegibility;
  user-select: none; cursor: default;
}
h1, h2, h3, h4, p { margin: 0; font-weight: inherit; font-size: inherit; }
input, textarea, select, button { font: inherit; color: inherit; }
button { cursor: pointer; background: none; border: 0; padding: 0; }
button:disabled { cursor: default; }
img { -webkit-user-drag: none; }
a { color: var(--primary-text); text-decoration: none; }
a:hover { text-decoration: underline; }

/* text selection only where it makes sense */
input, textarea, .selectable { user-select: text; cursor: text; }
::selection { background: color-mix(in oklab, var(--primary) 28%, transparent); color: inherit; }

/* focus: keyboard only */
:focus { outline: none; }
:focus-visible { outline: 2px solid var(--ring); outline-offset: 1px; border-radius: var(--radius-sm); }
/* inputs draw their own ring (see Input) */
input:focus-visible, textarea:focus-visible { outline: none; }

/* thin scrollbars */
::-webkit-scrollbar { width: 8px; height: 8px; }
::-webkit-scrollbar-track, ::-webkit-scrollbar-corner { background: transparent; }
::-webkit-scrollbar-thumb {
  background: color-mix(in oklab, var(--muted-foreground) 30%, transparent);
  border-radius: var(--radius-full); border: 2px solid transparent; background-clip: content-box;
}
::-webkit-scrollbar-thumb:hover { background-color: color-mix(in oklab, var(--muted-foreground) 55%, transparent); }
.scroll-thin::-webkit-scrollbar { width: 6px; height: 6px; }

@media (prefers-reduced-motion: reduce) {
  *, *::before, *::after { animation-duration: 1ms !important; transition-duration: 1ms !important; }
}
```

### 2.1 Utility classes (global; prefer these over ad-hoc CSS in pages)

Numbers
- `.tnum` → `font-variant-numeric: tabular-nums;`
- `.num` (legacy, keep) → tabular-nums + `font-family: var(--font-display)`.
- `.kpi-num` → `font-family: var(--font-display); font-size: var(--fs-2xl); font-weight: 600; line-height: var(--lh-tight); letter-spacing: -0.01em; font-variant-numeric: tabular-nums;`
- `.mono` → `font-family: var(--font-mono); font-size: 0.94em;`

Text
- Size: `.fs-xs` 11, `.fs-sm` 11.5, `.fs-base` 12.5, `.fs-md` 13, `.fs-lg` 15, `.fs-xl` 20, `.fs-2xl` 22.
- Weight: `.fw-medium` 500, `.fw-semibold` 600.
- Color: `.text-fg`, `.text-muted` (muted-foreground), `.text-subtle` (subtle-foreground), `.text-primary`
  (uses `--primary-text`), `.text-coral` (`--coral-text`), `.text-success`, `.text-warning`, `.text-destructive`.
- `.truncate` → `overflow:hidden; text-overflow:ellipsis; white-space:nowrap; min-width:0;`
- `.nowrap`, `.lh-tight`, `.lh-snug`.
- `.label` → `font-size: var(--fs-sm); color: var(--muted-foreground); line-height: var(--lh-snug);`
- Legacy (keep, retuned): `.muted` = text-muted, `.faint` = text-subtle, `.small` = fs-sm, `.ellipsis` = truncate.

Layout
- `.page` → `max-width: var(--page-max); margin: 0 auto; padding: 0 var(--page-px) 24px;`
- `.page-header` → `position: sticky; top: 0; z-index: var(--z-sticky); height: var(--subheader-h);
  display:flex; align-items:center; gap: 8px; background: var(--background); margin-bottom: 4px;`
  (sticky so period controls stay visible while scrolling the content area).
- `.page-title` → `font-size: var(--fs-lg); font-weight: 600; line-height: var(--lh-snug); white-space: nowrap;`
- `.page-subtitle` → `font-size: var(--fs-sm); color: var(--muted-foreground);` (inline after title, gap 8).
- `.grid-12` → `display:grid; grid-template-columns: repeat(12, minmax(0, 1fr)); gap: var(--grid-gap); align-items: stretch;`
- `.grid-12.tight` → gap 10px.
- `.span-1` … `.span-12` → `grid-column: span N;` `.span-full` → `grid-column: 1 / -1;`
- `.row-span-2` → `grid-row: span 2;`
- Narrow override (viewport ≤ 1100px): `.sm-span-4`, `.sm-span-6`, `.sm-span-12` →
  `@media (max-width: 1100px) { .sm-span-6 { grid-column: span 6; } … }` (declared after `.span-*`).
- `.stack` → flex column, gap 12. `.stack-8` → gap 8. `.row` → `display:flex; align-items:center; gap:8px; min-width:0;`
  `.row-6`, `.row-4` → gap 6 / 4. `.cluster` → row + `flex-wrap: wrap`. `.spacer` → `flex: 1;` `.ml-auto` → `margin-left:auto;`
- `.hairline` → `border-top: 1px solid var(--border-soft);`
- Page change `.page-in`: the new page fades in from opacity 0, `var(--dur-2) var(--ease-out)`; the old one goes at once.

Legacy classes `.card .card-title .btn .input .seg .switch .tag .dot .empty .grid .page-head` stay in a
`/* LEGACY */` block re-tuned to the new tokens/sizes (btn h26, input h26, card radius 8 + border) so not-yet
migrated screens don't break. Foundation deletes the block at the end when `grep` finds no users.

---------------------------------------------------------------------------------------------------

## 3. `components/ui/*` — exact APIs

Barrel `components/ui/index.ts`:

```ts
export { default as Button } from "./Button.vue";
export { default as IconButton } from "./IconButton.vue";
export { default as Card } from "./Card.vue";
export { default as Badge } from "./Badge.vue";
export { default as Segmented } from "./Segmented.vue";
export { default as Tabs } from "./Tabs.vue";
export { default as Select } from "./Select.vue";
export { default as Input } from "./Input.vue";
export { default as SearchInput } from "./SearchInput.vue";
export { default as Switch } from "./Switch.vue";
export { default as Checkbox } from "./Checkbox.vue";
export { default as Tooltip } from "./Tooltip.vue";
export { default as Kbd } from "./Kbd.vue";
export { default as Stat } from "./Stat.vue";
export { default as DataTable } from "./DataTable.vue";
export { default as Meter } from "./Meter.vue";
export { default as Avatar } from "./Avatar.vue";
export { default as EmptyState } from "./EmptyState.vue";
export { default as Skeleton } from "./Skeleton.vue";
export { default as Divider } from "./Divider.vue";
export { default as ColorDot } from "./ColorDot.vue";
export { default as Dialog } from "./Dialog.vue";
export { default as Popover } from "./Popover.vue";
export * from "./types";
```

`components/ui/types.ts`:

```ts
export type Size = "sm" | "md" | "lg";
export type ButtonVariant = "default" | "primary" | "secondary" | "ghost" | "outline" | "soft" | "destructive" | "link";
export type BadgeVariant = "default" | "secondary" | "outline" | "primary" | "success" | "warning" | "destructive" | "coral";
export interface SegOption<V extends string | number = string> { value: V; label: string; icon?: string; title?: string; disabled?: boolean }
export interface TabOption<V extends string | number = string> { value: V; label: string; icon?: string; count?: number; disabled?: boolean }
export interface SelectOption<V extends string | number = string | number> {
  value: V; label: string; icon?: string; color?: string; description?: string; disabled?: boolean;
}
export interface Column<T = any> {
  key: string;
  title: string;
  width?: number | string;          // number = px; omitted = flexible
  minWidth?: number;
  align?: "left" | "right" | "center"; // default "left"; "right" also applies .tnum
  sortable?: boolean;
  sort?: (a: T, b: T) => number;    // ascending comparator; if absent compares row[key]
  format?: (row: T) => string | number; // default cell content when no #cell-<key> slot
  ellipsis?: boolean;               // default true
  headerTitle?: string;             // native title tooltip on header
}
export interface SortState { key: string; dir: "asc" | "desc" }
export interface MeterSegment { value: number; color: string; label?: string }
```

Internal composable `components/ui/useIndicator.ts` (used by TopBar, Segmented, Tabs):
`useIndicator(container: Ref<HTMLElement | undefined>, active: () => unknown): { style: Ref<CSSProperties>, ready: Ref<boolean> }`.
Finds the child `[data-active="true"]` inside container; style = `{ width: w+'px', transform: translateX(x px), opacity: found ? 1 : 0 }`
where x = `el.offsetLeft`. Recompute on `watch(active, …, { flush: "post" })`, `ResizeObserver(container)`,
`document.fonts.ready`. The first measurement sets `ready=false` → no transition (no slide from 0); then `ready=true`
enables `transition: transform var(--dur-3) var(--ease-spring), width var(--dur-3) var(--ease-spring)`.

### 3.1 Button
Props:
| prop | type | default |
|---|---|---|
| variant | ButtonVariant | `"default"` |
| size | Size | `"md"` |
| icon | string | – (left icon) |
| iconRight | string | – |
| loading | boolean | false |
| disabled | boolean | false |
| block | boolean | false (width 100%) |
| type | `"button" \| "submit"` | `"button"` |
| title | string | – |
Emits: `click(e: MouseEvent)` (native, not emitted when disabled/loading). Slots: `default` (label).

Visual: inline-flex, center, `gap` sm 4 / md 6 / lg 6; height 22/26/30; padding-x 8/10/12; font 11.5/12.5/13,
weight 500, `white-space:nowrap`; radius md (sm uses `--radius-sm`+1 = 5px); icon 12/14/14.
- default: bg `--card`, border 1px `--border`, shadow-xs, color fg; hover bg `--muted`; active bg `--hover-strong`.
- primary: bg `--primary`, color `--primary-foreground`, no border; hover `--primary-hover`.
- secondary: bg `--secondary`, no border; hover `--hover-strong` over it.
- ghost: transparent, color `--muted-foreground`; hover bg `--hover`, color fg; active `--hover-strong`.
- outline: transparent + 1px `--border`; hover `--hover`.
- soft: bg `--primary-soft`, color `--primary-text`; hover bg `color-mix(in oklab, var(--primary) 20%, transparent)`.
- destructive: bg `--destructive`, color `--destructive-foreground`; hover 90% mix black.
- link: no bg/padding/height, color `--primary-text`, hover underline.
- disabled/loading: opacity .5, `pointer-events:none`. loading: 12px spinner (border 1.5px, currentColor, 600ms spin) replaces left icon.
- focus-visible: `outline: 2px solid var(--ring); outline-offset: 1px`.
- transition: background/color/border-color `var(--dur-1)`.
```vue
<Button variant="primary" icon="plus" @click="create">新建分类</Button>
<Button size="sm" variant="ghost" icon-right="right" @click="more">查看全部</Button>
<Button variant="destructive" :loading="busy">清空</Button>
```

### 3.2 IconButton
Props: `icon: string` (required), `size: Size = "md"` (square 22/26/30, icon 12/14/16),
`variant: "ghost" | "outline" | "default" = "ghost"`, `active: boolean = false`, `disabled: boolean = false`,
`title: string` (required; used for `title` and `aria-label`), `danger: boolean = false`.
Emits `click(e)`. No slots.
Visual: radius md; ghost color `--muted-foreground`, hover bg `--hover` + fg; active → bg `--hover-strong`, color fg;
danger → hover color `--destructive`, bg `--destructive-soft`; outline = 1px border; default = Button default look.
```vue
<IconButton icon="more" title="更多" @click="openMenu($event)" />
<IconButton icon="left" size="sm" title="上一页" :disabled="!canPrev" @click="prev" />
```

### 3.3 Card
Props: `title?: string`, `description?: string`, `padding: "none" | "sm" | "md" = "md"` (sm = 10px, md = 12px 14px),
`interactive: boolean = false`, `fill: boolean = false` (height 100%, flex column; body `flex:1; min-height:0`),
`bodyClass?: string`, `loading: boolean = false` (body replaced by 3 Skeleton lines).
Emits: `click(e)` (only meaningful with `interactive`).
Slots: `header-left` (replaces title+description), `header-right` (actions; use `sm` controls), `default`, `footer`.
Visual: bg `--card`, border 1px `--border`, radius lg, shadow `--shadow-card`. Header (rendered if title or either header
slot): flex, align center, gap 8, min-height 22, margin-bottom 10. Title 12.5/600/lh-snug fg, `white-space:nowrap`;
description inline after title (gap 6) 11.5 `--muted-foreground`, truncate; header-right `margin-left:auto; display:flex; gap:6px`.
With `padding="none"` the header keeps its own padding `12px 14px 0` and body has 0 padding (tables edge-to-edge).
Footer: margin-top 10, padding-top 8, `border-top: 1px solid var(--border-soft)`, font 11.5 muted, flex gap 8.
interactive: cursor pointer, hover border-color `--input-strong`, transition `var(--dur-1)`.
```vue
<Card title="应用排行" description="按使用时长" class="span-4">
  <template #header-right><Segmented v-model="mode" :options="modes" size="sm" /></template>
  <DataTable :rows="rows" :columns="cols" row-key="id" dense /></Card>
```

### 3.4 Badge
Props: `variant: BadgeVariant = "secondary"`, `size: "sm" | "md" = "md"`, `color?: string` (custom hex, e.g. category
color: bg `color-mix(in oklab, color 14%, transparent)`, text `color` mixed 75% with `--foreground`), `dot: boolean = false`
(6px dot before text in the variant color), `icon?: string` (11px). Slot `default`.
Visual: inline-flex, gap 4, height 16 (sm) / 18 (md), padding 0 5 / 0 6, radius sm, font 11 / 11.5, weight 500, nowrap.
Variants: default = fg bg + background text; secondary = `--muted` bg + muted-fg; outline = 1px border, muted-fg;
primary = `--primary-soft` + `--primary-text`; success/warning/destructive/coral = `--*-soft` bg + `--*` (coral: `--coral-text`).
```vue
<Badge variant="coral" dot>深夜</Badge>
<Badge :color="cat.color">{{ cat.name }}</Badge>
<Badge size="sm" variant="primary">新</Badge>
```

### 3.5 Segmented
Props: `modelValue` (v-model, `string | number`), `options: SegOption[]`, `size: "sm" | "md" = "md"`, `block: boolean = false`.
Emits `update:modelValue(v)`, `change(v)`. No slots.
Visual: track inline-flex, bg `--muted`, padding 2, radius md, height 22/26 (sm/md) — items height 18/22.
Items: padding 0 8 (sm) / 0 10 (md), font 11.5/12.5, weight 500, color muted-fg, hover fg, active fg; gap 4 icon+label
(icon 12/14); icon-only option (label `""`) is square and must carry `title`. `block` → items `flex:1`.
Active indicator = absolutely positioned element behind items (z 0, items z 1), bg `--pill-bg`, radius 4, shadow-xs,
`inset-block: 2px`, moved by `useIndicator`. Disabled option opacity .4. Keyboard: ←/→ change selection when focused.
```vue
<Segmented v-model="metric" :options="[{ value: 'time', label: '时长' }, { value: 'visits', label: '访问' }]" size="sm" />
<Segmented v-model="view" :options="[{ value: 'list', label: '', icon: 'list', title: '列表' }, { value: 'grid', label: '', icon: 'grid', title: '网格' }]" />
```

### 3.6 Tabs (underline tabs; in-page/in-card section switching)
Props: `modelValue` (v-model), `options: TabOption[]`, `size: "sm" | "md" = "md"` (height 26/30, font 12/12.5),
`bordered: boolean = true` (container `border-bottom: 1px solid var(--border)`).
Emits `update:modelValue`, `change`. Slot `right` (controls right-aligned on the tab row).
Visual: items inline-flex, gap 14 between items, padding 0 2, color muted-fg, hover fg, active fg weight 500; icon 14;
`count` → after label, font 11, `.tnum`, color subtle-fg (active: muted-fg). Indicator 2px `--primary` bar at bottom
(overlapping the border), radius 2, slid with `useIndicator`.
```vue
<Tabs v-model="tab" :options="[{ value: 'pages', label: '页面', count: pages.length }, { value: 'hours', label: '时段' }]">
  <template #right><SearchInput v-model="q" :width="160" /></template></Tabs>
```

### 3.7 Select (custom listbox; no native select)
Props: `modelValue` (v-model, `string | number | null`), `options: SelectOption[]`, `placeholder: string = "请选择"`,
`size: Size = "md"`, `width: number | string = "auto"` (auto → min-width 120), `disabled = false`,
`searchable: boolean = false` (filter input at top of panel), `placement: "bottom-start" | "bottom-end" = "bottom-start"`.
Emits `update:modelValue(v)`, `change(v)`. Slots: `option="{ option, selected }"` (custom row), `trigger-label="{ option }"`.
Trigger: looks like Input (height by size, padding 0 8, radius md, 1px `--input`, bg `--input-bg`), shows option ColorDot/icon +
label (truncate) or placeholder (subtle-fg), `down` icon 12 muted at right; open → border `--ring` + ring-soft shadow.
Panel: Popover look, `min-width = trigger width`, max-height 260 scroll, padding 4; rows 26px, padding 0 8, radius sm,
font 12.5, gap 8 (icon 14 / ColorDot 8), description below label 11 muted (row grows to 36); hover/keyboard-active bg `--hover`;
selected → `check` icon 14 `--primary-text` at right. Keys: ↑/↓ move, Enter select, Esc close, Home/End.
```vue
<Select v-model="catId" :options="state.categories.map(c => ({ value: c.id, label: c.name, color: c.color }))" :width="160" />
<Select v-model="top" :options="[{ value: 10, label: '前 10' }, { value: 20, label: '前 20' }]" size="sm" />
```

### 3.8 Input
Props: `modelValue` (v-model, `string | number`), `type: "text" | "number" | "password" = "text"`, `placeholder?: string`,
`size: Size = "md"`, `icon?: string` (left, 14, muted), `maxlength?: number`, `disabled = false`, `invalid = false`,
`autofocus = false`, `selectOnFocus = false`.
Emits `update:modelValue`, `enter(e: KeyboardEvent)`, `escape(e)`, `blur(e)`, `focus(e)`.
Slots: `prefix`, `suffix` (inside the box, e.g. unit text / clear button). Exposes `focus()`, `select()`.
Visual: wrapper inline-flex, height 22/26/30, padding 0 8 (with icon: icon at 8px, text padding-left 26), radius md,
1px `--input`, bg `--input-bg`, font 12.5 (sm 11.5); placeholder `--subtle-foreground`; hover border `--input-strong`;
focus-within border `--ring` + `box-shadow: 0 0 0 3px var(--ring-soft)`; invalid border `--destructive` + destructive-soft ring;
disabled opacity .5. Transition border/box-shadow `var(--dur-1)`.
```vue
<Input v-model="name" placeholder="分类名称" :maxlength="15" @enter="save" />
<Input v-model.number="n" type="number" size="sm" style="width:72px"><template #suffix>个</template></Input>
```

### 3.9 SearchInput
Props: `modelValue` (v-model string), `placeholder: string = "搜索…"`, `width: number | string = 180`, `size: "sm" | "md" = "md"`,
`debounce: number = 120` (ms before emitting update), `hotkey: boolean = false` (Ctrl+F focuses it; shows `<Kbd>Ctrl F</Kbd>`
at right when empty and unfocused).
Emits `update:modelValue`, `enter(value)`. Exposes `focus()`.
Visual: Input with `search` icon; when value non-empty a 16px ghost `close` (x) button at right clears (emits immediately,
no debounce). Esc clears when non-empty, else blurs.
```vue
<SearchInput v-model="q" placeholder="搜索应用" hotkey />
```

### 3.10 Switch
Props: `modelValue` (v-model boolean), `size: "sm" | "md" = "md"`, `disabled = false`. Emits `update:modelValue`, `change(v)`.
Slot `default` → label to the right (gap 8, font 12.5); clicking label toggles.
Visual: `role="switch"`, `aria-checked`. md track 28×16, thumb 12 (inset 2, translateX 12 when on); sm track 24×14, thumb 10
(translateX 10). Off track `--input-strong`; on `--primary`; thumb `#fff` with `0 1px 2px rgba(0,0,0,.2)`;
transition `var(--dur-3) var(--ease-spring)`. Focus-visible ring on track. Disabled opacity .5.
```vue
<Switch v-model="cfg.General.IsStartatboot">开机自启动</Switch>
```

### 3.11 Checkbox
Props: `modelValue` (v-model boolean), `indeterminate = false`, `disabled = false`, `label?: string`.
Emits `update:modelValue`, `change(v)`. Slot `default` (label, overrides `label`).
Visual: 14×14 box, radius sm, 1px `--input-strong`, bg `--input-bg`; checked/indeterminate → bg+border `--primary`, glyph in
`--primary-foreground` (`check` 10px stroke 2.5 / `minus`); hover border `--muted-foreground`; label gap 6, font 12.5.
```vue
<Checkbox v-model="allChecked" :indeterminate="someChecked" @click.stop />
<Checkbox v-model="cfg.Behavior.IsSleepWatch" label="离开时暂停记录" />
```

### 3.12 Tooltip
Props: `content?: string`, `placement: "top" | "bottom" | "left" | "right" = "top"`, `delay: number = 350`,
`disabled = false`, `maxWidth: number = 260`. Slots: `default` (trigger; wrapped in `<span style="display:inline-flex">`), `content`.
Visual: teleported to body, `z-index: var(--z-tooltip)`, offset 6px, flips when off-screen; bg `--foreground`, color
`--background`, font 11.5 / lh 1.4, padding 4px 8px, radius 5px, no arrow, `white-space: pre-line`. Fade+scale .97 in
`var(--dur-2)`. Hides on pointerdown/scroll. Not rendered if no content.
```vue
<Tooltip :content="app.file"><span class="truncate">{{ displayName(app) }}</span></Tooltip>
```

### 3.13 Kbd
Props: none required; `size: "sm" | "md" = "sm"`. Slot `default` (text; spaces separate keys → render as separate caps
with 2px gap, e.g. "Ctrl F").
Visual: inline-flex, height 16 (md 18), min-width 16, padding 0 4, radius sm, bg `--muted`, 1px `--border`,
`border-bottom-width: 1.5px`, font `--font-mono` 11px, color muted-fg.
```vue
<Kbd>Ctrl F</Kbd>
```

### 3.14 Stat (KPI tile)
Props:
| prop | type | default | notes |
|---|---|---|---|
| label | string | required | 11.5 muted |
| value | string \| number | required | already formatted (e.g. `dur(sec)`) |
| unit | string | – | 12.5 muted after value |
| delta | number \| null | undefined | percent from `change()`; `undefined` hides row-3 delta; `null` → "上期无数据"; `0` → "持平" |
| deltaInverse | boolean | false | true when "up is bad" (colors swap) |
| deltaLabel | string | `"较上期"` | |
| hint | string | – | 11 muted, after delta (or alone) |
| icon | string | – | 14, muted, before label |
| variant | `"card" \| "plain"` | `"card"` | plain = no border/bg/padding (inside a Card) |
| size | `"md" \| "sm"` | `"md"` | value 22 (md) / 20 (sm) |
| loading | boolean | false | value → Skeleton 80×18 |
Emits `click(e)` (adds pointer + hover border when a listener is passed — declare `interactive?: boolean` prop default false
to opt in). Slots: `spark` (right side, 88×30 area, bottom aligned), `footer` (replaces row 3).
Layout (card variant): bg card, 1px border, radius lg, shadow-card, padding 10px 12px, min-height 74. Flex row:
left column (min-width 0, flex 1): row1 = icon + label (gap 6, height 16); row2 = `.kpi-num` value (margin-top 6, truncate)
+ unit; row3 (margin-top 4, height 16, font 11, flex gap 6): delta chip + deltaLabel muted + hint. Right: spark slot box,
`align-self: flex-end`, width 88, height 30.
Delta chip: inline-flex gap 2, height 16, padding 0 4, radius sm, weight 500, `.tnum`; icon `arrow-up-right` /
`arrow-down-right` 11. Positive & !inverse → `--success` on `--success-soft`; negative & !inverse → `--coral-text` on
`--coral-soft`; inverse swaps. Text `${Math.abs(delta)}%`. `0` → muted "持平" without chip bg; `null` → muted "上期无数据".
```vue
<Stat label="使用时长" icon="clock" :value="dur(sum.totalSeconds)" :delta="change(sum.totalSeconds, sum.prevTotalSeconds)">
  <template #spark><Sparkline :values="series" /></template></Stat>
<Stat label="深夜使用" icon="moon" :value="dur(late)" :delta="d" delta-inverse variant="plain" size="sm" />
```

### 3.15 DataTable
`<script setup lang="ts" generic="T">`
Props:
| prop | type | default |
|---|---|---|
| rows | T[] | required |
| columns | Column<T>[] | required |
| rowKey | `string \| ((row: T, index: number) => string \| number)` | required (string = top-level field) |
| dense | boolean | false (row 30px; dense 26px) |
| maxHeight | number \| string | – (number = px; enables internal scroll + sticky header) |
| emptyText | string | `"暂无数据"` |
| loading | boolean | false (shows 6 Skeleton rows) |
| defaultSort | SortState \| null | null |
| clickable | boolean | false (pointer cursor on rows) |
| activeKey | string \| number \| null | null (row highlighted `--primary-softer`) |
| hideHeader | boolean | false |
| striped | boolean | false |
Emits: `row-click(row: T)`, `row-contextmenu(row: T, e: MouseEvent)` (component calls `e.preventDefault()`),
`sort-change(sort: SortState | null)`.
Slots: `#cell-<key>="{ row, index }"` (index = position in the displayed, sorted list), `#header-<key>="{ column }"`,
`#empty` (replaces EmptyState), `#footer` (row under table, e.g. "显示更多").
Behaviour: client-side sort. Clicking a sortable header cycles desc → asc → (defaultSort or none). Comparator: `column.sort`
else `row[key]` (numbers numeric, strings `localeCompare(…, "zh-CN")`); desc = reversed comparator. Cell content when no slot:
`format?.(row) ?? row[key]`.
Visual: `<table>` `table-layout: fixed; width: 100%; border-collapse: separate; border-spacing: 0;` with `<colgroup>`
from `width/minWidth`. Header: height 26, font 11.5, weight 500, color muted-fg, `border-bottom: 1px solid var(--border)`,
bg `--card`, sticky top 0 (`z-index: var(--z-sticky)`) when maxHeight set. Header sort affordance: active column shows
`arrow-down`/`arrow-up` 11 in fg; sortable inactive shows `chevrons-up-down` 11 at opacity 0 → .5 on header hover.
Cells: padding 0 8; first cell padding-left 14 and last cell padding-right 14 (always, header too, so tables sit edge-to-edge
in `padding="none"` Cards), font 12.5, `border-bottom: 1px solid var(--border-soft)` (last row none), ellipsis by default,
`align:right` → `.tnum`. Row hover bg `--hover`; activeKey row `--primary-softer`; striped even rows
`color-mix(in oklab, var(--muted) 50%, transparent)`. Empty → `<EmptyState size="sm" :title="emptyText" />`.
```vue
<DataTable :rows="usage" :columns="[{ key: 'name', title: '应用' }, { key: 'seconds', title: '时长', width: 90, align: 'right', sortable: true, format: r => dur(r.seconds) }]"
  :row-key="r => r.app.id" dense clickable :max-height="360" @row-click="r => router.push(`/app/${r.app.id}`)" @row-contextmenu="(r, e) => appMenu(e, r.app, router, reload)">
  <template #cell-name="{ row }"><Avatar :file="row.app.iconFile" :name="displayName(row.app)" /> {{ displayName(row.app) }}</template></DataTable>
```

### 3.16 Meter (thin bar)
Props: `value: number = 0`, `max: number = 100`, `color: string = "var(--primary)"`, `height: number = 4`,
`segments?: MeterSegment[]` (stacked; overrides value/color; widths = value / max, or / sum if `max` not given → pass
`:max="total"`), `track: boolean = true`, `title?: string`.
Visual: block, width 100%, track `--muted` (hidden if `track=false`), radius full, overflow hidden; fill width % with
`transition: width var(--dur-4) var(--ease-out)`; segments separated by 1px `--card` gap (use `box-shadow: 1px 0 0 var(--card)`).
```vue
<Meter :value="row.seconds" :max="maxSeconds" :color="categoryOf(row.app.categoryId).color" />
<Meter :segments="cats.map(c => ({ value: c.seconds, color: c.color, label: c.name }))" :max="total" :height="6" />
```

### 3.17 Avatar (wraps AppIcon)
Props: `file?: string` (iconFile), `name: string`, `size: number = 20`, `kind: "app" | "site" | "category" = "app"`.
Visual: app → `<AppIcon :file :name :size :radius="Math.round(size*0.22)" />`; site → container `size`, radius sm, bg `--muted`,
favicon at `round(size*0.7)` centered (AppIcon inside, radius 2), letter fallback inherits; category → emoji/icon image
`size*0.8` in a `size` square with bg `color-mix(cat color 14%)` — callers pass `file` = category.iconFile (iconUrl handles emoji).
Common sizes: 16 (inline in text), 20 (table rows), 28 (list cards), 40 (detail header).
```vue
<Avatar :file="app.iconFile" :name="displayName(app)" :size="20" />
<Avatar kind="site" :file="site.iconFile" :name="site.domain" :size="16" />
```

### 3.18 EmptyState
Props: `icon: string = "inbox"`, `title: string = "暂无数据"`, `description?: string`, `size: "sm" | "md" = "md"`.
Slots: `default` (replaces description), `action`.
Visual: md → column, centered, padding 28px 12px, gap 6; icon 18 inside 34px circle bg `--muted` color muted-fg; title
12.5/500 fg; description 11.5 muted, max-width 280, centered; action margin-top 6. sm → row, centered, padding 16, gap 6,
icon 14 muted (no circle), title 11.5 muted, no description.
```vue
<EmptyState icon="globe" title="还没有网页数据" description="安装浏览器扩展后自动记录网站使用时间"><template #action><Button size="sm" @click="go">查看设置</Button></template></EmptyState>
```

### 3.19 Skeleton
Props: `width: number | string = "100%"`, `height: number | string = 12`, `radius: number | string = 4`, `circle = false`,
`count: number = 1` (stacked with gap 6; last one 60% width).
Visual: bg `linear-gradient(90deg, var(--muted) 0%, var(--hover-strong) 50%, var(--muted) 100%)`, `background-size: 200% 100%`,
animation 1.4s linear infinite shimmer.
```vue
<Skeleton :height="180" :radius="6" />
<Skeleton :count="3" />
```

### 3.20 Divider
Props: `vertical = false`, `label?: string`, `spacing: number = 8` (margin on the cross axis), `height: number = 16` (vertical).
Visual: horizontal 1px `--border` full width, margin `spacing` 0; with label → flex, label 11 subtle-fg between two lines (gap 8).
Vertical: inline-block 1px × height, margin 0 `spacing`, `align-self:center`.
```vue
<Divider vertical :spacing="4" />
<Divider label="网页" />
```

### 3.21 ColorDot
Props: `color: string` (required), `size: number = 8`, `shape: "circle" | "square" | "bar" = "circle"` (square radius 2;
bar = 3×size*1.5 radius 2), `ring = false` (2px `--card` ring, for overlapping), `title?: string`.
```vue
<ColorDot :color="cat.color" /> <ColorDot :color="c" shape="square" :size="10" />
```

### 3.22 Dialog
Props: `open` (v-model:open boolean), `title: string`, `description?: string`, `width: 360 | 480 | number = 360`,
`closeOnMask = true`, `closeOnEsc = true`, `showClose = true`, `busy = false` (disables mask/Esc close).
Emits `update:open`, `close()` (after any close). Slots: `default` (body), `footer` (buttons; right aligned), `title`.
Visual: teleport to body. Mask fixed inset 0, `z-index: var(--z-dialog)`, bg `rgba(9,9,11,.4)` (dark `.6`), grid center.
Panel: width px, max-width calc(100vw - 32px), max-height calc(100vh - 64px), bg `--popover`, 1px `--border`, radius xl,
shadow-pop, padding 16. Header: title 15/600 lh-snug, description 12.5 muted margin-top 4 `white-space: pre-wrap`; close
`IconButton icon="close" size="sm"` absolute top 10 right 10. Body margin-top 14, scroll if tall, gap 12 for forms
(form rows: label 11.5 muted above control, gap 4). Footer margin-top 16, flex end, gap 8, buttons size md.
Enter: mask fade, panel opacity+scale .98→1 `var(--dur-2) var(--ease-out)`. Focus first focusable on open, restore on close.
```vue
<Dialog v-model:open="editing" title="编辑分类" :width="480">
  <CategoryForm v-model="draft" />
  <template #footer><Button @click="editing = false">取消</Button><Button variant="primary" @click="save">保存</Button></template></Dialog>
```

### 3.23 Popover
Props: `open` (v-model:open boolean, default false), `placement: "bottom" | "top" | "left" | "right" = "bottom"`,
`align: "start" | "center" | "end" = "start"`, `offset: number = 4`, `width: number | "trigger" | "auto" = "auto"`,
`padding: "none" | "sm" | "md" = "sm"` (0 / 4 / 10), `closeOnClickOutside = true`, `disabled = false`.
Emits `update:open`, `close()`. Slots: `trigger="{ open, toggle, close }"`, `default="{ close }"`.
Behaviour: trigger wrapper `display:inline-flex`; panel teleported to body, `position:fixed`, from trigger
`getBoundingClientRect()`; flips to opposite side if it overflows, clamps 6px from viewport edges; repositions on resize/scroll
(capture); closes on outside pointerdown, Esc, window blur. `z-index: var(--z-popover)`.
Visual: bg `--popover`, 1px `--border`, radius lg, shadow-pop; enter opacity+translateY(±3px) `var(--dur-2)`.
```vue
<Popover v-model:open="pick" align="end"><template #trigger="{ toggle }"><IconButton icon="calendar" title="选择年份" @click="toggle" /></template>
  <template #default="{ close }"><YearList @pick="y => { year = y; close(); }" /></template></Popover>
```

### 3.24 Icon.vue additions (foundation; keep API `name,size,stroke`)
Change defaults to `size = 14`, `stroke = 1.75`. Keep all existing names. Add (24-grid paths):
```
"arrow-up": "M12 19V5M5 12l7-7 7 7",
"arrow-down": "M12 5v14M19 12l-7 7-7-7",
"arrow-up-right": "M7 17 17 7M7 7h10v10",
"arrow-down-right": "M7 7l10 10M17 7v10H7",
"chevrons-up-down": "m7 15 5 5 5-5M7 9l5-5 5 5",
"up": "m18 15-6-6-6 6",
"minus": "M5 12h14",
"alert": "M12 9v4M12 17h.01M10.3 3.9 1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0z",
"check-circle": "M22 11.1V12a10 10 0 1 1-5.9-9.1M22 4 12 14l-3-3",
"sparkles": "M12 3l1.9 5.1L19 10l-5.1 1.9L12 17l-1.9-5.1L5 10l5.1-1.9zM19 3v4M21 5h-4M5 17v4M7 19H3",
"flame": "M8.5 14.5A2.5 2.5 0 0 0 11 12c0-1.4-.5-2-1-3-1.1-2.1-.2-4 2-6 .5 2.5 2 4.9 4 6.5 2 1.6 3 3.5 3 5.5a7 7 0 1 1-14 0c0-1.2.4-2.3 1-3.3.3 1.6 1.4 2.8 2.5 2.8z",
"activity": "M22 12h-4l-3 9L9 3l-3 9H2",
"filter": "M22 3H2l8 9.5V19l4 2v-8.5z",
"refresh": "M3 12a9 9 0 0 1 15-6.7L21 8M21 3v5h-5M21 12a9 9 0 0 1-15 6.7L3 16M3 21v-5h5",
"timer": "M10 2h4M12 14l3-3M12 22a8 8 0 1 0 0-16 8 8 0 0 0 0 16z",
"history": "M3 12a9 9 0 1 0 3-6.7L3 8M3 3v5h5M12 7v5l4 2",
"target": "M12 22a10 10 0 1 0 0-20 10 10 0 0 0 0 20zM12 18a6 6 0 1 0 0-12 6 6 0 0 0 0 12zM12 14a2 2 0 1 0 0-4 2 2 0 0 0 0 4z",
"file": "M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8zM14 2v6h6M16 13H8M16 17H8",
"hash": "M4 9h16M4 15h16M10 3 8 21M16 3l-2 18",
"pie": "M21.2 15.9A10 10 0 1 1 8 2.8M22 12A10 10 0 0 0 12 2v10z",
"tag": "M12.6 2.6A2 2 0 0 0 11.2 2H4a2 2 0 0 0-2 2v7.2a2 2 0 0 0 .6 1.4l8.7 8.7a2.4 2.4 0 0 0 3.4 0l6.6-6.6a2.4 2.4 0 0 0 0-3.4zM7.5 8a.5.5 0 1 0 0-1 .5.5 0 0 0 0 1z",
"inbox": "M22 12h-6l-2 3h-4l-2-3H2M5.5 5.1 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.5-6.9A2 2 0 0 0 16.8 4H7.2a2 2 0 0 0-1.7 1.1z",
"x": "M18 6 6 18M6 6l12 12",
```

---------------------------------------------------------------------------------------------------

## 4. Shell: App.vue + TopBar

### 4.1 App.vue
```
<div class="shell">            display:flex; flex-direction:column; height:100%;
  <TopBar />                   flex:none; height 44
  <main class="content">       flex:1; min-height:0; overflow-y:auto; overflow-x:hidden; scrollbar-gutter: stable;
    <router-view v-slot> <component :key="route.path" class="page-in"/>
  </main>
  <Overlay />
</div>
```
Pages render `<div class="page">` with `.page-header` first. Routes in main.ts (foundation): `/` Overview, `/apps` Apps,
`/web` Web, `/categories`, `/categories/:kind/:id`, `/app/:id`, `/site/:id`, `/settings`. StartPage mapping
`["/", "/apps", "/web", "/categories"]` (index 1 used to be 统计, 2 详细).

### 4.2 TopBar.vue (no props, no emits; reads `state.status`, `useRoute()`)
Bar: `height: var(--topbar-h)`, `display:grid; grid-template-columns: minmax(0,1fr) auto minmax(0,1fr); align-items:center;`
bg `--background`, `border-bottom: 1px solid var(--border)`, `z-index: var(--z-topbar)`, `data-tauri-drag-region` on the
`<header>` AND on every non-interactive wrapper/text node container (brand box, brand text, left/right filler) — Tauri only
honours the attribute on the element actually hit. Double-click drag region = maximize (Tauri default).

Left (justify-self start, padding-left 14, flex gap 8): logo mark 18×18, radius 5, bg `--primary`, centered white
glyph: inline SVG 12px — circle r=7 stroke 2 `--primary-foreground` + a 90° arc wedge filled (clock/ring motif: "time ring"). Then
"Tai" 13px/600 fg, letter-spacing .01em.

Center: capsule nav `<nav class="capsule">`:
- Track: inline-flex, height 30, padding 3, gap 2, radius full, bg `--muted`, position relative.
- Items (`<router-link>` rendered as `<a>`), height 24, padding 0 12, radius full, flex gap 6, font 12.5 weight 500,
  color muted-fg; hover fg; active fg; `data-active` when active; icon 14: 概览 `home`, 应用 `app`, 网站 `globe`, 分类 `layers`.
  At viewport ≤ 1000px icons hidden (`@media`), padding 0 10.
- Active rule: 概览 → path `/`; 应用 → `/apps` or startsWith `/app/`; 网站 → `/web` or startsWith `/site/`;
  分类 → startsWith `/categories`. `/settings` → none active (indicator opacity 0, fades `var(--dur-2)`).
- Indicator: absolutely positioned `<span>` (top 3, bottom 3, left 0), bg `--pill-bg`, radius full, shadow-xs (dark: plus
  `inset 0 0 0 1px rgba(255,255,255,.04)`), z 0 under items (items `position:relative; z-index:1`), driven by `useIndicator`
  with transform/width transition `var(--dur-3) var(--ease-spring)`.

Right (justify-self end, flex, align center, min-width 0, gap 6; window controls flush to the edge):
1. Status pill (min-width 0, flex-shrink 1, max-width 260): height 24, padding 0 9 0 8, radius full, 1px `--border`,
   bg transparent, flex gap 6, font 11.5, color muted-fg, truncate. Wrapped in `Tooltip` (content below).
   | state | dot (6px) | text | tooltip |
   |---|---|---|---|
   | tracking | `--success`, pulse ring `box-shadow 0 0 0 0 → 0 0 0 4px transparent`, 2s infinite | `正在记录` + ` · ` + process (process in fg, weight 500) | `正在记录：<process>` |
   | idle | `--subtle-foreground` | `空闲` | `未检测到前台活动` |
   | away | `--warning` | `离开中` | `用户离开，已暂停计时` |
   | locked | `--muted-foreground` + `lock` icon 11 instead of dot | `已锁屏` | `屏幕已锁定` |
   At viewport ≤ 960px the process part is hidden.
2. `IconButton icon="settings" title="设置"` size md ghost, `active` when route is `/settings`; click → `router.push("/settings")`.
3. `Divider vertical :height="16" :spacing="4"`.
4. Window controls: three buttons 46×44, no radius, icon color muted-fg, `stroke 1.5`; icons `min` 14, `max`/`restore` 12
   (restore when maximized; track via `win.isMaximized()` + `onResized` as in old TitleBar), `close` 14. Hover bg
   `--hover-strong`, fg; close hover bg `#e81123`, color `#fff`; close active `#c50f1f`. Actions: minimize, toggleMaximize,
   `hide()` (close to tray). Titles: 最小化 / 最大化|还原 / 关闭到托盘. Focus-visible: `outline-offset: -2px`.
In browser (not Tauri) render the controls but no-op.

Width check: at the 860px minimum window, center ≈ 4×~50 = 200px; sides ≈ 330px each; right fixed part
(gear 26 + divider 9 + controls 138 + gaps) ≈ 185 → pill gets ≈ 140px and truncates. OK.

---------------------------------------------------------------------------------------------------

## 5. PeriodNav.vue (keep current API)
```ts
props: { periods?: Period[] /* default ["day","week","month","year"] */, hotkeys?: boolean /* default false */, size?: "sm" | "md" /* default "md" */ }
v-model:period (Period, required), v-model:anchor (Date, required)
```
Layout (inline-flex, align center, gap 8, height 26):
`[Segmented size=sm options 日/周/月/年]` (omitted if only one period) — `[IconButton left sm "上一段"] [label] [IconButton right sm "下一段"]`
(these three in a tight group, gap 2) — `[Button size=sm variant=ghost "今天"]`.
- Label: min-width 112, centered, font 12.5 weight 500 `.tnum`, fg; text = `periodLabel(period, anchor)`; title attribute
  shows the exact range `yyyy-MM-dd ~ yyyy-MM-dd` (`ymd(rangeOf(...))`).
- Chevrons disabled via `canShift(period, anchor, ±1)`; shifting clamps to `today()` (existing logic).
- Changing period sets `anchor = today()` (existing behaviour).
- "今天" button: sets `anchor = today()`; disabled (and visually `opacity:.4`) when `rangeOf(period, anchor)` already
  contains today. Tooltip: 日 "回到今天" / 周 "回到本周" / 月 "回到本月" / 年 "回到今年".
- `hotkeys`: window keydown when target is not input/textarea and no dialog/menu open (`!dialog.value && !menu.value`):
  `ArrowLeft` → go(-1), `ArrowRight` → go(1), `t`/`T` → today. Only the page's primary PeriodNav sets it.
- `size="sm"` (inside cards): Segmented sm, label 11.5 min-width 96, no 今天 button.
```vue
<PeriodNav v-model:period="period" v-model:anchor="anchor" hotkeys />
<PeriodNav v-model:period="p" v-model:anchor="a" :periods="['month', 'year']" size="sm" />
```

---------------------------------------------------------------------------------------------------

## 6. Overlay.vue restyle (driven by lib/ui.ts + store.toasts; API unchanged)

lib/ui.ts additive change only: `MenuItem` gets optional `shortcut?: string` (display text like "Ctrl C"). Nothing else changes.

### 6.1 Context menu
- Mask fixed inset 0 transparent, `z-index: var(--z-menu)`; click/contextmenu on mask closes. Also close on Esc, window
  blur, resize, wheel.
- Panel: fixed, min-width 176, max-width 280, padding 4, bg `--popover`, 1px `--border`, radius lg, shadow-pop; clamped 6px
  inside viewport (existing measure logic); `transform-origin` = corner nearest the cursor; enter opacity 0 + scale .97 →
  1 in `var(--dur-2) var(--ease-out)`.
- Item: height 26, padding 0 8, radius sm, flex gap 8, font 12.5, color fg, text truncate; icon 14 muted-fg (reserve 14px
  even if no icon when any item in the menu has an icon, for alignment); hover / keyboard-active bg `--hover`, icon fg;
  disabled opacity .45; danger color `--destructive` (icon too), hover bg `--destructive-soft`.
- Right side (margin-left auto, gap 8): `shortcut` text font 11 `--font-mono` subtle-fg; `checked` → `check` icon 14
  `--primary-text`.
- Separator: 1px `--border`, margin 4px -4px.
- Keyboard: ↑/↓ cycle enabled items (focus wraps), Enter/Space runs, Esc closes. First ↓ focuses first item.

### 6.2 Dialog (imperative confirm/prompt)
Rendered with `<Dialog>` from components/ui (width 360, showClose false). Title = `dialog.title`, description =
`dialog.message`. Prompt input = `<Input size="md" autofocus select-on-focus>` (maxlength/placeholder from state), Enter → OK.
Footer: `Button` "取消" (default) + OK button: `danger ? variant="destructive" : variant="primary"`, label `dialog.ok ?? "确定"`.
Esc → cancel; mask click → cancel.

### 6.3 Toasts
- Container fixed, `left:50%; bottom:16px; transform:translateX(-50%)`, flex column-reverse, gap 6, align center,
  `z-index: var(--z-toast)`, pointer-events none.
- Toast: min-height 30, padding 6px 12px 6px 10px, flex gap 8, bg `--popover`, 1px `--border`, radius lg, shadow-pop, font
  12.5, fg, max-width 420, `white-space: pre-wrap`; icon 14: info → `check-circle` in `--success`; error → `alert` in
  `--destructive`. Pointer-events auto; click dismisses (remove from `toasts`).
- `<TransitionGroup name="toast">`: enter from opacity 0 + translateY(6px) scale .98; leave to opacity 0; `var(--dur-2)`.
