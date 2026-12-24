<script setup lang="ts">
// Colour skin picker (#434) for 设置 › 外观 › 配色: cards drawn in each option's own preview swatches (not live global
// vars), Tai default first, light or dark variants per `dark`. v-model = family id or "" (default).
import { computed, ref } from "vue";
import type { CSSProperties } from "vue";
import { t } from "../../i18n";
import { DEFAULT_SKIN_PREVIEW, SKIN_VARIANTS, type SkinPreview } from "../../lib/skins";
import { useIndicator } from "../ui/useIndicator";

const props = defineProps<{ dark: boolean }>();
const model = defineModel<string>({ required: true });

/** mini hourly bars (relative heights) for the hero tile */
const BARS = [0.25, 0.4, 0.3, 0.7, 1, 0.8, 0.55, 0.9, 0.45];
/** mini 24h strip for the 时段 tile */
const HOURS = [0.2, 0.5, 0.9, 0.6, 0.4, 0.7, 0.3];
/** stacked web/category split for the web tile: width fraction + swatch */
const SPLIT = [
  { w: 0.38, color: "var(--m-c3)" },
  { w: 0.24, color: "var(--m-c2)" },
  { w: 0.16, color: "var(--m-primary)" },
];

const options = computed(() => {
  const d = props.dark;
  const def = {
    value: "",
    familyName: t("set.colorScheme.default"),
    variantName: t(d ? "theme.dark" : "theme.light"),
    fullName: t("set.colorScheme.default"),
    preview: DEFAULT_SKIN_PREVIEW[d ? "dark" : "light"],
  };
  const rest = SKIN_VARIANTS.filter((s) => s.dark === d).map((s) => ({
    value: s.family as string,
    familyName: s.familyName,
    variantName: s.variantName,
    fullName: s.fullName,
    preview: s.preview,
  }));
  return [def, ...rest];
});

// Must sit on `.opt` itself: custom properties only inherit downwards, and `.opt`'s own background reads --m-bg.
function thumbVars(p: SkinPreview): CSSProperties {
  return {
    "--m-bg": p.bg,
    "--m-tile": p.card,
    "--m-line": p.line,
    "--m-fg": p.fg,
    "--m-primary": p.primary,
    "--m-c2": p.c2,
    "--m-c3": p.c3,
  } as CSSProperties;
}

// Shared sliding indicator (TopBar / Segmented / Tabs), vertical for the 3x2 grid.
const track = ref<HTMLElement>();
const { style: indStyle, ready } = useIndicator(track, () => [model.value, props.dark], { vertical: true });

const selectedPreview = computed<SkinPreview>(
  () => options.value.find((o) => o.value === model.value)?.preview ?? DEFAULT_SKIN_PREVIEW[props.dark ? "dark" : "light"],
);

// Accent ring shares the pill's rect but has no transform transition, so it never travels with the pill.
const hasActive = computed(() => indStyle.value.opacity === 1);
const ringStyle = computed<CSSProperties>(() => ({
  width: indStyle.value.width,
  height: indStyle.value.height,
  transform: indStyle.value.transform,
}));

function onKey(e: KeyboardEvent) {
  if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
  e.preventDefault();
  const opts = options.value;
  const i = Math.max(0, opts.findIndex((o) => o.value === model.value));
  const next = e.key === "ArrowRight" ? (i + 1) % opts.length : (i - 1 + opts.length) % opts.length;
  model.value = opts[next].value;
}
</script>

<template>
  <div ref="track" class="sp" role="radiogroup" tabindex="0" :aria-label="t('set.colorScheme')" @keydown="onKey">
    <span class="ind" :class="{ ready }" :style="[indStyle, thumbVars(selectedPreview)]" />
    <Transition name="ring">
      <span v-if="hasActive" :key="model" class="ring" :style="ringStyle" />
    </Transition>
    <button
      v-for="o in options"
      :key="o.value"
      type="button"
      tabindex="-1"
      class="opt"
      role="radio"
      :data-active="model === o.value ? 'true' : undefined"
      :aria-checked="model === o.value"
      :title="o.fullName"
      :style="thumbVars(o.preview)"
      @click="model = o.value"
    >
      <span class="thumb">
        <span class="mini">
          <span class="tl hero">
            <span class="num" />
            <span class="bars">
              <i v-for="(b, i) in BARS" :key="i" :style="{ height: b * 100 + '%' }" />
            </span>
          </span>
          <span class="tl hours">
            <i v-for="(h, i) in HOURS" :key="i" :style="{ height: h * 100 + '%' }" />
          </span>
          <span class="tl web">
            <i v-for="(s, i) in SPLIT" :key="i" :style="{ width: s.w * 100 + '%', background: s.color }" />
          </span>
        </span>
      </span>
      <span class="lb">{{ o.familyName }}</span>
      <span class="sub">{{ o.variantName }}</span>
    </button>
  </div>
</template>

<style scoped>
.sp {
  position: relative;
  isolation: isolate;
  display: grid;
  grid-template-columns: repeat(3, 76px);
  justify-content: end;
  gap: var(--s-6);
}
/* Selection pill: selected palette's primary tint + hairline + shared pill shadow; colour props transition too. */
.ind {
  position: absolute;
  left: 0;
  top: 0;
  z-index: 0;
  border: 1px solid color-mix(in oklab, var(--m-primary) 45%, transparent);
  border-radius: var(--radius-tile);
  box-shadow: var(--shadow-pill);
  background: color-mix(in oklab, var(--m-primary) 26%, transparent);
  pointer-events: none;
}
.ind.ready {
  transition: transform var(--dur-3) var(--ease-spring), width var(--dur-3) var(--ease-spring),
    height var(--dur-3) var(--ease-spring), background-color var(--dur-3) var(--ease-spring),
    border-color var(--dur-3) var(--ease-spring), box-shadow var(--dur-3) var(--ease-spring), opacity var(--dur-2);
}
/* No transform transition: old position fades out, new fades in after the pill lands (--dur-3 delay). */
.ring {
  position: absolute;
  left: 0;
  top: 0;
  z-index: 2;
  border: 1px solid var(--primary);
  border-radius: var(--radius-tile);
  pointer-events: none;
}
.ring-enter-active {
  transition: opacity var(--dur-2) var(--ease-out) var(--dur-3);
}
.ring-leave-active {
  transition: opacity var(--dur-1) var(--ease-out);
}
.ring-enter-from,
.ring-leave-to {
  opacity: 0;
}
.opt {
  display: flex;
  flex-direction: column;
  align-items: center;
  min-width: 0;
  padding: 3px;
  border: 1px solid var(--border);
  border-radius: var(--radius-tile);
  background: color-mix(in oklab, var(--m-bg) 20%, transparent);
  cursor: pointer;
  transition: background-color var(--dur-1), border-color var(--dur-1);
}
/* card content rides above the indicator; the card's own background stays below it */
.opt > * {
  position: relative;
  z-index: 1;
}
.thumb {
  position: relative;
  display: block;
  width: 100%;
  height: 32px;
  overflow: hidden;
  border-radius: var(--radius-sm);
  border: 1px solid color-mix(in oklab, var(--m-line) 65%, transparent);
  background: var(--m-bg);
}
.mini {
  position: absolute;
  inset: var(--s-2);
  display: grid;
  grid-template-columns: 1.65fr 1fr;
  grid-template-rows: 1fr 1fr;
  gap: var(--s-2);
}
.tl {
  position: relative;
  overflow: hidden;
  border-radius: var(--radius-sm);
  background: var(--m-tile);
  box-shadow: inset 0 0 0 var(--dpx, 1px) var(--m-line); /* 1 real pixel */
}
.hero {
  grid-row: span 2;
  display: flex;
  flex-direction: column;
  gap: var(--s-2);
  padding: var(--s-2);
}
.num {
  width: var(--s-16);
  height: var(--s-2);
  border-radius: var(--radius-sm);
  background: var(--m-fg);
  opacity: 0.8;
}
.bars {
  flex: 1;
  display: flex;
  align-items: flex-end;
  gap: var(--s-2);
}
.bars i {
  flex: 1;
  border-radius: var(--radius-sm) var(--radius-sm) 0 0;
  background: var(--m-primary);
}
.hours {
  display: flex;
  align-items: flex-end;
  gap: var(--dpx, 1px);
  padding: var(--s-2);
}
.hours i {
  flex: 1;
  border-radius: var(--radius-sm) var(--radius-sm) 0 0;
  background: var(--m-c2);
}
.web {
  display: flex;
  align-items: center;
  gap: var(--dpx, 1px);
  padding: 0 var(--s-2);
}
.web i {
  height: var(--s-4);
  border-radius: var(--radius-sm);
}
.lb {
  margin-top: var(--s-2);
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  font-size: var(--fs-xs);
  font-weight: var(--fw-medium);
  line-height: var(--lh-tight);
  white-space: nowrap;
  color: var(--muted-foreground);
  transition: color var(--dur-1);
}
.sub {
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  font-size: var(--fs-tick);
  line-height: var(--lh-tight);
  white-space: nowrap;
  color: var(--subtle-foreground);
}
.opt:not([data-active="true"]):hover {
  background: color-mix(in oklab, var(--m-bg) 30%, transparent);
  border-color: color-mix(in oklab, var(--border) 70%, var(--muted-foreground));
}
.opt[data-active="true"] .lb {
  color: var(--foreground);
  font-weight: var(--fw-semibold);
}
</style>
