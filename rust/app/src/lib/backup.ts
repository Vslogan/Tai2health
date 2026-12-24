// Automatic backup (#221): its texts and the failure warning. The status is `state.backup` (lib/store.ts).
import { t, tn } from "../i18n";
import { dateText } from "../i18n/fmt";
import type { BackupStatus, Config } from "./api";
import { codeText } from "./err";
import { addDays, today, ymd } from "./time";

/** 231 MB / 3.4 MB / 120 KB */
export function fileSize(b: number): string {
  const mb = b / 1024 / 1024;
  if (mb >= 10) return `${Math.round(mb)} MB`;
  if (mb >= 1) return `${mb.toFixed(1)} MB`;
  return `${Math.max(1, Math.round(b / 1024))} KB`;
}

/** 今天 09:02 / 12/19 09:02 */
function when(at: string): string {
  const [day, time] = [at.slice(0, 10), at.slice(11, 16)];
  const now = today();
  if (day === ymd(now)) return t("set.backup.today", { time });
  if (day === ymd(addDays(now, -1))) return t("set.backup.yesterday", { time });
  return t("set.backup.day", { day: dayText(day), time });
}
const dayText = (day: string) => dateText(day.slice(0, 4) === String(today().getFullYear()) ? "date.mdNum" : "date.ymdNum", day);

/** The line under 自动备份. `bad` = the last one failed. */
export function backupLine(s: BackupStatus | null, on: boolean): { text: string; bad?: boolean } {
  if (s?.running) return { text: t("set.backup.running") };
  if (s?.error && on) {
    const error = codeText(s.error.code, { size: fileSize(s.error.need ?? 0) });
    return { text: s.lastOk ? t("set.backup.failedLast", { error, day: dayText(s.lastOk.slice(0, 10)) }) : t("set.backup.failed", { error }), bad: true };
  }
  if (s?.lastOk) return { text: t("set.backup.last", { when: when(s.lastOk), size: fileSize(s.lastBytes ?? s.dbBytes) }) };
  return { text: t("set.backup.d") };
}

export const everyText = (days: number) => (days === 1 ? t("set.backup.daily") : days === 7 ? t("set.backup.weekly") : t("set.backup.everyN", { n: days }));

/** What to say when the window opens: failing, and more than three periods without a backup. A computer that was off for
 *  a week has no failure to report. */
export function backupWarning(s: BackupStatus | null, c: Config | null): string | null {
  if (!s?.error || !s.lastOk || !c?.Backup.IsEnabled) return null;
  const n = Math.round((today().getTime() - new Date(`${s.lastOk.slice(0, 10)}T00:00:00`).getTime()) / 86400000);
  return n > 3 * c.Backup.EveryDays ? tn("set.backup.warn", n) : null;
}
