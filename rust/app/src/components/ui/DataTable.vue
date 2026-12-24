<script setup lang="ts" generic="T">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { t } from "../../i18n";
import { compareNames } from "../../i18n/fmt";
import Icon from "../Icon.vue";
import EmptyState from "./EmptyState.vue";
import Skeleton from "./Skeleton.vue";
import type { Column, SortState } from "./types";

const props = withDefaults(
  defineProps<{
    rows: T[];
    columns: Column<T>[];
    rowKey: string | ((row: T, index: number) => string | number);
    dense?: boolean;
    maxHeight?: number | string;
    emptyText?: string;
    loading?: boolean;
    defaultSort?: SortState | null;
    clickable?: boolean;
    activeKey?: string | number | null;
    hideHeader?: boolean;
    striped?: boolean;
    /** fixed row height in px (default 26 dense / 30 comfy). Virtualisation relies on it. */
    rowHeight?: number;
    /** windowed rendering: "auto" = on when more than `virtualThreshold` rows (and no pager) */
    virtual?: boolean | "auto";
    virtualThreshold?: number;
    /** > 0 = built-in pager (rows per page) instead of rendering everything */
    pageSize?: number;
    /** sticky header against the nearest scrolling ancestor even without maxHeight */
    stickyHeader?: boolean;
    /** offset for the sticky header (e.g. "var(--subheader-h)") */
    stickyTop?: number | string;
    /** row inline style / class hooks */
    rowClass?: (row: T, index: number) => string | Record<string, boolean> | undefined;
  }>(),
  {
    dense: true,
    rowHeight: undefined,
    virtual: "auto",
    virtualThreshold: 200,
    pageSize: 0,
    stickyHeader: false,
    stickyTop: 0,
    rowClass: undefined,
    loading: false,
    defaultSort: null,
    clickable: false,
    activeKey: null,
    hideHeader: false,
    striped: false,
  },
);
const emit = defineEmits<{
  "row-click": [row: T];
  "row-contextmenu": [row: T, e: MouseEvent];
  "sort-change": [sort: SortState | null];
  "page-change": [page: number];
}>();
defineSlots<
  {
    [K in `cell-${string}`]?: (p: { row: T; index: number }) => any;
  } & {
    [K in `header-${string}`]?: (p: { column: Column<T> }) => any;
  } & {
    empty?: () => any;
    footer?: () => any;
    "pager-left"?: (p: { total: number; from: number; to: number }) => any;
  }
>();

const sort = ref<SortState | null>(props.defaultSort ?? null);
watch(
  () => props.defaultSort,
  (d) => (sort.value = d ?? null),
);

const keyOf = (row: T, i: number): string | number =>
  typeof props.rowKey === "function" ? props.rowKey(row, i) : ((row as any)[props.rowKey] as string | number);

function cmp(col: Column<T>) {
  if (col.sort) return col.sort;
  return (a: T, b: T) => {
    const x = (a as any)[col.key];
    const y = (b as any)[col.key];
    if (typeof x === "number" && typeof y === "number") return x - y;
    if (x == null && y == null) return 0;
    if (x == null) return -1;
    if (y == null) return 1;
    return compareNames(String(x), String(y));
  };
}
const shown = computed(() => {
  const s = sort.value;
  const col = s && props.columns.find((c) => c.key === s.key);
  if (!s || !col) return props.rows;
  const c = cmp(col);
  const arr = props.rows.slice();
  arr.sort(s.dir === "asc" ? c : (a, b) => c(b, a));
  return arr;
});

// ---- pager
const page = ref(0);
const pageCount = computed(() => (props.pageSize > 0 ? Math.max(1, Math.ceil(shown.value.length / props.pageSize)) : 1));
watch([() => props.rows, sort, () => props.pageSize], () => (page.value = 0));
watch(pageCount, (n) => page.value >= n && (page.value = n - 1));
function setPage(p: number) {
  const n = Math.max(0, Math.min(pageCount.value - 1, p));
  if (n === page.value) return;
  page.value = n;
  emit("page-change", n);
  nextTick(() => root.value?.scrollIntoView({ block: "nearest" }));
}
const paged = computed(() => {
  if (props.pageSize <= 0) return shown.value;
  const a = page.value * props.pageSize;
  return shown.value.slice(a, a + props.pageSize);
});
const pageFrom = computed(() => (shown.value.length ? page.value * props.pageSize + 1 : 0));
const pageTo = computed(() => Math.min(shown.value.length, (page.value + 1) * props.pageSize));

// ---- virtualisation (fixed row height, windowed tbody with spacer rows)
const rh = computed(() => props.rowHeight ?? (props.dense ? 26 : 30));
/** actual rendered row pitch (cell height + border); spacers use it so long lists never drift */
const pitch = ref(0);
const step = computed(() => pitch.value || rh.value);
const isVirtual = computed(
  () =>
    !props.loading &&
    props.pageSize <= 0 &&
    (props.virtual === true || (props.virtual === "auto" && paged.value.length > props.virtualThreshold)),
);
const root = ref<HTMLElement>();
const wrap = ref<HTMLElement>();
const body = ref<HTMLElement>();
const range = ref({ start: 0, end: 60 });
const OVERSCAN = 12;
let scroller: HTMLElement | Window | null = null;
let ro: ResizeObserver | null = null;
let raf = 0;

function findScroller(): HTMLElement | Window {
  if (props.maxHeight !== undefined && wrap.value) return wrap.value;
  let el = root.value?.parentElement ?? null;
  while (el) {
    const oy = getComputedStyle(el).overflowY;
    if (oy === "auto" || oy === "scroll" || oy === "overlay") return el;
    el = el.parentElement;
  }
  return window;
}
function measure() {
  raf = 0;
  if (!isVirtual.value || !body.value || !scroller) return;
  const viewTop = scroller instanceof Window ? 0 : scroller.getBoundingClientRect().top;
  const viewH = scroller instanceof Window ? window.innerHeight : scroller.clientHeight;
  const top = body.value.getBoundingClientRect().top - viewTop; // tbody top relative to viewport top
  const tr = body.value.querySelector<HTMLElement>("tr:not(.pad)");
  if (tr && tr.offsetHeight > 0 && Math.abs(tr.offsetHeight - pitch.value) > 0.5) pitch.value = tr.offsetHeight;
  const n = paged.value.length;
  const first = Math.floor(Math.max(0, -top) / step.value);
  const count = Math.ceil(viewH / step.value);
  const start = Math.max(0, Math.min(n, first - OVERSCAN));
  const end = Math.max(start, Math.min(n, first + count + OVERSCAN));
  if (start !== range.value.start || end !== range.value.end) range.value = { start, end };
}
const schedule = () => {
  if (!raf) raf = requestAnimationFrame(measure);
};
function bind() {
  unbind();
  if (!isVirtual.value) return;
  scroller = findScroller();
  scroller.addEventListener("scroll", schedule, { passive: true });
  window.addEventListener("resize", schedule);
  if (!(scroller instanceof Window)) {
    ro = new ResizeObserver(schedule);
    ro.observe(scroller);
  }
  measure();
}
function unbind() {
  scroller?.removeEventListener("scroll", schedule);
  window.removeEventListener("resize", schedule);
  ro?.disconnect();
  ro = null;
  scroller = null;
  if (raf) cancelAnimationFrame(raf), (raf = 0);
}
onMounted(() => nextTick(bind));
onBeforeUnmount(unbind);
watch(isVirtual, () => nextTick(bind));
watch(paged, () => nextTick(measure));
const visible = computed(() => {
  if (!isVirtual.value) return paged.value.map((row, i) => ({ row, i }));
  const { start, end } = range.value;
  return paged.value.slice(start, end).map((row, k) => ({ row, i: start + k }));
});
const padTop = computed(() => (isVirtual.value ? range.value.start * step.value : 0));
const padBottom = computed(() => (isVirtual.value ? Math.max(0, paged.value.length - range.value.end) * step.value : 0));
/** index passed to slots/rowKey = position in the full sorted list (pager offset included) */
const offset = computed(() => (props.pageSize > 0 ? page.value * props.pageSize : 0));
/** scroll so that a row (by key) is visible; works with virtualisation and pager */
function scrollToKey(key: string | number) {
  const idx = shown.value.findIndex((r, i) => keyOf(r, i) === key);
  if (idx < 0) return;
  if (props.pageSize > 0) page.value = Math.floor(idx / props.pageSize);
  nextTick(() => {
    const local = props.pageSize > 0 ? idx % props.pageSize : idx;
    const sc = scroller ?? findScroller();
    if (!body.value) return;
    const viewTop = sc instanceof Window ? 0 : sc.getBoundingClientRect().top;
    const viewH = sc instanceof Window ? window.innerHeight : sc.clientHeight;
    const y = body.value.getBoundingClientRect().top - viewTop + local * step.value;
    if (y >= 0 && y + step.value <= viewH) return;
    const delta = y - viewH / 2;
    if (sc instanceof Window) window.scrollBy(0, delta);
    else sc.scrollTop += delta;
  });
}
defineExpose({ scrollToKey, setPage });

function clickHeader(col: Column<T>) {
  if (!col.sortable) return;
  const s = sort.value;
  let next: SortState | null;
  if (!s || s.key !== col.key) next = { key: col.key, dir: "desc" };
  else if (s.dir === "desc") next = { key: col.key, dir: "asc" };
  else {
    const d = props.defaultSort;
    next = d && d.key !== col.key ? d : null;
  }
  sort.value = next;
  emit("sort-change", next);
}

const px = (v: number | string | undefined) => (v === undefined ? undefined : typeof v === "number" ? v + "px" : v);
const wrapStyle = computed(() => (props.maxHeight !== undefined ? { maxHeight: px(props.maxHeight), overflowY: "auto" as const } : undefined));
const rootStyle = computed(() => ({ "--dt-rh": rh.value + "px", "--dt-top": px(props.stickyTop) }));
function cellText(col: Column<T>, row: T) {
  const v = col.format ? col.format(row) : (row as any)[col.key];
  return v ?? "";
}
function onCtx(row: T, e: MouseEvent) {
  e.preventDefault();
  emit("row-contextmenu", row, e);
}
</script>

<template>
  <div
    ref="root"
    class="ui-dt"
    :class="{ dense, clickable, striped, scroll: maxHeight !== undefined, sticky: stickyHeader, virtual: isVirtual }"
    :style="rootStyle"
  >
    <div ref="wrap" class="wrap scroll-thin" :style="wrapStyle">
      <table>
        <colgroup>
          <col v-for="c in columns" :key="c.key" :style="{ width: px(c.width), minWidth: px(c.minWidth) }" />
        </colgroup>
        <thead v-if="!hideHeader">
          <tr>
            <th
              v-for="c in columns"
              :key="c.key"
              :class="[`a-${c.align ?? 'left'}`, { sortable: c.sortable, sorted: sort?.key === c.key }]"
              :title="c.headerTitle"
              :aria-sort="sort?.key === c.key ? (sort.dir === 'asc' ? 'ascending' : 'descending') : undefined"
              @click="clickHeader(c)"
            >
              <span class="th">
                <slot :name="`header-${c.key}`" :column="c">
                  <span class="truncate">{{ c.title }}</span>
                </slot>
                <Icon
                  v-if="c.sortable"
                  class="si"
                  :name="sort?.key === c.key ? (sort.dir === 'asc' ? 'arrow-up' : 'arrow-down') : 'chevrons-up-down'"
                  :size="11"
                />
              </span>
            </th>
          </tr>
        </thead>
        <tbody v-if="loading">
          <tr v-for="i in 6" :key="'sk' + i" class="sk">
            <td v-for="c in columns" :key="c.key" :class="`a-${c.align ?? 'left'}`">
              <Skeleton :width="c.align === 'right' ? '60%' : '80%'" :height="10" />
            </td>
          </tr>
        </tbody>
        <tbody v-else ref="body">
          <tr v-if="padTop" class="pad" aria-hidden="true"><td :colspan="columns.length" :style="{ height: padTop + 'px' }" /></tr>
          <tr
            v-for="{ row, i } in visible"
            :key="keyOf(row, i + offset)"
            :class="[
              { active: activeKey !== null && keyOf(row, i + offset) === activeKey, odd: i % 2 === 1 },
              rowClass?.(row, i + offset),
            ]"
            @click="emit('row-click', row)"
            @contextmenu="onCtx(row, $event)"
          >
            <td
              v-for="c in columns"
              :key="c.key"
              :class="[`a-${c.align ?? 'left'}`, { tnum: c.align === 'right', clip: c.ellipsis !== false }]"
            >
              <slot :name="`cell-${c.key}`" :row="row" :index="i + offset">{{ cellText(c, row) }}</slot>
            </td>
          </tr>
          <tr v-if="padBottom" class="pad" aria-hidden="true"><td :colspan="columns.length" :style="{ height: padBottom + 'px' }" /></tr>
        </tbody>
      </table>
      <div v-if="!loading && !shown.length" class="empty">
        <slot name="empty"><EmptyState size="sm" :title="emptyText" /></slot>
      </div>
    </div>
    <div v-if="pageSize > 0 && !loading && shown.length > pageSize" class="pager tnum">
      <slot name="pager-left" :total="shown.length" :from="pageFrom" :to="pageTo">
        <span class="pg-info">{{ pageFrom }}–{{ pageTo }} / {{ shown.length }}</span>
      </slot>
      <span class="spacer" />
      <button type="button" class="pg-btn" :disabled="page === 0" :title="t('ui.page.first')" @click="setPage(0)">
        <Icon name="chevrons-left" :size="12" />
      </button>
      <button type="button" class="pg-btn" :disabled="page === 0" :title="t('ui.page.prev')" @click="setPage(page - 1)">
        <Icon name="left" :size="12" />
      </button>
      <span class="pg-num">{{ page + 1 }} / {{ pageCount }}</span>
      <button type="button" class="pg-btn" :disabled="page >= pageCount - 1" :title="t('ui.page.next')" @click="setPage(page + 1)">
        <Icon name="right" :size="12" />
      </button>
      <button type="button" class="pg-btn" :disabled="page >= pageCount - 1" :title="t('ui.page.last')" @click="setPage(pageCount - 1)">
        <Icon name="chevrons-right" :size="12" />
      </button>
    </div>
    <div v-if="$slots.footer" class="foot"><slot name="footer" /></div>
  </div>
</template>

<style scoped>
.ui-dt {
  min-width: 0;
  width: 100%;
}
table {
  table-layout: fixed;
  width: 100%;
  border-collapse: separate;
  border-spacing: 0;
  font-size: var(--fs-base);
  font-variant-numeric: tabular-nums;
}
/* dashboard-01 table: muted header band, foreground medium header text, 1px row separators */
th {
  height: 26px;
  padding: 0 8px;
  font-size: var(--fs-sm);
  font-weight: var(--fw-medium);
  color: var(--foreground);
  text-align: left;
  white-space: nowrap;
  border-bottom: 1px solid var(--border);
  background: var(--muted);
}
.scroll th,
.sticky th {
  position: sticky;
  top: 0;
  z-index: var(--z-sticky);
}
.sticky:not(.scroll) th {
  top: var(--dt-top, 0);
}
th.sortable {
  cursor: pointer;
}
th.sortable:hover,
th.sorted {
  color: var(--foreground);
}
th.sortable:hover {
  background: color-mix(in oklab, var(--muted) 80%, var(--foreground) 4%);
}
.th {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  max-width: 100%;
  min-width: 0;
  vertical-align: middle;
}
.si {
  opacity: 0;
  transition: opacity var(--dur-1);
}
th.sortable:hover .si {
  opacity: 0.5;
}
th.sorted .si {
  opacity: 1;
}
td {
  height: var(--dt-rh, 30px);
  max-height: var(--dt-rh, 30px);
  padding: 0 8px;
  border-bottom: 1px solid var(--border);
  transition: background-color var(--dur-1);
  vertical-align: middle;
  line-height: 1.2;
}
tr.pad td {
  padding: 0;
  border: 0;
  max-height: none;
}
.virtual td {
  white-space: nowrap;
}
td.clip {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
th:first-child,
td:first-child {
  padding-left: 12px;
}
th:last-child,
td:last-child {
  padding-right: 12px;
}
.dense th,
.dense td {
  padding: 0 6px;
}
.dense th:first-child,
.dense td:first-child {
  padding-left: 10px;
}
.dense th:last-child,
.dense td:last-child {
  padding-right: 10px;
}
.a-right {
  text-align: right;
}
.a-right .th {
  flex-direction: row-reverse;
}
.a-center {
  text-align: center;
}
tbody tr:last-child td {
  border-bottom: 0;
}
tbody tr:not(.sk):not(.pad):hover td {
  background: color-mix(in oklab, var(--muted) 50%, transparent);
}
.striped tbody tr.odd td {
  background: color-mix(in oklab, var(--muted) 50%, transparent);
}
tbody tr.active td,
tbody tr.active:hover td {
  background: var(--muted);
}
.clickable tbody tr:not(.sk):not(.pad) {
  cursor: pointer;
}
.foot {
  border-top: 1px solid var(--border);
}
.pager {
  display: flex;
  align-items: center;
  gap: 2px;
  height: 28px;
  padding: 0 6px 0 10px;
  border-top: 1px solid var(--border);
  font-size: var(--fs-sm);
  color: var(--muted-foreground);
}
.pager .spacer {
  flex: 1;
}
.pg-num {
  min-width: 52px;
  text-align: center;
  color: var(--foreground);
}
.pg-btn {
  display: inline-grid;
  place-items: center;
  width: 22px;
  height: 22px;
  border-radius: var(--radius-md);
  border: 1px solid var(--border);
  color: var(--foreground);
}
.pg-btn + .pg-btn,
.pg-num + .pg-btn {
  margin-left: 2px;
}
.pg-btn:hover {
  background: var(--muted);
  color: var(--foreground);
}
.pg-btn:disabled {
  opacity: 0.35;
  pointer-events: none;
}
</style>
