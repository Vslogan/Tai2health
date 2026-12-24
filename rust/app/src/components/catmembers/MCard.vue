<script setup lang="ts">
// Card chrome of the members page lists (same frame as appdetail/DCard: 1px card border, radius 8, 44 px header with a
// 13/600 title + 11 px muted line, right tools, 24 px footer) but the body is a plain flex column the list fills, and
// the footer is a slot (it turns into a selection bar). `drop` highlights the card as a drag target.
import { narrow } from "../appdetail/geo";

defineProps<{ desc?: string; drop?: boolean; footBar?: boolean }>();
</script>

<template>
  <section class="mc" :class="{ nar: narrow, drop }">
    <header class="mc-h">
      <div class="mc-t">
        <h3><slot name="title" /></h3>
        <p v-if="desc" class="mc-d" :title="desc">{{ desc }}</p>
      </div>
      <div v-if="$slots.tools" class="mc-r"><slot name="tools" /></div>
    </header>
    <div class="mc-b"><slot /></div>
    <footer v-if="$slots.foot" class="mc-f" :class="{ bar: footBar }"><slot name="foot" /></footer>
  </section>
</template>

<style scoped>
.mc {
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
  transition: box-shadow var(--dur-2, 160ms), border-color var(--dur-2, 160ms);
}
.mc.drop {
  border-color: color-mix(in oklab, var(--foreground) 40%, var(--card-border));
  box-shadow: 0 0 0 3px color-mix(in oklab, var(--foreground) 8%, transparent);
}
.mc-h {
  flex: none;
  height: 44px;
  display: flex;
  align-items: flex-start;
  gap: 10px;
  padding: 10px 12px 0;
}
.nar .mc-h {
  height: 40px;
  padding-top: 9px;
}
.mc-t {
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
  gap: 6px;
  min-width: 0;
}
:slotted(span) {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}
.mc-d {
  margin: 2px 0 0;
  font-size: 11px;
  line-height: 14px;
  color: var(--muted-foreground);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.mc-r {
  flex: none;
  display: flex;
  align-items: flex-start;
  gap: 6px;
}
.mc-b {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}
.mc-f {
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
.mc-f.bar {
  height: 36px;
  border-top: 1px solid var(--border-soft);
  color: var(--foreground);
}
</style>
