<script setup lang="ts">
// Detail-page chart card (vA mock `card()`): 44 px header (13/600 title line that may carry a hero number + chip, one
// 11 px muted legend line, optional right tools), a body measured with ResizeObserver (slot props w / h), and a 24 px
// footer with one plain sentence. No own scroll; the global chart tooltip is hidden when the card goes away.
import { computed, onBeforeUnmount, ref } from "vue";
import { hideTip } from "../../lib/charts";
import { useSize } from "../overview/useSize";
import { narrow, type FootPart } from "./geo";

const props = defineProps<{
  desc?: string;
  /** Footer sentence; `{ b }` parts are bold. */
  foot?: FootPart[];
  busy?: boolean;
}>();
const body = ref<HTMLElement>();
const { w, h } = useSize(body);
const ready = computed(() => w.value > 0 && h.value > 0);
const footText = computed(() => (props.foot ?? []).map((p) => (typeof p === "string" ? p : p.b)).join(""));
onBeforeUnmount(hideTip);
</script>

<template>
  <section class="dc" :class="{ nar: narrow }">
    <header class="dc-h">
      <div class="dc-t">
        <h3><slot name="title" /></h3>
        <p v-if="desc" class="dc-d" :title="desc">{{ desc }}</p>
      </div>
      <div v-if="$slots.tools" class="dc-r"><slot name="tools" /></div>
    </header>
    <div ref="body" class="dc-b" :class="{ busy }">
      <slot v-if="ready" :w="w" :h="h" />
    </div>
    <footer class="dc-f" :title="footText">
      <span class="fl"><template v-for="(p, i) in foot ?? []" :key="i"><b v-if="typeof p !== 'string'">{{ p.b }}</b><template v-else>{{ p }}</template></template></span>
      <slot name="footRight" />
    </footer>
  </section>
</template>

<style scoped>
.dc {
  height: 100%;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  position: relative;
  background: var(--card);
  color: var(--card-foreground);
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
}
.nar .dc-h {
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
  margin: 0 12px;
  position: relative;
  transition: opacity var(--dur-2, 160ms);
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
.nar .dc-f {
  height: 22px;
}
.fl {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}
.fl b {
  color: var(--foreground);
  font-weight: 600;
}
html:lang(zh) .fl b {
  margin: 0 3px;
}
/* title parts shared by every card */
:slotted(.hero) {
  font-size: 18px;
  font-weight: 700;
  letter-spacing: -0.2px;
  font-variant-numeric: tabular-nums;
}
.nar :slotted(.hero) {
  font-size: 17px;
}
:slotted(.chip) {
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
:slotted(.chip.up) {
  color: var(--primary-text);
}
</style>
