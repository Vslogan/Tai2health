//! The picture of the desktop panel. All places are for 96 dpi.

use tai_core::i18n::{tr, trf, trn};
use tai_core::live_paint::Canvas;
use tai_core::live_panel::{column, mark_color};
use tai_core::live_place::px;
use tai_core::timeutil::dur_text;

use super::draw::{Font, Gdi};
use super::PanelLook;

const W: i32 = 360;
const H: i32 = 230;
const PAD: i32 = 12;
/// Top and bottom of the bars.
const TOP: i32 = 64;
const BASE: i32 = 168;

pub fn size(dpi: u32) -> (i32, i32) {
    (px(W, dpi), px(H, dpi))
}

pub fn draw(g: &mut Gdi, l: &PanelLook, face: &'static str) -> Canvas {
    let p = |v: i32| px(v, l.dpi);
    let font = |size: i32, weight: i32| Font { face, size: p(size), weight };
    let (small, tiny) = (font(11, 400), font(10, 400));
    let (main, grey) = (l.plate.main, l.plate.grey);
    let (w, h) = size(l.dpi);
    let mut c = Canvas::new(w, h);
    c.rect((0, 0, w, h), p(12), l.plate.bg, l.plate.alpha);
    g.text(&mut c, small, (p(PAD), p(12)), p(15), tr("live.today"), grey);
    let d = &l.data;
    if d.total <= 0 {
        let text = tr("live.empty");
        let x = (w - g.width(small, text)) / 2;
        g.text(&mut c, small, (x, 0), h, text, grey);
        return c;
    }

    let right = p(W - PAD);
    let big = font(22, 600);
    let total = dur_text(d.total);
    g.text(&mut c, big, (p(PAD), p(26)), p(29), &total, main);
    g.text_right(&mut c, small, (right, p(12)), p(15), &trn("live.apps", d.apps, &[]), grey);
    if let Some((name, secs)) = &d.top {
        let time = dur_text(*secs);
        let line = |name: &str| trf("live.top", &[("name", &name), ("time", &time)]);
        let room = right - p(PAD) - g.width(big, &total) - p(PAD) - g.width(small, &line(""));
        let name = g.fit(small, name, room);
        g.text_right(&mut c, small, (right, p(30)), p(15), &line(&name), grey);
    }

    // the scale, behind the bars
    let thin = p(1).max(1);
    for (y, key) in [(TOP, "live.m60"), ((TOP + BASE) / 2, "live.m30")] {
        c.rect((p(PAD), p(y), p(310), thin), 0, grey, 71);
        g.text(&mut c, tiny, (p(326), p(y - 7)), p(13), tr(key), grey);
    }
    let colors: Vec<_> = d.legend.iter().map(|part| mark_color(part, l.dark)).collect();
    for (hour, values) in d.hours.iter().enumerate() {
        let (x, mut y) = (p(PAD + 13 * hour as i32), p(BASE));
        for (len, color) in column(values, p(BASE) - p(TOP)).into_iter().zip(&colors) {
            y -= len;
            c.rect((x, y, p(9), len), 0, *color, 255);
        }
    }
    c.rect((p(PAD), p(BASE), p(310), thin), 0, grey, 102);
    for hour in [0, 6, 12, 18] {
        g.text(&mut c, tiny, (p(PAD + 13 * hour), p(BASE + 1)), p(13), &hour.to_string(), grey);
    }

    for (i, (part, color)) in d.legend.iter().zip(&colors).enumerate() {
        let (x, y) = (if i % 2 == 0 { PAD } else { 188 }, if i < 2 { 186 } else { 202 });
        c.rect((p(x), p(y + 4), p(8), p(8)), p(2), *color, 255);
        let time = g.text_right(&mut c, small, (p(x + 160), p(y)), p(16), &dur_text(part.seconds), grey);
        let name = g.fit(small, part.label(), p(160 - 13 - 8) - time);
        g.text(&mut c, small, (p(x + 13), p(y)), p(16), &name, main);
    }
    c
}
