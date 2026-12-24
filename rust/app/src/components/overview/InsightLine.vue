<script setup lang="ts">
// One 洞察 row (design/13 §9.2 + §9.5): [14px icon | glyph] [one plain sentence, ONE bold number, app names weight 500]
// [small muted tag: what "平时" was] [optional micro visual: pair · spark14 · dots · when24].
// The sentence never wraps. The block decides per row what gives way first (short tag → no visual → short sentence),
// so nothing is cut. Visuals use the subject's icon colour (`useIconColor`); day-level rows use --chart-1; "usual" is
// muted. No green / red anywhere: more or less screen time is neither good nor bad. Hover = --muted 55% + a tooltip
// (the full sentence, then what "平时" means in words); click opens /app/:id or /site/:id.
import { computed, toRef } from "vue";
import AppIcon from "../AppIcon.vue";
import Icon from "../Icon.vue";
import { useIconColor } from "../../lib/iconColor";
import { hideTip, showTip, tip, tipTitle, tipSub } from "../../lib/charts";
import { corner } from "../../lib/corners";
import type { Glyph, Insight, Subject } from "./insights";

const props = defineProps<{
  line: Insight;
  /** colour when the icon has no colour of its own */
  fallback: string;
  /** use the short sentence / the short tag (chosen by the block so nothing is cut) */
  shortH?: boolean;
  shortC?: boolean;
  /** drop the micro visual on this row (only when the sentence would not fit otherwise) */
  noViz?: boolean;
  /** visual slot size */
  vw: number;
  vh: number;
  /** row height (px) */
  h: number;
}>();
const emit = defineEmits<{ open: [to: string] }>();

const GLYPH: Record<Glyph, string> = { sigma: "", timer: "timer", sunrise: "", moon: "moon", layers: "layers", trophy: "trophy", calendar: "calendar" };
/** lucide glyphs the shared Icon set does not have */
const OWN: Partial<Record<Glyph, string>> = {
  sigma: "M18 7V5a1 1 0 0 0-1-1H6.5a.5.5 0 0 0-.4.8l4.5 6a2 2 0 0 1 0 2.4l-4.5 6a.5.5 0 0 0 .4.8H17a1 1 0 0 0 1-1v-2",
  sunrise: "M12 2v8M4.93 10.93l1.41 1.41M2 18h2M20 18h2M19.07 10.93l-1.41 1.41M22 22H2M8 6l4-4 4 4M16 18a4 4 0 0 0-8 0",
};
const markSubject = computed<Subject | null>(() => (typeof props.line.mark === "string" ? null : props.line.mark));
const glyph = computed(() => (typeof props.line.mark === "string" ? GLYPH[props.line.mark] || null : null));
const ownGlyph = computed(() => (typeof props.line.mark === "string" ? OWN[props.line.mark] ?? null : null));
const iconFile = computed(() => markSubject.value?.icon ?? null);
const isItem = computed(() => markSubject.value?.kind === "app" || markSubject.value?.kind === "site");
const color = useIconColor(iconFile, toRef(props, "fallback"));
const vizColor = computed(() => (isItem.value ? color.value : "var(--chart-1)"));

const headline = computed(() => (props.shortH && props.line.short?.headline) || props.line.headline);
const context = computed(() => (props.shortC && props.line.short?.context != null ? props.line.short.context : props.line.context));
/** `**x**` = the bold number, `[[name]]` = an app / site name */
const parts = computed(() =>
  headline.value.split(/(\*\*.+?\*\*|\[\[.+?\]\])/g).filter(Boolean).map((t) =>
    t.startsWith("**") ? { t: t.slice(2, -2), c: "num" } : t.startsWith("[[") ? { t: t.slice(2, -2), c: "nm" } : { t, c: "" },
  ),
);

function onEnter(e: MouseEvent) {
  const [first, ...rest] = props.line.tip;
  showTip(e, tip(tipTitle(first ?? headline.value.replace(/\*\*|\[\[|\]\]/g, "")), ...rest.map((t) => tipSub(t))));
}

// ------------------------------------------------------------------ micro visual geometry
const f1 = (n: number) => Math.round(n * 10) / 10;
const viz = computed(() => {
  const v = props.line.visual;
  if (!v || props.noViz) return null;
  const w = props.vw;
  const h = props.vh;
  switch (v.kind) {
    case "pair": {
      const top = Math.max(1, v.now, v.usual);
      const bw = (s: number) => Math.max(s > 0 ? 2 : 0, f1((s / top) * w));
      const bh = h >= 14 ? 4 : 3;
      const y0 = f1(h / 2 - bh - 1.5);
      return { kind: v.kind, now: bw(v.now), usual: Math.max(1, bw(v.usual)), bh, y0, y1: f1(h / 2 + 1.5), live: !!v.live };
    }
    case "spark14": {
      const vals = v.values;
      const m = Math.max(1, ...vals.map((x) => x ?? 0));
      const n = vals.length;
      const px = (i: number) => f1((i / Math.max(1, n - 1)) * (w - 4) + 2);
      const py = (val: number) => f1(h - 2 - (val / m) * (h - 4));
      let d = "";
      let seg: [number, number][] = [];
      /** faint dashed bridges over days the computer was off, so the line never looks broken */
      let gap = "";
      let prev: [number, number] | null = null;
      let broke = false;
      const flush = () => {
        if (seg.length) d += seg.map((p, i) => `${i ? "L" : "M"}${p[0]},${p[1]}`).join("");
        seg = [];
      };
      vals.forEach((val, i) => {
        if (val == null) {
          if (seg.length) broke = true;
          flush();
          return;
        }
        const p: [number, number] = [px(i), py(val)];
        if (broke && prev) gap += `M${prev[0]},${prev[1]}L${p[0]},${p[1]}`;
        broke = false;
        seg.push(p);
        prev = p;
      });
      flush();
      const li = n - 1;
      const last = vals[li] != null ? ([px(li), py(vals[li]!)] as const) : null;
      return { kind: v.kind, d, gap, last };
    }
    case "dots": {
      const n = v.cells.length;
      const pitch = Math.min(w / Math.max(1, n), 7);
      const x0 = w - pitch * n;
      return { kind: v.kind, dots: v.cells.map((c, i) => ({ cx: f1(x0 + pitch * (i + 0.5)), c })), r: Math.max(1.2, Math.min(2, pitch / 2 - 0.5)) };
    }
    case "when24": {
      const pitch = w / 24;
      const cw = Math.max(1, f1(pitch - 0.7));
      const ch = h >= 14 ? 8 : 7;
      return {
        kind: v.kind,
        ch,
        y: f1((h - ch) / 2),
        cells: v.hours.map((s, i) => {
          const hi = i >= v.span[0] && i < v.span[1] && s >= 60;
          return { x: f1(i * pitch), w: cw, hi, used: s >= 120, o: hi ? 0.45 + 0.55 * Math.min(1, s / 3600) : 1 };
        }),
      };
    }
  }
  return null;
});
</script>

<template>
  <div
    class="ir"
    :class="{ go: !!line.to }"
    :style="{ height: h + 'px' }"
    @click="line.to && emit('open', line.to)"
    @mouseenter="onEnter"
    @mousemove="onEnter"
    @mouseleave="hideTip"
  >
    <span class="mk">
      <AppIcon v-if="isItem" :file="iconFile || undefined" :name="markSubject?.name || '?'" :size="14" :radius="markSubject?.kind === 'site' ? 7 : 3" />
      <i v-else-if="markSubject?.kind === 'cat'" class="dot" :style="{ background: fallback }" />
      <Icon v-else-if="glyph" :name="glyph" :size="14" class="gi" />
      <svg v-else-if="ownGlyph" class="gi" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path :d="ownGlyph" /></svg>
    </span>
    <span class="hl"><template v-for="(p, i) in parts" :key="i"><b v-if="p.c === 'num'" class="num tnum">{{ p.t }}</b><span v-else-if="p.c === 'nm'" class="nm">{{ p.t }}</span><template v-else>{{ p.t }}</template></template></span>
    <span class="cx tnum">{{ context }}</span>
    <span v-if="!noViz" class="vs" :style="{ width: vw + 'px' }">
      <svg v-if="viz" class="vz" :width="vw" :height="vh" :viewBox="`0 0 ${vw} ${vh}`" aria-hidden="true">
        <template v-if="viz.kind === 'pair'">
          <rect x="0" :y="viz.y0" :width="viz.now" :height="viz.bh" :rx="corner(1.5)" :fill="vizColor" />
          <rect v-if="viz.live && viz.now > 4" :x="viz.now - 4" :y="viz.y0" width="4" :height="viz.bh" class="live" />
          <rect x="0" :y="viz.y1" :width="viz.usual" :height="viz.bh" :rx="corner(1.5)" class="usual" />
        </template>
        <template v-else-if="viz.kind === 'spark14'">
          <path v-if="viz.gap" :d="viz.gap" fill="none" :stroke="vizColor" stroke-width="1" stroke-dasharray="1.5 2" stroke-opacity="0.45" />
          <path :d="viz.d" fill="none" :stroke="vizColor" stroke-width="1.25" stroke-linejoin="round" stroke-linecap="round" />
          <circle v-if="viz.last" :cx="viz.last[0]" :cy="viz.last[1]" r="2" :fill="vizColor" />
        </template>
        <template v-else-if="viz.kind === 'dots'">
          <template v-for="(p, i) in viz.dots" :key="i">
            <circle v-if="p.c === 'on'" :cx="p.cx" :cy="vh / 2" :r="viz.r" :fill="vizColor" />
            <circle v-else-if="p.c === 'off'" :cx="p.cx" :cy="vh / 2" :r="viz.r - 0.4" fill="none" class="hollow" />
            <rect v-else :x="p.cx - 1.5" :y="vh / 2 - 0.5" width="3" height="1" class="dash" />
          </template>
        </template>
        <template v-else-if="viz.kind === 'when24'">
          <rect
            v-for="(c, i) in viz.cells"
            :key="i"
            :x="c.x"
            :y="viz.y"
            :width="c.w"
            :height="viz.ch"
            rx="0.6"
            :fill="c.hi ? vizColor : undefined"
            :fill-opacity="c.hi ? c.o : undefined"
            :class="c.hi ? undefined : c.used ? 'used' : 'off'"
          />
        </template>
      </svg>
    </span>
  </div>
</template>

<style scoped>
.ir {
  display: flex;
  align-items: center;
  gap: 7px;
  min-width: 0;
  margin: 0 -6px;
  padding: 0 6px;
  border-radius: 5px;
  font-size: 12px;
  line-height: 16px;
  color: var(--foreground);
}
.ir.go {
  cursor: pointer;
}
.ir:hover {
  background: color-mix(in oklab, var(--muted) 55%, transparent);
}
.mk {
  flex: none;
  width: 14px;
  height: 14px;
  display: grid;
  place-items: center;
}
.gi {
  color: var(--muted-foreground);
}
.dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
}
.hl {
  flex: 1 1 auto;
  min-width: 0;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.nm {
  font-weight: 500;
}
.num {
  font-weight: 600;
}
.cx {
  flex: none;
  max-width: 45%;
  font-size: 11px;
  color: var(--muted-foreground);
  text-align: right;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.cx:empty {
  display: none;
}
.tnum {
  font-variant-numeric: tabular-nums;
}
.vs {
  flex: none;
  display: flex;
  justify-content: flex-end;
}
.vz {
  display: block;
  overflow: visible;
}
.usual {
  fill: color-mix(in oklab, var(--muted-foreground) 40%, transparent);
}
.live {
  fill: var(--card);
  opacity: 0.45;
}
.off {
  fill: color-mix(in oklab, var(--muted) 80%, transparent);
}
.used {
  fill: color-mix(in oklab, var(--muted-foreground) 30%, transparent);
}
.hollow {
  stroke: color-mix(in oklab, var(--muted-foreground) 55%, transparent);
  stroke-width: 0.8;
}
.dash {
  fill: color-mix(in oklab, var(--muted-foreground) 45%, transparent);
}
</style>
