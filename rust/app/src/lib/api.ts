// Typed wrappers over the Rust IPC commands (see src-tauri/src/commands.rs).
import { invoke, convertFileSrc } from "@tauri-apps/api/core";

export interface App {
  id: number;
  name: string;
  alias: string;
  description: string;
  file: string;
  categoryId: number;
  iconFile: string;
  totalTime: number;
}
export interface Category {
  id: number;
  name: string;
  iconFile: string;
  color: string;
  isDirectoryMatch: boolean;
  directories: string[];
}
export interface WebSite {
  id: number;
  title: string;
  domain: string;
  alias: string;
  categoryId: number;
  iconFile: string;
  duration: number;
}
export interface WebCategory {
  id: number;
  name: string;
  iconFile: string;
  color: string;
}
/** `background` (from the backend; absent on client-built rows): tai-core's 后台程序 rule (design 14 §7.5). */
export interface AppUsage { app: App; seconds: number; background?: boolean }
/** `local` (from the backend; absent on client-built rows): tai-core's 本机地址 rule (design 14 §7.1). */
export interface SiteUsage { site: WebSite; seconds: number; local?: boolean }
export interface Bucket { time: string; seconds: number }
export interface CategoryBucket { time: string; values: [number, number][] }
export interface CategoryTotal { categoryId: number; seconds: number }
/** Heatmap icon mode. One cell = the item with the most seconds in that hour (ties: lowest id).
 *  `total` = all items in the cell; for apps it can exceed 3600 (each app-hour is capped, the sum is not).
 *  `top` = up to 3 `[id, seconds]`, most first (`top[0]` = `[id, seconds]`). */
export interface TopCell { id: number; seconds: number; total: number; top: [number, number][] }
/** `key` = calendar start of the bucket (day / Monday / 1st of month / quarter start); `from`..`to` = its in-range days
 *  (inclusive). A partial edge bucket shorter than a stub (week < 3, month < 7, quarter < 30 days) joins its
 *  neighbour, like lib/time `bucketsOf`. `hours` always has 24 entries, null = empty. */
export interface TopRow { key: string; from: string; to: string; hours: (TopCell | null)[] }
/** Rows plus details of every item named in a cell's `top`: `apps` for kind "app", `sites` for kind "site" (other list empty). */
export interface HourTops { rows: TopRow[]; apps: App[]; sites: WebSite[] }
export type HourTopsKind = "app" | "site";
export type HourTopsBucket = "day" | "week" | "month" | "quarter";
export interface PageVisit { url: string; title: string; logTime: string; seconds: number }
export interface Summary {
  totalSeconds: number;
  appCount: number;
  prevTotalSeconds: number;
  prevAppCount: number;
  top: AppUsage | null;
}
export interface WebSummary {
  totalSeconds: number;
  sites: number;
  pages: number;
  prevTotalSeconds: number;
  prevSites: number;
  prevPages: number;
}
/** Tracker state. "paused" = recording paused by the user (runtime only; a restart records again). */
/** `error`: the tracker's ticks keep failing (it keeps retrying; see the log). */
export interface Status { state: "idle" | "tracking" | "away" | "locked" | "paused" | "error"; process: string | null }
export interface IgnoreState { ignored: boolean; byRegex: boolean; whiteListed: boolean }
export interface AppInfo {
  version: string;
  dataDir: string;
  webServerRunning: boolean;
  /** Why the extension server did not start: `inUse` = another program holds 127.0.0.1:8908, `reserved` = Windows
   *  reserves the port (Hyper-V / WSL) or access is denied, `other` = see the log; null = running or switched off. */
  webError: "inUse" | "reserved" | "other" | null;
  /** Test instance (TAI_ROOT): never starts the extension server. */
  sandbox: boolean;
}
/** What 清空已忽略应用的记录 removes: apps with time + their seconds, sites with time + seconds (#383). */
export interface IgnoredData { apps: number; appSeconds: number; sites: number; siteSeconds: number; urlRules: boolean }

/** A Tai 1.x folder found on this machine (从 1.x 导入). Days are yyyy-MM-dd. */
export interface LegacyCandidate {
  dir: string;
  dbBytes: number;
  firstDay: string | null;
  lastDay: string | null;
  days: number;
  apps: number;
  hasIcons: boolean;
  hasFavicons: boolean;
  hasConfig: boolean;
  /** A Tai.exe from this folder is running (import is refused until it exits). */
  running: boolean;
  /** The enabled 1.x autostart task starts this folder. */
  autostart: boolean;
  /** The database could not be read. */
  error: string | null;
}
/** `state`: marker of an earlier decision; `fresh`: 2.0 has no records older than 7 days; `hasRows`: 2.0 has any
 *  records (an import replaces them). */
export interface LegacyStatus { state: "imported" | "dismissed" | null; fresh: boolean; hasRows: boolean }
export interface LegacyImportResult {
  days: number;
  apps: number;
  firstDay: string | null;
  lastDay: string | null;
  iconsCopied: number;
  /** Backup of 2.0's previous database (null when it was empty). */
  backup: string | null;
  /** The 1.x autostart task still starts the imported folder. */
  autostart: boolean;
  configImported: boolean;
}

export interface Link { Name: string; ProcessList: string[] }
/** 摄像头在座检测（2.0.1 新增，默认关闭）。 */
export interface Presence {
  IsEnabled: boolean;
  /** 第几个摄像头（0 = 系统默认）。认不出 `Device` 时才按序号取。 */
  DeviceIndex: number;
  /** 用哪一台的稳定标识（Media Foundation 的 symbolic link）；空 = 按 `DeviceIndex`。 */
  Device: string;
  /** 强制像素格式（MJPG / NV12 / YUY2 / RGB32…）；空 = 自动挑。驱动不配合时点名一种往往就好。 */
  Format: string;
  /** 自动挑选时宽度不超过这个值（0 = 不限）。 */
  MaxW: number;
  /** 键鼠空闲多久后开始看摄像头（秒）。 */
  IdleSecs: number;
  /** 持续空闲时的复查间隔（秒）。 */
  RecheckSecs: number;
  /** 连续几次判无人才算离座。 */
  Confirm: number;
  /** 没有新请求后摄像头继续开着的秒数。 */
  KeepSecs: number;
  /** 标定区域（相对整帧的 0..1）。 */
  Roi: { X: number; Y: number; W: number; H: number };
  /** 标定时记下的人在场占比（0 = 未标定）。 */
  Reference: number;
  /** 灵敏度：占比低于 参考值×此值 判无人。 */
  Sensitivity: number;
}
/** 摄像头支持的一种像素格式。 */
export interface PresenceCamFormat {
  width: number;
  height: number;
  fourcc: string;
}
/** 一台摄像头（`presence_devices()`）。 */
export interface PresenceCam {
  index: number;
  name: string;
  link: string;
  /** 枚举时传 `formats: false` 则为空（不临时开设备）。 */
  formats: PresenceCamFormat[];
}

/** `presence_state()` 的返回：设置页显示的在座检测实况。 */
export interface PresenceSnap {
  enabled: boolean;
  cameraOn: boolean;
  absent: boolean;
  negatives: number;
  frames: number;
  score: number;
  luma: number;
  motion: number;
  /** present / absent / dark / roi / 空 = 没测过。 */
  guess: string;
  absentSecs: number;
  ageSecs: number | null;
  error: string | null;
  device: string;
  /** 现在是怎么拿到画面的，如 `640×480 NV12 → 自己转`；空 = 还没成功打开。 */
  mode: string;
}
export interface PresenceSnapshot {
  file: string;
  width: number;
  height: number;
  score: number;
  state: PresenceSnap;
}
/** 一条闹钟（cron 是标准五段：分 时 日 月 周）。 */
export interface AlarmItem {
  Name: string;
  Cron: string;
  /** 提前几分钟挂倒计时卡片（0 = 只在到点时弹）。 */
  Ahead: number;
  /** auto = 到点弹一条会自己消失的；manual = 只能手动点掉。 */
  Action: string;
  IsEnabled: boolean;
}
/** 定时闹钟（2.0.3 新增，独立于统计与健康提醒）。 */
export interface Alarm {
  IsEnabled: boolean;
  /** 到点那条的样式。 */
  Style: ReminderStyle;
  /** 倒计时卡片的样式。 */
  Card: ReminderStyle;
  Items: AlarmItem[];
}
/** `alarm_status()` 的一行。 */
export interface AlarmRow {
  idx: number;
  next: string | null;
  hint: string;
}

/** 一条提醒长什么样（全局默认，或某条规则单独覆盖）。尺寸/边距都是逻辑像素，0 = 用兜底值。 */
export interface ReminderStyle {
  /** banner / card / sheet / os。 */
  Form: string;
  /** top-left / top / top-right / left / center / right / bottom-left / bottom / bottom-right / mouse / custom。 */
  Anchor: string;
  MarginX: number;
  MarginY: number;
  Width: number;
  Height: number;
  /** 自动消失秒数（0 = 不自动消失）。 */
  Seconds: number;
  Opacity: number;
  Bell: boolean;
  /** none / chime / soft / custom。 */
  Sound: string;
  SoundFile: string;
  AlwaysOnTop: boolean;
  ShowProgress: boolean;
  /** 遮罩硬模式：抢焦点、必须点确认（只有 sheet 有意义）。 */
  Hard: boolean;
}
export interface ReminderRule {
  IsEnabled: boolean;
  /** 主阈值（分钟）；late 例外 = 从 0 点起的小时数。 */
  Minutes: number;
  /** 允许的最大间断（分钟）：离开超过它就重新计时。 */
  GapMinutes: number;
  /** 触发后多久才再次提醒（分钟），0 = 用主阈值。 */
  EveryMinutes: number;
  /** 单独样式；缺省 = 跟随全局。 */
  Style?: ReminderStyle | null;
}
/** 键是 PascalCase（`#[serde(rename_all = "PascalCase")]`），小写的 id 只出现在提醒记录里。 */
export interface ReminderRules {
  Sedentary: ReminderRule;
  Stand: ReminderRule;
  Eyes: ReminderRule;
  Typing: ReminderRule;
  Appdrift: ReminderRule;
  Back: ReminderRule;
  Water: ReminderRule;
  Late: ReminderRule;
}
export interface ReminderQuiet {
  WhenAway: boolean;
  WhenLocked: boolean;
  WhenPaused: boolean;
  /** 形如 "23:00-07:00"，可多条，支持跨零点。 */
  Dnd: string[];
}
/** 健康提醒（2.0.2 新增）。 */
export interface Reminders {
  IsEnabled: boolean;
  Style: ReminderStyle;
  Quiet: ReminderQuiet;
  Rules: ReminderRules;
}
/** `reminder_status()` 的返回。 */
export interface ReminderStatus {
  enabled: boolean;
  /** 键盘钩子在跑（「连续打字」才准）。 */
  keys: boolean;
  activeSecs: number;
  /** 现在正处在勿扰时段里。 */
  dnd: boolean;
  firedToday: number;
}
/** `reminder_log()` 的一条。 */
export interface ReminderFired {
  id: string;
  title: string;
  body: string;
  level: string;
  at: string;
  style: ReminderStyle;
}

export interface Config {
  Links: Link[];
  General: {
    IsStartatboot: boolean;
    Theme: number;
    ThemeColor: string;
    IsSaveWindowSize: boolean;
    WindowWidth: number;
    WindowHeight: number;
    /** Main window maximized when last closed / quit (new in 2.0; restored on start with IsSaveWindowSize). */
    IsWindowMaximized?: boolean;
    StartPage: number;
    IsStartupShowMainWindow: boolean;
    IndexPageFrequentUseNum: number;
    IndexPageMoreNum: number;
    IsWebEnabled: boolean;
    /** Leave apps on the ignore list out of statistics (new in 2.0, default true). */
    HideIgnoredInStats: boolean;
    /** Hidden log level ("debug" / "info" / "warn"); absent = default. No UI; kept as is on save. */
    LogLevel?: string;
  };
  Behavior: {
    IsSleepWatch: boolean;
    IgnoreProcessList: string[];
    IgnoreURLList: string[];
    IsWhiteList: boolean;
    ProcessWhiteList: string[];
  };
  /** 摄像头在座检测（2.0.1）；旧配置里没有这一节时后端补默认值。 */
  Presence: Presence;
  /** 健康提醒（2.0.2）；同样由后端补默认值。 */
  Reminders: Reminders;
  /** 定时闹钟（2.0.3）。 */
  Alarm: Alarm;
}

// ------------------------------------------------------------------ Apps page catalogue (design 14 §7)
/** "app" = 应用 tab, "site" = 网站 tab. */
export type CatalogKind = "app" | "site";
/** One app in the all-time list (every app with time recorded). Seconds everywhere. */
export interface CatalogRow {
  /** `app.totalTime` = `total`. */
  app: App;
  /** yyyy-MM-dd of the first / last day with time. */
  firstDay: string;
  lastDay: string;
  /** "yyyy-MM-dd HH:mm" = start of the last hour row + its seconds. */
  lastUsed: string;
  /** Distinct days with time. */
  days: number;
  /** All-time seconds. */
  total: number;
  /** Seconds in the period. */
  period: number;
  /** Seconds in the previous period (its last day cut at `prevCutHour` when live). */
  prev: number;
  /** 后台程序 (§7.5): hidden unless ⋯ 显示后台程序. */
  background: boolean;
  /** On the user's ignore list: hidden unless ⋯ 显示已忽略的. */
  ignored: boolean;
}
/** One site in the all-time list; `site.duration` = `total`. */
export interface SiteCatalogRow {
  site: WebSite;
  firstDay: string;
  lastDay: string;
  lastUsed: string;
  days: number;
  total: number;
  period: number;
  prev: number;
  /** 本机地址 (localhost, IP literal, chrome-extension…, about, file): hidden unless ⋯ 显示本机地址. */
  local: boolean;
  ignored: boolean;
  /** Title of the site's most-visited page (all time); "" when none has a title. The list's main text (14 §13). */
  topTitle: string;
}
/** 明细 feed (14 §13): one app's seconds in one clock hour. `hour` = "yyyy-MM-dd HH:00"; seconds 1..3600. */
export interface AppHourCell { hour: string; id: number; seconds: number }
/** Row visuals: `d30` = 30 daily seconds (oldest first, last = `end`), `hours` = 24 all-time seconds per hour of day. */
export interface Spark { id: number; d30: number[]; hours: number[] }
/** Ridgeline: `hours` = seconds at each hour summed over the window / `days`; `total` = seconds in the window. */
export interface HourProfileRow { id: number; hours: number[]; total: number }
/** `days` = recorded days in the window (the divisor; 平均/天 = total / days). Rows in request order. */
export interface HourProfiles { days: number; rows: HourProfileRow[] }
/** `hours` = clock hours in the window with >= minSecs. `app` (kind "app") or `site` (kind "site") is set. */
export interface CoNode { id: number; hours: number; app?: App; site?: WebSite }
/** `a` is before `b` in `nodes`. `hours` = shared clock hours in the window; `hoursIn` = those inside the sub-range (period). */
export interface CoPair { a: number; b: number; hours: number; hoursIn: number }
/** Nodes = top items by qualifying hours (most first); pairs = every node pair with >= 1 shared hour, most first.
 *  `activeHours` = hours where any item qualified. Background apps / local sites excluded unless includeHidden. */
export interface CoUse { nodes: CoNode[]; pairs: CoPair[]; activeHours: number }
/** A stop: `from` = last active day before it, `to` = first one after it, `days` = to − from (>= 45). */
export interface LifeGap { from: string; to: string; days: number }
/** Data up to `end` only. `months[i]` = seconds in month `month0 + i` (through the month of `end`). */
export interface Lifeline {
  id: number;
  first: string;
  last: string;
  days: number;
  total: number;
  months: number[];
  gaps: LifeGap[];
  app?: App;
  site?: WebSite;
}
/** `month0` = "yyyy-MM" of the first recorded month of this kind ("" when none); ids without data are skipped. */
export interface Lifelines { month0: string; rows: Lifeline[] }

// ------------------------------------------------------------------ Categories page (design 16 §10; tai-core categories.rs)
// Seconds everywhere; days "yyyy-MM-dd"; months "yyyy-MM". Category id 0 = 未分类 (a deleted category counts as 0).
// "Item" = the records with the same display name (lower case, no spaces): one row on screen, moved together.
/** One category over all time up to `end`. `first` / `last` = first / last day with >= 60 s ("" = never);
 *  `lastAny` = last day with any time (the unused grid's 上次 M/D). `members` = records filed there now (used or not).
 *  `months[i]` = seconds in month `month0 + i` (through the month of `end`). `topFirst` / `topLast` = the record with the
 *  most seconds in the category on `first` / `last` (0 = none). */
export interface CatLine {
  id: number;
  first: string;
  last: string;
  lastAny: string;
  total: number;
  members: number;
  months: number[];
  topFirst: number;
  topLast: number;
}
/** One item. `ids` most seconds first (`ids[0]` = icon / category / detail page). `catId` = category of `ids[0]`;
 *  `allUnc` = every record uncategorised. `months` like `CatLine.months`. */
export interface ItemLine {
  name: string;
  ids: number[];
  catId: number;
  allUnc: boolean;
  first: string;
  last: string;
  total: number;
  months: number[];
}
/** `first` / `last` = recorded days of this kind (sites: last browse record, may be days before `end`); "" = no data.
 *  `cats`: 未分类 (0) first, then every existing category by id. `items`: total >= minItem, most first. */
export interface CategoryTimeline { first: string; last: string; month0: string; cats: CatLine[]; items: ItemLine[] }
/** One recorded day (total > 0). `total < 60` = 没有记录. `top` = most seconds incl. 未分类 (ties: lower id, 0 wins);
 *  `named` = among named categories (0 when the day only has 未分类; `namedSecs` then = the 未分类 seconds). */
export interface DayTop { day: string; total: number; top: number; topSecs: number; named: number; namedSecs: number }
/** `years` = every year with data (oldest first); `first` / `last` = the kind's recorded days; `days` = recorded days
 *  of `year` up to `end`, in order (missing days = no record). */
export interface CategoryYear { year: number; years: number[]; first: string; last: string; days: DayTop[] }
/** 像 AI 里的 X: `catId` = the category named "AI", `exampleId` = its biggest member. */
export interface LikeHint { catId: number; exampleId: number }
/** 同目录多在 X (apps) / 同域名多在 X (sites, `domain` set): majority category of the categorised records sharing a
 *  folder key / registrable domain (ties → no hint); `n` = how many of them. */
export interface SameHint { catId: number; n: number; domain?: string }
/** One uncategorised record. `total` / `recent` (30 days ending `end`) seconds; `first` / `last` "" = never used.
 *  `group` = the uncategorised, listable records with the same display name, biggest first (absent when alone): show
 *  one row (`group[0]`), move them all. `installer` (apps) / `local` (sites) rows are not listed, only counted in the
 *  foot. `app` / `site` only for never-used records (not in the catalogue). */
export interface UncHint {
  id: number;
  name: string;
  total: number;
  recent: number;
  first: string;
  last: string;
  group?: number[];
  installer: boolean;
  local: boolean;
  like?: LikeHint;
  same?: SameHint;
  app?: App;
  site?: WebSite;
}
/** X几点用: 24 values each = seconds at that hour / `days` (recorded days of this kind in the window). `all` = every
 *  app / site; clock hours over 3600 s are scaled to 3600 s (both series alike). */
export interface CategoryHours { days: number; cat: number[]; all: number[] }
/** 同目录 / 同域名 candidate row: `ids` = same-display-name records, biggest first (`id` = `ids[0]`); `catId` = its
 *  category now; `viaId` = the member whose folder / domain it is in; `domain` for sites. */
export interface NearItem { id: number; ids: number[]; name: string; catId: number; viaId: number; domain?: string; total: number; lastDay: string }
/** 成员的变化: "first" = 开始用 (`day` = first day), "last" = 之后没再用 (last day), "swap" = `id` 接替了 `oldId`
 *  (`day` = the new one's first day). Newest first, at most 6. */
export interface MemberChange { kind: "first" | "last" | "swap"; id: number; oldId?: number; day: string }

// ------------------------------------------------------------------ Detail pages (round-2 design A; tai-core detail.rs)
// Seconds everywhere; dates "yyyy-MM-dd"; hours "yyyy-MM-dd HH" (the data is hour-granular only).
// 平时 (one definition, see lib/detail.ts USUAL_NOTE): hour / day bars = the 28 days before the period, used days only,
// P25–P75 band + median; month bars = the 12 months before, used months only; fewer than 3 → no band (null).
/** 平时 range of one bar. */
export interface DetailBand { lo: number; mid: number; hi: number }
/** t card. unit "hour" = a one-day period: 30 slots = that day 00–23 + next day 00–05 (keys "yyyy-MM-dd HH");
 *  "day" = periods up to 62 days (keys "yyyy-MM-dd"); "month" = longer (keys "yyyy-MM"). `values[i]` null = not reached
 *  yet. `band[i]` null = < 3 used days/months in the reference window `refFrom..refTo` (`refCount` used ones). */
export interface DetailTrend {
  unit: "hour" | "day" | "month";
  keys: string[];
  values: (number | null)[];
  band: (DetailBand | null)[];
  refFrom: string;
  refTo: string;
  refCount: number;
}
/** Headline. `prev` = previous period (cut like the list when live). `usual` (one-day periods only) = median used-day total
 *  of the 28 days before (cut at the current hour when live); null = < 3 used days or a longer period.
 *  `rank` among `ranked` items used >= 60 s in the period (background apps / local sites left out); `all` = their seconds. */
export interface DetailPeriod {
  total: number;
  prev: number;
  usual: number | null;
  rank: number | null;
  ranked: number;
  all: number;
  live: boolean;
  /** min(end, today). */
  pend: string;
}
/** Day-view icon strip cell: the top other app (or site, for browsers / site pages) of that trend slot. */
export interface LaneCell { id: number; secs: number }
export interface DetailRun { start: string; hours: number; secs: number }
/** `periodCount/periodSecs` = runs that start inside the period. */
export interface RunBin { count: number; secs: number; periodCount: number; periodSecs: number }
/** f card 一次连着用多久: runs of consecutive clock hours with >= 5 min each. bins = 1 h, 2 h, 3 h, 4–5 h, 6 h+.
 *  Window `from..to`: 30 days (periods <= 7 days), 90 days (<= 62 days), all history (longer). A run >= 8 h may be
 *  "挂着没关". */
export interface DetailRuns { from: string; to: string; bins: RunBin[]; periodRuns: DetailRun[] }
/** One gantt row: `hours` = 24 values from 06:00 of `key` to 05:00 the next day (year view: key "yyyy-MM", summed per
 *  hour of day). `reference` = not in the period (day view: the comparison days, newest first; a live week: days before). */
export interface GanttRow { key: string; hours: number[]; total: number; reference: boolean }
/** c card. `usualStart/usualEnd` = most common first / last+1 hour with >= 5 min on the 6→30 axis (24 = 次日 0 点),
 *  counted over `from..to` (30 days for periods <= 7 days, else the period; 90 days when < 8 used days). */
export interface DetailGantt { rows: GanttRow[]; usualStart: number | null; usualEnd: number | null; from: string; to: string }
/** `hours` = own in-use hours where this item was in use too; `base` = the same share in the 90 days before `from`
 *  (平时 tick), null = < 4 own hours there. Ids are apps (app page) or site-group ids (site page). */
export interface CoRow { id: number; hours: number; base: number | null }
/** 常和它一起用的 / 同时在看的网站. `light` = too few >= 5 min (sites 3 min) hours: any use counted (partners >= 60 s).
 *  Window = the period, or 30 / 90 days back from its end until >= 6 partners have >= 2 hours. Top 14. */
export interface CoList { hours: number; light: boolean; from: string; to: string; baseHours: number; rows: CoRow[] }
/** 全部记录 facts (ignore the period). first/last = "yyyy-MM-dd HH". longestGap.days = idle days between two used days.
 *  peakHour = start of the 3-hour window with most time, peakShare 0–1. rank in `rankYear` (year of the period end).
 *  last30 = the 30×24 hours up to now, prev30 = the 30 days before that. */
export interface DayRun { from: string; to: string; days: number }
export interface DetailFacts {
  first: string;
  last: string;
  total: number;
  days: number;
  span: number;
  avg: number;
  bestDay: string;
  bestSecs: number;
  longestRun: DayRun | null;
  currentRun: DayRun | null;
  longestGap: DayRun | null;
  peakHour: number;
  peakShare: number;
  rankYear: number;
  rank: number | null;
  ranked: number;
  last30: number;
  prev30: number;
}
/** 热力图 时段: one row per week (Monday `start`), seconds per hour of day summed over the week. 26 weeks back from the
 *  period end (periods > 182 days: the period's weeks, at most 53). 日历 mode uses `day0` + `daily`. */
export interface HeatWeek { start: string; hours: number[] }
/** A stop >= 45 days: `from` = last used day, `to` = next used day (ongoing: data end + 1), `days` = to − from. */
export interface DetailStop { from: string; to: string; days: number; ongoing: boolean }
export interface IdSecs { id: number; secs: number; local: boolean }
/** Browsers only: sites seen in the hours where only this browser was open (估算). `sites` = site groups, top 60. */
export interface DetailInside { browserSecs: number; webSecs: number; sites: IdSecs[]; count: number }
/** Non-browsers: share of all app time (each hour capped at 1 h). 12 Monday weeks ending in the period's week, or the
 *  period's months (unit "month"). */
export interface SharePoint { from: string; to: string; secs: number; all: number; inPeriod: boolean }
export interface HourCell { day: string; hour: number; secs: number }
export interface AppDetail {
  app: App;
  browser: boolean;
  /** 少用应用 layout (间隔条码 + 全历史点阵): < 10 min a week lately. */
  light: boolean;
  facts: DetailFacts;
  period: DetailPeriod;
  trend: DetailTrend;
  /** Same length as trend.keys for unit "hour", else []. Ids: `laneKind`. */
  lanes: (LaneCell | null)[];
  laneKind: "app" | "site";
  runs: DetailRuns;
  gantt: DetailGantt;
  co: CoList;
  heat: HeatWeek[];
  /** Seconds per day from `day0` (first used day) to today: calendar, yearly cumulative lines, intervals. */
  day0: string;
  daily: number[];
  stops: DetailStop[];
  inside: DetailInside | null;
  share: SharePoint[];
  /** Every used hour (light apps only, else []). */
  hoursAll: HourCell[];
  /** Details of every app / site id referenced above. */
  apps: App[];
  sites: WebSite[];
  /** 关联计时: seconds credited through a link group (period / all time). Never part of any total. */
  linked: { period: number; total: number };
}
export interface SiteMember { id: number; domain: string; secs: number }
/** 新网页还是回头看: one column per month (10, or 9 + "period" for day / week periods; a year: its 12 months).
 *  new = time on URLs first seen inside the column. `isPeriod` = the selected period's column(s). */
export interface NewOldCol {
  key: string;
  from: string;
  to: string;
  newSecs: number;
  oldSecs: number;
  newUrls: number;
  oldUrls: number;
  isPeriod: boolean;
  future: boolean;
}
/** Pages with the same cleaned title are one row. `hours` = distinct clock hours; `last` = "yyyy-MM-dd HH:00:00". */
export interface PageRow { title: string; url: string; secs: number; hours: number; last: string; section: string }
/** Section keys: "/" (首页), "/video" (first path segment), "@动态" (a sub-domain). `label` = tab name or "" (no plain name). */
export interface PageSection { key: string; label: string; secs: number }
/** Per-URL totals in the period: < 1 min, 1–5, 5–20, 20 min+; ref = 90 days before (>= 15 URLs, not month unit) or all before. */
export interface UrlBin { count: number; secs: number; refCount: number; refSecs: number }
export interface UrlBins { bins: UrlBin[]; refFrom: string; refTo: string }
/** Browser of each hour the site was seen: appId > 0 that browser, 0 = several, -1 = none matched. */
export interface BrowserShare { appId: number; secs: number }
export interface SiteDetail {
  /** The requested site; `duration` = this page's all-time seconds. */
  site: WebSite;
  /** Main domain, e.g. "bilibili.com". */
  domain: string;
  /** The site is its main domain's root: sub-domains are counted (`members`). */
  grouped: boolean;
  members: SiteMember[];
  /** Last recorded web hour "yyyy-MM-dd HH" (the extension can stop earlier than the app). */
  dataEnd: string;
  facts: DetailFacts;
  period: DetailPeriod;
  trend: DetailTrend;
  lanes: (LaneCell | null)[];
  runs: DetailRuns;
  gantt: DetailGantt;
  co: CoList;
  heat: HeatWeek[];
  day0: string;
  daily: number[];
  stops: DetailStop[];
  newOld: NewOldCol[];
  /** Period pages (top 300) and the all-time top 40. */
  pages: PageRow[];
  pagesAll: PageRow[];
  urlCount: number;
  urlCountAll: number;
  sections: PageSection[];
  sectionsAll: PageSection[];
  urlBins: UrlBins;
  browsers: BrowserShare[];
  apps: App[];
  sites: WebSite[];
}

/** Period arguments of appDetail / siteDetail (= lib/catalog catalogRange: prevCutHour only when live). */
export interface DetailQuery { start: string; end: string; prevStart: string; prevEnd: string; prevCutHour: number | null }
export type SeriesKind = "hour" | "day" | "month";
export type ListName = "ignoreProcess" | "ignoreUrl" | "whiteList";

export const isTauri = "__TAURI_INTERNALS__" in window;

function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return invoke<T>(cmd, args);
}

export const api = {
  status: () => call<Status>("get_status"),
  /** Pause (true) / resume (false) recording; resolves with the status after the tracker applied it. */
  setPaused: (paused: boolean) => call<Status>("set_paused", { paused }),
  config: () => call<Config>("get_config"),
  saveConfig: (config: Config) => call<void>("save_config", { config }),
  /** `retry`: start the extension server again first when it should run but does not. */
  info: (retry = false) => call<AppInfo>("app_info", { retry }),

  /** `includeIgnored`: also apps left out of statistics (「统计里不算已忽略的应用」), for the 明细 charts. */
  appUsage: (start: string, end: string, take?: number, skip?: number, includeIgnored?: boolean) =>
    call<AppUsage[]>("app_usage", { start, end, take, skip, includeIgnored }),
  appUsageInHour: (hour: string) => call<AppUsage[]>("app_usage_in_hour", { hour }),
  appSummary: (start: string, end: string, prevStart: string, prevEnd: string) =>
    call<Summary>("app_summary", { start, end, prevStart, prevEnd }),
  appSeries: (kind: SeriesKind, start: string, end: string, appId?: number) =>
    call<Bucket[]>("app_series", { kind, start, end, appId }),
  categorySeries: (kind: SeriesKind, start: string, end: string) =>
    call<CategoryBucket[]>("category_series", { kind, start, end }),
  categoryTotals: (start: string, end: string) => call<CategoryTotal[]>("category_totals", { start, end }),
  allApps: () => call<App[]>("all_apps"),
  app: (id: number) => call<App | null>("get_app", { id }),
  appsByCategory: (categoryId: number) => call<App[]>("apps_by_category", { categoryId }),
  setAppCategory: (appIds: number[], categoryId: number) => call<void>("set_app_category", { appIds, categoryId }),
  setAppAlias: (appId: number, alias: string) => call<void>("set_app_alias", { appId, alias }),
  clearApp: (appId: number, month?: string) => call<void>("clear_app", { appId, month }),
  appIgnoreState: (process: string, exePath: string) => call<IgnoreState>("app_ignore_state", { process, exePath }),
  appsIgnored: (apps: [string, string][]) => call<boolean[]>("apps_ignored", { apps }),
  setListEntry: (list: ListName, value: string, on: boolean) => call<void>("set_list_entry", { list, value, on }),
  addToLink: (linkName: string, process: string) => call<void>("add_to_link", { linkName, process }),

  categories: () => call<Category[]>("categories"),
  saveCategory: (category: Category) => call<number>("save_category", { category }),
  deleteCategory: (id: number) => call<void>("delete_category", { id }),

  siteUsage: (start: string, end: string, take?: number, skip?: number) =>
    call<SiteUsage[]>("site_usage", { start, end, take, skip }),
  siteUsageInHour: (hour: string) => call<SiteUsage[]>("site_usage_in_hour", { hour }),
  /** Top app/site of every hour in `start`..`end` (yyyy-MM-dd, inclusive), one row per `bucket`.
   *  One batched call; use "day" up to ~45 days, "week" up to ~a year, "month" beyond. */
  hourTops: (kind: HourTopsKind, start: string, end: string, bucket: HourTopsBucket) =>
    call<HourTops>("insight_hour_tops", { kind, start, end, bucket }),
  webSummary: (start: string, end: string, prevStart: string, prevEnd: string) =>
    call<WebSummary>("web_summary", { start, end, prevStart, prevEnd }),
  webSeries: (kind: SeriesKind, start: string, end: string, siteId?: number) =>
    call<Bucket[]>("web_series", { kind, start, end, siteId }),
  webCategorySeries: (start: string, end: string) => call<CategoryBucket[]>("web_category_series", { start, end }),
  webCategoryTotals: (start: string, end: string) => call<CategoryTotal[]>("web_category_totals", { start, end }),
  site: (id: number) => call<WebSite | null>("get_site", { id }),
  pageVisits: (start: string, end: string, siteId: number) => call<PageVisit[]>("page_visits", { start, end, siteId }),
  allSites: () => call<WebSite[]>("all_sites"),
  sitesByCategory: (categoryId: number) => call<WebSite[]>("sites_by_category", { categoryId }),
  setSiteCategory: (siteIds: number[], categoryId: number) => call<void>("set_site_category", { siteIds, categoryId }),
  setSiteAlias: (siteId: number, alias: string) => call<void>("set_site_alias", { siteId, alias }),
  clearSite: (siteId: number) => call<void>("clear_site", { siteId }),
  urlIgnoreState: (domain: string) => call<IgnoreState>("url_ignore_state", { domain }),
  webCategories: () => call<WebCategory[]>("web_categories"),
  saveWebCategory: (category: WebCategory) => call<number>("save_web_category", { category }),
  deleteWebCategory: (id: number) => call<void>("delete_web_category", { id }),

  // ---- Apps page (design 14). Dates yyyy-MM-dd, inclusive.
  /** Every app ever recorded, newest `lastUsed` first. `prevCutHour` only for a live period (hours < cut of prevEnd). */
  appCatalog: (start: string, end: string, prevStart: string, prevEnd: string, prevCutHour?: number | null) =>
    call<CatalogRow[]>("app_catalog", { start, end, prevStart, prevEnd, prevCutHour: prevCutHour ?? null }),
  siteCatalog: (start: string, end: string, prevStart: string, prevEnd: string, prevCutHour?: number | null) =>
    call<SiteCatalogRow[]>("site_catalog", { start, end, prevStart, prevEnd, prevCutHour: prevCutHour ?? null }),
  /** Batch for visible rows (~40 ids). Output in `ids` order. */
  catalogSparks: (kind: CatalogKind, ids: number[], end: string) => call<Spark[]>("catalog_sparks", { kind, ids, end }),
  hourProfiles: (kind: CatalogKind, ids: number[], start: string, end: string) =>
    call<HourProfiles>("insight_hour_profiles", { kind, ids, start, end }),
  /** 常一起用的. Window [start, end]; `hoursIn` counted inside [subStart, subEnd]. minSecs 300 apps / 180 sites. */
  coUse: (kind: CatalogKind, start: string, end: string, subStart: string, subEnd: string, minSecs: number, top = 8, includeHidden = false) =>
    call<CoUse>("insight_co_use", { kind, start, end, subStart, subEnd, minSecs, top, includeHidden }),
  lifelines: (kind: CatalogKind, ids: number[], end: string) => call<Lifelines>("insight_lifelines", { kind, ids, end }),
  /** 很久没用 rows: last day > 60 days before `end`, total >= minTotal s, biggest first (background / local excluded). */
  stoppedItems: (kind: CatalogKind, end: string, minTotal = 1800, take = 3) =>
    call<Lifelines>("insight_stopped", { kind, end, minTotal, take }),
  /** 明细 feed, 应用 tab: every (clock hour, app) with >= 1 s in [start, end]; newest hour first, most seconds first.
   *  (网站 tab pages: insights.webHistory, paged.) */
  appHourCells: (start: string, end: string) => call<AppHourCell[]>("app_hour_cells", { start, end }),
  // ---- Detail pages (lib/detail.ts). Pass detailArgs(sel) from lib/detail.ts.
  appDetail: (appId: number, a: DetailQuery) => call<AppDetail>("app_detail", { appId, ...a }),
  siteDetail: (siteId: number, a: DetailQuery) => call<SiteDetail>("site_detail", { siteId, ...a }),
  // ---- Categories page (design 16 §10, lib/categories.ts). Period sums come from appCatalog / siteCatalog.
  /** All-time category lines + items >= minItem s (20 h apps / 10 h sites for 分类大事记; 1 h is plenty). Sites are
   *  memoised in tai-core until the next write, so calling it after uncategorizedHints is cheap. */
  categoryTimeline: (kind: CatalogKind, end: string, minItem = 3600) =>
    call<CategoryTimeline>("category_timeline", { kind, end, minItem }),
  /** Day tops of one year (data up to `end`). */
  categoryYear: (kind: CatalogKind, year: number, end: string) => call<CategoryYear>("category_year", { kind, year, end }),
  /** Every uncategorised record, biggest first (installers / local sites included, flagged). Cache until the next move. */
  uncategorizedHints: (kind: CatalogKind, end: string) => call<UncHint[]>("uncategorized_hints", { kind, end }),
  categoryHours: (kind: CatalogKind, catId: number, start: string, end: string) =>
    call<CategoryHours>("category_hours", { kind, catId, start, end }),
  categoryNear: (kind: CatalogKind, catId: number) => call<NearItem[]>("category_near", { kind, catId }),
  categoryChanges: (kind: CatalogKind, catId: number, end: string) =>
    call<MemberChange[]>("category_changes", { kind, catId, end }),
  /** Batch move for either kind (undo = call again per original category). */
  setCategory: (kind: CatalogKind, ids: number[], categoryId: number) =>
    kind === "app" ? call<void>("set_app_category", { appIds: ids, categoryId }) : call<void>("set_site_category", { siteIds: ids, categoryId }),

  // ---- 从 1.x 导入 (components/LegacyImport.vue)
  legacyStatus: () => call<LegacyStatus>("legacy_status"),
  legacyScan: () => call<LegacyCandidate[]>("legacy_scan"),
  /** Validate a picked folder; rejects with "这个文件夹里没有 Tai 1.x 的数据". */
  legacyInspect: (dir: string) => call<LegacyCandidate>("legacy_inspect", { dir }),
  /** Rejects with a short Chinese message that says whether 2.0's records were kept, restored or left broken. */
  legacyImport: (dir: string) => call<LegacyImportResult>("legacy_import", { dir }),
  legacyDismiss: () => call<void>("legacy_dismiss"),
  /** false = Windows refused (no admin rights) or sandbox. */
  legacyDisableAutostart: () => call<boolean>("legacy_disable_autostart"),

  // ---- 摄像头在座检测 (2.0.1, tai-core presence.rs)
  presenceState: () => call<PresenceSnap>("presence_state"),
  /** 系统里的摄像头列表（含每台支持的格式；`false` 只列名字，不开设备）。 */
  presenceDevices: (formats = true) => call<PresenceCam[]>("presence_devices", { formats }),
  /** 抓一帧存成标定底图（阻塞到拍完）。失败时 reject 一句中文原因。 */
  presenceSnapshot: () => call<PresenceSnapshot>("presence_snapshot"),
  /** 立刻按当前区域测一帧。 */
  presenceCheck: () => call<PresenceSnap>("presence_check"),

  // ---- 健康提醒 (2.0.2, tai-core reminders.rs)
  reminderStatus: () => call<ReminderStatus>("reminder_status"),
  /** 今天已经提醒过什么（倒序，只存在内存里，重启即清）。 */
  reminderLog: () => call<ReminderFired[]>("reminder_log"),
  reminderSnooze: (id: string, mins: number) => call<void>("reminder_snooze", { id, mins }),
  reminderAck: (id: string) => call<void>("reminder_ack", { id }),
  /** 只收起当前弹层，不记冷却（设置页「收起当前提醒」）。 */
  reminderHide: () => call<void>("reminder_hide"),
  /** 用给定样式弹一条示例提醒（省略 = 用配置里存的那套）。 */
  reminderPreview: (style?: ReminderStyle | null) => call<boolean>("reminder_preview", { style: style ?? null }),

  // ---- 定时闹钟 (2.0.3, tai-core alarms.rs)
  /** 每条闹钟的下一次时刻 + cron 校验说明。 */
  alarmStatus: () => call<AlarmRow[]>("alarm_status"),
  /** 输入框旁边那句「下次：…」（解析失败也是中文一句）。 */
  alarmHint: (cron: string) => call<string>("alarm_hint", { cron }),
  alarmClose: (ids: number[], hush: boolean, card: boolean) => call<void>("alarm_close", { ids, hush, card }),
  alarmPreview: (idx: number) => call<boolean>("alarm_preview", { idx }),

  clearRange: (start: string, end: string) => call<void>("clear_range", { start, end }),
  ignoredData: () => call<IgnoredData>("ignored_data"),
  clearIgnored: () => call<IgnoredData>("clear_ignored"),
  exportData: (dir: string, start: string, end: string) => call<string[]>("export_data", { dir, start, end }),
  openPath: (path: string) => call<void>("open_path", { path }),
  revealInFolder: (path: string) => call<void>("reveal_in_folder", { path }),
  openUrl: (url: string) => call<void>("open_url", { url }),
  quit: () => call<void>("quit"),
  /** Write a frontend error / warning to the log file (the backend clips and rate-limits it). */
  logFrontend: (level: "error" | "warn" | "info", message: string) => call<void>("log_frontend", { level, message }),
  /** Version, system, switches (counts only) and the last 200 log lines, for 复制诊断信息. */
  diagnosticsText: () => call<string>("diagnostics_text"),
};

/** URL for an icon stored as a path relative to the data root (`AppIcons\x.png`, `WebFavicons\y.ico`). */
export function iconUrl(file: string | undefined | null): string {
  if (!file) return "";
  const emoji = file.match(/Emoji\/\((\d+)\)\.png$/);
  if (emoji) return `/emoji/${emoji[1]}.png`;
  const norm = file.replace(/\\/g, "/");
  const i = Math.max(norm.lastIndexOf("AppIcons/"), norm.lastIndexOf("WebFavicons/"));
  if (i < 0) return "";
  const rel = norm.slice(i);
  return isTauri ? convertFileSrc(rel, "taiicon") : "";
}

/** 标定底图的 URL（`Presence/calibrate.png`，后端对这一路径回 no-store，加 # 让 <img> 每次重画）。 */
export function presenceImageUrl(): string {
  return isTauri ? convertFileSrc("Presence/calibrate.png", "taiicon") : "";
}

/** Category icons are stored as the C# pack URI so the old app can still read them. */
export const emojiIconFile = (n: number) => `pack://application:,,,/Tai;component/Resources/Emoji/(${n}).png`;
export const EMOJI_COUNT = 44;
