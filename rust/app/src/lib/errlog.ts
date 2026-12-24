// Frontend errors -> the log file (L8). The backend clips, strips URLs to the host and rate-limits; this side keeps
// a small budget too, so an error thrown on every animation frame cannot flood the IPC channel.
import { api, isTauri } from "./api";

const WINDOW_MS = 60_000;
const PER_WINDOW = 20;
let windowStart = 0;
let sent = 0;

export function describe(err: unknown): string {
  if (err instanceof Error) {
    const head = `${err.name}: ${err.message}`;
    // V8 stacks already start with "Name: message"
    return err.stack ? (err.stack.startsWith(head) ? err.stack : `${head}\n${err.stack}`) : head;
  }
  // An error code of the shell: its args can hold names, only the code goes to the log.
  if (typeof err === "string") return /^\{"(?:args|code)":/.test(err) ? `code ${/"code":"(\w+)"/.exec(err)?.[1] ?? "?"}` : err;
  try {
    return JSON.stringify(err);
  } catch {
    return String(err);
  }
}

/** Log an error from `where` (with an optional source location) to the backend log. Never throws. */
export function logError(where: string, err: unknown, at = "", level: "error" | "warn" = "error") {
  if (!isTauri) return;
  const now = Date.now();
  if (now - windowStart > WINDOW_MS) {
    windowStart = now;
    sent = 0;
  }
  if (sent >= PER_WINDOW) return;
  sent++;
  const msg = `${where}${at ? ` @ ${at}` : ""}: ${describe(err)}`.slice(0, 4000);
  // swallowed: a failing log call must not raise another unhandled rejection
  api.logFrontend(level, msg).catch(() => {});
}
