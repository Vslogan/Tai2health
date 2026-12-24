<script setup lang="ts">
// Left column, bottom 常和它一起用的 (vA gen.py partners()): one row per app that was in use in the same hours — icon,
// name, a meter (share of this app's hours, bar in the partner's icon colour) with a thin 平时 tick, the shared hours,
// and ×N against 平时 ("新" when it was never there). Row height follows the card; click a row → that app's page.
import { computed } from "vue";
import { t, tn } from "../../i18n";
import { useRouter } from "vue-router";
import type { App, CoList } from "../../lib/api";
import { displayName } from "../../lib/actions";
import { showTip, tip, tipIconTitle, tipRow, tipSub } from "../../lib/charts";
import { coMultiplier, coText, isPeriodWindow, periodShort, rollingDays, windowWord } from "../../lib/detail";
import { itemColor } from "../../lib/iconColor";
import { selToQuery, type Sel } from "../../lib/time";
import AppIcon from "../AppIcon.vue";
import DCard from "./DCard.vue";
import { narrow, shortName, tw, type FootPart } from "./geo";

const props = defineProps<{
  sel: Sel;
  co: CoList;
  apps: App[];
  busy?: boolean;
}>();
const router = useRouter();
const appBy = computed(() => new Map(props.apps.map((a) => [a.id, a])));

interface Row {
  id: number;
  name: string;
  file: string;
  color: string;
  hours: number;
  share: number;
  base: number | null;
  mult: string | null;
  up: boolean;
}
const rows = computed<Row[]>(() => {
  const n = Math.max(1, props.co.hours);
  return props.co.rows.map((r, i) => {
    const it = appBy.value.get(r.id);
    const name = it ? displayName(it) : `#${r.id}`;
    const file = it?.iconFile ?? "";
    const share = r.hours / n;
    const mult = coMultiplier(share, r.base);
    return { id: r.id, name, file, color: itemColor(file, null, i, name), hours: r.hours, share, base: r.base, mult, up: mult === "new" || (r.base != null && r.base > 0 && share / r.base >= 1.5) };
  });
});
const win = computed(() => {
  const p = periodShort(props.sel);
  if (isPeriodWindow(props.sel, props.co.from, props.co.to)) return p;
  return props.sel.period !== "custom" && !rollingDays(props.co.from, props.co.to) ? p : windowWord(props.co.from, props.co.to);
});
/** minutes an hour counts from */
const MIN = 5;
const desc = computed(() => (props.co.light ? t("detail.co.desc.light", { period: win.value }) : t(narrow.value ? "detail.co.desc.short" : "detail.co.desc.app", { period: win.value, m: MIN })));
const foot = computed<FootPart[]>(() => {
  const r0 = rows.value[0];
  if (!r0) return [tn("detail.co.foot.none", props.co.hours)];
  const p = Math.round(r0.share * 100);
  return [narrow.value ? tn("detail.co.foot.short", props.co.hours, { p, name: shortName(r0.name) }) : tn("detail.co.foot.of", props.co.hours, { p, name: r0.name })];
});

function fit(w: number, h: number) {
  const base = narrow.value ? 24 : 26;
  const n = Math.max(1, Math.floor((h - 4) / base));
  const list = rows.value.slice(0, n);
  const rh = list.length >= 3 ? Math.min(32, (h - 4) / list.length) : base;
  const top = Math.max(0.01, ...list.map((r) => r.share));
  // narrow: short names (Chrome, Telegram), no multiplier column, a 50 px meter — the name gets the room
  const nar = narrow.value || w < 250;
  const nm = (r: Row) => (nar ? shortName(r.name) : r.name);
  const fixed = nar ? 16 + 50 + 38 + 3 * 6 : 158;
  const nw = Math.max(40, Math.min(140, w - fixed, Math.max(40, ...list.map((r) => tw(nm(r), 12))) + 4));
  const gtc = nar ? `16px ${nw}px minmax(50px, 1fr) 38px` : `16px ${nw}px minmax(0, 1fr) 38px 30px`;
  return { list, rh, top, nw, nar, nm, gtc };
}
function open(r: Row) {
  router.push({ path: `/app/${r.id}`, query: selToQuery(props.sel, "p", "week") });
}
function hover(ev: MouseEvent, r: Row) {
  showTip(
    ev,
    tip(
      tipIconTitle(r.name, r.file, "app"),
      tipRow(r.color, t("detail.co.hours.app"), t("detail.co.hoursOf", { n: r.hours, p: Math.round(r.share * 100) }), { strong: true }),
      r.base != null && tipRow(null, t("detail.usual"), `${Math.round(r.base * 100)}%`, { muted: true }),
      tipSub(t("detail.click.it")),
    ),
  );
}
</script>

<template>
  <DCard :desc="desc" :foot="foot" :busy="busy">
    <template #title><span>{{ t("detail.co.title.app") }}</span></template>
    <template #default="{ w, h }">
      <div v-if="!rows.length" class="empty">{{ t("detail.co.none.app") }}</div>
      <div v-else class="prs">
        <template v-for="F in [fit(w, h)]" :key="'f'">
          <button
            v-for="r in F.list"
            :key="r.id"
            type="button"
            class="pr"
            :style="{ height: F.rh + 'px', gridTemplateColumns: F.gtc }"
            @click="open(r)"
            @mousemove="hover($event, r)"
          >
            <AppIcon :file="r.file" :name="r.name" :size="16" :radius="4" />
            <span class="pn">{{ F.nm(r) }}</span>
            <span class="pb">
              <i :style="{ width: Math.max(2, (100 * r.share) / F.top) + '%', background: r.color }" />
              <b v-if="r.base != null" class="tk" :style="{ left: Math.min(100, (100 * r.base) / F.top) + '%' }" />
            </span>
            <span class="pv"><b>{{ r.hours }}</b><span class="m">{{ " " + t("detail.co.h") }}</span></span>
            <span v-if="!F.nar" class="mx" :class="{ up: r.up }">{{ r.mult ? coText(r.mult) : "" }}</span>
          </button>
        </template>
      </div>
    </template>
  </DCard>
</template>

<style scoped>
.prs {
  display: flex;
  flex-direction: column;
  padding-top: 2px;
}
.pr {
  display: grid;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  text-align: left;
  border-radius: 4px;
  margin: 0 -4px;
  padding: 0 4px;
  color: var(--foreground);
}
.pr:hover {
  background: var(--hover);
}
.pn {
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.pb {
  position: relative;
  height: 6px;
  border-radius: 3px;
  background: var(--muted);
}
.pb i {
  display: block;
  height: 100%;
  border-radius: 3px;
  opacity: 0.85;
}
.pb .tk {
  position: absolute;
  top: -3px;
  width: 1.5px;
  height: 12px;
  margin-left: -0.75px;
  background: var(--foreground);
  opacity: 0.55;
  border-radius: 1px;
}
.pv {
  text-align: right;
  white-space: nowrap;
  font-variant-numeric: tabular-nums;
}
.pv b {
  font-weight: 600;
}
.pv .m {
  font-size: 10.5px;
  color: var(--muted-foreground);
}
.mx {
  font-size: 10.5px;
  color: var(--muted-foreground);
  text-align: right;
  font-variant-numeric: tabular-nums;
}
.mx.up {
  color: var(--primary-text);
}
.empty {
  color: var(--subtle-foreground);
  font-size: 12px;
  padding: 10px 0;
}
</style>
