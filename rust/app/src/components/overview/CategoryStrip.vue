<script setup lang="ts">
// 分类 card body (design/13-header-insights.md §9.4): a 今天 / 平时 100% strip, one row per category (colour square,
// name, top app icons, time, a plain comparison word), and a one-line footer about 未分类. No donut, no %, no ±, no
// green / red. 未分类 is a quiet light grey, always last, with a hollow ring and an app count instead of a comparison.
// The card header (in pages/Overview.vue) says once what "平时" is, so the rows never repeat it.
import { computed, ref } from "vue";
import { t, tn } from "../../i18n";
import { cap } from "../../i18n/core";
import type { AppUsage, CategoryTotal, SiteAppUsage, WindowUsage } from "../../lib/api";
import { state } from "../../lib/store";
import { displayName, siteName } from "../../lib/actions";
import { titleCode, windowsOf } from "../../lib/categories";
import { hexToOklch, oklch } from "../../lib/palette";
import { esc, hideTip, showTip, textPx, tip, tipDivider, tipRow } from "../../lib/charts";
import AppIcon from "../AppIcon.vue";
import { useSize } from "./useSize";
import { sum } from "./data";
import type { CatNorm } from "./catNorm";
import { frac, fracOf, refIn, tot, vsLong, vsShort, type Ref } from "./words";

export interface CatDef {
  id: number;
  name: string;
  color: string;
}

const props = defineProps<{
  /** raw category totals of the period (unknown ids count as 未分类) */
  cats: CategoryTotal[];
  /** apps of the period, most used first */
  apps: AppUsage[];
  /** websites counted in app categories */
  share: SiteAppUsage | null;
  /** windows counted in other categories than their app */
  windows: WindowUsage | null;
  /** usual values; null while loading */
  norm: CatNorm | null;
  /** the user's categories (without 未分类) */
  defs: CatDef[];
  /** main bar label: 今天 / 昨天 / 周X / 这天 / 这周 */
  label: string;
  week: boolean;
  /** what "平时" is */
  base: Ref;
  /** custom range (§9.8.5 E): its number of days, else 0; week = true then */
  days: number;
  live: boolean;
  emptyText: string;
}>();
const emit = defineEmits<{ open: [to: string] }>();

const root = ref<HTMLElement>();
const { w: W, h: H } = useSize(root);

const M = 60;
const H1 = 3600;
const UNCAT = 0;
const REST = -2;
/** dark mode lifts very dark category colours (工具 #000000) so the marker, base line and tint stay visible (§9.4.4) */
function lift(c: string): string {
  if (!state.dark || !/^#[0-9a-f]{6}$/i.test(c)) return c;
  const [L, C, h] = hexToOklch(c);
  return L < 0.45 ? oklch(0.55, C, h) : c;
}
const defsL = computed(() => props.defs.map((d) => ({ ...d, color: lift(d.color) })));
const defBy = computed(() => new Map(defsL.value.map((d) => [d.id, d])));
const keyOf = (id: number) => (id > 0 && defBy.value.has(id) ? id : UNCAT);
const nameOf = (id: number) => defBy.value.get(id)?.name ?? t("cat.uncategorized");
const colorOf = (id: number) => defBy.value.get(id)?.color ?? "var(--muted-foreground)";
const merge = (pairs: Iterable<[number, number]>) => {
  const m = new Map<number, number>();
  for (const [id, v] of pairs) if (v > 0) m.set(keyOf(id), (m.get(keyOf(id)) ?? 0) + v);
  return m;
};

const cur = computed(() => merge(props.cats.map((c) => [c.categoryId, c.seconds] as [number, number])));
const usualCut = computed(() => merge(props.norm?.cut ?? []));
const usualFull = computed(() => merge(props.norm?.full ?? []));
const total = computed(() => sum([...cur.value.values()]));
/** live day, < 30m so far: a judgement this early means nothing, show the usual value instead (§9.4.4) */
const lowData = computed(() => props.live && !props.week && total.value < 30 * M);
/** what "平时" is, inside tooltip sentences */
const refWord = computed(() => refIn(props.base));

/** An app, or a website or windows (`id` < 0) counted in an app category. */
interface Member { kind: "app" | "site"; id: number; name: string; iconFile: string; seconds: number }
const appsBy = computed(() => {
  const m = new Map<number, Member[]>();
  const add = (cat: number, x: Member) => {
    if (x.seconds < M) return;
    const k = keyOf(cat);
    if (!m.has(k)) m.set(k, []);
    m.get(k)!.push(x);
  };
  const gave = new Map([...(props.share?.browsers ?? []), ...(props.windows?.hosts ?? [])].map((b) => [b.id, b.seconds]));
  for (const { app, seconds } of props.apps)
    add(app.categoryId, { kind: "app", id: app.id, name: displayName(app), iconFile: app.iconFile, seconds: seconds - (gave.get(app.id) ?? 0) });
  for (const { site, catId, seconds } of props.share?.sites ?? []) add(catId, { kind: "site", id: site.id, name: siteName(site), iconFile: site.iconFile, seconds });
  const byId = new Map(props.windows ? props.apps.map((a) => [a.app.id, a.app]) : []);
  for (const { app: id, catId, seconds } of props.windows?.windows ?? []) {
    const app = byId.get(id);
    if (app) add(catId, { kind: "app", id: titleCode(id), name: windowsOf(displayName(app)), iconFile: app.iconFile, seconds });
  }
  if (props.share || props.windows) for (const v of m.values()) v.sort((a, b) => b.seconds - a.seconds);
  return m;
});
const memberTip = (a: Member) => tipRow(null, a.name, tot(a.seconds), { icon: a.iconFile ?? "", kind: a.kind });

// ------------------------------------------------------------------ layout (§9.4.6)
const compact = computed(() => H.value < 190);
const wide = computed(() => W.value >= 420);
const narrow = computed(() => W.value < 262);
const barBase = computed(() => (compact.value ? 24 : 28));
/** main bar + (4px gap + 12px 平时 line) */
const stripH = computed(() => barBase.value + (compact.value ? 0 : 16));
const FOOT = 18;
const GAP = 12;
const rowsSpace = computed(() => Math.max(24, H.value - stripH.value - GAP - FOOT));
const maxRows = computed(() => Math.max(2, Math.floor(rowsSpace.value / 24)));

// ------------------------------------------------------------------ rows (§9.4.4)
interface Row {
  key: number;
  name: string;
  color: string;
  /** member category ids (one, or several for 其余 N 类) */
  ids: number[];
  x: number;
  u: number;
  apps: Member[];
  unused: boolean;
}
const named = computed<Row[]>(() => {
  const T = total.value;
  const out: Row[] = [];
  for (const d of defsL.value) {
    const x = cur.value.get(d.id) ?? 0;
    const full = usualFull.value.get(d.id) ?? 0;
    // a usual-but-unused row only helps on a young live day (it shows the usual value); on a finished day or a
    // week a "没用过" row is a wasted line: it is folded into the footer instead
    if (!(x >= Math.max(M, 0.01 * T) || (lowData.value && full >= 5 * M))) continue;
    out.push({ key: d.id, name: d.name, color: d.color, ids: [d.id], x, u: usualCut.value.get(d.id) ?? 0, apps: appsBy.value.get(d.id) ?? [], unused: x < M });
  }
  return out.sort((a, b) => Number(a.unused) - Number(b.unused) || (a.unused ? (usualFull.value.get(b.key) ?? 0) - (usualFull.value.get(a.key) ?? 0) : b.x - a.x));
});
const uncatRow = computed<Row | null>(() => {
  const x = cur.value.get(UNCAT) ?? 0;
  if (x < M) return null;
  return { key: UNCAT, name: nameOf(UNCAT), color: "", ids: [UNCAT], x, u: 0, apps: appsBy.value.get(UNCAT) ?? [], unused: false };
});
const rows = computed<Row[]>(() => {
  const tail = uncatRow.value ? [uncatRow.value] : [];
  const room = maxRows.value - tail.length;
  let list = named.value;
  // too many: usual-but-unused rows go first, then the smallest named rows merge into 其余 N 类
  while (list.length > room && list[list.length - 1]?.unused) list = list.slice(0, -1);
  if (list.length > room) {
    const keep = list.slice(0, Math.max(0, room - 1));
    const rest = list.slice(keep.length);
    const restRow: Row = {
      key: REST,
      name: tn("cats.otherCats", rest.length),
      color: "",
      ids: rest.flatMap((r) => r.ids),
      x: sum(rest.map((r) => r.x)),
      u: sum(rest.map((r) => r.u)),
      apps: rest.flatMap((r) => r.apps).sort((a, b) => b.seconds - a.seconds),
      unused: false,
    };
    list = [...keep, restRow];
  }
  return [...list, ...tail];
});
const rowOfCat = computed(() => {
  const m = new Map<number, number>();
  for (const r of rows.value) for (const id of r.ids) m.set(id, r.key);
  return m;
});

// fill order (§9.4.6): rows grow to 30, the bar grows to 40, a young live day gets "今天才用了"; anything still left lets
// rows breathe up to 34 and is then shared by the gaps above and below the rows (flex spacers), so no gap gets taller
// than one row
const rowH0 = computed(() => Math.max(24, Math.min(30, rowsSpace.value / Math.max(1, rows.value.length))));
const left0 = computed(() => Math.max(0, rowsSpace.value - rowH0.value * rows.value.length));
const barH = computed(() => Math.min(40, barBase.value + left0.value));
const left1 = computed(() => left0.value - (barH.value - barBase.value));
const lowLine = computed(() => props.live && !props.week && total.value > 0 && total.value < H1 && left1.value >= 22);
const rowH = computed(() => (lowLine.value ? rowH0.value : rowH0.value + Math.max(0, Math.min(4, left1.value / Math.max(1, rows.value.length)))));

// ------------------------------------------------------------------ strip (§9.4.3)
interface Seg {
  id: number;
  name: string;
  color: string;
  share: number;
}
/** named by time, largest first; 未分类 always the right end */
const order = computed(() => {
  const ids = [...cur.value.keys()].filter((k) => k !== UNCAT).sort((a, b) => (cur.value.get(b) ?? 0) - (cur.value.get(a) ?? 0));
  for (const k of [...usualCut.value.keys()].filter((k) => k !== UNCAT && !cur.value.has(k)).sort((a, b) => (usualCut.value.get(b) ?? 0) - (usualCut.value.get(a) ?? 0))) ids.push(k);
  ids.push(UNCAT);
  return ids;
});
function segsOf(m: Map<number, number>): Seg[] {
  const T = sum([...m.values()]);
  if (!(T > 0)) return [];
  return order.value.filter((id) => (m.get(id) ?? 0) > 0).map((id) => ({ id, name: nameOf(id), color: id === UNCAT ? "" : colorOf(id), share: (m.get(id) ?? 0) / T }));
}
const mainSegs = computed(() => segsOf(cur.value));
const usualSegs = computed(() => segsOf(usualCut.value));
/** width of the labels in front of the bars: two Chinese characters, more for longer words (Yesterday) */
const lbW = computed(() => Math.max(24, ...[props.label, t("detail.usual")].map((s) => Math.ceil(textPx(s, "400 11px")))));
const barW = computed(() => Math.max(0, W.value - (compact.value ? 0 : lbW.value + 6)));
/** rough text width at 11.5px (CJK ≈ 11.5, other ≈ 6.5) */
const textW = (s: string) => [...s].reduce((w, c) => w + (c.codePointAt(0)! > 0x2e80 ? 11.5 : 6.5), 0);
const showLabel = (s: Seg) => s.share * barW.value >= textW(s.name) + 16;

const tintPct = computed(() => (state.dark ? 35 : 28));
function segStyle(s: Seg, usual = false) {
  const hot = hoverIds.value?.includes(s.id) ?? false;
  const base = { flexGrow: s.share, flexBasis: "0px", minWidth: "2px" } as Record<string, string | number>;
  if (s.id === UNCAT) return { ...base, background: "var(--cs-uncat)" };
  const t = hot ? 45 : tintPct.value;
  return {
    ...base,
    background: `color-mix(in oklab, ${s.color} ${usual ? Math.max(t, 45) : t}%, var(--card))`,
    boxShadow: usual ? "none" : `inset 0 -3px 0 ${s.color}`,
  };
}

// ------------------------------------------------------------------ words
function word(r: Row): string {
  if (r.key === UNCAT) return tn("common.nApps", r.apps.length);
  if (!props.norm) return "";
  if (lowData.value) return t(narrow.value ? "detail.usualDur" : "ov.cats.usualNow", { dur: tot(r.u) });
  // a row shown only because the category is usually used: say so plainly, whatever the cut usual value is
  if (r.unused) return t("vs.short.unused");
  return vsShort(r.x, r.u);
}
const nIcons = (r: Row) => (narrow.value ? 2 : W.value < 300 && r.name.length >= 4 ? 2 : 3);
const iconSize = computed(() => (narrow.value ? 14 : 16));
const restColors = (r: Row) => r.ids.map(colorOf);

/** usual categories (≥ 5m on a usual day) that got no time this period and have no row */
const idle = computed(() => (lowData.value ? [] : defsL.value.filter((d) => (cur.value.get(d.id) ?? 0) < M && (usualFull.value.get(d.id) ?? 0) >= 5 * M)));
const footer = computed(() => {
  const T = total.value;
  if (!(T > 0)) return { text: "", bare: "", link: "" };
  const f0 = footer0(T);
  return { ...f0, text: [idleText(), f0.text].filter(Boolean).join(" · "), bare: f0.text };
});
function idleText(): string {
  if (!idle.value.length) return "";
  const names = idle.value.map((d) => d.name).join(t("common.listSep"));
  return props.days ? tn("ov.cats.idle.days", props.days, { names }) : t(props.week ? "ov.cats.idle.week" : "ov.cats.idle.day", { names });
}
function footer0(T: number) {
  const p = ((cur.value.get(UNCAT) ?? 0) / T) * 100;
  if (p <= 0) return { text: t("ov.cats.done"), link: "" };
  if (p < 5) return { text: t("ov.cats.nearlyDone"), link: t("ov.cats.goShort") };
  return { text: cap(t(fracOf(p).k === "pct" ? "ov.cats.left.pct" : "ov.cats.left.word", { f: frac(p) })), link: t("ov.cats.go") };
}
/** the footer words that fit next to the link: all of it, else without the idle lead, else none */
const footText = computed(() => {
  const room = W.value - (footer.value.link ? 70 : 0);
  return [footer.value.text, footer.value.bare].find((t) => textW(t) <= room) ?? "";
});

// ------------------------------------------------------------------ hover + tooltip (§9.4.7)
const hoverKey = ref<number | null>(null);
const hoverIds = computed(() => {
  const k = hoverKey.value;
  if (k == null) return null;
  return rows.value.find((r) => r.key === k)?.ids ?? [k];
});
const dimSeg = (id: number) => hoverIds.value != null && !hoverIds.value.includes(id);
const dimRow = (r: Row) => hoverKey.value != null && hoverKey.value !== r.key;

/** "大约一半多的时间" / "大约 16% 的时间" */
function shareWords(q: number): string {
  const p = q * 100;
  return cap(t(fracOf(p).k === "pct" ? "ov.cats.tip.share.pct" : "ov.cats.tip.share.word", { f: frac(p) }));
}
function rowTip(r: Row): string {
  const T = total.value;
  const head = tipRow(r.key === UNCAT || r.key === REST ? "var(--cs-uncat-dot)" : r.color, r.name, tot(r.x), { strong: true });
  const lines: string[] = [];
  if (r.key === REST) {
    lines.push(tipDivider());
    for (const id of r.ids) lines.push(tipRow(colorOf(id), nameOf(id), tot(cur.value.get(id) ?? 0)));
    return tip(head, ...lines);
  }
  if (r.key !== UNCAT && props.norm) {
    const u = r.u;
    const p = { ref: refWord.value, dur: tot(u) };
    const s = lowData.value ? t("cmp.total", p) : r.unused ? t("ov.cats.tip.unused", p) : t("ov.cats.tip.vs", { ...p, vs: vsLong(r.x, u, props.base) });
    lines.push(`<div style="font-size:11px;line-height:16px;color:var(--popover-foreground);margin-top:2px">${esc(cap(s))}</div>`);
  }
  if (T > 0 && r.x > 0) lines.push(`<div style="font-size:11px;line-height:16px;color:var(--muted-foreground)">${esc(shareWords(r.x / T))}</div>`);
  const top = r.apps.slice(0, 5);
  if (top.length) {
    lines.push(tipDivider());
    for (const a of top) lines.push(memberTip(a));
    const rest = r.apps.slice(5);
    if (rest.length) lines.push(`<div style="font-size:11px;color:var(--muted-foreground)">${esc(tn(rest.some((a) => a.kind === "site" || a.id < 0) ? "cats.otherItems" : "ov.cats.tip.more", rest.length))}</div>`);
  }
  if (r.key === UNCAT) lines.push(`<div style="font-size:11px;color:var(--muted-foreground);margin-top:3px">${esc(t("ov.cats.tip.go"))}</div>`);
  return tip(head, ...lines);
}
function segTip(id: number): string {
  const k = rowOfCat.value.get(id);
  const r = k != null ? rows.value.find((x) => x.key === k) : null;
  if (r && r.key !== REST) return rowTip(r);
  const x = cur.value.get(id) ?? 0;
  const u = usualCut.value.get(id) ?? 0;
  const T = total.value;
  return tip(
    tipRow(colorOf(id), nameOf(id), tot(x), { strong: true }),
    props.norm && u > 0 ? `<div style="font-size:11px;line-height:16px;color:var(--popover-foreground);margin-top:2px">${esc(cap(t("cmp.total", { ref: refWord.value, dur: tot(u) })))}</div>` : "",
    T > 0 ? `<div style="font-size:11px;line-height:16px;color:var(--muted-foreground)">${esc(shareWords(x / T))}</div>` : "",
    ...(appsBy.value.get(id) ?? []).slice(0, 5).flatMap((a, i) => (i === 0 ? [tipDivider(), memberTip(a)] : [memberTip(a)])),
  );
}
function onRowMove(ev: MouseEvent, r: Row) {
  hoverKey.value = r.key;
  showTip(ev, rowTip(r));
}
function onSegMove(ev: MouseEvent, id: number) {
  hoverKey.value = rowOfCat.value.get(id) ?? id;
  showTip(ev, segTip(id));
}
function leave() {
  hoverKey.value = null;
  hideTip();
}
const pathOf = (id: number) => (id > 0 && defBy.value.has(id) ? `/categories/app/${id}` : "/categories");
function openRow(r: Row) {
  hideTip();
  emit("open", r.key === REST || r.key === UNCAT ? "/categories" : pathOf(r.key));
}
function openSeg(id: number) {
  hideTip();
  emit("open", pathOf(id));
}
const ariaOf = (r: Row) => `${r.name} ${tot(r.x)} ${word(r)}`;
</script>

<template>
  <div ref="root" class="cs" :class="{ compact, narrow }">
    <template v-if="W > 8 && H > 8">
      <div v-if="!rows.length && !(total > 0)" class="cs-empty">{{ emptyText }}</div>
      <template v-else>
        <div class="cs-strip" @mouseleave="leave">
          <div class="cs-line">
            <span v-if="!compact" class="cs-lb" :style="{ width: lbW + 'px' }">{{ label }}</span>
            <div class="cs-bar" :style="{ height: barH + 'px' }">
              <div
                v-for="s in mainSegs"
                :key="s.id"
                class="cs-seg"
                :class="{ uc: s.id === 0, dim: dimSeg(s.id) }"
                :style="segStyle(s)"
                @mousemove="onSegMove($event, s.id)"
                @click="openSeg(s.id)"
              >
                <span v-if="showLabel(s)" class="cs-sl">{{ s.name }}</span>
              </div>
              <div v-if="!mainSegs.length" class="cs-seg uc" style="flex: 1" />
            </div>
          </div>
          <div v-if="!compact" class="cs-line u">
            <span class="cs-lb" :style="{ width: lbW + 'px' }">{{ t("detail.usual") }}</span>
            <div class="cs-bar thin">
              <div v-for="s in usualSegs" :key="s.id" class="cs-seg" :class="{ uc: s.id === 0, dim: dimSeg(s.id) }" :style="segStyle(s, true)" />
            </div>
          </div>
        </div>

        <div class="cs-gap" />
        <div class="cs-rows" :class="{ wide: wide && !lowData }" @mouseleave="leave">
          <button
            v-for="r in rows"
            :key="r.key"
            type="button"
            class="cs-row"
            :class="{ unused: r.unused, dim: dimRow(r), hot: hoverKey === r.key }"
            :style="{ height: rowH + 'px' }"
            :aria-label="ariaOf(r)"
            @mousemove="onRowMove($event, r)"
            @focus="hoverKey = r.key"
            @blur="hoverKey = null"
            @click="openRow(r)"
          >
            <i v-if="r.key === 0" class="cs-mk ring" />
            <i v-else-if="r.key === -2" class="cs-mk none" />
            <i v-else class="cs-mk" :style="{ background: r.color }" />
            <span class="cs-n">{{ r.name }}</span>
            <span class="cs-ic" :style="{ '--ic': iconSize + 'px' }">
              <template v-if="r.key === -2">
                <i v-for="(c, i) in restColors(r)" :key="i" class="cs-sq" :style="{ background: c }" />
              </template>
              <template v-else>
                <AppIcon v-for="a in r.apps.slice(0, nIcons(r))" :key="a.kind + a.id" :file="a.iconFile" :name="a.name" :size="iconSize" />
                <span v-if="r.apps.length > nIcons(r)" class="cs-more tnum">+{{ r.apps.length - nIcons(r) }}</span>
              </template>
            </span>
            <span class="cs-t tnum">{{ tot(r.x) }}</span>
            <span v-if="wide && !lowData" class="cs-u tnum">{{ r.key === 0 || !norm ? "" : t("detail.usualDur", { dur: tot(r.u) }) }}</span>
            <span class="cs-w">{{ word(r) }}</span>
          </button>
        </div>

        <div v-if="lowLine" class="cs-low">{{ t("ov.cats.low", { dur: tot(total) }) }}</div>
        <div class="cs-sp" />
        <div v-if="footer.text" class="cs-foot">
          <span v-if="footText" class="cs-ft">{{ footText }}</span>
          <template v-if="footer.link">
            <span v-if="footText" class="cs-dot">·</span>
            <button type="button" class="cs-go" @click="emit('open', '/categories')">{{ footer.link }} ›</button>
          </template>
        </div>
      </template>
    </template>
  </div>
</template>

<style scoped>
.cs {
  --cs-uncat: var(--chart-uncat-soft, color-mix(in oklab, var(--muted-foreground) 22%, var(--card)));
  --cs-uncat-dot: color-mix(in oklab, var(--muted-foreground) 45%, var(--card));
  flex: 1;
  min-height: 0;
  min-width: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.cs-empty {
  flex: 1;
  display: grid;
  place-items: center;
  font-size: 11.5px;
  color: var(--muted-foreground);
}

/* ---------------- strip ---------------- */
.cs-strip {
  flex: none;
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.cs-gap {
  flex: 1 1 0;
  min-height: 12px;
  max-height: 30px;
}
.cs-line {
  display: flex;
  align-items: center;
  gap: 6px;
}
.cs-lb {
  flex: none;
  font-size: 11px;
  line-height: 14px;
  color: var(--muted-foreground);
  white-space: nowrap;
}
.cs-bar {
  flex: 1;
  min-width: 0;
  display: flex;
  gap: 2px;
  border-radius: 6px;
  overflow: hidden;
  transition: height 0.15s;
}
.cs-line.u {
  height: 12px;
}
.cs-line.u .cs-lb {
  line-height: 12px;
}
.cs-bar.thin {
  height: 6px;
  border-radius: 3px;
  gap: 1px;
}
.cs-seg {
  position: relative;
  display: flex;
  align-items: center;
  min-width: 2px;
  overflow: hidden;
  cursor: pointer;
  transition: opacity 0.12s, background-color 0.12s;
}
.cs-seg.dim {
  opacity: 0.5;
}
.cs-sl {
  padding: 0 0 2px 8px;
  font-size: 11.5px;
  line-height: 14px;
  font-weight: 500;
  white-space: nowrap;
  color: var(--foreground);
  pointer-events: none;
}
.cs-seg.uc .cs-sl {
  color: var(--muted-foreground);
  padding-bottom: 0;
}

/* ---------------- rows ---------------- */
.cs-rows {
  flex: none;
  display: grid;
  grid-template-columns: 12px minmax(48px, max-content) minmax(0, 1fr) minmax(52px, max-content) minmax(84px, max-content);
  column-gap: 6px;
  margin: 0 -4px;
}
.cs-rows.wide {
  grid-template-columns: 12px minmax(48px, max-content) minmax(0, 1fr) minmax(52px, max-content) minmax(72px, max-content) minmax(84px, max-content);
}
.narrow .cs-rows {
  grid-template-columns: 12px minmax(36px, max-content) minmax(0, 1fr) minmax(46px, max-content) minmax(58px, max-content);
}
.cs-row {
  all: unset;
  grid-column: 1 / -1;
  display: grid;
  grid-template-columns: subgrid;
  /* `all: unset` drops the inherited subgrid gap; without this the marker sits flush against the name */
  column-gap: 6px;
  align-items: center;
  padding: 0 4px;
  border-radius: 5px;
  cursor: pointer;
  min-width: 0;
  transition: opacity 0.12s, background-color 0.12s;
}
.cs-row.hot {
  background: color-mix(in oklab, var(--muted) 55%, transparent);
}
.cs-row:focus-visible {
  outline: 2px solid var(--ring);
  outline-offset: -2px;
}
.cs-row.dim {
  opacity: 0.5;
}
.cs-row.unused {
  opacity: 0.55;
}
.cs-row.unused.dim {
  opacity: 0.3;
}
.cs-mk {
  /* the first track is 12px: the row's 4px subgrid padding eats into it, the marker sits at its right edge */
  justify-self: end;
  width: 8px;
  height: 8px;
  border-radius: 2px;
  box-sizing: border-box;
}
.cs-mk.ring {
  border-radius: 50%;
  border: 1.5px solid var(--muted-foreground);
}
.cs-mk.none {
  background: transparent;
}
.cs-n {
  font-size: 12px;
  font-weight: 500;
  line-height: 16px;
  color: var(--foreground);
  white-space: nowrap;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}
/* one line of icons: what does not fit wraps below and is hidden, never a half icon */
.cs-ic {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  align-content: flex-start;
  gap: 4px;
  height: var(--ic);
  min-width: 0;
  overflow: hidden;
}
.cs-more {
  flex: none;
  font-size: 10.5px;
  line-height: 14px;
  color: var(--muted-foreground);
}
.cs-sq {
  flex: none;
  width: 6px;
  height: 6px;
  margin-block: calc((var(--ic) - 6px) / 2);
  border-radius: 1.5px;
}
.cs-t {
  justify-self: end;
  font-size: 12px;
  font-weight: 600;
  line-height: 16px;
  color: var(--foreground);
  white-space: nowrap;
  font-variant-numeric: tabular-nums;
}
.cs-u {
  justify-self: end;
  font-size: 11px;
  line-height: 16px;
  color: var(--muted-foreground);
  white-space: nowrap;
  font-variant-numeric: tabular-nums;
}
.cs-w {
  justify-self: end;
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  font-size: 11.5px;
  line-height: 16px;
  color: var(--muted-foreground);
  white-space: nowrap;
}

/* ---------------- tail ---------------- */
.cs-low {
  flex: none;
  margin-top: 6px;
  text-align: center;
  font-size: 11.5px;
  color: var(--muted-foreground);
}
.cs-sp {
  flex: 1 1 0;
  min-height: 0;
  max-height: 30px;
}
.cs-foot {
  flex: none;
  height: 18px;
  display: flex;
  align-items: center;
  gap: 5px;
  font-size: 11.5px;
  line-height: 16px;
  color: var(--muted-foreground);
  white-space: nowrap;
  min-width: 0;
}
.cs-ft {
  min-width: 0;
  overflow: hidden;
}
.cs-go {
  all: unset;
  cursor: pointer;
  color: var(--foreground);
  font-weight: 500;
}
.cs-go:hover {
  text-decoration: underline;
}
</style>
