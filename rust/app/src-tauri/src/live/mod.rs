//! The live displays (设置 › 实时显示), both on one thread, `tai-live`, that starts with the first of them: the taskbar
//! timer and the desktop panel. Plain windows with a picture, no second WebView. Numbers: `tai_core::live` and
//! `tai_core::live_panel`, places: `tai_core::live_place`.
//!
//! The thread and the main thread never wait for each other: everything goes through posted messages.

mod draw;
mod menu;
mod panel;
mod window;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{Local, NaiveDate, Timelike};
use parking_lot::Mutex;
use tai_core::config::LivePatch;
use tai_core::i18n::{lang, tr, Lang};
use tai_core::live::{clock_text, StripView};
use tai_core::live_paint::{strip_width, Canvas, Plate, DARK, LIGHT};
use tai_core::live_panel::{PanelData, Version};
use tai_core::live_place::{place, px, screen_at, screen_of, spot_at, strip_hidden, Anchor, Kind, LiveState, MonView, Placed, Screen};
use tai_core::screens::{bar_above, desk_place, BarItems, DeskMove, light_themes, notify_state, screens, top_windows, STRIP_HEIGHT};
use tai_core::session::State;
use tai_core::tracker::Shared;
use tauri::{AppHandle, Manager};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::{GetSystemMetricsForDpi, SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, DispatchMessageW, GetMessagePos, GetMessageW, KillTimer, PostMessageW, SetTimer, SetWindowPos, ShowWindow, TranslateMessage,
    EVENT_SYSTEM_FOREGROUND, HWND_TOPMOST, MSG, SM_CXDRAG, SM_CYDRAG, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOWNOACTIVATE,
    WINEVENT_OUTOFCONTEXT,
};

use crate::AppState;
use draw::{Font, Gdi};
use window::{MSG_FRONT, MSG_LOOK, MSG_QUIT};

/// The control window; 0 = the thread does not run, -1 = it is starting.
static CONTROL: AtomicIsize = AtomicIsize::new(0);
/// Only one caller starts the thread.
static STARTING: Mutex<()> = Mutex::new(());

const TIMER: usize = 1;
/// While something is full screen the timer only looks whether that is over.
const HIDDEN_MS: u32 = 2000;
/// The panel looks that often whether something was recorded, cleared or sorted anew.
const PANEL_MS: u32 = 2000;
/// After another window came to the front the panel looks more often for a while.
const DESK_MS: u32 = 250;
const DESK_SETTLES: Duration = Duration::from_millis(1500);
/// What is on the taskbar is asked that often, and a moment after another window came to the front: a program that was
/// started has its button by then.
const BAR_EVERY: Duration = Duration::from_secs(10);
const BAR_AFTER_FRONT: Duration = Duration::from_millis(700);
/// The first answer is waited for that long.
const BAR_FIRST: Duration = Duration::from_millis(1500);
/// A new taskbar gets its buttons one after the other: for a while it is asked more often.
const BAR_FILLS: Duration = Duration::from_secs(5);
const BAR_NEW: Duration = Duration::from_secs(1);

fn post(msg: u32) {
    let h = CONTROL.load(Ordering::SeqCst);
    if h > 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(h as _)), msg, WPARAM(0), LPARAM(0));
        }
    }
}

/// Bring the displays in line with the settings. From any thread, never waits.
pub fn apply(app: &AppHandle) {
    let _one = STARTING.lock();
    if CONTROL.load(Ordering::SeqCst) != 0 {
        return post(MSG_LOOK);
    }
    let set = app.state::<AppState>().shared.config.read().live.clone();
    if !set.strip && !set.panel {
        return;
    }
    CONTROL.store(-1, Ordering::SeqCst);
    let h = app.clone();
    if let Err(e) = std::thread::Builder::new().name("tai-live".into()).spawn(move || run(h)) {
        log::error!("live display: {e}");
        CONTROL.store(0, Ordering::SeqCst);
    }
}

/// The language or the theme changed.
pub fn restyle() {
    post(MSG_LOOK);
}

pub fn quit() {
    post(MSG_QUIT);
}

thread_local! {
    static LIVE: RefCell<Option<Displays>> = const { RefCell::new(None) };
}

/// None when the thread is in the middle of something: Windows can call a window while one of its functions runs.
fn with<R>(f: impl FnOnce(&mut Displays) -> R) -> Option<R> {
    LIVE.with(|l| l.try_borrow_mut().ok()?.as_mut().map(f))
}

fn run(app: AppHandle) {
    let started = (|| -> windows::core::Result<HWND> {
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        let control = window::control()?;
        LIVE.with(|l| *l.borrow_mut() = Some(Displays::new(app, control)));
        Ok(control)
    })();
    match started {
        Ok(h) => CONTROL.store(h.0 as isize, Ordering::SeqCst),
        Err(e) => {
            log::error!("live display: {e}");
            // Not again before the next start: the window class may exist by now.
            return;
        }
    }
    // The settings may have changed since the thread was asked for.
    with(|l| l.look());
    let mut m = MSG::default();
    unsafe {
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

unsafe extern "system" fn front_changed(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    post(MSG_FRONT);
}

/// Taskbar window → what is on it.
type Taken = HashMap<isize, Vec<(i32, i32)>>;

/// Asks Explorer what is on the taskbars, on a thread of its own, and posts [`MSG_LOOK`] when the answer is new.
struct BarWatch {
    ask: Sender<Vec<isize>>,
    answer: Arc<Mutex<Option<Taken>>>,
    /// The taskbars there are: window, width, height.
    bars: Vec<(isize, i32, i32)>,
    /// Since when these are there.
    since: Instant,
    /// When to ask again.
    due: Instant,
}

impl BarWatch {
    fn start() -> Self {
        let (ask, asked) = channel::<Vec<isize>>();
        let answer = Arc::new(Mutex::new(None));
        let out = answer.clone();
        // ends when the sender is gone
        let _ = std::thread::Builder::new().name("tai-live-bar".into()).spawn(move || {
            unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
            let items = BarItems::new().map_err(|e| log::warn!("live display: taskbar: {e}")).ok();
            while let Ok(bars) = asked.recv() {
                let Some(items) = &items else { continue };
                // Explorer did not answer: what it said before
                let last: Taken = out.lock().clone().unwrap_or_default();
                let new: Taken = bars.into_iter().filter_map(|b| Some((b, items.taken(b).ok().or_else(|| last.get(&b).cloned())?))).collect();
                let mut old = out.lock();
                if old.as_ref() != Some(&new) {
                    *old = Some(new);
                    drop(old);
                    post(MSG_LOOK);
                }
            }
        });
        let now = Instant::now();
        Self { ask, answer, bars: Vec::new(), since: now, due: now }
    }

    /// Put what is known on the screens. False while the first answer about a taskbar is on its way.
    fn fill(&mut self, all: &mut [Screen]) -> bool {
        let now = Instant::now();
        let bars: Vec<_> = all.iter().filter_map(|s| s.bar.as_ref()).map(|b| (b.hwnd, b.rect.2 - b.rect.0, b.rect.3 - b.rect.1)).collect();
        if bars != self.bars {
            (self.bars, self.since, self.due) = (bars, now, now);
        }
        if now >= self.due {
            self.due = now + if now - self.since < BAR_FILLS { BAR_NEW } else { BAR_EVERY };
            let _ = self.ask.send(self.bars.iter().map(|b| b.0).collect());
        }
        let known = self.answer.lock();
        for b in all.iter_mut().filter_map(|s| s.bar.as_mut()) {
            b.taken = known.as_ref().and_then(|k| k.get(&b.hwnd)).cloned().unwrap_or_default();
        }
        now - self.since > BAR_FIRST || self.bars.iter().all(|b| known.as_ref().is_some_and(|k| k.contains_key(&b.0)))
    }
}

/// Where the mouse went down.
struct Drag {
    mouse: (i32, i32),
    window: (i32, i32),
    moving: bool,
}

/// What a picture shows: drawn again only when it changes.
#[derive(Clone, PartialEq)]
enum Look {
    Strip(StripLook),
    Panel(PanelLook),
}

#[derive(Clone, PartialEq)]
struct PanelLook {
    data: Arc<PanelData>,
    plate: Plate,
    dark: bool,
    dpi: u32,
    lang: Lang,
}

#[derive(Clone, PartialEq)]
struct StripLook {
    rows: Rows,
    plate: Plate,
    bare: bool,
    dpi: u32,
    face: &'static str,
}

#[derive(Clone, PartialEq)]
enum Rows {
    Time([(&'static str, String); 2]),
    Word(&'static str),
}

struct Display {
    kind: Kind,
    h: HWND,
    shown: bool,
    locked: bool,
    pos: (i32, i32),
    size: (i32, i32),
    dpi: u32,
    look: Option<Look>,
    drag: Option<Drag>,
}

impl Display {
    fn dragged(&self) -> bool {
        self.drag.as_ref().is_some_and(|d| d.moving)
    }

    /// Put a picture of `size` there. True when the window was not shown before.
    fn show(&mut self, gdi: &mut Gdi, screen: &Screen, at: &Placed, size: (i32, i32), look: Look, draw: impl FnOnce(&mut Gdi, &Look) -> Canvas) -> bool {
        if self.look.as_ref() != Some(&look) || window::pos(self.h) != Some(at.pos) || self.size != size {
            let c = draw(gdi, &look);
            if let Err(e) = gdi.show(self.h, &c, at.pos) {
                log::debug!("live display: {e}");
                return false;
            }
            (self.size, self.dpi, self.look) = (size, screen.dpi, Some(look));
        }
        self.pos = at.pos;
        if self.shown {
            return false;
        }
        self.shown = true;
        unsafe {
            let _ = ShowWindow(self.h, SW_SHOWNOACTIVATE);
        }
        true
    }

    fn hide(&mut self) {
        if self.shown {
            self.shown = false;
            unsafe {
                let _ = ShowWindow(self.h, SW_HIDE);
            }
        }
    }

    fn set_locked(&mut self, locked: bool) {
        if self.locked != locked {
            self.locked = locked;
            window::set_locked(self.h, locked);
        }
    }
}

/// Reads the panel's numbers on a thread of its own, as a big database can take a while, and posts [`MSG_LOOK`].
#[derive(Default)]
struct PanelWatch {
    /// What the last question was about.
    asked: Option<(Version, NaiveDate)>,
    busy: Arc<AtomicBool>,
    answer: Arc<Mutex<Option<Arc<PanelData>>>>,
}

impl PanelWatch {
    /// The newest numbers. Asks for others when something was written since.
    fn data(&mut self, shared: &Arc<Shared>) -> Option<Arc<PanelData>> {
        let day = Local::now().date_naive();
        if !self.busy.load(Ordering::SeqCst) {
            if let Some(now) = shared.db.version().map(|v| (v, day)).filter(|n| Some(n) != self.asked.as_ref()) {
                self.ask(shared, now);
            }
        }
        self.answer.lock().clone()
    }

    fn ask(&mut self, shared: &Arc<Shared>, now: (Version, NaiveDate)) {
        self.busy.store(true, Ordering::SeqCst);
        let (shared, busy, answer) = (shared.clone(), self.busy.clone(), self.answer.clone());
        let started = std::thread::Builder::new().name("tai-live-panel".into()).spawn(move || {
            match shared.db.panel_data(now.1) {
                Ok(d) => *answer.lock() = Some(Arc::new(d)),
                Err(e) => log::warn!("live display: panel: {e:#}"),
            }
            busy.store(false, Ordering::SeqCst);
            post(MSG_LOOK);
        });
        match started {
            Ok(_) => self.asked = Some(now),
            Err(_) => self.busy.store(false, Ordering::SeqCst),
        }
    }
}

pub(super) struct Displays {
    app: AppHandle,
    shared: Arc<Shared>,
    control: HWND,
    /// `Data`, see [`LiveState`].
    dir: PathBuf,
    places: LiveState,
    gdi: Gdi,
    strip: Option<Display>,
    panel: Option<Display>,
    hook: Option<HWINEVENTHOOK>,
    bar: Option<BarWatch>,
    /// The timer's last numbers: kept while there are no new ones.
    view: StripView,
    watch: PanelWatch,
    /// When another window came to the front.
    front_since: Instant,
}

/// Where the mouse was at the message that is being handled.
fn mouse() -> (i32, i32) {
    let p = unsafe { GetMessagePos() };
    (p as i16 as i32, (p >> 16) as i16 as i32)
}

impl Displays {
    fn new(app: AppHandle, control: HWND) -> Self {
        let shared = app.state::<AppState>().shared.clone();
        let dir = shared.data_dir.join("Data");
        let places = LiveState::load(&dir, crate::is_sandbox());
        Self {
            app,
            shared,
            control,
            dir,
            places,
            gdi: Gdi::new(),
            strip: None,
            panel: None,
            hook: None,
            bar: None,
            view: StripView::Word(State::Idle),
            watch: PanelWatch::default(),
            front_since: Instant::now(),
        }
    }

    /// Everything that can have changed: the settings, the screens, what is in front, the numbers.
    fn look(&mut self) {
        let set = self.shared.config.read().live.clone();
        for (kind, on) in [(Kind::Strip, set.strip), (Kind::Panel, set.panel)] {
            if on != self.slot(kind).is_some() {
                if on {
                    self.open(kind);
                } else {
                    self.close(kind);
                }
            }
            if let Some(d) = self.slot(kind) {
                d.set_locked(set.locked);
            }
        }
        self.set_hook(self.strip.is_some() || self.panel.is_some());
        let mut all = screens();
        let strip = self.look_strip(&mut all, set.screen_line);
        let panel = self.look_panel(&all);
        if let Some(ms) = strip.into_iter().chain(panel).min() {
            unsafe { SetTimer(Some(self.control), TIMER, ms, None) };
        } else {
            unsafe {
                let _ = KillTimer(Some(self.control), TIMER);
            }
        }
    }

    fn slot(&mut self, kind: Kind) -> &mut Option<Display> {
        match kind {
            Kind::Strip => &mut self.strip,
            Kind::Panel => &mut self.panel,
        }
    }

    /// When to look again, in ms; None = there is no timer.
    fn look_strip(&mut self, all: &mut [Screen], screen_line: bool) -> Option<u32> {
        if self.strip.as_ref()?.dragged() {
            return Some(until_next_second());
        }
        if matches!(self.places.strip.anchor, Anchor::Taskbar | Anchor::TaskbarLeft) {
            if !self.bar.get_or_insert_with(BarWatch::start).fill(all) {
                return Some(100);
            }
        } else {
            self.bar = None;
        }
        let screen = screen_of(all, &self.places.strip).filter(|s| !hidden_on(all, s));
        if let Some(screen) = screen {
            self.numbers();
            if self.draw_strip(screen, screen_line) {
                return Some(until_next_second());
            }
        }
        // full screen, or the taskbar it lies on is away
        self.strip.as_mut()?.hide();
        Some(HIDDEN_MS)
    }

    /// When to look again, in ms; None = there is no panel.
    fn look_panel(&mut self, all: &[Screen]) -> Option<u32> {
        let plate = self.plate(false);
        let p = self.panel.as_mut()?;
        if p.dragged() {
            return Some(PANEL_MS);
        }
        let data = self.watch.data(&self.shared);
        let (Some(data), Some(screen)) = (data, screen_of(all, &self.places.panel)) else { return Some(PANEL_MS) };
        let size = panel::size(screen.dpi);
        let at = place(screen, &self.places.panel, size, Kind::Panel);
        let look = Look::Panel(PanelLook { data, plate, dark: plate == DARK, dpi: screen.dpi, lang: lang() });
        let new = p.show(&mut self.gdi, screen, &at, size, look, |g, l| match l {
            Look::Panel(l) => panel::draw(g, l, face()),
            Look::Strip(_) => unreachable!(),
        });
        if let Some(to) = if new { Some(DeskMove::Lower) } else { desk_place(p.h) } {
            window::put_on_desktop(p.h, to);
        }
        // Windows shows the desktop a moment after it says that it is in front
        Some(if self.front_since.elapsed() < DESK_SETTLES { DESK_MS } else { PANEL_MS })
    }

    fn front(&mut self) {
        self.front_since = Instant::now();
        if let Some(b) = &mut self.bar {
            b.due = b.due.min(Instant::now() + BAR_AFTER_FRONT);
        }
        self.look();
    }

    fn open(&mut self, kind: Kind) {
        match window::display(kind) {
            Ok(h) => {
                let new = Display { kind, h, shown: false, locked: false, pos: (0, 0), size: (0, 0), dpi: 96, look: None, drag: None };
                *self.slot(kind) = Some(new);
            }
            Err(e) => log::error!("live display: {e}"),
        }
    }

    fn close(&mut self, kind: Kind) {
        match kind {
            Kind::Strip => self.bar = None,
            Kind::Panel => self.watch = PanelWatch::default(),
        }
        if let Some(d) = self.slot(kind).take() {
            unsafe {
                let _ = DestroyWindow(d.h);
            }
        }
    }

    /// Hear at once when another window comes to the front.
    fn set_hook(&mut self, on: bool) {
        unsafe {
            if !on {
                if let Some(h) = self.hook.take() {
                    let _ = UnhookWinEvent(h);
                }
            } else if self.hook.is_none() {
                let h = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(front_changed), 0, 0, WINEVENT_OUTOFCONTEXT);
                self.hook = Some(h).filter(|h| !h.is_invalid());
            }
        }
    }

    fn close_all(&mut self) {
        self.close(Kind::Strip);
        self.close(Kind::Panel);
        self.set_hook(false);
        unsafe {
            let _ = KillTimer(Some(self.control), TIMER);
        }
    }

    fn numbers(&mut self) {
        let now = Local::now().naive_local();
        let now = now.with_nanosecond(0).unwrap_or(now);
        match self.shared.strip_view(now) {
            Ok(Some(v)) => self.view = v,
            Ok(None) => {}
            Err(e) => log::debug!("live display: {e:#}"),
        }
    }

    fn plate(&self, on_bar: bool) -> Plate {
        let (bar, apps) = light_themes();
        if on_bar {
            return if bar { LIGHT } else { DARK }.bare();
        }
        let light = match self.shared.config.read().general.theme {
            0 => true,
            1 => false,
            _ => apps,
        };
        if light {
            LIGHT
        } else {
            DARK
        }
    }

    /// False when there is no place for it: its taskbar has slid away.
    fn draw_strip(&mut self, screen: &Screen, screen_line: bool) -> bool {
        let (dpi, face) = (screen.dpi, face());
        let font = Font { face, size: px(12, dpi), weight: 400 };
        let second = tr(if screen_line { "live.screen" } else { "live.today" });
        let labels = [tr("live.session"), second];
        let words = ["live.idle", "live.away", "live.paused", "live.error"].map(tr);
        let width = |g: &mut Gdi, s: &str| g.width(font, s);
        let label_w = labels.map(|s| width(&mut self.gdi, s));
        let word_w = words.map(|s| width(&mut self.gdi, s));
        let number_w = width(&mut self.gdi, "00:00:00");
        let size = (strip_width(dpi, &label_w, number_w, &word_w), px(STRIP_HEIGHT, dpi));
        let at = place(screen, &self.places.strip, size, Kind::Strip);
        if !at.visible {
            return false;
        }
        let rows = match self.view {
            StripView::Time { session, app_today, screen_today } => {
                Rows::Time([(labels[0], clock_text(session)), (labels[1], clock_text(if screen_line { screen_today } else { app_today }))])
            }
            StripView::Word(s) => Rows::Word(match s {
                State::Away => words[1],
                State::Paused => words[2],
                State::Error => words[3],
                _ => words[0],
            }),
        };
        let look = Look::Strip(StripLook { rows, plate: self.plate(at.on_bar), bare: at.on_bar, dpi, face });
        let Some(s) = &mut self.strip else { return true };
        let new = s.show(&mut self.gdi, screen, &at, size, look, |g, l| match l {
            Look::Strip(l) => strip_picture(g, l, font, size),
            Look::Panel(_) => unreachable!(),
        });
        // only against the taskbar: other windows that want to be on top may be there
        if new || (at.on_bar && bar_above(s.h)) {
            unsafe {
                let _ = SetWindowPos(s.h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
        true
    }

    // ---- mouse

    fn of(&mut self, h: HWND) -> Option<&mut Display> {
        self.strip.iter_mut().chain(&mut self.panel).find(|d| d.h == h)
    }

    fn press(&mut self, h: HWND) {
        if let Some(s) = self.of(h) {
            s.drag = Some(Drag { mouse: mouse(), window: window::pos(h).unwrap_or(s.pos), moving: false });
        }
    }

    fn drag(&mut self, h: HWND) {
        let Some(s) = self.of(h) else { return };
        let Some(d) = &mut s.drag else { return };
        let (x, y) = mouse();
        let (dx, dy) = (x - d.mouse.0, y - d.mouse.1);
        if !d.moving {
            let (far_x, far_y) = unsafe { (GetSystemMetricsForDpi(SM_CXDRAG, s.dpi), GetSystemMetricsForDpi(SM_CYDRAG, s.dpi)) };
            if dx.abs() <= far_x && dy.abs() <= far_y {
                return;
            }
            d.moving = true;
        }
        s.pos = (d.window.0 + dx, d.window.1 + dy);
        unsafe {
            let _ = SetWindowPos(s.h, None, s.pos.0, s.pos.1, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER);
        }
    }

    /// The button is up: stay here.
    fn drop_at(&mut self, h: HWND) {
        // the mouse may be further than the last move that was heard of
        self.drag(h);
        let Some(s) = self.of(h) else { return };
        let Some(d) = s.drag.take() else { return };
        if !d.moving {
            return;
        }
        let (pos, size, kind) = (s.pos, s.size, s.kind);
        if let Some(screen) = screen_at(&screens(), pos, size) {
            let spot = spot_at(screen, pos, size, kind);
            match kind {
                Kind::Strip => self.places.strip = spot,
                Kind::Panel => self.places.panel = spot,
            }
            if let Err(e) = self.places.save(&self.dir) {
                log::warn!("live display: place not saved: {e:#}");
            }
        }
        self.look();
    }

    /// Something else took the mouse in the middle of a drag.
    fn put_back(&mut self, h: HWND) {
        let Some(s) = self.of(h) else { return };
        if s.drag.take().is_some_and(|d| d.moving) {
            self.look();
        }
    }

    fn open_tai(&mut self) {
        let h = self.app.clone();
        let _ = self.app.run_on_main_thread(move || crate::show_main_window(&h));
    }

    /// What the menu of a window needs: its owner, the display, and whether the second line is the screen time.
    fn menu_info(&mut self, h: HWND) -> Option<(HWND, Kind, bool)> {
        let kind = self.of(h)?.kind;
        Some((self.control, kind, self.shared.config.read().live.screen_line))
    }

    /// On its own thread: it writes the settings and tells the tray, which waits for the main thread.
    fn change(&mut self, patch: LivePatch) {
        let h = self.app.clone();
        std::thread::spawn(move || {
            if let Err(e) = crate::update_live(&h, &patch) {
                log::error!("live display: {e:#}");
            }
        });
    }
}

fn until_next_second() -> u32 {
    // a little late: the tracker's own tick comes on the full second
    1030 - Local::now().timestamp_subsec_millis().min(999)
}

fn face() -> &'static str {
    if lang().code().starts_with("zh") {
        "Microsoft YaHei UI"
    } else {
        "Segoe UI"
    }
}

fn strip_picture(g: &mut Gdi, l: &StripLook, font: Font, (w, h): (i32, i32)) -> Canvas {
    let mut c = Canvas::new(w, h);
    c.rect((0, 0, w, h), if l.bare { 0 } else { px(8, l.dpi) }, l.plate.bg, l.plate.alpha);
    let (pad, line) = (px(8, l.dpi), px(16, l.dpi));
    match &l.rows {
        Rows::Time(rows) => {
            for ((label, number), top) in rows.iter().zip([px(4, l.dpi), px(20, l.dpi)]) {
                g.text(&mut c, font, (pad, top), line, label, l.plate.grey);
                g.text_right(&mut c, font, (w - pad, top), line, number, l.plate.main);
            }
        }
        Rows::Word(word) => {
            let x = (w - g.width(font, word)) / 2;
            g.text(&mut c, font, (x, 0), h, word, l.plate.main);
        }
    }
    c
}

/// Something is full screen on the timer's screen.
fn hidden_on(all: &[Screen], screen: &Screen) -> bool {
    let mons: Vec<MonView> = all.iter().zip(top_windows(all)).map(|(s, top)| MonView { rect: s.rect, top }).collect();
    let (busy, presentation) = notify_state();
    let me = all.iter().position(|s| std::ptr::eq(s, screen)).unwrap_or(0);
    strip_hidden(&mons, me, busy, presentation)
}
