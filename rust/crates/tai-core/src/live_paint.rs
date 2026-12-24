//! Colours and sizes of the live displays, without any drawing: the shell draws them with GDI
//! (`src-tauri/src/live/draw.rs`).

use crate::live_place::{px, Rect4};

pub type Rgb = (u8, u8, u8);

/// The plate behind the text, and the text on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plate {
    pub bg: Rgb,
    pub alpha: u8,
    pub main: Rgb,
    pub grey: Rgb,
}

pub const DARK: Plate = Plate { bg: (24, 24, 27), alpha: 199, main: (250, 250, 250), grey: (212, 212, 216) };
pub const LIGHT: Plate = Plate { bg: (255, 255, 255), alpha: 214, main: (9, 9, 11), grey: (63, 63, 70) };

impl Plate {
    /// On the taskbar there is no plate. Alpha 1 cannot be seen, but the window still gets the mouse.
    pub fn bare(self) -> Self {
        Self { bg: (0, 0, 0), alpha: 1, ..self }
    }
}

/// Premultiplied blue, green, red, alpha: what a layered window takes.
pub type Bgra = [u8; 4];

/// `color` on top of `under`; `cover` (0..=255) = how much of the pixel it fills, or how solid it is.
pub fn over(under: Bgra, color: Rgb, cover: u8) -> Bgra {
    let div = |x: u32| (x + 127) / 255;
    let k = cover as u32;
    let mix = |u: u8, c: u8| (div(c as u32 * k) + div(u as u32 * (255 - k))).min(255) as u8;
    [mix(under[0], color.2), mix(under[1], color.1), mix(under[2], color.0), mix(under[3], 255)]
}

/// The picture of a display, transparent at first. Everything outside is left out.
pub struct Canvas {
    pub w: i32,
    pub h: i32,
    pub px: Vec<Bgra>,
}

impl Canvas {
    pub fn new(w: i32, h: i32) -> Self {
        Self { w, h, px: vec![[0; 4]; (w.max(0) * h.max(0)) as usize] }
    }

    pub fn dot(&mut self, x: i32, y: i32, color: Rgb, cover: u8) {
        if cover > 0 && x >= 0 && y >= 0 && x < self.w && y < self.h {
            let p = &mut self.px[(y * self.w + x) as usize];
            *p = over(*p, color, cover);
        }
    }

    /// A rectangle (left, top, width, height) with round corners of radius `r`.
    pub fn rect(&mut self, (x, y, w, h): Rect4, r: i32, color: Rgb, cover: u8) {
        for j in 0..h {
            for i in 0..w {
                // distance of the pixel's middle to the middle of its corner's circle
                let off = |v: i32, len: i32| (r as f64 - v as f64 - 0.5).max(v as f64 + 0.5 - (len - r) as f64).max(0.0);
                let inside = (r as f64 + 0.5 - off(i, w).hypot(off(j, h))).clamp(0.0, 1.0);
                self.dot(x + i, y + j, color, if r > 0 { (cover as f64 * inside).round() as u8 } else { cover });
            }
        }
    }
}

/// Width of the taskbar timer. `labels`, `number` (the width of `00:00:00`) and `words` (what stands there when nothing
/// is counted) are measured text widths: the timer keeps its width while the seconds run.
pub fn strip_width(dpi: u32, labels: &[i32], number: i32, words: &[i32]) -> i32 {
    let max = |v: &[i32]| v.iter().copied().max().unwrap_or(0);
    let pad = px(8, dpi);
    (3 * pad + max(labels) + number).max(2 * pad + max(words))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths() {
        let w = |dpi, label2: i32, zh: bool, k: f64| {
            let s = |v: i32| (v as f64 * k).round() as i32;
            let (first, number, word) = if zh { (24, 48, 48) } else { (39, 42, 71) };
            strip_width(dpi, &[s(first), s(label2)], s(number), &[s(word)])
        };
        assert_eq!([w(96, 24, true, 1.0), w(96, 48, true, 1.0)], [96, 120]);
        assert_eq!([w(96, 33, false, 1.0), w(96, 62, false, 1.0)], [105, 128]);
        assert_eq!(strip_width(96, &[], 0, &[90]), 106, "a long word");
        assert!(w(120, 24, true, 1.25) > w(96, 24, true, 1.0));
    }

    #[test]
    fn blending() {
        let on = |p: Plate, text, k| over(over([0; 4], p.bg, p.alpha), text, k);
        assert_eq!([0, 128, 255].map(|k| on(DARK, DARK.main, k)), [[21, 19, 19, 199], [135, 134, 134, 227], [250, 250, 250, 255]]);
        assert_eq!([0, 128].map(|k| on(DARK.bare(), DARK.main, k)), [[0, 0, 0, 1], [125, 125, 125, 128]]);
        // never brighter than its alpha: Windows adds the channels up without a check
        for plate in [DARK, LIGHT, DARK.bare(), LIGHT.bare()] {
            for text in [plate.main, plate.grey] {
                for k in 0..=255 {
                    let p = on(plate, text, k);
                    assert!(p.iter().all(|c| *c <= p[3]), "{plate:?} {k}");
                }
            }
        }
    }

    #[test]
    fn shapes() {
        let mut c = Canvas::new(20, 12);
        c.rect((0, 0, 20, 12), 4, DARK.bg, DARK.alpha);
        let a = |c: &Canvas, x: i32, y: i32| c.px[(y * c.w + x) as usize][3];
        assert_eq!([a(&c, 0, 0), a(&c, 10, 0), a(&c, 0, 6), a(&c, 10, 6)], [0, 199, 199, 199]);
        assert!((1..199).contains(&a(&c, 1, 1)), "{}", a(&c, 1, 1));
        for (x, y) in [(19, 0), (0, 11), (19, 11)] {
            assert_eq!(a(&c, x, y), 0);
        }
        assert_eq!([a(&c, 1, 1); 3], [a(&c, 18, 1), a(&c, 1, 10), a(&c, 18, 10)]);
        // over the edge: nothing happens there
        c.rect((18, 10, 9, 9), 0, (255, 0, 0), 255);
        assert_eq!(c.px[(11 * 20 + 19) as usize], [0, 0, 255, 255]);
        c.dot(-1, 3, (1, 2, 3), 255);
        assert_eq!(Canvas::new(0, 5).px.len(), 0);
    }

    fn luminance(c: [f64; 3]) -> f64 {
        let f = |v: f64| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
    }

    /// The text can be read on any wallpaper.
    #[test]
    fn contrast() {
        for (plate, main, grey) in [(DARK, 8.3, 5.8), (LIGHT, 13.6, 7.1)] {
            for (text, want) in [(plate.main, main), (plate.grey, grey)] {
                let c = |v: Rgb| [v.0, v.1, v.2].map(|x| x as f64 / 255.0);
                let a = plate.alpha as f64 / 255.0;
                let worst = (0..=255)
                    .map(|w| {
                        let (x, y) = (luminance(c(plate.bg).map(|b| b * a + w as f64 / 255.0 * (1.0 - a))), luminance(c(text)));
                        (x.max(y) + 0.05) / (x.min(y) + 0.05)
                    })
                    .fold(f64::MAX, f64::min);
                assert!(worst >= want, "{plate:?}: {worst:.2}");
            }
        }
    }
}
