// 提醒弹层的入口（独立窗口，不加载主界面那套壳）。
//
// 显示什么、什么时候消失都由 Rust 侧决定：这里只负责把 `reminder:show` 的 payload 画出来，
// 并把按钮点出来（`reminder_ack` / `reminder_snooze`）。所以关掉 JavaScript 也最多是「看不到进度条」。
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

interface Payload {
  id: string;
  title: string;
  body: string;
  /** info / warn / alert：只影响左边那条色带。 */
  level: string;
  at: string;
  form: string;
  opacity: number;
  seconds: number;
  progress: boolean;
  hard: boolean;
}

const root = document.getElementById("root");
const ACCENT: Record<string, string> = { info: "#5b8cff", warn: "#efa03a", alert: "#e5574f" };
/** 「稍后」按下去默认静音几分钟。 */
const LATER_MINS = 10;

function esc(v: string): string {
  return v.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c] ?? c);
}

let current = "";

function clear() {
  current = "";
  if (root) root.innerHTML = "";
}

function act(kind: "ack" | "later") {
  const id = current;
  clear();
  // 先本地收掉，Rust 侧的销毁只是走个流程；命令失败也不该把东西留在屏幕上。
  invoke(kind === "ack" ? "reminder_ack" : "reminder_snooze", kind === "ack" ? { id } : { id, mins: LATER_MINS }).catch(
    () => undefined,
  );
}

function render(f: Payload) {
  if (!root) return;
  current = f.id;
  const form = f.form === "sheet" || f.form === "card" ? f.form : "banner";
  const accent = ACCENT[f.level] ?? ACCENT.info;
  const showX = f.hard ? "" : `<button class="x" data-act="ack" title="知道了">✕</button>`;
  const bar =
    form === "sheet" ? "" : `<div class="prog" ${f.progress && f.seconds > 0 ? "" : 'style="display:none"'}><i></i></div>`;
  const dur = Math.max(1, f.seconds);
  root.innerHTML = `
    <div class="wrap ${form}${f.hard ? " hard" : ""}" style="--accent:${esc(accent)};--op:${Number(f.opacity) || 0.96}">
      <div class="panel">
        <div class="rail"></div>
        <div class="txt">
          <div class="head"><span class="ttl">${esc(f.title)}</span><span class="at">${esc(f.at)}</span></div>
          <p class="bdy">${esc(f.body)}</p>
          ${form === "sheet" ? `<div class="tip">${f.hard ? "按 Esc 或点「知道了」继续工作" : "点空白处也能关掉"}</div>` : ""}
        </div>
        ${showX}
        <div class="acts">
          <button data-act="later">稍后 ${LATER_MINS} 分钟</button>
          <button class="primary" data-act="ack">知道了</button>
        </div>
        ${bar}
      </div>
    </div>`;
  const prog = root.querySelector<HTMLElement>(".prog i");
  if (prog) prog.style.animationDuration = `${dur}s`;

  root.querySelectorAll<HTMLButtonElement>("button[data-act]").forEach((b) => {
    b.addEventListener("click", (e) => {
      e.stopPropagation();
      act(b.dataset.act === "later" ? "later" : "ack");
    });
  });
  // 遮罩：点空白处 = 知道了（硬模式不给这个后门，只能点按钮）
  const wrap = root.querySelector<HTMLElement>(".wrap");
  if (wrap && form === "sheet" && !f.hard) {
    wrap.addEventListener("click", () => act("ack"));
  }
  const primary = root.querySelector<HTMLButtonElement>("button.primary");
  if (form === "sheet" && primary) primary.focus();
}

window.addEventListener("keydown", (e) => {
  if (!current) return;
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

// 窗口是在有提醒之后才建的，可能比监听注册更早：主动要一次当前状态，免得漏掉第一条。
invoke("reminder_current")
  .then((v) => {
    if (v) render(v as Payload);
  })
  .catch(() => undefined);
