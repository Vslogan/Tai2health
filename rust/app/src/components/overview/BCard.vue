<script setup lang="ts">
// Dense shadcn card for the overview bento (design/12-dense-varied.md §3): plain card, 1px zinc border, radius 8,
// header = 13px semibold title over an 11px muted description (+ optional right slot), body that fills the remaining
// height, ONE footer line (11.5px, optional trend icon). Short cards drop the description (container query) so the
// bento never scrolls.
import Icon from "../Icon.vue";

withDefaults(
  defineProps<{
    title?: string;
    description?: string;
    /** single footer line */
    foot?: string;
    /** trend icon after the footer line */
    footDir?: "up" | "down" | "flat" | null;
    /** muted tail after the footer line (same line) */
    footSub?: string;
    /** header separated from the body by a border (shadcn "Chart – Interactive") */
    split?: boolean;
  }>(),
  { footDir: null, split: false },
);
</script>

<template>
  <section class="bc" :class="{ split }">
    <header v-if="title || $slots.right" class="bc-h">
      <div class="bc-t">
        <div class="bc-tl">
          <h3>{{ title }}</h3>
          <slot name="meta" />
        </div>
        <p v-if="description" class="truncate" :title="description">{{ description }}</p>
      </div>
      <div v-if="$slots.right" class="bc-r"><slot name="right" /></div>
    </header>
    <div class="bc-b"><slot /></div>
    <footer v-if="foot || footSub || $slots.footer" class="bc-f">
      <slot name="footer">
        <span v-if="foot" class="f1 truncate" :title="foot">{{ foot }}</span>
        <Icon v-if="footDir === 'up'" name="trend" :size="12" class="fi" />
        <Icon v-else-if="footDir === 'down'" name="trend-down" :size="12" class="fi" />
        <span v-if="footSub" class="f2 truncate" :title="footSub">{{ footSub }}</span>
      </slot>
    </footer>
  </section>
</template>

<style scoped>
.bc {
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  background: var(--card);
  color: var(--card-foreground);
  border: 1px solid var(--card-border);
  border-radius: 8px;
  box-shadow: var(--shadow-card);
  overflow: hidden;
  container-type: size;
}
.bc-h {
  flex: none;
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: 10px 12px 0;
  min-width: 0;
}
.split .bc-h {
  align-items: stretch;
  padding: 0;
  border-bottom: 1px solid var(--card-border);
}
.split .bc-t {
  padding: 8px 12px;
  justify-content: center;
}
.bc-t {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 1px;
}
/* what has no room next to the title wraps below and is hidden */
.bc-tl {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  min-width: 0;
  max-height: 18px;
  overflow: hidden;
  white-space: nowrap;
}
h3 {
  min-width: 0;
  margin: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  font-size: 13px;
  font-weight: 600;
  line-height: 17px;
  letter-spacing: -0.005em;
}
p {
  margin: 0;
  font-size: 11px;
  line-height: 14px;
  color: var(--muted-foreground);
}
.bc-r {
  flex: none;
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}
.split .bc-r {
  align-items: stretch;
}
.bc-b {
  flex: 1;
  min-height: 0;
  min-width: 0;
  display: flex;
  flex-direction: column;
  padding: 6px 12px 0;
}
.bc-b:last-child {
  padding-bottom: 10px;
}
.bc-f {
  flex: none;
  display: flex;
  align-items: center;
  gap: 5px;
  height: 18px;
  padding: 2px 12px 8px;
  box-sizing: content-box;
  min-width: 0;
  font-size: 11.5px;
  line-height: 16px;
}
.f1 {
  font-weight: 500;
  flex: 0 1 auto;
}
.fi {
  flex: none;
}
.f2 {
  flex: 1 1 0;
  color: var(--muted-foreground);
}
.bc-f > .f1 + .f2,
.bc-f > .fi + .f2 {
  margin-left: 3px;
}
/* short cards: the description goes */
@container (max-height: 168px) {
  .bc-h p {
    display: none;
  }
  .bc-h {
    padding-top: 8px;
  }
  .bc-f {
    padding-bottom: 6px;
  }
}
</style>
