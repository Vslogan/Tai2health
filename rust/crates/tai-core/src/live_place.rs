//! Where the taskbar timer and the desktop panel are: arithmetic only, and the file that remembers the places
//! (`Data\live-state.json`). The windows are in the shell (`src-tauri/src/live/`).

use std::path::Path;

use anyhow::Result;
use serde::{Deserialize, Serialize};

/// Left, top, right, bottom, in real pixels.
pub type Rect4 = (i32, i32, i32, i32);

/// The taskbar of a screen.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bar {
    pub rect: Rect4,
    /// Left edge of the tray icons.
    pub tray: i32,
    /// Its window.
    pub hwnd: isize,
    /// Where buttons and the displays of other programs are, from left to right edge ([`crate::screens::BarItems`]).
    pub taken: Vec<(i32, i32)>,
}

impl Bar {
    /// The free place nearest to `x` for something `w` wide; None when there is none.
    pub fn free(&self, x: i32, w: i32) -> Option<i32> {
        let mut taken = self.taken.clone();
        taken.sort_unstable();
        taken.push((self.tray, self.rect.2.max(self.tray)));
        let mut from = self.rect.0;
        let mut best: Option<i32> = None;
        for (l, r) in taken {
            if l - from >= w {
                let here = x.clamp(from, l - w);
                if best.is_none_or(|b| (here - x).abs() < (b - x).abs()) {
                    best = Some(here);
                }
            }
            from = from.max(r);
        }
        best
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    /// Interface name of the monitor.
    pub id: String,
    pub rect: Rect4,
    /// Without the taskbar.
    pub work: Rect4,
    pub dpi: u32,
    pub primary: bool,
    /// None when there is no room on it: upright, or lower than the timer.
    pub bar: Option<Bar>,
}

/// What a place is measured from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Anchor {
    /// On the taskbar, from the tray icons to the left.
    Taskbar,
    /// On the taskbar, from its left end.
    TaskbarLeft,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Spot {
    /// [`Screen::id`]; empty = the main screen, which also stands in while the monitor is not connected.
    #[serde(default)]
    pub monitor: String,
    pub anchor: Anchor,
    /// Distance from the anchor at 96 dpi.
    pub dx: i32,
    pub dy: i32,
}

impl Spot {
    fn new(anchor: Anchor, dx: i32, dy: i32) -> Self {
        Self { monitor: String::new(), anchor, dx, dy }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct LiveState {
    pub strip: Spot,
    pub panel: Spot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Strip,
    Panel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placed {
    pub pos: (i32, i32),
    /// On the taskbar: no plate behind the text.
    pub on_bar: bool,
    /// False while its taskbar is hidden.
    pub visible: bool,
}

const FILE: &str = "live-state.json";

impl LiveState {
    fn defaults(sandbox: bool) -> Self {
        if sandbox {
            // a test instance does not cover the timer of the installed one
            return Self { strip: Spot::new(Anchor::TopLeft, 24, 24), panel: Spot::new(Anchor::TopLeft, 24, 80) };
        }
        Self { strip: Spot::new(Anchor::Taskbar, 8, 0), panel: Spot::new(Anchor::TopRight, 24, 24) }
    }

    /// `data_dir` = the folder of the database. The defaults when the file is missing or damaged.
    pub fn load(data_dir: &Path, sandbox: bool) -> Self {
        let Ok(s) = std::fs::read_to_string(data_dir.join(FILE)) else {
            return Self::defaults(sandbox);
        };
        serde_json::from_str(&s).unwrap_or_else(|e| {
            log::warn!("{FILE}: {e}");
            Self::defaults(sandbox)
        })
    }

    pub fn save(&self, data_dir: &Path) -> Result<()> {
        let (path, tmp) = (data_dir.join(FILE), data_dir.join(format!("{FILE}.tmp")));
        std::fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }
}

/// A length given for 96 dpi.
pub fn px(v: i32, dpi: u32) -> i32 {
    (v as f64 * dpi as f64 / 96.0 + 0.5).floor() as i32
}

fn unpx(v: i32, dpi: u32) -> i32 {
    (v as f64 * 96.0 / dpi as f64 + 0.5).floor() as i32
}

/// The screen a spot belongs to.
pub fn screen_of<'a>(screens: &'a [Screen], spot: &Spot) -> Option<&'a Screen> {
    let same = screens.iter().find(|s| !spot.monitor.is_empty() && s.id == spot.monitor);
    same.or_else(|| screens.iter().find(|s| s.primary)).or(screens.first())
}

/// The screen most of a window is on, else the nearest one.
pub fn screen_at(screens: &[Screen], pos: (i32, i32), size: (i32, i32)) -> Option<&Screen> {
    let (cx, cy) = (pos.0 + size.0 / 2, pos.1 + size.1 / 2);
    let away = |v: i32, a: i32, b: i32| (a - v).max(v - b + 1).max(0) as i64;
    screens.iter().min_by_key(|s| away(cx, s.rect.0, s.rect.2).pow(2) + away(cy, s.rect.1, s.rect.3).pow(2))
}

fn into(pos: (i32, i32), size: (i32, i32), area: Rect4) -> (i32, i32) {
    let fit = |v: i32, len: i32, a: i32, b: i32| v.min(b - len).max(a);
    (fit(pos.0, size.0, area.0, area.2), fit(pos.1, size.1, area.1, area.3))
}

/// Where the timer may be: on the whole screen; the panel only where windows are.
fn area(s: &Screen, kind: Kind) -> Rect4 {
    match kind {
        Kind::Strip => s.rect,
        Kind::Panel => s.work,
    }
}

pub fn place(s: &Screen, spot: &Spot, size: (i32, i32), kind: Kind) -> Placed {
    let (w, h) = size;
    let mut spot = spot.clone();
    let mut on_bar = None;
    if matches!(spot.anchor, Anchor::Taskbar | Anchor::TaskbarLeft) {
        on_bar = s.bar.as_ref().and_then(|b| {
            let dx = px(spot.dx, s.dpi);
            let x = if spot.anchor == Anchor::Taskbar { b.tray - dx - w } else { b.rect.0 + dx };
            Some((b, b.free(x, w)?))
        });
        // no taskbar, or it is full
        spot = Spot::new(Anchor::BottomRight, 8, 8);
    }
    let (dx, dy) = (px(spot.dx, s.dpi), px(spot.dy, s.dpi));
    let (left, right) = (s.work.0 + dx, s.work.2 - dx - w);
    let (top, bottom) = (s.work.1 + dy, s.work.3 - dy - h);
    let pos = match (spot.anchor, on_bar) {
        (_, Some((b, x))) => (x, b.rect.1 + (b.rect.3 - b.rect.1 - h) / 2),
        (Anchor::TopRight, _) => (right, top),
        (Anchor::BottomLeft, _) => (left, bottom),
        (Anchor::BottomRight, _) => (right, bottom),
        _ => (left, top),
    };
    let visible = on_bar.is_none_or(|(b, _)| bar_shown(b.rect, s.rect));
    Placed { pos: into(pos, size, area(s, kind)), on_bar: on_bar.is_some(), visible }
}

/// The spot of a window that was dropped at `pos`.
pub fn spot_at(s: &Screen, pos: (i32, i32), size: (i32, i32), kind: Kind) -> Spot {
    let (w, h) = size;
    let (x, y) = into(pos, size, area(s, kind));
    let (cx, cy) = (x + w / 2, y + h / 2);
    let monitor = if s.primary { String::new() } else { s.id.clone() };
    let near = |v: i32| unpx(v, s.dpi).max(0);
    if let (Kind::Strip, Some(b)) = (kind, &s.bar) {
        let r = b.rect;
        if cx >= r.0 && cx < r.2 && cy >= r.1 && cy < r.3 {
            let left = cx < (r.0 + b.tray) / 2;
            let (anchor, dx) = if left { (Anchor::TaskbarLeft, x - r.0) } else { (Anchor::Taskbar, b.tray - x - w) };
            return Spot { monitor, anchor, dx: near(dx), dy: 0 };
        }
    }
    let k = s.work;
    let (left, top) = (cx < (k.0 + k.2) / 2, cy < (k.1 + k.3) / 2);
    let anchor = match (top, left) {
        (true, true) => Anchor::TopLeft,
        (true, false) => Anchor::TopRight,
        (false, true) => Anchor::BottomLeft,
        (false, false) => Anchor::BottomRight,
    };
    // the strip may lie outside the work area: negative there
    let dx = unpx(if left { x - k.0 } else { k.2 - x - w }, s.dpi);
    let dy = unpx(if top { y - k.1 } else { k.3 - y - h }, s.dpi);
    Spot { monitor, anchor, dx, dy }
}

/// A taskbar that hides itself leaves a line at the edge.
pub fn bar_shown(bar: Rect4, mon: Rect4) -> bool {
    let seen = bar.3.min(mon.3) - bar.1.max(mon.1);
    seen * 2 >= bar.3 - bar.1
}

fn covers(r: Rect4, mon: Rect4) -> bool {
    r.0 <= mon.0 && r.1 <= mon.1 && r.2 >= mon.2 && r.3 >= mon.3
}

/// Whether a window tells if something is full screen on `mon`: not one that lies outside of it, and not a small one
/// that stays on top, as it does so over a full-screen window too. `work` is the screen without the taskbar.
pub fn judged(r: Rect4, mon: Rect4, work: Rect4, on_top: bool) -> bool {
    let touches = r.0 < mon.2 && r.2 > mon.0 && r.1 < mon.3 && r.3 > mon.1;
    touches && (!on_top || covers(r, work))
}

/// The screen a taskbar belongs to. One that has hidden itself leaves only a line there: the rest of it lies on the
/// next screen, if there is one below (or above, for a taskbar at the top). On its way it lies on both, and only
/// `before`, the screen it was on, tells which one is right.
pub fn bar_screen(bar: Rect4, mons: &[Rect4], before: Option<Rect4>) -> Option<usize> {
    /// The line is 2 pixels high.
    const LINE: i32 = 4;
    let rows = |m: &Rect4| if bar.0.max(m.0) < bar.2.min(m.2) { (bar.3.min(m.3) - bar.1.max(m.1)).max(0) } else { 0 };
    let on: Vec<(usize, i32)> = mons.iter().map(rows).enumerate().filter(|(_, n)| *n > 0).collect();
    if on.len() > 1 {
        if let Some(k) = on.iter().map(|(k, _)| *k).find(|&k| Some(mons[k]) == before) {
            return Some(k);
        }
        if on.iter().all(|(_, n)| *n > LINE) {
            // at the bottom, as nearly all are: the upper edge is on its own screen all the way
            return on.iter().map(|(k, _)| *k).find(|&k| mons[k].1 <= bar.1 && bar.1 < mons[k].3);
        }
    }
    on.into_iter().min_by_key(|(_, n)| *n).map(|(k, _)| k)
}

/// The top ordinary window of a screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TopWin {
    pub rect: Rect4,
    pub zoomed: bool,
    /// It has a border to resize it.
    pub thick_frame: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonView {
    pub rect: Rect4,
    pub top: Option<TopWin>,
}

/// Something is full screen where the timer is. `busy` and `presentation` are what Windows says about all screens
/// together, so a maximised window that covers its screen (no taskbar there, or it hides) only counts as full screen
/// when no other screen explains `busy`.
pub fn strip_hidden(mons: &[MonView], me: usize, busy: bool, presentation: bool) -> bool {
    let covers = |m: &MonView| m.top.filter(|t| covers(t.rect, m.rect));
    let windowed = |t: &TopWin| t.zoomed && t.thick_frame;
    if presentation {
        return true;
    }
    match mons.get(me).and_then(covers) {
        None => false,
        Some(t) if !windowed(&t) => true,
        Some(_) => busy && !mons.iter().enumerate().any(|(i, m)| i != me && covers(m).is_some_and(|t| !windowed(&t))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen() -> Screen {
        Screen {
            id: r"\\?\DISPLAY#A".into(),
            rect: (0, 0, 1920, 1080),
            work: (0, 0, 1920, 1020),
            dpi: 120,
            primary: true,
            bar: Some(Bar { rect: (0, 1020, 1920, 1080), tray: 1199, ..Default::default() }),
        }
    }

    const STRIP: (i32, i32) = (120, 50);
    const PANEL: (i32, i32) = (450, 288);

    #[test]
    fn places() {
        let s = screen();
        let at = |s: &Screen, a, dx, dy| place(s, &Spot::new(a, dx, dy), STRIP, Kind::Strip);
        assert_eq!(at(&s, Anchor::Taskbar, 8, 0), Placed { pos: (1069, 1025), on_bar: true, visible: true });
        assert_eq!(at(&s, Anchor::TaskbarLeft, 240, 0).pos, (300, 1025));
        let none = Screen { bar: None, ..s.clone() };
        assert_eq!(at(&none, Anchor::Taskbar, 8, 0), Placed { pos: (1790, 960), on_bar: false, visible: true });
        assert_eq!(at(&s, Anchor::TopLeft, 3000, -50).pos, (1800, 0));
        // the taskbar has slid away
        let hidden = Screen { work: s.rect, bar: Some(Bar { rect: (0, 1078, 1920, 1138), tray: 1199, ..Default::default() }), ..s.clone() };
        assert!(!at(&hidden, Anchor::Taskbar, 8, 0).visible);
        assert!(at(&hidden, Anchor::TopLeft, 8, 8).visible);
    }

    /// Between the buttons, as measured on a full taskbar with another program's display on its left.
    #[test]
    fn beside_the_buttons() {
        let with = |taken: &[(i32, i32)]| {
            let mut s = screen();
            s.bar.as_mut().unwrap().taken = taken.to_vec();
            s
        };
        let at = |s: &Screen, a, dx| place(s, &Spot::new(a, dx, 0), STRIP, Kind::Strip);
        let few = with(&[(519, 1015)]);
        assert_eq!(at(&few, Anchor::Taskbar, 8).pos, (1069, 1025), "nothing in the way");
        assert_eq!(at(&few, Anchor::Taskbar, 200).pos, (1015, 1025), "beside the last button");
        assert_eq!(at(&few, Anchor::TaskbarLeft, 400).pos, (399, 1025), "beside the first");
        // 73 px are left at the tray, 122 on the other side
        let full = with(&[(575, 1125), (2, 397), (519, 575)]);
        assert_eq!(at(&full, Anchor::Taskbar, 8), Placed { pos: (399, 1025), on_bar: true, visible: true });
        let none = with(&[(2, 400), (519, 1125)]);
        assert_eq!(at(&none, Anchor::Taskbar, 8), Placed { pos: (1790, 960), on_bar: false, visible: true });
        // buttons may lie over each other, or reach into the tray
        let odd = with(&[(0, 900), (300, 600), (1100, 1300)]);
        assert_eq!(at(&odd, Anchor::TaskbarLeft, 0).pos, (900, 1025));
    }

    #[test]
    fn dropped_and_put_back() {
        let s = screen();
        for (pos, (anchor, dx, dy), to) in [
            ((300, 1026), (Anchor::TaskbarLeft, 240, 0), (300, 1025)),
            ((1000, 1022), (Anchor::Taskbar, 63, 0), (1000, 1025)),
            ((1150, 1022), (Anchor::Taskbar, 0, 0), (1079, 1025)),
            ((600, 500), (Anchor::BottomLeft, 480, 376), (600, 500)),
        ] {
            let spot = spot_at(&s, pos, STRIP, Kind::Strip);
            assert_eq!(spot, Spot::new(anchor, dx, dy));
            assert_eq!(place(&s, &spot, STRIP, Kind::Strip).pos, to);
        }
    }

    #[test]
    fn panel_places() {
        let s = screen();
        let at = |a, dx, dy| place(&s, &Spot::new(a, dx, dy), PANEL, Kind::Panel).pos;
        assert_eq!(at(Anchor::TopRight, 24, 24), (1440, 30));
        assert_eq!(at(Anchor::BottomRight, 24, 24), (1440, 702));
        let spot = spot_at(&s, (1440, 900), PANEL, Kind::Panel);
        assert_eq!(spot, Spot::new(Anchor::BottomRight, 24, 0));
        assert_eq!(place(&s, &spot, PANEL, Kind::Panel).pos, (1440, 732));

        let two = Screen { id: "B".into(), rect: (1920, 0, 4480, 1440), work: (1920, 0, 4480, 1368), dpi: 144, primary: false, bar: None };
        assert_eq!(place(&two, &Spot::new(Anchor::BottomRight, 24, 24), (540, 345), Kind::Panel).pos, (3904, 987));
        let spot = spot_at(&two, (3904, 987), (540, 345), Kind::Panel);
        assert_eq!(spot, Spot { monitor: "B".into(), anchor: Anchor::BottomRight, dx: 24, dy: 24 });

        // the second monitor is gone, then back
        let both = [s.clone(), two.clone()];
        assert_eq!(screen_of(&both, &spot), Some(&two));
        assert_eq!(screen_of(&both[..1], &spot), Some(&s));
        assert_eq!(screen_of(&[], &spot), None);
        assert_eq!(screen_at(&both, (1800, 100), STRIP), Some(&s));
        assert_eq!(screen_at(&both, (1890, 100), STRIP), Some(&two));
        assert_eq!(screen_at(&both, (5000, 3000), STRIP), Some(&two));
    }

    #[test]
    fn taskbar_shown() {
        let bar = |top| bar_shown((0, top, 1920, top + 60), (0, 0, 1920, 1080));
        assert_eq!([bar(1020), bar(1078), bar(1050)], [true, false, true]);
    }

    #[test]
    fn whose_taskbar() {
        let (main, below, above, right) = ((0, 0, 1920, 1080), (0, 1080, 1920, 2160), (0, -1080, 1920, 0), (1920, 0, 3840, 1080));
        let all = [below, main, above, right];
        assert_eq!(bar_screen((0, 1020, 1920, 1080), &all, None), Some(1), "shown");
        assert_eq!(bar_screen((0, 1078, 1920, 1138), &all, None), Some(1), "slid down");
        assert_eq!(bar_screen((0, -38, 1920, 2), &all, None), Some(1), "at the top, slid up");
        assert_eq!(bar_screen((1920, 1078, 3840, 1138), &all, None), Some(3));
        assert_eq!(bar_screen((0, 1078, 1920, 1138), &[main], None), Some(0));
        assert_eq!(bar_screen((9000, 0, 9100, 40), &all, None), None);
        for y in 1020..=1078 {
            assert_eq!(bar_screen((0, y, 1920, y + 60), &all, Some(main)), Some(1), "on its way down: {y}");
        }
        for y in -38..=0 {
            assert_eq!(bar_screen((0, y, 1920, y + 40), &all, Some(main)), Some(1), "on its way up: {y}");
        }
        assert_eq!(bar_screen((0, 1040, 1920, 1100), &all, None), Some(1), "first seen on its way");
        assert_eq!(bar_screen((0, 2100, 1920, 2160), &all, Some(main)), Some(0), "moved to another screen");
        assert_eq!(bar_screen((0, 1078, 1920, 1138), &all, Some((0, 0, 2560, 1440))), Some(1), "the screens have changed");
    }

    #[test]
    fn full_screen() {
        let one = (0, 0, 1920, 1080);
        let two = (1920, 0, 3840, 1080);
        let small = (900, 300, 1200, 500);
        let judged = |r, on_top| judged(r, one, (0, 0, 1920, 1020), on_top);
        assert!(judged(small, false) && judged(one, true) && judged((-9, -9, 1929, 1029), false));
        assert!(!judged(small, true), "a pinned window lies over a full-screen video too");
        assert!(judged((-9, -9, 1929, 1029), true), "pinned and maximised: nothing is seen behind it");
        assert!(!judged((-7500, 125, -5880, 1174), false), "nobody sees it");
        let win = |rect, max| Some(TopWin { rect, zoomed: max, thick_frame: max });
        let full = win(one, false);
        let maxed = win((-9, -9, 1929, 1029), true);
        let covering = win((-9, -9, 1929, 1089), true);
        let game = win(two, false);
        for (top, other, busy, presentation, hidden) in [
            (full, None, false, false, true),
            (maxed, None, true, false, false),
            (covering, None, false, false, false),
            (covering, None, true, false, true),
            (covering, game, true, false, false),
            (None, game, true, false, false),
            (None, None, false, true, true),
        ] {
            let mons = [MonView { rect: one, top }, MonView { rect: two, top: other }];
            assert_eq!(strip_hidden(&mons, 0, busy, presentation), hidden, "{top:?} {other:?} {busy}");
        }
    }

    #[test]
    fn file() {
        let dir = tempfile::tempdir().unwrap();
        let d = LiveState::load(dir.path(), false);
        assert_eq!((d.strip.anchor, d.strip.dx, d.panel.anchor), (Anchor::Taskbar, 8, Anchor::TopRight));
        assert_eq!(LiveState::load(dir.path(), true).strip, Spot::new(Anchor::TopLeft, 24, 24));
        let mine = LiveState { panel: Spot { monitor: "gone".into(), anchor: Anchor::BottomLeft, dx: 3, dy: -4 }, ..d.clone() };
        mine.save(dir.path()).unwrap();
        assert_eq!(LiveState::load(dir.path(), false), mine);
        let text = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert!(text.contains(r#""Anchor": "bottomLeft""#), "{text}");
        // loading and placing on another screen does not touch the file
        assert_eq!(screen_of(&[screen()], &mine.panel).unwrap().id, screen().id);
        assert_eq!(std::fs::read_to_string(dir.path().join(FILE)).unwrap(), text);
        std::fs::write(dir.path().join(FILE), r#"{"Strip":{"Anchor":"middle"}}"#).unwrap();
        assert_eq!(LiveState::load(dir.path(), false), d);
    }
}
