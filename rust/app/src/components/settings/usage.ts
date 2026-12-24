// Shared, lazily loaded daily usage history for the Settings charts (记录概况 / range previews / 一览 KPIs).
// One pair of IPC calls (daily app + web buckets, 2020-01-01 → today), cached for a minute across mounts; `reloadUsage()` after
// destructive edits (清空数据). Pure data, no colours.
import { computed, shallowRef } from "vue";
import { api, dataGen, type Bucket } from "../../lib/api";
import { addDays, today, ymd } from "../../lib/time";

export interface DayRow {
  /** yyyy-MM-dd */
  date: string;
  app: number;
  web: number;
}
export interface MonthRow {
  /** yyyy-MM */
  month: string;
  app: number;
  web: number;
}

/** Earliest date the date pickers allow (DateRange MIN). */
export const HISTORY_START = "2020-01-01";

const days = shallowRef<DayRow[] | null>(null);
const failed = shallowRef(false);
let inflight: Promise<void> | null = null;
let loadedAt = 0;
let loadedGen = 0;
/** Re-fetch when the cached history is older than this (new tracking since the last visit). */
const STALE_MS = 60_000;

async function load(): Promise<void> {
  const end = ymd(today());
  try {
    const [a, w] = await Promise.all([
      api.appSeries("day", HISTORY_START, end),
      api.webSeries("day", HISTORY_START, end).catch(() => [] as Bucket[]),
    ]);
    const map = new Map<string, DayRow>();
    const row = (d: string) => {
      let r = map.get(d);
      if (!r) map.set(d, (r = { date: d, app: 0, web: 0 }));
      return r;
    };
    for (const b of a) row(b.time.slice(0, 10)).app += Math.max(0, b.seconds);
    for (const b of w) row(b.time.slice(0, 10)).web += Math.max(0, b.seconds);
    days.value = [...map.values()].sort((x, y) => (x.date < y.date ? -1 : x.date > y.date ? 1 : 0));
    failed.value = false;
  } catch {
    failed.value = true;
    days.value = [];
  }
}

export function reloadUsage(): Promise<void> {
  loadedAt = Date.now();
  loadedGen = dataGen.value;
  inflight = load();
  return inflight;
}

/** Inclusive slice of the loaded history (empty while loading). */
export function sliceDays(all: DayRow[] | null, start: string, end: string): DayRow[] {
  if (!all || !start || !end || start > end) return [];
  return all.filter((r) => r.date >= start && r.date <= end);
}

/** Sum equal chunks of rows so at most `max` columns remain (keeps the first date of each chunk). */
export function chunkDays(rows: DayRow[], max: number): DayRow[] {
  if (rows.length <= max) return rows;
  const size = Math.ceil(rows.length / max);
  const out: DayRow[] = [];
  for (let i = 0; i < rows.length; i += size) {
    const part = rows.slice(i, i + size);
    out.push({
      date: part[0].date,
      app: part.reduce((s, r) => s + r.app, 0),
      web: part.reduce((s, r) => s + r.web, 0),
    });
  }
  return out;
}

export function useUsage() {
  if (!inflight || loadedGen !== dataGen.value || Date.now() - loadedAt > STALE_MS) reloadUsage();
  const first = computed(() => days.value?.find((r) => r.app > 0 || r.web > 0)?.date ?? null);
  const recorded = computed(() => days.value?.filter((r) => r.app > 0 || r.web > 0).length ?? 0);
  const totals = computed(() => {
    let app = 0;
    let web = 0;
    for (const r of days.value ?? []) {
      app += r.app;
      web += r.web;
    }
    return { app, web };
  });
  /** Month rows from the first recorded month through the current month (zero-filled). */
  const months = computed<MonthRow[]>(() => {
    const all = days.value;
    const f = first.value;
    if (!all || !f) return [];
    const map = new Map<string, MonthRow>();
    const t = today();
    for (let d = new Date(Number(f.slice(0, 4)), Number(f.slice(5, 7)) - 1, 1); d <= t; d = new Date(d.getFullYear(), d.getMonth() + 1, 1)) {
      const k = ymd(d).slice(0, 7);
      map.set(k, { month: k, app: 0, web: 0 });
    }
    for (const r of all) {
      const m = map.get(r.date.slice(0, 7));
      if (!m) continue;
      m.app += r.app;
      m.web += r.web;
    }
    return [...map.values()];
  });
  /** Last `n` days (ending today) and the `n` days before them. */
  function window(n: number): { cur: DayRow[]; prev: DayRow[] } {
    const t = today();
    return {
      cur: sliceDays(days.value, ymd(addDays(t, -(n - 1))), ymd(t)),
      prev: sliceDays(days.value, ymd(addDays(t, -(2 * n - 1))), ymd(addDays(t, -n))),
    };
  }
  return { days, failed, first, recorded, totals, months, window, loading: computed(() => days.value === null) };
}
