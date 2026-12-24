# components/ui — catalogue

Spec: `app/design/09-shadcn-random.md` (authoritative: shadcn/ui "new-york" — neutral zinc chrome, colour lives in data +
the palette primary; random re-rollable palette from `lib/palette.ts`; high density, many charts) over 08/07/06
(no rings/goals/专注/insight panels, bento overview, per-page archetypes, density). Import from the barrel:

```ts
import { Button, Card, DataTable, type Column } from "../components/ui";
```

All sizes: `"sm" | "md" | "lg"` → 24 / 28 / 32 px (`--h-sm/md/lg`). Icons are names from `components/Icon.vue` (default 14px).
No component sets an outer margin; use the layout utilities in `style.css` (`.row`, `.v-stack`, `.grid-12`, `.span-N`).

| Component | Purpose | Key API |
|---|---|---|
| Button | shadcn button 24/28/32 | `variant` default(=primary fill)/primary/outline(**default when omitted**: border, muted on hover)/secondary(muted fill)/ghost/soft(primary tint)/destructive/link, `size`, `icon`, `iconRight`, `loading`, `disabled`, `block`, `type`, `title`; `@click` |
| IconButton | square icon-only button | `icon`*, `title`* (also aria-label), `size`, `variant` ghost(default)/outline/default(=outline), `active`, `danger`, `disabled`; `@click` |
| Card | shadcn Card: 1px border, radius 8, tiny shadow light / none dark. Header = CardTitle 13/600 over CardDescription 11.5 muted + right action | `title`, `description`, `inline` (description beside title), `padding` none/sm/md, `surface` card/tile/ghost, `interactive`, `fill`, `bodyClass`, `loading`; slots `title`, `header-left` (replaces title+desc), `action` / `header-right` (right action), default, `footer` |
| Badge | shadcn badge 18px (sm 16) | `variant` default(primary fill)/secondary(muted)/outline/primary(tint)/success/warning/destructive/**delta**/move/stand/exercise/coral, `size` sm/md, `color` (category: colour dot + outline chip), `dot`, `icon`, `delta` + `inverse` (variant="delta": "+12%" green ↑ / red ↓ on a tinted bg; slot overrides text) |
| Segmented | shadcn TabsList: muted track, white active pill (sliding) | `v-model`, `options: SegOption[]`, `size` sm/md, `block`; `@change`; ←/→ keys |
| Tabs | shadcn tabs | `v-model`, `options: TabOption[]` (`count`), `size`, `variant` pill(default: muted track + white pill)/underline, `bordered` (default false); slot `right` |
| Select | custom listbox | `v-model`, `options: SelectOption[]` (`color`/`icon`/`description`), `placeholder`, `size`, `width`, `searchable`, `placement`; slots `option`, `trigger-label` |
| Input | text/number/password | `v-model`, `type`, `placeholder`, `size`, `icon`, `maxlength`, `invalid`, `autofocus`, `selectOnFocus`; `@enter @escape @blur @focus`; slots `prefix`/`suffix`; exposes `focus()`/`select()` |
| SearchInput | debounced search | `v-model`, `placeholder`, `width` (180), `size`, `debounce` (120), `hotkey` (Ctrl+F); `@enter`; exposes `focus()` |
| Switch | toggle | `v-model`, `size`, `disabled`; default slot = label |
| Slider | range slider | `v-model`, `min`, `max`, `step`, `mark` (tick at the default value), `width` (132), `label` (aria) |
| Checkbox | checkbox | `v-model`, `indeterminate`, `disabled`, `label`; default slot = label |
| Tooltip | hover tip as a small card (popover bg, border, radius 6, shadow; teleported) | `content`, `placement`, `delay` (350), `disabled`, `maxWidth`; slots default (trigger), `content` |
| Kbd | key caps | default slot text, spaces split keys: `<Kbd>Ctrl F</Kbd>` |
| Stat | shadcn KPI card: label + Δ badge (row 1), numeral 24/700 foreground (+0.55em unit) + hint, sparkline/area slot below (36px) | `label`*, `value`*, `unit`, `delta` (undefined hides / null "—" / 0 "持平"), `deltaMode` semantic(default: green ↑ / red ↓ tinted badge)/neutral(grey), `deltaInverse`, `deltaLabel` (tooltip), `hint`, `icon`, `tone` move/stand/exercise/default (tints the icon only), `variant` card/tile/plain, `size` sm(20)/md(24)/lg(26), `sparkSide` bottom(default)/right(≤112×32, lg 40), `sparkHeight` (36), `loading`, `interactive`, `active`; slots `spark`, `footer` |
| DataTable | dense sortable table (generic `T`), 26px rows by default (28px muted header, 1px border rows, hover = muted, active = muted + 2px primary edge), windowed rendering or pager for long lists | `rows`, `columns: Column<T>[]`, `rowKey`, `dense` (**default true**, 26px; false = 30px), `rowHeight`, `virtual` (`"auto"` default: windowed when > `virtualThreshold`=200 rows; `true`/`false`), `pageSize` (> 0 = built-in pager, e.g. 50; disables virtual), `maxHeight` (own scroller + sticky header), `stickyHeader` + `stickyTop` (sticky against the page scroller), `rowClass(row,i)`, `emptyText`, `loading`, `defaultSort`, `clickable`, `activeKey`, `hideHeader`, `striped`; `@row-click @row-contextmenu @sort-change @page-change`; slots `#cell-<key>="{row,index}"`, `#header-<key>`, `#empty`, `#footer`, `#pager-left="{total,from,to}"`; exposes `scrollToKey(key)`, `setPage(n)`. Virtual mode finds the nearest scrolling ancestor (`main.content`) itself; keep cell content single-line. |
| Meter | thin bar | `value`, `max`, `color`, `height` (4), `segments: MeterSegment[]`, `track`, `title` |
| Avatar | app / site / category icon | `file`, `name`*, `size` (20), `kind` app/site/category, `color` (category tint, optional extra) |
| EmptyState | no data | `icon` (inbox), `title`, `description`, `size` sm/md; slots default, `action` |
| Skeleton | shimmer placeholder | `width`, `height`, `radius`, `circle`, `count` |
| Divider | separator | `vertical`, `label`, `spacing` (8), `height` (16, vertical) |
| ColorDot | color swatch | `color`*, `size` (8), `shape` circle/square/bar, `ring`, `title` |
| Dialog | modal | `v-model:open`, `title`*, `description`, `width` (360), `closeOnMask`, `closeOnEsc`, `showClose`, `busy`; `@close`; slots default, `footer`, `title` |
| Popover | anchored panel | `v-model:open`, `placement`, `align`, `offset`, `width` number/"trigger"/"auto", `padding`, `closeOnClickOutside`, `disabled`; slots `trigger="{open,toggle,close}"`, default `="{close}"`; exposes `reposition()` |

### Archetype primitives (06-fitness §5, 07-bento)

| Component | Purpose | Key API |
|---|---|---|
| SplitPane | workbench split: main left, sticky inspector right | `side` (number px / CSS length, default `"32%"`), `sideMin` 280, `sideMax` 560, `gap` 8, `stickyTop` (e.g. `"var(--subheader-h)"`), `sideHeight` viewport(default, side scrolls itself)/content, `reverse` (side on the left: anchor index), `stackBelow` 900 (stacks under 900px), `collapsed`; slots default (main), `side` |
| Section | archetype-aware section header + body | `title`, `variant` fitness(= Apple big title 15/700, no border; name kept for compatibility) / toolbar(30px row + hairline) / anchor(eyebrow + 14/700, scroll-margin) / numbered("01" + 14/700 + rule) / plain, `description`, `eyebrow` (anchor), `index` (numbered), `id`, `gap`, `tile` (body in a borderless tile); slots default, `title`, `actions` |
| Tile | shadcn card tile: 1px border, radius 8 (`--tile-radius`), tiny shadow (light); hover = border + faint tint; `selected` = primary border | `title`, `meta`, `padding` none/sm/md/lg, `wash` (legacy: only a 2px top accent line, no gradient), `washStrength` (ignored), `raised` (nested), `interactive`, `selected`, `fill`, `as` (tag); `@click`; slots default, `title`, `actions` |
| Chip | quiet stat chip (neutral square arrow/icon badge, foreground value, neutral Δ; inline = small hairline rectangle) | `label`*, `value`, `unit`, `delta` (%), `direction` up/down/flat/auto(from delta), `tone` (compat; only tints an explicit `icon` for move/stand), `icon` (replaces arrow), `variant` trend(2-line)/inline(header pill), `size` sm/md, `interactive`, `active`, `title`; `@click` |
| GroupedList | Settings inset group (radius 8, border, header 13/600) | `header`, `footer`, `id`, `insetSeparators` (true); slots default (GroupedRow…), `header`, `header-right`, `footer` |
| GroupedRow | 36px row: neutral square icon · label/sublabel · value · control · › | `label`*, `sublabel`, `icon`, `iconColor` (softly tints the glyph only), `value`, `chevron`, `interactive`, `destructive`, `disabled`, `multiline`; `@click`; slots default (right control: Switch/Select/Button), `icon`, `label`, `sublabel` |

Types: `Tone` = `"move" | "exercise" | "stand" | "default"` (legacy names: move = apps sage, stand = web mist, exercise = positive), `ChipTone`, `SectionVariant`.
`lib/store.ts` exports the fixed data-colour table (legacy name `RINGS`; no ring UI exists any more).

### Tokens (style.css) — shadcn zinc + random palette (09 §1–2)
- **Palette-driven (defaults in style.css, overridden at runtime by `lib/palette.ts` via `<style id="tai-palette">`):**
  `--primary-base` `--primary-text` `--primary-foreground` (skipped under `html.custom-accent`), `--chart-1..8`,
  `--heat-0..4` (+ `--heat-alt-*`), `--heat-web-0..4` (+ `--heat-stand-*`), `--web`, `--web-text`, `--palette-primary`.
  Defaults: primary blue `#2563EB` (dark `#60A5FA`), web teal `#0D9488` (dark `#2DD4BF`), chart = tailwind 500s
  blue/teal/amber/rose/violet/lime/orange/cyan (dark 400s). Re-roll dispatches `tai:palette`.
- Derived from those (re-theme automatically): `--primary` `--primary-hover` `--primary-soft` (12%) `--primary-softer` `--ring`
  `--ring-soft` `--web-soft`; legacy data names `--move*` = primary, `--stand*` = web, `--accent` = primary.
- Surfaces (light / dark): background `#FAFAFA` / `#09090B`, card/popover `#FFFFFF` / `#09090B`, border/input `#E4E4E7` /
  `#27272A`, muted/secondary `#F4F4F5` / `#27272A`, foreground `#09090B` / `#FAFAFA`, muted-fg `#71717A` / `#A1A1AA`,
  subtle-fg `#A1A1AA` / `#71717A`, `--pill-bg` (active tab pill), `--tile-raised`.
- Semantic (fixed, saturated): `--success` green-600 (dark 500), `--destructive` red-600 (dark red-400), `--warning`,
  `--positive` `--negative`, and their `-soft` tints; Δ badges `--delta-up` / `--delta-up-soft` (green) and
  `--delta-down` / `--delta-down-soft` (red). `--exercise*` = positive green, `--coral*` = red. System names
  `--yellow --orange --blue --purple --teal --gray --red --green --indigo` = tailwind 500 (dark 400).
- Chart chrome: `--chart-grid` (= border, dashed), `--chart-axis` (muted), `--chart-other`, `--chart-uncategorized`,
  `--chart-track`, `--chart-rule`, `--chart-avg`, `--chart-gap` (= surface, 1px stacked gaps), `--chart-callout`.
- Shape: `--radius-tile` = `--tile-radius` = `--card-radius` = 8px; `--radius-sm/md/lg/xl` 4/6/8/10.
  Shadows: `--shadow-card` / `--shadow-xs` = `0 1px 2px rgba(0,0,0,.04)` light, none dark; `--shadow-pop`; `--shadow-pill`.
- Type: base 12px; `--fs-section` 13 (CardTitle), `--fs-desc` 11.5 (CardDescription), `--fs-sm` 11, `--fs-xs` 10.5,
  `--fs-2xl` 24 KPI, `--fs-hero` 32; `--fw-num` = `--fw-bold` = 700. No uppercase micro-labels.
- Density: `--h-sm/md/lg` 24/28/32, `--row-h` 26, `--topbar-h` 40, `--subheader-h` 36, `--card-p` / `--tile-p` 12px 14px.
- Motion: `--dur-1..4` 120/160/200/300ms. `html.tai-palette-fade` (set ~260ms by palette.ts and on light/dark flips)
  cross-fades background-color / color / border-color / fill / stroke for 200ms, never layout.
- Utilities: `.tile` / `.b-tile` / `.bento` (shadcn cards), `.card-title` `.card-desc` `.card-head` (`.card-head-text`,
  `.card-head-action`), `.tile-num` (≤ 32px/700), `.kpi-num`, `.hero-num`, `.delta.up|.down` (Δ badge),
  `.dot-legend` (8px colour squares), `.text-move|stand|…`, `.section-title`.

Icons (`components/Icon.vue`) include: ring rings flame trophy crown medal heart award star bolt zap target sparkles
arrow-up/down/left/right arrow-up-right arrow-down-right trend trend-down history clock timer hourglass sunrise sunset moon moon-star sun
bubbles stream swimlane timeline barcode scatter pie bar-chart activity gauge percent sidebar-right sidebar-left split mosaic kanban rows columns
grid list layers transfer globe folder folderopen tag hash chevron-left/right/up/down chevrons-left/right/up/down chevrons-up-down left right up down
filter drag grip plus minus plus-circle minus-circle check check-circle x x-circle close search info help alert external external-link link
copy edit trash eye eyeoff pin bookmark user users bell palette code terminal message briefcase book gamepad music video image mouse keyboard
cpu monitor database shield lock power settings sliders menu more loader refresh download upload calendar coffee compass wand rocket app home file inbox dot.

Internal: `useIndicator(container, active, { vertical })` — sliding indicator for TopBar / Segmented / Tabs and SkinPicker (`vertical` = 2-D grid).

Types (`./types`): `Size`, `ButtonVariant`, `BadgeVariant`, `SegOption`, `TabOption`, `SelectOption`, `Column`, `SortState`, `MeterSegment`.

Imperative helpers stay in `lib/ui.ts`: `openMenu(ev, items)` (items may carry `shortcut`), `confirm()`, `prompt()`,
and `toast()` / `fail()` in `lib/store.ts` — rendered by `components/Overlay.vue`.

Related foundation components: `PeriodNav` (`v-model:period`, `v-model:anchor`, `periods`, `hotkeys`, `size`),
`AppIcon` (`file`, `name`, `size`, `radius`), `Icon` (`name`, `size`=14, `stroke`=1.75), `TopBar`.
