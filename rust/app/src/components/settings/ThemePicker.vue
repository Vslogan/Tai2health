<script setup lang="ts">
// Appearance picker in the macOS style: three thumbnails (浅色 / 深色 / 跟随系统), each a tiny window showing a
// miniature shadcn bento (11-shadcn-bento): zinc chrome (white / zinc-950) with data drawn in the LIVE random palette
// (--primary / --chart-* / --web), so the thumbnails re-theme on every roll. v-model = General.Theme (0 / 1 / 2).
import { t } from "../../i18n";
import { themeName } from "./names";

const model = defineModel<number>({ required: true });
/** mini hourly bars (relative heights) for the hero tile */
const BARS = [0.25, 0.4, 0.3, 0.7, 1, 0.8, 0.55, 0.9, 0.45];
/** mini 24h strip for the 时段 tile */
const HOURS = [0.2, 0.5, 0.9, 0.6, 0.4, 0.7, 0.3];
/** stacked web/category split for the web tile (fractions of the track) */
const SPLIT = [0.38, 0.24, 0.16];
</script>

<template>
  <div class="tp" role="radiogroup" :aria-label="t('set.theme')">
    <button
      v-for="v in [0, 1, 2]"
      :key="v"
      type="button"
      class="opt"
      :class="{ on: model === v }"
      role="radio"
      :aria-checked="model === v"
      @click="model = v"
    >
      <span class="thumb" :class="`t${v}`">
        <span v-for="half in v === 2 ? ['l', 'd'] : [v === 1 ? 'd' : 'l']" :key="half" class="pane" :class="half">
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
              <i v-for="(w, i) in SPLIT" :key="i" :style="{ width: w * 100 + '%', background: `var(--chart-${i + 2})` }" />
            </span>
          </span>
        </span>
      </span>
      <span class="lb">{{ themeName(v) }}</span>
    </button>
  </div>
</template>

<style scoped>
.tp {
  display: flex;
  gap: 10px;
}
.opt {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 4px;
  padding: 0;
  border: 0;
  background: none;
  cursor: pointer;
}
.thumb {
  position: relative;
  display: flex;
  width: 76px;
  height: 46px;
  overflow: hidden;
  border-radius: 6px;
  border: 1px solid var(--border);
  outline: 2px solid transparent;
  outline-offset: 1px;
  transition: outline-color var(--dur-2);
}
.opt:hover .thumb {
  outline-color: var(--border);
}
.opt.on .thumb {
  outline-color: var(--foreground);
}
.pane {
  position: relative;
  flex: 1;
  min-width: 0;
  overflow: hidden;
}
/* the auto thumbnail shows one bento split across both halves */
.t2 .pane {
  flex: none;
  width: 50%;
}
.t2 .pane.d .mini {
  left: -32px;
}
/* neutral zinc chrome (fixed per thumbnail); data colours come from the live palette vars */
.pane.l {
  --m-bg: #fafafa;
  --m-tile: #ffffff;
  --m-line: #e4e4e7;
  --m-fg: #09090b;
  --m-track: #f4f4f5;
  background: var(--m-bg);
}
.pane.d {
  --m-bg: #09090b;
  --m-tile: #09090b;
  --m-line: #27272a;
  --m-fg: #fafafa;
  --m-track: #27272a;
  background: var(--m-bg);
}
.mini {
  position: absolute;
  left: 5px;
  top: 5px;
  width: 66px;
  height: 36px;
  display: grid;
  grid-template-columns: 40px 1fr;
  grid-template-rows: 1fr 1fr;
  gap: 3px;
}
.tl {
  position: relative;
  overflow: hidden;
  border-radius: 2px;
  background: var(--m-tile);
  outline: 0.5px solid var(--m-line);
  outline-offset: -0.5px;
}
.hero {
  grid-row: span 2;
  display: flex;
  flex-direction: column;
  gap: 3px;
  padding: 4px;
}
.num {
  width: 14px;
  height: 3px;
  border-radius: 1px;
  background: var(--m-fg);
  opacity: 0.8;
}
.bars {
  flex: 1;
  display: flex;
  align-items: flex-end;
  gap: 1.5px;
}
.bars i {
  flex: 1;
  border-radius: 1px 1px 0 0;
  background: var(--primary);
  transition: background-color 200ms;
}
.hours {
  display: flex;
  align-items: flex-end;
  gap: 1px;
  padding: 3px;
}
.hours i {
  flex: 1;
  border-radius: 1px 1px 0 0;
  background: var(--chart-2);
  transition: background-color 200ms;
}
.web {
  display: flex;
  align-items: center;
  gap: 0.5px;
  padding: 0 3px;
}
.web i {
  height: 4px;
  border-radius: 1px;
  transition: background-color 200ms;
}
.lb {
  font-size: 12px;
  color: var(--muted-foreground);
}
.opt.on .lb {
  color: var(--foreground);
  font-weight: var(--fw-semibold);
}
</style>
