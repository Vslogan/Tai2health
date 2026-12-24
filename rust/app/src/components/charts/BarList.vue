<script setup lang="ts">
/**
 * BarList: horizontal bar list (shadcn / Tremor BarList, 09 §3). One row per item: a rounded tinted bar whose width
 * is the value relative to the largest item, with icon · name inside the bar and the value (+ optional share) on the
 * right. Hover dims the other rows; rows are buttons (click → select). Pure HTML; colours are CSS expressions, so a
 * palette re-roll re-themes for free.
 *
 * Props:
 *   items: BarListItem[]          { id, name, value, color?, icon?, sub? }  (icon = DB icon file or URL)
 *   max?: number                  rows before folding the rest into「其他 N 项」(default 8; 0 = no limit)
 *   color?: string                default bar colour (default var(--primary)); item.color wins when `useItemColor`
 *   useItemColor?: boolean        use each item's colour (default true when the item has one)
 *   fill?: "soft" | "solid"       13 §9.3.2 quiet bar: the item colour mixed into the card (soft 10% / dark 14%,
 *                                 default; solid 16% / dark 20%), no accent edge,
 *                                 foreground text (the bar never competes with the icon)
 *   share?: boolean               show the share % after the value (default false)
 *   total?: number                denominator for shares (default = sum of items)
 *   format?: (v: number) => string   value formatter (default durShort)
 *   rowHeight?: number            px (default 24)
 *   gap?: number                  px between rows (default 4)
 *   selected?: number | string | null   highlighted row (others dim)
 *   icons?: boolean               show icons (default true when any item has `icon`): each row's app / site icon
 *                                 (bare 14px <AppIcon>, no plate (13 §9.3.1); dark glyphs flip in dark mode; letter
 *                                 avatar when it has no icon file or the file fails; round for kind "site"); only the
 *                                 folded「其他」row keeps a colour square. Tooltip title too.
 *   emptyText?: string
 * Slots: icon="{ item }"   custom leading icon (e.g. <AppIcon>)
 *        value="{ item, share }"   custom right-hand value
 * Emits: select(id)   (「其他」 row emits -1)
 *        hover(id | null)
 *        menu({ id, event })   right-click
 */
import { computed, onMounted, ref, watch } from "vue";
import { t, tn } from "../../i18n";
import { dur } from "../../lib/time";
import AppIcon from "../AppIcon.vue";
import { DIM, durShort, hideTip, iconRadius, normalizeColor, pct, showTip, tip, tipIconTitle, tipRow, tokens } from "../../lib/charts";

export interface BarListItem {
  id: number | string;
  name: string;
  value: number;
  color?: string;
  icon?: string;
  /** Secondary text after the name (muted), e.g. a category. */
  sub?: string;
  /** "site" = round favicon (default "app"). */
  kind?: "app" | "site";
}

const props = withDefaults(
  defineProps<{
    items: BarListItem[];
    max?: number;
    color?: string;
    useItemColor?: boolean;
    fill?: "soft" | "solid";
    share?: boolean;
    total?: number;
    format?: (v: number) => string;
    rowHeight?: number;
    gap?: number;
    selected?: number | string | null;
    icons?: boolean;
    emptyText?: string;
  }>(),
  {
    max: 8,
    color: "var(--primary)",
    useItemColor: true,
    fill: "soft",
    share: false,
    rowHeight: 24,
    gap: 4,
    selected: null,
    icons: undefined,
  },
);
const emit = defineEmits<{
  select: [id: number | string];
  hover: [id: number | string | null];
  menu: [p: { id: number | string; event: MouseEvent }];
}>();

const fmt = (v: number) => (props.format ? props.format(v) : durShort(v));
const hov = ref<number | string | null>(null);
const act = computed(() => hov.value ?? props.selected);

const rows = computed(() => {
  void tokens();
  const s = props.items.filter((i) => i.value > 0).sort((a, b) => b.value - a.value);
  const cap = props.max > 0 ? props.max : s.length;
  const head = s.length > cap ? s.slice(0, cap - 1) : s;
  const rest = s.length > cap ? s.slice(cap - 1) : [];
  const out = head.map((i) => ({
    key: String(i.id),
    id: i.id,
    name: i.name,
    sub: i.sub,
    value: i.value,
    color: props.useItemColor && i.color ? (i.color.startsWith("var(") ? i.color : normalizeColor(i.color)) : props.color,
    icon: i.icon ?? "",
    kind: i.kind ?? ("app" as const),
    other: false,
  }));
  if (rest.length)
    out.push({
      key: "__other",
      id: -1,
      name: tn("common.nOthers", rest.length),
      sub: undefined,
      value: rest.reduce((a, i) => a + i.value, 0),
      color: "var(--chart-other, var(--muted-foreground))",
      icon: "",
      kind: "app" as const,
      other: true,
    });
  return out;
});
const peak = computed(() => Math.max(1, ...rows.value.map((r) => r.value)));
const denom = computed(() => props.total ?? props.items.reduce((a, i) => a + Math.max(0, i.value), 0));
const showIcons = computed(() => props.icons ?? props.items.some((i) => !!i.icon));

// grow from 0 on mount / data change (380ms)
const grown = ref(false);
function regrow() {
  grown.value = false;
  requestAnimationFrame(() => requestAnimationFrame(() => (grown.value = true)));
}
onMounted(regrow);
watch(() => props.items, regrow);

const width = (v: number) => (grown.value ? Math.max(2, (v / peak.value) * 100) : 0) + "%";
/** 13 §9.3.2 quiet surface: item colour into the card (`--bl-k` = 10/14% soft, 16/20% solid; dark values via CSS) */
const bg = (c: string) => `color-mix(in srgb, ${c} var(--bl-k), var(--card))`;

function onMove(ev: MouseEvent, r: (typeof rows.value)[number]) {
  if (hov.value !== r.id) {
    hov.value = r.id;
    emit("hover", r.id);
  }
  const title = tipIconTitle(r.name, showIcons.value && !r.other ? r.icon : undefined, r.kind);
  showTip(ev, tip(title, tipRow(r.color, t("common.duration"), dur(r.value)), tipRow(null, t("common.share"), `${pct(r.value, denom.value)}%`, { muted: true })));
}
function onLeave() {
  hov.value = null;
  emit("hover", null);
  hideTip();
}
</script>

<template>
  <div class="bl" :class="fill" :style="{ '--rh': rowHeight + 'px', '--dim': DIM }">
    <div v-if="!rows.length" class="bl-empty">{{ emptyText ?? t('common.noRecords') }}</div>
    <div v-else class="bl-rows" :class="{ hasAct: act != null }" :style="{ gap: gap + 'px' }" @mouseleave="onLeave">
      <button
        v-for="r in rows"
        :key="r.key"
        type="button"
        class="bl-row"
        :class="{ on: act === r.id }"
        @mousemove="onMove($event, r)"
        @click="emit('select', r.id)"
        @contextmenu.prevent="emit('menu', { id: r.id, event: $event })"
      >
        <span class="bl-track">
          <span class="bl-bar" :style="{ width: width(r.value), background: bg(r.color), '--c': r.color }" />
          <span class="bl-lab">
            <span v-if="showIcons" class="bl-ic">
              <slot name="icon" :item="r">
                <i v-if="r.other" class="bl-sq" :style="{ background: r.color }" />
                <AppIcon v-else :file="r.icon || undefined" :name="r.name" :size="14" :radius="iconRadius(14, r.kind)" />
              </slot>
            </span>
            <span class="bl-name">{{ r.name }}</span>
            <span v-if="r.sub" class="bl-sub">{{ r.sub }}</span>
          </span>
        </span>
        <span class="bl-val">
          <slot name="value" :item="r" :share="pct(r.value, denom)">
            {{ fmt(r.value) }}<small v-if="share">{{ pct(r.value, denom) }}%</small>
          </slot>
        </span>
      </button>
    </div>
  </div>
</template>

<style scoped>
.bl {
  width: 100%;
  min-width: 0;
  --bl-k: 10%;
}
.bl.solid {
  --bl-k: 16%;
}
html.dark .bl {
  --bl-k: 14%;
}
html.dark .bl.solid {
  --bl-k: 20%;
}
.bl-empty {
  display: grid;
  place-items: center;
  min-height: 60px;
  font-size: var(--fs-sm, 12px);
  color: var(--muted-foreground);
}
.bl-rows {
  display: flex;
  flex-direction: column;
}
.bl-row {
  all: unset;
  box-sizing: border-box;
  display: flex;
  align-items: center;
  gap: 10px;
  height: var(--rh);
  min-width: 0;
  cursor: pointer;
  transition: opacity 150ms;
}
.bl-row:focus-visible {
  outline: 2px solid var(--ring);
  outline-offset: 1px;
  border-radius: 4px;
}
.hasAct .bl-row:not(.on) {
  opacity: var(--dim, 0.45);
}
.bl-track {
  position: relative;
  flex: 1;
  min-width: 0;
  height: 100%;
  display: flex;
  align-items: center;
}
.bl-bar {
  position: absolute;
  left: 0;
  top: 0;
  bottom: 0;
  border-radius: 4px;
  transition: width 380ms cubic-bezier(0.33, 1, 0.68, 1), background-color 200ms;
}
.bl-lab {
  position: relative;
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  padding: 0 8px;
  font-size: 12px;
  line-height: 1;
  color: var(--foreground);
}
.bl-ic {
  flex: none;
  width: 14px;
  height: 14px;
  display: inline-grid;
  place-items: center;
}
.bl-sq {
  width: 8px;
  height: 8px;
  border-radius: 2px;
}
.bl-name {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-weight: 500;
}
.bl-sub {
  flex: none;
  font-size: 11px;
  color: var(--muted-foreground);
  white-space: nowrap;
}
.bl-val {
  flex: none;
  min-width: 44px;
  text-align: right;
  font-size: 12px;
  font-weight: 500;
  color: var(--foreground);
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
.bl-val small {
  margin-left: 6px;
  font-size: 11px;
  font-weight: 400;
  color: var(--muted-foreground);
}
@media (prefers-reduced-motion: reduce) {
  .bl-bar {
    transition: none;
  }
}
</style>
