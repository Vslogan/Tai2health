<script setup lang="ts">
// 洞察 block (design/13 §9.2 + §9.5): a dense list of plain sentences, grouped by order plus a thin divider that carries
// a tiny label (应用 / 最近一周 / 小纪录; the first group needs none: its sentences start with 今天 / 周一 / 这周).
//   full  (card ≥ 370px, 1280–1920): rows ≥ 22px · divider 12px with label · visual 64×14 (56×14 below 430px)
//   small (< 370px, 1080):           rows ≥ 21px · divider 5px hairline    · visual 40×12
// Row count N = clamp(5, floor((H − 2 dividers) / rowH), 10) from the measured height (ResizeObserver), emitted as
// `limit` (the page builds that many rows). Spare height grows rows up to 28px, never the dividers, so no gap is ever
// taller than one row. A row that does not fit steps down, one step per pass, until it does:
//   full sentence + full tag + visual → short tag → no visual → short sentence + full tag + visual → short tag → no visual
// so the full plain sentence is kept as long as possible and nothing is ever cut.
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from "vue";
import { t as tx } from "../../i18n";
import { Skeleton } from "../ui";
import InsightLine from "./InsightLine.vue";
import type { Insight, InsightResult } from "./insights";

const props = defineProps<{ result: InsightResult | null; fallback: (l: Insight, i: number) => string; emptyText: string }>();
const emit = defineEmits<{ open: [to: string]; limit: [n: number] }>();

const el = ref<HTMLElement>();
const W = ref(0);
const Hh = ref(0);
let ro: ResizeObserver | undefined;
let raf = 0;
const read = () => {
  if (!el.value) return;
  W.value = el.value.clientWidth;
  Hh.value = el.value.clientHeight;
};
onMounted(() => {
  read();
  ro = new ResizeObserver(() => {
    cancelAnimationFrame(raf);
    raf = requestAnimationFrame(read);
  });
  if (el.value) ro.observe(el.value);
});
onBeforeUnmount(() => {
  cancelAnimationFrame(raf);
  ro?.disconnect();
});

const small = computed(() => W.value > 0 && W.value < 370);
const spec = computed(() =>
  small.value
    ? { rowH: 21, vw: 40, vh: 12, brk: 5, label: false }
    : { rowH: 22, vw: W.value >= 430 ? 64 : 56, vh: 14, brk: 17, label: true },
);
const limit = computed(() => {
  if (!(Hh.value > 0)) return 0;
  const s = spec.value;
  return Math.max(5, Math.min(10, Math.floor((Hh.value - 2 * s.brk) / s.rowH)));
});
watch(limit, (n) => n > 0 && emit("limit", n), { immediate: true });

const groups = computed(() => props.result?.groups ?? []);
const nRows = computed(() => groups.value.reduce((s, g) => s + g.rows.length, 0));
/** rows grow into spare height (≤ 28px); dividers stay fixed */
const rowH = computed(() => {
  const s = spec.value;
  const n = nRows.value;
  if (!n) return s.rowH;
  const free = Hh.value - s.brk * Math.max(0, groups.value.length - 1);
  return Math.max(s.rowH, Math.min(32, Math.floor(free / n)));
});
/** running index of each row (fallback colours) */
const flat = computed(() => {
  let k = 0;
  return groups.value.map((g) => g.rows.map(() => k++));
});

// ---------------- fit: step each overflowing row down the ladder until it fits
/** [shortH, shortC, noViz] per step */
const LADDER: [boolean, boolean, boolean][] = [
  [false, false, false],
  [false, true, false],
  [false, true, true],
  [true, false, false],
  [true, true, false],
  [true, true, true],
];
const step = reactive(new Map<string, number>());
const lv = (key: string) => LADDER[Math.min(LADDER.length - 1, (small.value ? 4 : 0) + (step.get(key) ?? 0))];
let fitTicket = 0;
async function fit() {
  const t = ++fitTicket;
  step.clear();
  for (let pass = 0; pass < LADDER.length; pass++) {
    await nextTick();
    if (t !== fitTicket || !el.value) return;
    const over = [...el.value.querySelectorAll<HTMLElement>(".ir")].filter((r) => {
      const hl = r.querySelector<HTMLElement>(".hl");
      const cx = r.querySelector<HTMLElement>(".cx");
      return (hl && hl.scrollWidth > hl.clientWidth) || (cx && cx.scrollWidth > cx.clientWidth);
    });
    if (!over.length) return;
    for (const r of over) {
      const k = r.dataset.key;
      if (k) step.set(k, (step.get(k) ?? 0) + 1);
    }
  }
}
watch([() => props.result, small, W], fit);
</script>

<template>
  <div ref="el" class="ib">
    <template v-if="!result">
      <Skeleton v-for="k in Math.max(5, limit || 6)" :key="k" :height="12" :radius="4" class="ib-sk" />
    </template>
    <div v-else-if="result.young != null" class="ib-none">{{ tx("ov.insights.young") }}</div>
    <div v-else-if="!groups.length" class="ib-none">{{ emptyText }}</div>
    <div v-else class="il">
      <template v-for="(g, gi) in groups" :key="g.group">
        <div v-if="gi" class="brk" :style="{ height: spec.brk + 'px' }">
          <span v-if="spec.label" class="gl">{{ g.label }}</span>
        </div>
        <InsightLine
          v-for="(l, li) in g.rows"
          :key="l.key"
          :data-key="l.key"
          :line="l"
          :fallback="fallback(l, flat[gi][li])"
          :short-h="lv(l.key)[0]"
          :short-c="lv(l.key)[1]"
          :no-viz="lv(l.key)[2]"
          :vw="spec.vw"
          :vh="spec.vh"
          :h="rowH"
          @open="(to: string) => emit('open', to)"
        />
      </template>
    </div>
  </div>
</template>

<style scoped>
.ib {
  flex: 1;
  min-height: 0;
  min-width: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.il {
  display: flex;
  flex-direction: column;
  min-width: 0;
}
.brk {
  flex: none;
  display: flex;
  align-items: flex-end;
  gap: 6px;
  padding-bottom: 1px;
  box-sizing: border-box;
}
.brk::after {
  content: "";
  flex: 1;
  align-self: center;
  margin-top: 4px;
  height: 1px;
  background: var(--border);
}
.gl {
  font-size: 10px;
  line-height: 12px;
  font-weight: 500;
  color: var(--muted-foreground);
  white-space: nowrap;
}
.ib-sk {
  margin: 6px 0;
}
.ib-none {
  flex: 1;
  display: grid;
  place-items: center;
  text-align: center;
  font-size: 12px;
  color: var(--muted-foreground);
}
</style>
