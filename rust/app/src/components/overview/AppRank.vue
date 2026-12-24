<script lang="ts">
/** body height the list needs for `n` rows at the base row height + the count line (§9.6: the card shrinks to it) */
export const rankNeed = (n: number) => n * 26 + 22;
/** body height the list can use at most for `n` rows (rows grow to 30px) */
export const rankNeedMax = (n: number) => n * 30 + 22;
</script>

<script setup lang="ts">
// D 应用排行 meter list (design/13 §8.3 D): icon · name (never truncated before 6 CJK chars) · bar in the app's icon
// colour · time · small muted Δ. A 2px tick on the track marks the previous period's value. Only apps with ≥ 1m;
// rows are 26px and grow up to 30px (36px when the card stands alone, §9.6) when there are fewer apps than rows; the last line says how many apps there were
// ("共 N 个应用 · 其余 <1m"). Never an empty 0-width bar.
import { computed, ref } from "vue";
import { t, tn } from "../../i18n";
import AppIcon from "../AppIcon.vue";
import { esc, hideTip, showTip, tip, tipIconTitle, tipRow } from "../../lib/charts";
import { durShort, pctOf } from "./fmt";
import { useSize } from "./useSize";

export interface RankRow {
  id: number;
  name: string;
  icon: string;
  value: number;
  prev: number;
  color: string;
  /** category name for the tooltip */
  cat: string;
  /** new in this period */
  isNew?: boolean;
}

const props = withDefaults(
  defineProps<{ rows: RankRow[]; total: number; prevLabel: string; appCount: number; showDelta?: boolean; emptyText?: string }>(),
  { showDelta: true },
);
const emit = defineEmits<{ select: [id: number]; menu: [p: { id: number; event: MouseEvent }] }>();

const MIN = 26;
const FOOT = 22;
const box = ref<HTMLElement>();
const { h } = useSize(box);
const eligible = computed(() => props.rows.filter((r) => r.value >= 60));
const n = computed(() => Math.max(1, Math.floor((h.value - FOOT) / MIN)));
const shown = computed(() => eligible.value.slice(0, n.value));
/** a short list's rows stretch up to 36px. With a §9.6 companion the card is sized for 30px rows (rankNeedMax), so
 *  36 only kicks in when the card stands alone with < 120px left over — then the blank under the list stays small. */
const FILL_MAX = 36;
const rowH = computed(() => (shown.value.length >= n.value ? (h.value - FOOT) / n.value : Math.min(FILL_MAX, (h.value - FOOT) / Math.max(1, shown.value.length))));
const peak = computed(() => Math.max(1, ...shown.value.map((r) => Math.max(r.value, r.prev))));
const w = (v: number) => `${Math.max(0, Math.min(100, (v / peak.value) * 100))}%`;
const foot = computed(() => {
  const hidden = eligible.value.length - shown.value.length;
  const small = Math.max(0, props.appCount - eligible.value.length);
  const parts = [tn("ov.rank.count", props.appCount)];
  if (hidden > 0) parts.push(t("ov.rank.hidden", { n: hidden }));
  if (small > 0) parts.push(hidden > 0 ? t("ov.rank.small", { n: small }) : t("ov.rank.smallRest"));
  return parts.join(" · ");
});

function delta(r: RankRow): { t: string; c: string } | null {
  if (r.isNew && !(r.prev > 60)) return { t: t("cmp.cell.new"), c: "nw" };
  if (!(r.prev > 60)) return null;
  const d = ((r.value - r.prev) / r.prev) * 100;
  if (Math.abs(d) < 3) return { t: t("ov.rank.same"), c: "" };
  const a = Math.abs(d);
  return { t: `${d > 0 ? "+" : "−"}${a >= 1000 ? Math.round(a / 100) / 10 + "k" : Math.round(a)}%`, c: d > 0 ? "up" : "dn" };
}
function onTip(ev: MouseEvent, r: RankRow) {
  const dd = delta(r);
  showTip(
    ev,
    tip(
      tipIconTitle(r.name, r.icon),
      tipRow(r.color, t("common.duration"), durShort(r.value)),
      tipRow(null, t("common.share"), `${pctOf(r.value, props.total)}%`),
      tipRow(null, esc(props.prevLabel), r.prev > 0 ? durShort(r.prev) : t("ov.notUsed"), { muted: true }),
      !props.showDelta && dd && tipRow(null, t("ov.rank.change"), dd.t, { muted: true }),
      r.cat && tipRow(null, t("common.category"), r.cat, { muted: true }),
    ),
  );
}
</script>

<template>
  <div ref="box" class="ar" @mouseleave="hideTip">
    <div v-if="!shown.length" class="ar-empty">{{ emptyText ?? t("common.noRecords") }}</div>
    <template v-else>
      <div
        v-for="r in shown"
        :key="r.id"
        class="ar-r"
        :class="{ nod: !showDelta }"
        :style="{ height: rowH + 'px', '--c': r.color }"
        @mousemove="onTip($event, r)"
        @click="emit('select', r.id)"
        @contextmenu.prevent="emit('menu', { id: r.id, event: $event })"
      >
        <span class="nmc">
          <AppIcon :file="r.icon || undefined" :name="r.name" :size="14" :radius="3" />
          <span class="nm">{{ r.name }}</span>
        </span>
        <span class="trk">
          <i class="cur" :style="{ width: w(r.value) }" />
          <i v-if="r.prev > 0" class="prv" :style="{ left: `calc(${w(r.prev)} - 1px)` }" />
        </span>
        <span class="v tnum">{{ durShort(r.value) }}</span>
        <span v-if="showDelta" class="d tnum" :class="delta(r)?.c">{{ delta(r)?.t ?? "" }}</span>
      </div>
      <div class="ar-f"><span class="truncate">{{ foot }}</span></div>
    </template>
  </div>
</template>

<style scoped>
.ar {
  position: relative;
  display: flex;
  flex-direction: column;
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
}
.ar-empty {
  flex: 1;
  display: grid;
  place-items: center;
  font-size: var(--fs-sm);
  color: var(--muted-foreground);
}
.ar-r {
  flex: none;
  display: grid;
  grid-template-columns: minmax(64px, 1fr) minmax(28px, 34%) auto 34px;
  align-items: center;
  column-gap: 8px;
  min-width: 0;
  padding: 0 2px;
  box-sizing: border-box;
  border-bottom: 1px solid var(--border-soft);
  font-size: 12px;
  cursor: pointer;
  transition: background-color 120ms;
}
.ar-r.nod {
  grid-template-columns: minmax(64px, 1fr) minmax(28px, 34%) auto;
}
.ar-r:hover {
  background: color-mix(in oklab, var(--muted) 55%, transparent);
}
.nmc {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}
.nm {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--foreground);
}
.trk {
  position: relative;
  height: 8px;
  border-radius: 3px;
  background: var(--muted);
}
.cur {
  position: absolute;
  left: 0;
  top: 0;
  height: 8px;
  min-width: 2px;
  border-radius: 3px;
  background: var(--c);
  transition: width 300ms ease-out, background-color 200ms;
}
.prv {
  position: absolute;
  top: -2px;
  width: 2px;
  height: 12px;
  border-radius: 1px;
  background: color-mix(in oklab, var(--foreground) 55%, transparent);
}
.v {
  text-align: right;
  white-space: nowrap;
  font-weight: 500;
  min-width: 38px;
}
.d {
  text-align: right;
  white-space: nowrap;
  font-size: 10.5px;
  color: var(--muted-foreground);
}
.d.up {
  color: color-mix(in oklab, var(--success) 80%, var(--muted-foreground));
}
.d.dn {
  color: color-mix(in oklab, var(--destructive) 80%, var(--muted-foreground));
}
.d.nw {
  color: var(--primary-text);
}
.ar-f {
  flex: none;
  height: 22px;
  display: flex;
  align-items: flex-end;
  font-size: 11px;
  color: var(--muted-foreground);
  white-space: nowrap;
}
</style>
