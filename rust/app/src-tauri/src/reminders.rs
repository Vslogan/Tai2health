//! 健康提醒的外壳层：把 core 状态机说出来的话变成屏幕上的东西。
//!
//! 一条工作线程 + 一个按需创建的无边框窗口（`reminder.html`，前端是独立入口，不带主界面那套壳）：
//! - `banner` 角落横幅：不抢焦点（`WS_EX_NOACTIVATE`），到点自己走；
//! - `card` 置顶卡片：也不抢焦点，但带按钮，鼠标可以点；
//! - `sheet` 遮罩：盖住工作区，能抢焦点；`hard` 则必须点掉；
//! - `os` 系统通知：托盘气泡，发不出去（通知被系统关了）就退回 `banner`。
//!
//! 窗口只在有东西要看时存在，关掉即销毁；什么时候该提醒全在 core，这里只负责显示和收按钮。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use chrono::{NaiveDateTime, Timelike};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Value};
use tai_core::alarms::{self, Item as AlarmItem};
use tai_core::config::Style;
use tai_core::reminders::Fired;
use tai_core::tracker::Shared;
use tauri::window::Color;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};

use crate::AppState;

/// 提醒窗口的 label（capabilities 里也要出现这个名字，否则页面没有 IPC 权限）。
const LABEL: &str = "reminder";
/// 工作线程的轮询间隔：决定自动消失的精度，也决定按下按钮后的反应速度。
const POLL: Duration = Duration::from_millis(120);
/// 配置里尺寸填 0 时的兜底大小（逻辑像素）。
const DEF_W: i32 = 392;
const DEF_H: i32 = 148;

/// 一次要显示的东西：页面用的 payload + 决定窗口行为的样式。
/// `kind` 用来避免闹钟把健康提醒挤掉之后又被自己的 Clear 收走。
struct Popup {
    payload: Value,
    style: Style,
    kind: &'static str,
}

enum Msg {
    Show(Box<Fired>),
    Popup(Box<Popup>),
    Hide,
    /// 只收掉某一类弹层（闹钟改配置时不该顺手把健康横幅关掉）。
    HideKind(&'static str),
    Quit,
}

/// 可克隆的句柄：命令、core 回调、托盘都通过它跟工作线程说话（只塞队列，绝不阻塞调用方）。
#[derive(Clone, Default)]
pub struct ReminderHost {
    tx: Arc<Mutex<Option<Sender<Msg>>>>,
    quit: Arc<AtomicBool>,
    worker: Arc<Mutex<Option<JoinHandle<()>>>>,
    /// 屏幕上现在是什么（新建的 webview 可能错过 `emit`，自己来要一次）。
    last: Arc<Mutex<Option<Value>>>,
}

impl ReminderHost {
    /// 起工作线程（`setup` 里调用一次）。线程本身不建窗口，收到提醒才建，平时几乎不耗资源。
    pub fn start(app: &AppHandle) -> Self {
        let host = Self::default();
        let (tx, rx) = std::sync::mpsc::channel::<Msg>();
        *host.tx.lock() = Some(tx);
        let quit = host.quit.clone();
        let shared = app.state::<AppState>().shared.clone();
        let alarms = app.state::<AppState>().alarms.clone();
        let w = Worker {
            app: app.clone(),
            shared,
            alarms,
            rx,
            until: None,
            hard: false,
            kind: "",
            next_alarm: Instant::now(),
            balloon: Default::default(),
            last: host.last.clone(),
        };
        match std::thread::Builder::new().name("tai-reminders".into()).spawn(move || w.run(quit)) {
            Ok(j) => *host.worker.lock() = Some(j),
            Err(e) => log::error!("reminder worker failed to start: {e}"),
        }
        host
    }

    fn send(&self, m: Msg) {
        if let Some(tx) = self.tx.lock().as_ref() {
            let _ = tx.send(m);
        }
    }

    /// 弹一条提醒（core 的跟踪线程调用）。
    pub fn show(&self, f: Fired) {
        self.send(Msg::Show(Box::new(f)));
    }

    /// 直接显示一个已经拼好的弹层（闹钟走这条路）。
    pub(crate) fn popup(&self, p: Popup) {
        self.send(Msg::Popup(Box::new(p)));
    }

    /// 立刻收起当前提醒（设置页关掉、托盘「安静一会儿」）。
    pub fn hide(&self) {
        self.send(Msg::Hide);
    }

    /// 只收掉 `kind` 那一类（`reminder` / `alarm`），屏幕上不是它就什么都不做。
    pub(crate) fn hide_kind(&self, kind: &'static str) {
        self.send(Msg::HideKind(kind));
    }

    /// 设置页的「立即预览」：用给定样式显示一条示例提醒。
    pub fn preview(&self, style: Style) {
        let f = Fired {
            id: "preview".into(),
            title: "这是一条示例提醒".into(),
            body: "标题、正文、按钮和消失时间都按你现在存的样式画，改完再点一次就能看到。".into(),
            level: "info",
            at: now(),
            style: style.normalized(),
        };
        self.send(Msg::Show(Box::new(f)));
    }

    /// 退出时调用：关窗口、停线程。只等一小会儿，绝不让退出卡住。
    pub fn shutdown(&self) {
        self.send(Msg::Quit);
        *self.tx.lock() = None;
        self.quit.store(true, Ordering::Relaxed);
        if let Some(j) = self.worker.lock().take() {
            for _ in 0..20 {
                if j.is_finished() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

/// 键盘钩子的持有者。「连续打字」规则要它才准；规则关掉时钩子必须一起摘掉，不在系统里白挂着。
#[derive(Default)]
pub struct KeyWatchGuard {
    #[cfg(windows)]
    inner: Option<tai_core::win::KeyWatch>,
}

impl KeyWatchGuard {
    /// 想要开着就装上、不想要就摘掉；返回现在是否在跑。
    pub fn set(&mut self, want: bool) -> bool {
        #[cfg(windows)]
        let on = {
            if want && self.inner.is_none() {
                self.inner = tai_core::win::KeyWatch::start();
                if self.inner.is_none() {
                    log::warn!("keyboard hook refused; 连续打字 规则将只按空闲时间判断");
                }
            } else if !want && self.inner.is_some() {
                self.inner = None; // Drop 里停线程 + UnhookWindowsHookEx
            }
            self.inner.is_some()
        };
        #[cfg(not(windows))]
        let on = {
            let _ = want;
            false
        };
        on
    }

    pub fn watching(&self) -> bool {
        #[cfg(windows)]
        let on = self.inner.is_some();
        #[cfg(not(windows))]
        let on = false;
        on
    }
}

/// 按配置启停键盘钩子（`save_config` 的 diff 里调用）。
pub fn apply_keys(app: &AppHandle, want: bool) -> bool {
    app.state::<AppState>().keys.lock().set(want)
}

/// `os` 形式的托盘图标：Windows 上是真的 `Balloon`，别的平台是个空壳（那条路会退回横幅）。
#[cfg(windows)]
type BalloonHolder = Option<tai_core::win::Balloon>;
#[cfg(not(windows))]
#[derive(Default)]
struct BalloonHolder;

struct Worker {
    app: AppHandle,
    shared: Arc<Shared>,
    alarms: Arc<Mutex<alarms::Engine>>,
    rx: Receiver<Msg>,
    /// 当前弹层的消失时刻（`None` = 不自动消失）。
    until: Option<Instant>,
    /// 遮罩硬模式 / 闹钟的手动模式：必须由人点掉。
    hard: bool,
    /// 屏幕上现在是谁：`reminder` / `alarm` / 空。
    kind: &'static str,
    /// 闹钟状态机每秒推一次（比窗口轮询慢，省 CPU）。
    next_alarm: Instant,
    balloon: BalloonHolder,
    last: Arc<Mutex<Option<Value>>>,
}

impl Worker {
    fn run(mut self, quit: Arc<AtomicBool>) {
        while !quit.load(Ordering::Relaxed) {
            match self.rx.recv_timeout(POLL) {
                Ok(Msg::Show(f)) => self.show(*f),
                Ok(Msg::Popup(p)) => self.present(*p),
                Ok(Msg::Hide) => self.hide(),
                Ok(Msg::HideKind(k)) => {
                    if self.kind == k {
                        self.hide();
                    }
                }
                Ok(Msg::Quit) => break,
                Err(RecvTimeoutError::Timeout) => {
                    if Instant::now() >= self.next_alarm {
                        self.next_alarm = Instant::now() + Duration::from_secs(1);
                        self.alarm_tick();
                    }
                    match self.until {
                        Some(at) if Instant::now() >= at => self.hide(),
                        Some(_) | None => {
                            // 硬遮罩不自动消失，但窗口可能被人从别处关了
                            if self.hard && self.app.get_webview_window(LABEL).is_none() {
                                self.hard = false;
                                self.until = None;
                            }
                        }
                    }
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        self.hide();
    }

    fn show(&mut self, f: Fired) {
        let style = f.style.clone().normalized();
        let ack_only = style.form == "sheet" && style.hard;
        let payload = json!({
            "kind": "reminder",
            "id": f.id,
            "title": f.title,
            "body": f.body,
            "level": f.level,
            "at": f.at.format("%H:%M").to_string(),
            "form": style.form,
            "opacity": style.opacity,
            "seconds": style.seconds,
            "progress": style.show_progress,
            "ackOnly": ack_only,
            "sticky": ack_only || style.seconds <= 0,
            "countdown": null,
            "idx": null,
        });
        // `os` 形式：系统通知发得出去就到此为止；被拒就改成横幅再走一遍（不弹第二层窗）。
        if style.form == "os" {
            #[cfg(windows)]
            if self.balloon(&f.title, &f.body) {
                log::debug!("reminder {} shown as a system notification", f.id);
                // 屏幕上没有我们的窗口：别让后来的 Clear 以为自己该收东西
                *self.last.lock() = None;
                self.until = None;
                self.hard = false;
                self.kind = "";
                return;
            }
            log::debug!("reminder form os unavailable, falling back to banner");
            let mut p = payload.clone();
            p["form"] = json!("banner");
            let mut st = style;
            st.form = "banner".into();
            self.present(Popup { payload: p, style: st, kind: "reminder" });
            return;
        }
        self.present(Popup { payload, style, kind: "reminder" });
    }

    /// 真正开窗口：位置、焦点、声音、消失时间都从 payload / style 里取。
    fn present(&mut self, p: Popup) {
        let Popup { payload, style, kind } = p;
        let style = style.normalized();
        let ack_only = payload["ackOnly"].as_bool().unwrap_or(false);
        let sticky = payload["sticky"].as_bool().unwrap_or(false);
        // 先记下，窗口若是刚刚才建起来，页面加载完自己来取（见 `reminder_current`）。
        *self.last.lock() = Some(payload.clone());

        let win = match self.window(&style) {
            Some(w) => w,
            None => return,
        };
        if let Err(e) = self.place(&win, &style) {
            log::debug!("reminder placement: {e}");
        }
        // 必须点掉的弹层不给关（✕ 和 Esc 都算后门）；其它形态留着。
        let _ = win.set_closable(!ack_only);
        let _ = win.set_always_on_top(style.always_on_top);
        let _ = win.emit("reminder:show", &payload);
        let _ = win.show();

        // 焦点：遮罩和「只能手动关」的闹钟才抢，健康横幅安静地待在角落里。
        if style.form == "sheet" || ack_only {
            let _ = win.set_focus();
        } else {
            #[cfg(windows)]
            if let Ok(h) = win.hwnd() {
                tai_core::win::no_activate(h.0 as isize, true);
            }
        }
        if style.bell {
            #[cfg(windows)]
            tai_core::win::ring(&style.sound, &style.sound_file);
        }

        self.kind = kind;
        self.hard = ack_only;
        self.until = if sticky || ack_only || style.seconds <= 0 {
            None
        } else {
            Some(Instant::now() + Duration::from_secs(style.seconds.max(1) as u64))
        };
    }

    /// 闹钟：每秒推一次状态机，把「挂卡片 / 到点 / 收掉」变成弹层。
    fn alarm_tick(&mut self) {
        let (items, on, ring_style, card_style) = {
            let cfg = self.shared.config.read();
            (cfg.alarm.items.clone(), cfg.alarm.is_enabled, cfg.alarm.style.clone(), cfg.alarm.card.clone())
        };
        if !on && self.kind != "alarm" {
            return;
        }
        let t = now();
        let evs = self.alarms.lock().tick(&items, on, t);
        // 一个 tick 里最多只会出现一类事件（core 里 `rang` 挡着），但同一分钟可能有多条一起到点：
        // 合并成一条弹层，否则第二条会把第一条顶掉，用户只听见两声响、看见一张卡。
        let mut rings: Vec<(usize, &AlarmItem)> = Vec::new();
        let mut due = t;
        for e in evs {
            match e {
                alarms::Event::Show { idx, due: d } => {
                    let Some(it) = items.get(idx) else { continue };
                    due = d;
                    let secs = (d - t).num_seconds().max(0);
                    let payload = json!({
                        "kind": "alarm",
                        "id": format!("alarm-card-{idx}"),
                        "idx": idx,
                        "ids": vec![idx],
                        "title": it.label(),
                        "body": format!("{} 到点", d.format("%H:%M")),
                        "level": "info",
                        "at": t.format("%H:%M").to_string(),
                        "form": card_style.form,
                        "opacity": card_style.opacity,
                        "seconds": 0,
                        "progress": false,
                        "ackOnly": false,
                        "sticky": true,
                        "countdown": alarms::countdown_text(secs),
                        "hint": alarms_hint(it),
                    });
                    self.present(Popup { payload, style: card_style.clone(), kind: "alarm" });
                }
                alarms::Event::Ring { idx, due: d } => {
                    if let Some(it) = items.get(idx) {
                        rings.push((idx, it));
                        due = d;
                    }
                }
                alarms::Event::Clear => {
                    if self.kind == "alarm" {
                        self.hide();
                    }
                }
            }
        }
        if rings.is_empty() {
            return;
        }
        let manual = rings.iter().any(|(_, it)| it.is_manual());
        let mut st = ring_style.clone();
        if st.form == "os" {
            // 闹钟的「系统通知」和硬遮罩是两回事：必须点掉的东西不能交给会自动消失的通知。
            st.form = "card".into();
        }
        let names: Vec<String> = rings.iter().map(|(_, it)| it.label()).collect();
        let title = if names.len() == 1 {
            names[0].clone()
        } else {
            format!("{} 等 {} 条闹钟", names[0], names.len())
        };
        let mut body = format!("{} 到点了（原定 {}）。", names.join("、"), due.format("%H:%M"));
        if manual {
            let n = rings.iter().filter(|(_, it)| it.is_manual()).count();
            body.push_str(&format!("其中 {n} 条不点「知道了」不会走。"));
        }
        let payload = json!({
            "kind": "alarm",
            "id": format!("alarm-{}", due.format("%H%M")),
            // 合并弹层：一次「知道了」要把这些条目都算作已确认
            "idx": rings[0].0,
            "ids": rings.iter().map(|(i, _)| *i).collect::<Vec<usize>>(),
            "title": title,
            "body": body,
            "level": if manual { "alert" } else { "warn" },
            "at": t.format("%H:%M").to_string(),
            "form": st.form,
            "opacity": st.opacity,
            "seconds": if manual { 0 } else { st.seconds },
            "progress": st.show_progress && !manual,
            "ackOnly": manual,
            "sticky": manual || st.seconds <= 0,
            "countdown": null,
            "hint": rings.iter().map(|(_, it)| alarms_hint(it)).collect::<Vec<_>>().join(" · "),
        });
        self.present(Popup { payload, style: st, kind: "alarm" });
    }

    /// 拿到提醒窗口，没有就建一个（先隐藏，定位好了再显示，免得跳一下）。
    fn window(&self, style: &Style) -> Option<WebviewWindow> {
        if let Some(w) = self.app.get_webview_window(LABEL) {
            return Some(w);
        }
        let (w, h) = popup_size(style);
        let built = WebviewWindowBuilder::new(&self.app, LABEL, WebviewUrl::App("reminder.html".into()))
            .title("Tai 提醒")
            .decorations(false)
            .transparent(true)
            .background_color(Color(0, 0, 0, 0))
            .shadow(false)
            .resizable(false)
            .minimizable(false)
            .maximizable(false)
            .skip_taskbar(true)
            .always_on_top(style.always_on_top)
            .focused(false)
            .visible(false)
            .inner_size(w as f64, h as f64)
            .position(0.0, 0.0)
            .accept_first_mouse(true)
            .build();
        match built {
            Ok(win) => Some(win),
            Err(e) => {
                log::error!("reminder window failed to open: {e}");
                None
            }
        }
    }

    /// 尺寸/位置都按主屏工作区算，用物理像素；配置里的边距和尺寸按逻辑像素理解（高分屏上不跑偏）。
    fn place(&self, win: &WebviewWindow, style: &Style) -> tauri::Result<()> {
        let sf = win.scale_factor().unwrap_or(1.0);
        let (lw, lh) = popup_size(style);
        let (l, t, r, b) = work_area();
        let mut pw = ((lw as f64 * sf).round() as i32).min(r - l).max(80);
        let mut ph = ((lh as f64 * sf).round() as i32).min(b - t).max(60);
        if style.form == "sheet" && (style.width <= 0 || style.height <= 0) {
            // 遮罩默认铺满整个工作区
            pw = r - l;
            ph = b - t;
        }
        win.set_size(PhysicalSize::new(pw as u32, ph as u32))?;
        let (x, y) = anchor(style, (l, t, r, b), (pw, ph), sf);
        win.set_position(PhysicalPosition::new(x, y))?;
        Ok(())
    }

    fn hide(&mut self) {
        self.until = None;
        self.hard = false;
        self.kind = "";
        *self.last.lock() = None;
        #[cfg(windows)]
        {
            self.balloon = None;
        }
        if let Some(w) = self.app.get_webview_window(LABEL) {
            let _ = w.emit("reminder:hide", ());
            let _ = w.destroy();
        }
    }

    /// 托盘气泡：第一次用时注册一个隐藏图标并一直留着（同一个 GUID 注册两次会失败），之后复用。
    #[cfg(windows)]
    fn balloon(&mut self, title: &str, body: &str) -> bool {
        if self.balloon.is_none() {
            let raw = self
                .app
                .get_webview_window("main")
                .and_then(|w| w.hwnd().ok())
                .map(|h| h.0 as isize)
                .unwrap_or(0);
            if raw == 0 {
                return false;
            }
            // 本机本进程固定的 16 字节；只要不变就行。
            let guid: [u8; 16] = [
                0x7f, 0x3a, 0x0c, 0x91, 0xb4, 0x2e, 0x4d, 0xa6, 0x9c, 0x1f, 0x5b, 0x08, 0xe2, 0x44, 0x77, 0x10,
            ];
            self.balloon = tai_core::win::Balloon::register(raw, guid);
        }
        match self.balloon.as_ref() {
            Some(b) => b.show(title, body),
            None => false,
        }
    }
}

/// 弹层尺寸（逻辑像素）：`0` = 用兜底值（遮罩在 `place` 里另有处理）。
fn popup_size(style: &Style) -> (i32, i32) {
    let w = if style.width > 0 { style.width } else { DEF_W };
    let h = if style.height > 0 { style.height } else { DEF_H };
    (w, h)
}

/// 锚点 → 物理像素左上角。`margin_*` 是逻辑像素，按 `sf` 换算。
fn anchor(style: &Style, area: (i32, i32, i32, i32), size: (i32, i32), sf: f64) -> (i32, i32) {
    let (l, t, r, b) = area;
    let (pw, ph) = size;
    let aw = r - l;
    let ah = b - t;
    let mx = (style.margin_x.max(0) as f64 * sf).round() as i32;
    let my = (style.margin_y.max(0) as f64 * sf).round() as i32;
    let (x, y) = match style.anchor.as_str() {
        "top-left" => (l + mx, t + my),
        "top" => (l + (aw - pw) / 2, t + my),
        "top-right" => (r - pw - mx, t + my),
        "left" => (l + mx, t + (ah - ph) / 2),
        "right" => (r - pw - mx, t + (ah - ph) / 2),
        "bottom-left" => (l + mx, b - ph - my),
        "bottom" => (l + (aw - pw) / 2, b - ph - my),
        "bottom-right" => (r - pw - mx, b - ph - my),
        "custom" => (l + mx, t + my),
        "mouse" => match cursor_pos() {
            Some((cx, cy)) => {
                let pad = (20.0 * sf) as i32;
                let mut x = cx + pad;
                let mut y = cy + pad;
                if x + pw > r {
                    x = (cx - pad - pw).max(l);
                }
                if y + ph > b {
                    y = (cy - pad - ph).max(t);
                }
                (x, y)
            }
            None => (l + (aw - pw) / 2, t + my),
        },
        // center，以及任何没认出来的值
        _ => (l + (aw - pw) / 2, t + (ah - ph) / 2),
    };
    (x.clamp(l, (r - pw).max(l)), y.clamp(t, (b - ph).max(t)))
}

/// 主屏工作区（物理像素）。取不到时退回一个安全的 1920×1080。
fn work_area() -> (i32, i32, i32, i32) {
    #[cfg(windows)]
    let a = tai_core::win::work_area().unwrap_or((0, 0, 1920, 1080));
    #[cfg(not(windows))]
    let a = (0, 0, 1920, 1080);
    a
}

fn cursor_pos() -> Option<(i32, i32)> {
    #[cfg(windows)]
    let c = tai_core::win::cursor_pos();
    #[cfg(not(windows))]
    let c = None;
    c
}

fn now() -> NaiveDateTime {
    chrono::Local::now().naive_local()
}

/// 设置页要看的几件事：开关、钩子在不在跑、坐了多久、现在是不是勿扰。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub enabled: bool,
    pub keys: bool,
    pub active_secs: i64,
    pub dnd: bool,
    pub fired_today: usize,
}

#[tauri::command]
pub fn reminder_status(st: tauri::State<AppState>) -> Status {
    let cfg = st.shared.config.read();
    let t = now();
    let e = st.shared.reminders.lock();
    Status {
        enabled: cfg.reminders.is_enabled,
        keys: st.keys.lock().watching(),
        active_secs: e.active_secs(t),
        dnd: cfg.reminders.in_dnd(t.hour() as i32 * 60 + t.minute() as i32),
        fired_today: e.today().len(),
    }
}

/// 现在屏幕上是什么（`reminder.html` 加载完第一时间来问，避免错过事件）。
#[tauri::command]
pub fn reminder_current(st: tauri::State<AppState>) -> Option<Value> {
    st.reminders.lock().clone().and_then(|h| h.last.lock().clone())
}

/// 今天已经提醒过的（倒序）。纯内存，重启即清，不进数据库。
#[tauri::command]
pub fn reminder_log(st: tauri::State<AppState>) -> Vec<Fired> {
    st.shared.reminders.lock().today()
}

/// 「稍后再说」：这条规则 `mins` 分钟内不再开口，同时收起当前弹层。
#[tauri::command]
pub fn reminder_snooze(st: tauri::State<AppState>, id: String, mins: i64) {
    st.shared.reminders.lock().snooze(&id, now(), mins);
    hide_now(&st);
}

/// 「知道了」：按规则自己的冷却时间重来。预览那条不用记账。
#[tauri::command]
pub fn reminder_ack(st: tauri::State<AppState>, id: String) {
    if !id.is_empty() && id != "preview" {
        st.shared.reminders.lock().ack(&id, now());
    }
    hide_now(&st);
}

fn hide_now(st: &tauri::State<AppState>) {
    if let Some(h) = st.reminders.lock().clone() {
        h.hide();
    }
}

/// 只把当前弹层收掉，不动冷却（设置页的「收起当前提醒」）。
#[tauri::command]
pub fn reminder_hide(st: tauri::State<AppState>) {
    hide_now(&st);
}

/// 设置页「立即预览」：不带样式时用配置里存的那套。
#[tauri::command]
pub fn reminder_preview(st: tauri::State<AppState>, style: Option<Value>) -> bool {
    let style = match style {
        Some(v) => match serde_json::from_value::<Style>(v) {
            Ok(s) => s,
            Err(e) => {
                log::warn!("reminder preview ignored a bad style: {e}");
                return false;
            }
        },
        None => st.shared.config.read().reminders.style.clone(),
    };
    match st.reminders.lock().clone() {
        Some(h) => {
            h.preview(style);
            true
        }
        None => false,
    }
}

/// 卡片上那句小字：说清这条闹钟是什么节奏。
fn alarms_hint(it: &AlarmItem) -> String {
    match alarms::parse_cron(&it.cron) {
        Ok(spec) => spec.describe(&it.cron),
        Err(e) => format!("cron 看不懂：{e}"),
    }
}

/// 设置页用：每条闹钟的下一次时刻 + cron 是否有效。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AlarmRow {
    pub idx: usize,
    pub next: Option<String>,
    pub hint: String,
}

#[tauri::command]
pub fn alarm_status(st: tauri::State<AppState>) -> Vec<AlarmRow> {
    let cfg = st.shared.config.read();
    let t = now();
    cfg.alarm
        .items
        .iter()
        .enumerate()
        .map(|(idx, it)| AlarmRow {
            idx,
            next: match alarms::parse_cron(&it.cron) {
                Ok(spec) => spec.next_after(t).map(|n| n.format("%m-%d %H:%M").to_string()),
                Err(_) => None,
            },
            hint: match alarms::next_hint(&it.cron, t) {
                Ok(h) => h,
                Err(e) => e,
            },
        })
        .collect()
}

/// 输入框旁边那句「下次：…」校验（中文原因，不抛异常）。
#[tauri::command]
pub fn alarm_hint(cron: String) -> String {
    match alarms::next_hint(&cron, now()) {
        Ok(h) => h,
        Err(e) => format!("无法解析：{e}"),
    }
}

/// 关掉弹层。`card` = 屏幕上那张是倒计时卡片：`dismiss` 只是这次不再挂出来，到点照响；
/// `hush` = 「安静到下次」，本次到点连提示音一起跳过。已经响过的那条点「知道了」什么都不用记，
/// 否则 `dismiss` 会拿**下一次**的时刻当本次用，把明天的倒计时卡片也静音掉。
#[tauri::command]
pub fn alarm_close(st: tauri::State<AppState>, ids: Vec<usize>, hush: bool, card: bool) {
    let t = now();
    if hush || card {
        let mut e = st.alarms.lock();
        for idx in ids {
            if hush {
                e.hush(idx, t);
            } else {
                e.dismiss(idx);
            }
        }
    }
    if let Some(h) = st.reminders.lock().clone() {
        h.hide_kind("alarm");
    }
}

/// 设置页「试一下」：按现在的样式立刻弹一条（不动任何排程）。
#[tauri::command]
pub fn alarm_preview(st: tauri::State<AppState>, idx: usize) -> bool {
    let (items, alarm) = {
        let cfg = st.shared.config.read();
        (cfg.alarm.items.clone(), cfg.alarm.clone())
    };
    let Some(it) = items.get(idx) else { return false };
    let t = now();
    let due = alarms::parse_cron(&it.cron).ok().and_then(|s| s.next_after(t)).unwrap_or(t);
    let manual = it.is_manual();
    let mut st2 = alarm.style.clone();
    if st2.form == "os" {
        st2.form = "card".into();
    }
    let payload = json!({
        "kind": "alarm",
        "id": format!("alarm-{idx}"),
        "idx": idx,
        "ids": vec![idx],
        "title": it.label(),
        "body": format!("这是预览：真的到点时会说「{} 到点了」。", due.format("%H:%M")),
        "level": "warn",
        "at": t.format("%H:%M").to_string(),
        "form": st2.form,
        "opacity": st2.opacity,
        "seconds": if manual { 0 } else { 20 },
        "progress": st2.show_progress && !manual,
        // 「必须手动点掉」的条目，预览就该是必须手动点掉的样子
        "ackOnly": manual,
        "sticky": manual,
        "countdown": null,
        "hint": alarms_hint(it),
    });
    match st.reminders.lock().clone() {
        Some(h) => {
            h.popup(Popup { payload, style: st2, kind: "alarm" });
            true
        }
        None => false,
    }
}

/// 配置保存后调用：cron 改了 / 条目增删了，缓存的下一次时刻一律作废（不拿旧时刻补响），
/// 屏幕上那张倒计时卡片也一起收掉——它显示的是已经被改掉的条目。健康横幅不受影响。
pub fn alarms_changed(app: &AppHandle) {
    app.state::<AppState>().alarms.lock().forget();
    if let Some(h) = app.state::<AppState>().reminders.lock().clone() {
        h.hide_kind("alarm");
    }
}
