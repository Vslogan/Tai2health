<script setup lang="ts">
// Card shell of the site detail page (round-2 mock vA geometry): header 44 px (13/600 title — may carry a hero number
// and a chip — plus one 11 px muted legend line, optional right block), a self-measuring body (ResizeObserver → `w`/`h`
// slot props, the chart draws to exactly that box), footer 24 px with one plain line (v-html: may hold <b>).
// The unscoped block below styles the SVG text classes the cards share (ax, nm, ph, val, inl, pk, rv, halo…).
import { onBeforeUnmount, ref } from "vue";
import { hideTip } from "../../lib/charts";
import { useSize } from "../overview/useSize";
import { plain } from "./draw";

defineProps<{ title?: string; desc?: string; foot?: string; busy?: boolean; area?: string; compact?: boolean }>();
const body = ref<HTMLElement>();
const { w, h } = useSize(body);
onBeforeUnmount(hideTip);
</script>

<template>
  <section class="dc" :class="{ compact }" :style="area ? { gridArea: area } : undefined">
    <header class="dc-h">
      <div class="dc-t">
        <h3><slot name="title"><span>{{ title }}</span></slot></h3>
        <p v-if="desc" class="dc-d" :title="desc">{{ desc }}</p>
      </div>
      <div v-if="$slots.right" class="dc-r"><slot name="right" /></div>
    </header>
    <div ref="body" class="dc-b" :class="{ busy }" @mouseleave="hideTip">
      <slot v-if="w > 0 && h > 0" :w="w" :h="h" />
    </div>
    <footer class="dc-f">
      <slot name="foot"><span class="dc-fl" :title="plain(foot)" v-html="foot" /></slot>
    </footer>
  </section>
</template>

<style scoped>
.dc {
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  position: relative;
  background: var(--card);
  color: var(--card-foreground, var(--foreground));
  border: 1px solid var(--card-border);
  border-radius: 8px;
  box-shadow: var(--shadow-card);
}
.dc-h {
  flex: none;
  height: 44px;
  display: flex;
  align-items: flex-start;
  gap: 10px;
  padding: 10px 12px 0;
  box-sizing: border-box;
  min-width: 0;
}
.compact .dc-h {
  height: 40px;
  padding-top: 9px;
}
.dc-t {
  flex: 1;
  min-width: 0;
}
h3 {
  margin: 0;
  font-size: 13px;
  font-weight: 600;
  line-height: 17px;
  white-space: nowrap;
  display: flex;
  align-items: center;
  gap: 7px;
  min-width: 0;
  /* what has no room (the chip first) wraps below and is hidden */
  flex-wrap: wrap;
  max-height: 19px;
  overflow: hidden;
}
h3 > span,
:slotted(span:not(.hero, .chip)) {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}
.dc-d {
  margin: 2px 0 0;
  font-size: 11px;
  line-height: 14px;
  color: var(--muted-foreground);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.dc-r {
  flex: none;
  display: flex;
  align-items: flex-start;
  gap: 6px;
}
.dc-b {
  flex: 1;
  min-height: 0;
  min-width: 0;
  margin: 0 12px;
  position: relative;
  transition: opacity 160ms;
}
.dc-b.busy {
  opacity: 0.55;
}
.dc-f {
  flex: none;
  height: 24px;
  padding: 0 12px;
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 11.5px;
  color: var(--muted-foreground);
  white-space: nowrap;
  overflow: hidden;
}
.compact .dc-f {
  height: 22px;
}
.dc-fl {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}
.dc-f :deep(b) {
  color: var(--foreground);
  font-weight: 600;
}
html:lang(zh) .dc-f :deep(b) {
  margin: 0 3px;
}
</style>

<style>
/* shared SVG text / line classes of the site detail charts (mock vA css); scoped under .sdp so they never leak into the app detail cards (same .dc class) */
.sdp .dc svg {
  display: block;
  overflow: visible;
}
.sdp .dc svg text {
  font-family: var(--font);
}
.sdp .dc text.ax { font-size: 10px; fill: var(--subtle-foreground); }
.sdp .dc text.ax.b { fill: var(--muted-foreground); font-weight: 600; }
.sdp .dc text.nm { font-size: 11.5px; fill: var(--foreground); }
.sdp .dc text.nm.b { font-weight: 600; }
.sdp .dc text.ph { font-size: 10px; fill: var(--muted-foreground); }
.sdp .dc text.val { font-size: 10.5px; fill: var(--foreground); font-weight: 600; font-variant-numeric: tabular-nums; }
.sdp .dc text.inl { font-size: 10.5px; fill: var(--foreground); font-weight: 600; pointer-events: none; }
.sdp .dc text.inl.dk { fill: #fff; }
.sdp .dc text.rv { font-size: 11px; font-variant-numeric: tabular-nums; }
.sdp .dc text.rv .b { fill: var(--foreground); font-weight: 600; }
.sdp .dc text.rv .m { fill: var(--muted-foreground); font-size: 10.5px; }
.sdp .dc text.pk { font-size: 10.5px; fill: var(--muted-foreground); }
.sdp .dc text.pk.b { fill: var(--foreground); font-weight: 600; }
.sdp .dc .halo { paint-order: stroke; stroke: var(--card); stroke-width: 3px; stroke-linejoin: round; }
.sdp .dc .hgrid { stroke: var(--border-soft); stroke-width: 1; }
.sdp .dc .axl { stroke: var(--border); stroke-width: 1; }
.sdp .dc .vgrid { stroke: var(--border); stroke-width: 1; }
.sdp .dc .vgrid2 { stroke: var(--border-soft); stroke-width: 1; }
.sdp .dc .track { stroke: var(--border-soft); stroke-width: 1; }
.sdp .dc .divl { stroke: var(--border); stroke-width: 1; stroke-dasharray: 2 3; }
.sdp .dc .wkend { fill: var(--sd-zone); }
.sdp .dc .hit { fill: transparent; cursor: default; }
.sdp .dc .hit.click { cursor: pointer; }
.sdp .dc .hit:hover { fill: var(--hover); }
.sdp .dc .hero { font-size: 18px; font-weight: 700; letter-spacing: -0.2px; font-variant-numeric: tabular-nums; }
.sdp .dc .chip {
  font-size: 11px;
  font-weight: 500;
  height: 19px;
  padding: 0 7px;
  border-radius: 5px;
  background: var(--muted);
  color: var(--muted-foreground);
  display: inline-flex;
  align-items: center;
}
.sdp .dc .chip.up { color: var(--sd-up); }
.sdp .dc .rk { text-align: right; font-size: 11px; line-height: 15px; white-space: nowrap; color: var(--muted-foreground); }
.sdp .dc .rk b { color: var(--foreground); font-weight: 600; font-size: 12px; }
.sdp .dc .dc-empty {
  position: absolute;
  inset: 0;
  display: grid;
  place-items: center;
  font-size: 12px;
  color: var(--subtle-foreground);
}
</style>
