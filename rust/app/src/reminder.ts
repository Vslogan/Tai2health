// 提醒弹层的入口（独立窗口，不加载主界面那套壳）。
//
// 显示什么、什么时候消失都由 Rust 侧决定：这里只把 `reminder:show` 的 payload 画出来，并把按钮点回去。
// 两种来源共用一个窗口：健康提醒（kind=reminder）和定时闹钟（kind=alarm，带倒计时数字）。
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

interface Payload {
  /** reminder | alarm */
  kind: string;
  id: string;
  /** 闹钟条目下标（kind=alarm 时有值，健康提醒为 null）。 */
  idx: number | null;
  /** 同一分钟多条一起到点时是合并弹层：一次确认要把这些都算掉。 */
  ids?: number[] | null;
  title: string;
  body: string;
  /** info / warn / alert：只影响左边那条色带。 */
  level: string;
  at: string;
  form: string;
  opacity: number;
  seconds: number;
  progress: boolean;
  /** 必须点按钮才关得掉（遮罩硬模式、闹钟的手动模式）。 */
  ackOnly: boolean;
  /** 不自动消失。 */
  sticky: boolean;
  /** 倒计时数字（mm:ss），有值时画成大字号并本地走秒。 */
  countdown: string | null;
  /** 一行说明（闹钟的 cron 人话版）。 */
  hint?: string;
}

const root = document.getElementById("root");
const ACCENT: Record<string, string> = { info: "#5b8cff", warn: "#efa03a", alert: "#e5574f" };
/** 健康提醒「稍后」按下去默认静音几分钟。 */
const LATER_MINS = 10;

function esc(v: string): string {
  return v.replace(
    /[&<>"']/g,
    (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c] ?? c,
  );
}

let current: Payload | null = null;
let ticker: number | undefined;

function clear() {
  current = null;
  if (ticker) {
    window.clearInterval(ticker);
    ticker = undefined;
  }
  if (root) root.innerHTML = "";
}

/** 按钮点下去：本地先收掉（Rust 侧销毁窗口），命令失败也不该把东西留在屏幕上。 */
function act(kind: "ack" | "later") {
  const p = current;
  clear();
  if (!p) return;
  if (p.kind === "alarm") {
    // 倒计时卡片上的「知道了」= 只收卡片（到点照样响）；「安静到下次」= 本次一起静音。
    const ids = p.ids?.length ? p.ids : p.idx == null ? [] : [p.idx];
    // 只有「还在倒计时的卡片」需要记 dismiss；已经响过的那条点掉就算完了（不然会把下一次的卡片也静音）。
    const card = p.id.startsWith("alarm-card");
    invoke("alarm_close", { ids, hush: kind === "later", card }).catch(() => undefined);
    return;
  }
  invoke(kind === "ack" ? "reminder_ack" : "reminder_snooze", kind === "ack" ? { id: p.id } : { id: p.id, mins: LATER_MINS }).catch(
    () => undefined,
  );
}

function mmss(total: number): string {
  const s = Math.max(0, total);
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = s % 60;
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${String(sec).padStart(2, "0")}` : `${String(m).padStart(2, "0")}:${String(sec).padStart(2, "0")}`;
}

/** "04:12" / "1:02:05" -> 秒数（本地继续走）。 */
function parseMmss(v: string): number {
  const parts = v.split(":").map((x) => Number(x) || 0);
  if (parts.length === 3) return parts[0] * 3600 + parts[1] * 60 + parts[2];
  if (parts.length === 2) return parts[0] * 60 + parts[1];
  return 0;
}

function render(f: Payload) {
  if (!root) return;
  clear();
  current = f;
  const form = f.form === "sheet" || f.form === "card" ? f.form : "banner";
  const accent = ACCENT[f.level] ?? ACCENT.info;
  const isAlarm = f.kind === "alarm";
  const showX = f.ackOnly ? "" : `<button class="x" data-act="ack" title="${isAlarm ? "关闭" : "知道了"}">✕</button>`;
  // 按钮跟着语义走：倒计时卡片没什么可「确认」的，只留「安静到下次」（✕ = 只收卡片，到点照响）；
  // 到点那条才需要「知道了」。健康横幅本来就没有按钮（不挡手，看完自己走）。
  const isCard = isAlarm && f.id.startsWith("alarm-card");
  const buttons: { act: "ack" | "later"; label: string; primary?: boolean }[] = [];
  if (isCard) buttons.push({ act: "later", label: "安静到下次", primary: true });
  else if (isAlarm) buttons.push({ act: "ack", label: "知道了", primary: true });
  else {
    buttons.push({ act: "later", label: `稍后 ${LATER_MINS} 分钟` });
    buttons.push({ act: "ack", label: "知道了", primary: true });
  }
  const acts =
    form === "banner" || !buttons.length
      ? ""
      : `<div class="acts">${buttons
          .map((b) => `<button${b.primary ? ' class="primary"' : ""} data-act="${b.act}">${esc(b.label)}</button>`)
          .join("")}</div>`;
  const dur = Math.max(1, f.seconds);
  const cd = f.countdown ? `<div class="cd">${esc(f.countdown)}</div>` : "";
  const hint = f.countdown || !f.hint ? "" : `<div class="hintl">${esc(f.hint)}</div>`;
  root.innerHTML = `
    <div class="wrap ${form}${f.ackOnly ? " hard" : ""}" style="--accent:${esc(accent)};--op:${Number(f.opacity) || 0.96}">
      <div class="panel">
        <div class="rail"></div>
        <div class="txt">
          <div class="head"><span class="ttl">${esc(f.title)}</span><span class="at">${esc(f.at)}</span></div>
          ${cd}
          <p class="bdy">${esc(f.body)}</p>
          ${hint}
          ${f.ackOnly ? `<div class="tip">这条必须点「知道了」才会走</div>` : ""}
        </div>
        ${showX}
        ${acts}
        <div class="prog" ${f.progress && f.seconds > 0 ? "" : 'style="display:none"'}><i></i></div>
      </div>
    </div>`;

  const bar = root.querySelector<HTMLElement>(".prog i");
  if (bar) bar.style.animationDuration = `${dur}s`;
  root.querySelectorAll<HTMLButtonElement>("button[data-act]").forEach((b) => {
    b.addEventListener("click", (e) => {
      e.stopPropagation();
      act(b.dataset.act === "later" ? "later" : "ack");
    });
  });
  const wrap = root.querySelector<HTMLElement>(".wrap");
  if (wrap && form === "sheet" && !f.ackOnly) wrap.addEventListener("click", () => act("ack"));
  const primary = root.querySelector<HTMLButtonElement>("button.primary");
  if ((form === "sheet" || f.ackOnly) && primary) primary.focus();

  // 倒计时：Rust 每秒也会推一次，但本地走秒看起来才顺。
  if (f.countdown) {
    let left = parseMmss(f.countdown);
    const el = root.querySelector<HTMLElement>(".cd");
    ticker = window.setInterval(() => {
      left = Math.max(0, left - 1);
      if (el) el.textContent = mmss(left);
      if (left === 0 && ticker) window.clearInterval(ticker);
    }, 1000);
  }
}

window.addEventListener("keydown", (e) => {
  if (!current) return;
  // ackOnly = 必须点按钮（硬遮罩 / 手动闹钟）：键盘后门一概不留，但按钮永远是关得掉的。
  if (current.ackOnly) return;
  if (e.key === "Escape") {
    e.preventDefault();
    act("ack");
  } else if (e.key === "Enter" && !(e.target instanceof HTMLButtonElement && e.target.dataset.act === "later")) {
    e.preventDefault();
    act("ack");
  }
});

listen<Payload>("reminder:show", (e) => render(e.payload)).catch(() => undefined);
listen("reminder:hide", () => clear()).catch(() => undefined);

// 窗口是在有东西要看之后才建的，可能比监听注册更早：主动要一次当前内容，免得漏掉第一条。
invoke("reminder_current")
  .then((v) => {
    if (v) render(v as Payload);
  })
  .catch(() => undefined);
