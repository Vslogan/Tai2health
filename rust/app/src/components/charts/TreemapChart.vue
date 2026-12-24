<script lang="ts">
/** id of the merged "其他 N 个" tile */
export const REST_ID = "__rest";
</script>

<script setup lang="ts">
/**
 * TreemapChart: flat one-level treemap (12-dense-varied §5 F 网站: tile area = time). 13 §9.3.2 "quiet tiles": each
 * tile is the card colour + 7% (dark 9%) of its item colour (no accent edge)
 * (2px on tiles < 24px wide), a 1px hairline, radius 4, 2px card-coloured gaps. Text is the plain foreground; the
 * time line is the item colour made readable (lib/charts accentText). Icons are bare 16px <AppIcon>s (no plate; dark
 * glyphs flip in dark mode; letter avatar for missing / 0-byte files), so a favicon never melts into its tile.
 * HTML, not canvas: squarified layout (ratio 1.4, largest first; same algorithm as ECharts treemap), absolutely placed
 * tiles that morph on data / size changes (300ms), shared DOM tooltip (lib/charts showTip). Colours are CSS
 * expressions resolved per theme (re-theme on dark toggle / `tai:palette` via tokens()).
 *
 * Props:
 *   items: TreemapItem[]          { id, name, value, color? (default var(--chart-N) by index), label?, tip?, icon?, kind? }
 *                                 label = second label line (e.g. "1h 12m"); tip = extra tooltip rows
 *                                 icon (IconRef: DB path / URL; "" = letter) = the app / site the tile IS: a bare 16px
 *                                 icon leads the label, tiles too small for the name but ≥ 22×22 show the icon alone,
 *                                 and the tooltip title carries it; kind "site" = round favicon
 *   format?: (v: number) => string   tooltip value (default durShort)
 *   valueLabel?: string           tooltip name of the value row (default "时长")
 *   minLabelArea?: number         px² a tile needs for name + second line (default 2600; half of it: name only)
 *   restLabel?: (n: number) => string   name of the merged tile (default "其他 {n} 个")
 *   height?: number | string      default "100%"
 *   emptyText?: string
 * Tiles that would be too small to show anything (< 24×22) are merged into one quiet "其他 N 个" tile (id REST_ID), so
 * no tile is ever blank. A name that does not fit whole is never cut: the tile shows its icon + time instead (the
 * name is in the tooltip). Tiles never list text such as page titles — at most the hourly "when" chart (owner: "最多显示
 * 图表就行了，不要显示文字"); details belong in the tooltip.
 * Emits: select(id)   hover(id | null)   menu({ id, event })   (select(REST_ID) for the merged tile)
 */
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { t, tn } from "../../i18n";
import AppIcon from "../AppIcon.vue";
import Icon from "../Icon.vue";
import {
  accentText, cssColor, durShort, hideTip, iconRadius, iconRefFile, iconRefKind, quietFill, showTip, tip, tipIconTitle, tipRow, tokens, type IconRef,
} from "../../lib/charts";

export interface TreemapItem {
  id: string | number;
  name: string;
  value: number;
  color?: string;
  /** second label line on big tiles */
  label?: string;
  /** extra tooltip rows (icon: an app / site row → its icon instead of the colour square) */
  tip?: { label: string; value: string; color?: string; icon?: IconRef; kind?: "app" | "site" }[];
  /** the app / site this tile is (IconRef; "" = letter avatar) */
  icon?: IconRef;
  kind?: "app" | "site";
  /** seconds per clock hour: tall tiles draw a small "when" strip (24 bars) along their bottom */
  hours?: number[];
}

const props = withDefaults(
  defineProps<{
    items: TreemapItem[];
    format?: (v: number) => string;
    valueLabel?: string;
    minLabelArea?: number;
    height?: number | string;
    emptyText?: string;
    restLabel?: (n: number) => string;
  }>(),
  { minLabelArea: 2600, height: "100%" },
);
const emit = defineEmits<{ select: [id: string | number]; hover: [id: string | number | null]; menu: [p: { id: string | number; event: MouseEvent }] }>();

const fmt = (v: number) => (props.format ? props.format(v) : durShort(v));
const valueName = () => props.valueLabel ?? t("common.duration");
/** keep the caller's index (default colour by rank), largest first */
const list = computed(() =>
  props.items
    .map((d, i) => ({ d, i }))
    .filter((x) => x.d.value > 0)
    .sort((a, b) => b.d.value - a.d.value || a.i - b.i),
);
const empty = computed(() => !list.value.length);

const box = ref<HTMLDivElement>();
const W = ref(0);
const H = ref(0);
let ro: ResizeObserver | undefined;
let raf = 0;
onMounted(() => {
  const read = () => {
    W.value = box.value?.clientWidth ?? 0;
    H.value = box.value?.clientHeight ?? 0;
  };
  read();
  ro = new ResizeObserver(() => {
    cancelAnimationFrame(raf);
    raf = requestAnimationFrame(read);
  });
  if (box.value) ro.observe(box.value);
});
onBeforeUnmount(() => {
  cancelAnimationFrame(raf);
  ro?.disconnect();
  hideTip();
});

const GAP = 2;
const RATIO = 1.4;
interface Rect { x: number; y: number; w: number; h: number }
/** Squarified treemap (Bruls et al.; ECharts' variant with squareRatio): `areas` sorted desc → rects in `r`. */
function squarify(areas: number[], r: Rect): Rect[] {
  const out: Rect[] = new Array(areas.length);
  const rect = { ...r };
  const worst = (row: number[], sum: number, len: number) => {
    let mx = 0, mn = Infinity;
    for (const a of row) {
      if (a > mx) mx = a;
      if (a < mn) mn = a;
    }
    const sq = sum * sum, f = len * len * RATIO;
    return sq ? Math.max((f * mx) / sq, sq / (f * mn)) : Infinity;
  };
  const place = (idx: number[], sum: number, len: number, flush: boolean) => {
    const horiz = len === rect.w; // lay the row left → right along the top
    let other = len ? sum / len : 0;
    if (flush || other > (horiz ? rect.h : rect.w)) other = horiz ? rect.h : rect.w;
    let last = horiz ? rect.x : rect.y;
    const end = horiz ? rect.x + rect.w : rect.y + rect.h;
    idx.forEach((k, j) => {
      const step = other ? areas[k] / other : 0;
      const remain = end - last;
      const m = j === idx.length - 1 || remain < step ? remain : step;
      out[k] = horiz ? { x: last, y: rect.y, w: m, h: other } : { x: rect.x, y: last, w: other, h: m };
      last += m;
    });
    if (horiz) {
      rect.y += other;
      rect.h -= other;
    } else {
      rect.x += other;
      rect.w -= other;
    }
  };
  let len = Math.min(rect.w, rect.h);
  let best = Infinity;
  let row: number[] = [];
  let sum = 0;
  for (let i = 0; i < areas.length; ) {
    row.push(i);
    sum += areas[i];
    const s = worst(row.map((k) => areas[k]), sum, len);
    if (s <= best) {
      i++;
      best = s;
    } else {
      row.pop();
      sum -= areas[i];
      place(row, sum, len, false);
      len = Math.min(rect.w, rect.h);
      row = [];
      sum = 0;
      best = Infinity;
    }
  }
  if (row.length) place(row, sum, len, true);
  return out;
}

/** rough text width (CJK ≈ size, other ≈ 0.58 × size) */
const textW = (s: string, size: number) => [...s].reduce((w, c) => w + (/[\u3000-\u9fff\uff00-\uffef]/.test(c) ? size : size * 0.58), 0);
const MIN_W = 24;
const MIN_H = 22;
/** the layout, with the tail merged into one "其他 N 个" tile while any tile would be too small to show anything */
const laid = computed(() => {
  const w = W.value, h = H.value;
  const all = list.value;
  if (!all.length || w <= 0 || h <= 0) return { items: [] as { d: TreemapItem; i: number; rest?: TreemapItem[] }[], rects: [] as Rect[] };
  const o = GAP / 2;
  const R: Rect = { x: -o, y: -o, w: w + GAP, h: h + GAP };
  const layout = (items: { d: TreemapItem; i: number }[]) => {
    const total = items.reduce((a, x) => a + x.d.value, 0) || 1;
    return squarify(items.map((x) => (x.d.value / total) * R.w * R.h), R);
  };
  let keep = all.length;
  let last = { items: [] as { d: TreemapItem; i: number; rest?: TreemapItem[] }[], rects: [] as Rect[] };
  for (let pass = 0; pass < 10; pass++) {
    const items: { d: TreemapItem; i: number; rest?: TreemapItem[] }[] = all.slice(0, keep);
    if (keep < all.length) {
      const rest = all.slice(keep).map((x) => x.d);
      items.push({ d: { id: REST_ID, name: props.restLabel ? props.restLabel(rest.length) : tn("chart.nOthers", rest.length), value: rest.reduce((a, x) => a + x.value, 0), color: "var(--muted-foreground)" }, i: -1, rest });
    }
    const rects = layout(items);
    last = { items, rects };
    const small = items.findIndex((_, k) => k > 0 && (rects[k].w - GAP < MIN_W || rects[k].h - GAP < MIN_H));
    // merge everything from the first too-small tile on (the layout changes, so check again); a too-small merged
    // tile takes one more item in
    if (small < 0 || keep <= 1) return { items, rects };
    keep = small >= keep ? keep - 1 : small;
  }
  return last;
});

const tiles = computed(() => {
  void tokens(); // re-theme on dark toggle / palette re-roll
  const { items, rects } = laid.value;
  if (!items.length) return [];
  const full = props.minLabelArea;
  return items.map(({ d, i, rest }, k) => {
    const r = rects[k];
    const o = GAP / 2;
    const x = r.x + o, y = r.y + o;
    const tw = Math.max(0, r.w - GAP), th = Math.max(0, r.h - GAP);
    const c = cssColor(d.color || `var(--chart-${(Math.max(0, i) % 8) + 1})`);
    const fill = rest ? quietFill(c, { light: 0.05, dark: 0.07 }) : quietFill(c);
    const a = tw * th;
    const hasIc = d.icon !== undefined;
    // the name must fit whole (inner width = tile − 11px padding − icon 21px)
    const nameFits = textW(d.name, 11) <= tw - 11 - (hasIc ? 21 : 0);
    const lbl = d.label ?? (rest ? fmt(d.value) : undefined);
    const two = !!lbl && nameFits && a >= full && th >= 38 && tw >= 44;
    const one = !two && nameFits && a >= full / 2 && th >= 22 && tw >= (hasIc ? 44 : 28);
    // name does not fit: icon + time (icon alone when even the time does not fit)
    // tall but narrow: icon + time on the first line, the whole name wrapped under it (≤ 2 lines)
    // a name with no break point (e.g. "localhost:18767") must fit on one line: it is never split mid-word
    const breakable = /[\s\u2e80-\u9fff\uac00-\ud7af]/.test(d.name.trim());
    const stack = hasIc && !two && !one && !!lbl && th >= 64 && tw >= 52 && textW(d.name, 11) * 1.08 <= (breakable ? 2 : 1) * (tw - 12);
    const icTime = hasIc && !two && !one && !stack && !!lbl && th >= 38 && tw >= Math.max(30, textW(lbl, 10.5) * 1.12 + 14);
    const icOnly = hasIc && !two && !one && !icTime && tw >= 22 && th >= 22;
    // rest tile too small for its name: "+N"
    const plus = !!rest && !two && !one && tw >= 22 && th >= 18;
    // tiles show no text beyond name + time; the only extra is a "when" chart along the bottom: 24 hourly bars + a
    // 0 / 12 / 24 axis (owner: "最多显示图表就行了，不要显示文字"). Room: top label (≈ 36px, + wrapped name lines in
    // stack mode) + 6px gap + strip ≥ 14px + 12px axis + 5px padding.
    const nameLines = stack ? (textW(d.name, 11) * 1.08 <= tw - 12 ? 1 : 2) : 0;
    const stripRoom = th - 36 - nameLines * 16 - 6 - 12 - 5;
    const stripH = (two || stack) && d.hours?.some((v) => v > 0) && stripRoom >= 14 && tw >= 90 ? Math.round(Math.min(32, stripRoom)) : 0;
    const hm = stripH ? Math.max(1, ...d.hours!) : 1;
    return {
      key: String(d.id),
      k,
      d,
      style: {
        left: x + "px",
        top: y + "px",
        width: tw + "px",
        height: th + "px",
        "--c": c,
        "--f": fill,
        "--fh": quietFill(c, { light: 0.14, dark: 0.18 }),
        "--tc": accentText(c, fill),
      } as Record<string, string>,
      mode: two ? "two" : one ? "one" : stack ? "stack" : icTime ? "it" : icOnly ? "icon" : plus ? "plus" : "none",
      lbl,
      strip: stripH ? { h: stripH, bars: d.hours!.map((v) => (v > 0 ? Math.max(1.5, (v / hm) * stripH) : 0)) } : null,
      rest,
      hasIc,
      file: hasIc ? iconRefFile(d.icon) || undefined : undefined,
      kind: iconRefKind(d.icon, d.kind),
    };
  });
});

const hov = ref<string | number | null>(null);
function onMove(ev: MouseEvent, tl: (typeof tiles.value)[number]) {
  const d = tl.d;
  if (hov.value !== d.id) {
    hov.value = d.id;
    emit("hover", d.id);
  }
  if (tl.rest) {
    showTip(ev, tip(tipIconTitle(d.name, undefined), tipRow(null, valueName(), fmt(d.value)), ...tl.rest.slice(0, 8).map((x) => tipRow(null, x.name, fmt(x.value), { icon: x.icon, kind: x.kind })), tl.rest.length > 8 ? tipRow(null, t("chart.nMore", { n: tl.rest.length - 8 }), "") : ""));
    return;
  }
  showTip(
    ev,
    tip(
      tipIconTitle(d.name, d.icon, d.kind),
      tipRow(tl.style["--c"], valueName(), fmt(d.value)),
      ...(d.tip ?? []).map((r) => tipRow(r.color ?? null, r.label, r.value, { icon: r.icon, kind: r.kind })),
    ),
  );
}
function onLeave() {
  hov.value = null;
  emit("hover", null);
  hideTip();
}
</script>

<template>
  <div ref="box" class="tm" :style="{ height: typeof height === 'number' ? height + 'px' : height }" @contextmenu.prevent>
    <div v-if="empty" class="tm-empty">
      <Icon v-if="H >= 72" name="chart" :size="16" class="ce-ic" />
      <span>{{ emptyText ?? t('common.noRecords') }}</span>
    </div>
    <div v-else class="tm-plot" @mouseleave="onLeave">
      <button
        v-for="tl in tiles"
        :key="tl.key"
        type="button"
        class="tile"
        :class="[`m-${tl.mode}`, { on: hov === tl.d.id }]"
        :style="tl.style"
        :aria-label="`${tl.d.name} ${tl.d.label ?? fmt(tl.d.value)}`"
        @mousemove="onMove($event, tl)"
        @click="emit('select', tl.d.id)"
        @contextmenu.prevent="!tl.rest && emit('menu', { id: tl.d.id, event: $event })"
      >
        <template v-if="tl.mode === 'icon'">
          <AppIcon :file="tl.file" :name="tl.d.name" :size="16" :radius="iconRadius(16, tl.kind)" class="ic" />
        </template>
        <span v-else-if="tl.mode === 'it'" class="lab">
          <AppIcon :file="tl.file" :name="tl.d.name" :size="16" :radius="iconRadius(16, tl.kind)" />
          <span class="tv tnum">{{ tl.lbl }}</span>
        </span>
        <span v-else-if="tl.mode === 'plus'" class="plus tnum">+{{ tl.rest!.length }}</span>
        <span v-else-if="tl.mode === 'stack'" class="lab">
          <span class="nm-row">
            <AppIcon :file="tl.file" :name="tl.d.name" :size="16" :radius="iconRadius(16, tl.kind)" />
            <span class="tv tnum">{{ tl.lbl }}</span>
          </span>
          <span class="nm wrap">{{ tl.d.name }}</span>
        </span>
        <span v-else-if="tl.mode !== 'none'" class="lab">
          <span class="nm-row">
            <AppIcon v-if="tl.hasIc" :file="tl.file" :name="tl.d.name" :size="16" :radius="iconRadius(16, tl.kind)" class="ic" />
            <span class="nm">{{ tl.d.name }}</span>
          </span>
          <span v-if="tl.mode === 'two'" class="tv tnum" :class="{ ind: tl.hasIc }">{{ tl.lbl }}</span>
        </span>
        <span v-if="tl.strip" class="when" :style="{ height: tl.strip.h + 12 + 'px' }">
          <svg :height="tl.strip.h" width="100%" :viewBox="`0 0 240 ${tl.strip.h}`" preserveAspectRatio="none" aria-hidden="true">
            <rect v-for="(b, j) in tl.strip.bars" :key="j" :x="j * 10 + 1" :y="tl.strip.h - Math.max(b, 1)" width="8" :height="Math.max(b, 1)" rx="1" :class="b > 0 ? 'on' : 'off'" />
          </svg>
          <span class="wx tnum"><span>0</span><span>12</span><span>{{ t('clock.h', { h: 24 }) }}</span></span>
        </span>
      </button>
    </div>
  </div>
</template>

<style scoped>
.tm {
  position: relative;
  width: 100%;
  min-width: 0;
  min-height: 0;
}
.tm-plot {
  position: absolute;
  inset: 0;
  overflow: hidden;
}
.tile {
  all: unset;
  position: absolute;
  box-sizing: border-box;
  overflow: hidden;
  border-radius: 4px;
  background: var(--f);
  /* faint hairline so pale tiles keep their shape on the card (no accent edge: owner "别加粗左侧") */
  box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--foreground) 6%, transparent);
  cursor: pointer;
  transition:
    left 300ms cubic-bezier(0.33, 1, 0.68, 1),
    top 300ms cubic-bezier(0.33, 1, 0.68, 1),
    width 300ms cubic-bezier(0.33, 1, 0.68, 1),
    height 300ms cubic-bezier(0.33, 1, 0.68, 1),
    background-color 150ms;
}
.tile.on {
  background: var(--fh);
  box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--c) 55%, transparent);
}
.tile:focus-visible {
  outline: 2px solid var(--ring);
  outline-offset: -2px;
}
.lab {
  position: absolute;
  left: 6px;
  right: 5px;
  top: 5px;
  display: flex;
  flex-direction: column;
  gap: 1px;
  min-width: 0;
}
.nm-row {
  display: flex;
  align-items: center;
  gap: 5px;
  min-width: 0;
  height: 16px;
}
.nm {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 11px;
  line-height: 16px;
  font-weight: 600;
  color: var(--foreground);
}
.nm.wrap {
  margin-top: 3px;
  white-space: normal;
  overflow-wrap: break-word;
  line-height: 16px;
}
.tv {
  font-size: 10.5px;
  line-height: 14px;
  font-weight: 500;
  color: var(--tc);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.tv.ind {
  padding-left: 21px;
}
.when {
  position: absolute;
  left: 7px;
  right: 7px;
  bottom: 5px;
  display: flex;
  flex-direction: column;
  gap: 1px;
  pointer-events: none;
}
.when svg {
  display: block;
  width: 100%;
}
.when .on {
  fill: color-mix(in oklab, var(--c) 62%, transparent);
}
.when .off {
  fill: color-mix(in oklab, var(--c) 16%, transparent);
}
.wx {
  display: flex;
  justify-content: space-between;
  font-size: 9.5px;
  line-height: 11px;
  color: var(--muted-foreground);
}
.plus {
  position: absolute;
  inset: 0;
  display: grid;
  place-items: center;
  font-size: 10.5px;
  font-weight: 600;
  color: var(--muted-foreground);
}
.m-icon .ic {
  position: absolute;
  left: 3px;
  top: 3px;
}
.tm-empty {
  height: 100%;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 6px;
  padding: 0 8px;
  font-size: var(--fs-base);
  line-height: var(--lh-snug);
  text-align: center;
  color: var(--muted-foreground);
}
.ce-ic {
  color: var(--subtle-foreground);
}
@media (prefers-reduced-motion: reduce) {
  .tile {
    transition: none;
  }
}
</style>
