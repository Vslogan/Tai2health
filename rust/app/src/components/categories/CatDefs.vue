<script setup lang="ts">
// SVG defs of the Categories pages: the 未分类 hatch (`HATCH` = url(#tai-cat-hatch), `HATCH_L` lighter). Pattern ids
// are document-global; every card that hatches includes this (identical duplicates are harmless).
</script>

<template>
  <svg class="cat-defs" width="0" height="0" aria-hidden="true">
    <defs>
      <pattern id="tai-cat-hatch" patternUnits="userSpaceOnUse" width="5" height="5" patternTransform="rotate(45)">
        <rect width="5" height="5" style="fill: var(--cat-hatchbg)" />
        <line x1="0" y1="0" x2="0" y2="5" style="stroke: var(--cat-hatch); stroke-width: 1.6; opacity: var(--cat-hatch-op)" />
      </pattern>
      <pattern id="tai-cat-hatch-l" patternUnits="userSpaceOnUse" width="6" height="6" patternTransform="rotate(45)">
        <rect width="6" height="6" style="fill: var(--cat-hatchbg)" />
        <line x1="0" y1="0" x2="0" y2="6" style="stroke: var(--cat-hatch); stroke-width: 1; opacity: 0.42" />
      </pattern>
    </defs>
  </svg>
</template>

<style>
/* Categories page tokens (16 mock CSS): hatch lines / background, the 已归类 bar, drop target */
:root {
  --cat-hatch: #a1a1aa;
  --cat-hatchbg: var(--skin-hatchbg, #f4f4f5);
  --cat-hatch-op: 0.65;
  --cat-cov: #52525b;
  --cat-unc-fill: var(--skin-unc-fill, #f1f1f3);
  --cat-zone: var(--skin-zone, #f6f6f7);
  --cat-drop: color-mix(in oklab, var(--primary) 9%, var(--card));
  --cat-dropb: var(--primary);
  --cat-sel: color-mix(in oklab, var(--primary) 7%, var(--card));
}
html.dark {
  --cat-hatch: #52525b;
  --cat-hatchbg: var(--skin-hatchbg, #121215);
  --cat-hatch-op: 0.6;
  --cat-cov: #a1a1aa;
  --cat-unc-fill: var(--skin-unc-fill, #1f1f23);
  --cat-zone: var(--skin-zone, #1c1c1f);
  --cat-drop: color-mix(in oklab, var(--primary) 16%, var(--card));
  --cat-sel: color-mix(in oklab, var(--primary) 12%, var(--card));
}
.cat-defs {
  position: absolute;
  width: 0;
  height: 0;
  overflow: hidden;
}
</style>
