<script setup lang="ts">
// Icon with a colored letter-avatar fallback when the file is missing. `file` = DB icon path (`AppIcons\x.png`,
// `WebFavicons\y.ico`) or an image URL (http(s) / data: / blob: / absolute path); empty → letter avatar.
// Always drawn bare (13 §9.3.1: no contrast plates, and none baked into the image either). In dark mode
// (lib/charts iconLook): a white background baked into the file (QQ's square, Apple's disc) is cut away; a dark glyph
// on transparency (GitHub, Apple) is lightness-inverted (invert + hue-rotate 180°: shape and hue kept); a dim grey
// glyph (Codex, Windows Terminal) is brightened. An image that loads with no pixels (0-byte favicon) counts as broken.
import { computed, ref, watch } from "vue";
import { iconUrl } from "../lib/api";
import { iconLook } from "../lib/charts";
import { letterHue } from "../lib/iconColor";
import { cornerCss } from "../lib/corners";
import { state } from "../lib/store";

const props = withDefaults(defineProps<{ file?: string; name: string; size?: number; radius?: number; outline?: boolean }>(), {
  size: 32,
});
const broken = ref(false);
const src = computed(() => (props.file && /^(https?:|data:|blob:|\/)/.test(props.file) ? props.file : iconUrl(props.file)));
watch(src, () => (broken.value = false));

const hue = computed(() => letterHue(props.name));
const letter = computed(() => (props.name.trim()[0] ?? "?").toUpperCase());
const r = computed(() => props.radius ?? Math.round(props.size * 0.22));
const circle = computed(() => r.value >= props.size * 0.4);
const box = computed(() => ({ width: props.size + "px", height: props.size + "px", borderRadius: circle.value ? "50%" : cornerCss(r.value, true) }));
const look = computed(() => (state.dark && !broken.value && src.value ? iconLook(src.value) : undefined));
const shown = computed(() => look.value?.cut ?? src.value);
const fx = computed(() => look.value?.fx ?? "");
function onLoad(e: Event) {
  const im = e.target as HTMLImageElement;
  if (!im.naturalWidth || !im.naturalHeight) broken.value = true;
}
</script>

<template>
  <span class="ai" :class="[fx && `fx-${fx}`, { edge: look?.edge, circle }]" :style="box">
    <img v-if="src && !broken" :src="shown" alt="" loading="lazy" decoding="async" @load="onLoad" @error="broken = true" />
    <span v-else class="ai-fallback" :class="{ ol: outline }" :style="{ '--ai-h': hue, fontSize: Math.max(8, Math.round(size * 0.5)) + 'px' }">{{ letter }}</span>
  </span>
</template>

<style scoped>
.ai {
  flex: none;
  display: inline-grid;
  place-items: center;
  overflow: hidden;
  vertical-align: middle;
  box-sizing: border-box;
}
.ai img {
  width: 100%;
  height: 100%;
  object-fit: contain;
}
/* dark mode only (the classes are set only then): dark glyph → flip lightness, keep the hue; dim grey glyph → lift */
html.dark .ai.fx-invert img {
  filter: invert(1) hue-rotate(180deg);
}
/* a black square icon (T3 Code, X) keeps its outline on a dark card: a hairline, not a plate */
html.dark .ai.edge {
  box-shadow: 0 0 0 1px rgb(255 255 255 / 0.16);
}
html.dark .ai.fx-lift img {
  filter: brightness(1.75) contrast(1.1);
}
.ai-fallback {
  width: 100%;
  height: 100%;
  display: grid;
  place-items: center;
  font-weight: 600;
  line-height: 1;
  border-radius: inherit;
  /* letter avatar: a saturated hashed hue with a white letter, readable on any card and in both themes */
  background: oklch(0.6 0.14 var(--ai-h));
  color: #fff;
}
html.dark .ai-fallback {
  background: oklch(0.6 0.13 var(--ai-h));
}
/* outline: a stroked initial (no plate), for lists that mix missing icons with bare ones */
.ai-fallback.ol,
html.dark .ai-fallback.ol {
  background: none;
  box-shadow: inset 0 0 0 1px var(--muted-foreground);
  color: var(--muted-foreground);
  font-weight: 500;
}
</style>
