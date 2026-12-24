//! Drawing text with GDI: letters are drawn white on black, and how bright a pixel is says how much of it they fill
//! ([`Canvas`] puts the colours together). ClearType without its colours: they need a background that is known, but its
//! letters are more even than those of the plain smoothing.

use std::borrow::Cow;
use std::collections::HashMap;

use tai_core::live_paint::{Bgra, Canvas, Rgb};
use windows::core::{Result, HSTRING};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, GdiFlush, GetTextExtentPoint32W, GetTextMetricsW, SelectObject,
    SetBkMode, SetTextColor, TextOutW, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CLEARTYPE_NATURAL_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DIB_RGB_COLORS, FONT_QUALITY, HBITMAP, HDC, HFONT, OUT_DEFAULT_PRECIS, TEXTMETRICW, TRANSPARENT,
};
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

/// `size` in real pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Font {
    pub face: &'static str,
    pub size: i32,
    pub weight: i32,
}

/// Room for what a letter draws beside its box.
const EDGE: i32 = 3;

pub struct Gdi {
    dc: HDC,
    fonts: HashMap<Font, HFONT>,
}

/// A picture GDI can draw into, rows from the top.
struct Dib {
    h: HBITMAP,
    bits: *mut Bgra,
    len: usize,
}

impl Dib {
    fn new(w: i32, h: i32) -> Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let h_bmp = unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)? };
        Ok(Self { h: h_bmp, bits: bits.cast(), len: (w * h) as usize })
    }

    fn pixels(&mut self) -> &mut [Bgra] {
        // SAFETY: CreateDIBSection gave w * h pixels of 4 bytes, and they live as long as the bitmap.
        unsafe { std::slice::from_raw_parts_mut(self.bits, self.len) }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.h.into());
        }
    }
}

impl Gdi {
    pub fn new() -> Self {
        unsafe {
            let dc = CreateCompatibleDC(None);
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(0xff_ffff));
            Self { dc, fonts: HashMap::new() }
        }
    }

    fn select(&mut self, f: Font) {
        let make = || unsafe {
            let (out, clip) = (OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS);
            CreateFontW(-f.size, 0, 0, 0, f.weight, 0, 0, 0, DEFAULT_CHARSET, out, clip, FONT_QUALITY(CLEARTYPE_NATURAL_QUALITY as u8), 0, &HSTRING::from(f.face))
        };
        let h = *self.fonts.entry(f).or_insert_with(make);
        unsafe { SelectObject(self.dc, h.into()) };
    }

    pub fn width(&mut self, f: Font, s: &str) -> i32 {
        self.select(f);
        let (text, mut size) = (s.encode_utf16().collect::<Vec<_>>(), SIZE::default());
        unsafe {
            let _ = GetTextExtentPoint32W(self.dc, &text, &mut size);
        }
        size.cx
    }

    /// `s` from `x` on, in the middle of a line that starts at `top` and is `line` high.
    pub fn text(&mut self, c: &mut Canvas, f: Font, (x, top): (i32, i32), line: i32, s: &str, color: Rgb) {
        let w = self.width(f, s) + 2 * EDGE;
        let mut m = TEXTMETRICW::default();
        unsafe {
            let _ = GetTextMetricsW(self.dc, &mut m);
        }
        let h = m.tmHeight.max(1);
        let Ok(mut dib) = Dib::new(w, h) else { return };
        let text: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let old = SelectObject(self.dc, dib.h.into());
            let _ = TextOutW(self.dc, EDGE, 0, &text);
            let _ = GdiFlush();
            SelectObject(self.dc, old);
        }
        let y = top + (line - h).div_euclid(2);
        for (i, p) in dib.pixels().iter().enumerate() {
            c.dot(x - EDGE + i as i32 % w, y + i as i32 / w, color, ((p[0] as u32 + p[1] as u32 + p[2] as u32) / 3) as u8);
        }
    }

    /// [`Self::text`] that ends at `right`. Returns its width.
    pub fn text_right(&mut self, c: &mut Canvas, f: Font, (right, top): (i32, i32), line: i32, s: &str, color: Rgb) -> i32 {
        let w = self.width(f, s);
        self.text(c, f, (right - w, top), line, s, color);
        w
    }

    /// `s`, cut with an ellipsis when it is wider than `max`.
    pub fn fit<'a>(&mut self, f: Font, s: &'a str, max: i32) -> Cow<'a, str> {
        if self.width(f, s) <= max {
            return s.into();
        }
        let ends: Vec<usize> = s.char_indices().map(|(i, _)| i).collect();
        let cut = |n: usize| format!("{}…", s[..ends[n]].trim_end());
        // the most characters that fit
        let n = ends.partition_point(|&i| i == 0 || self.width(f, &format!("{}…", s[..i].trim_end())) <= max);
        cut(n.saturating_sub(1)).into()
    }

    /// Put the picture on a layered window and move the window there.
    pub fn show(&self, hwnd: HWND, c: &Canvas, pos: (i32, i32)) -> Result<()> {
        let mut dib = Dib::new(c.w, c.h)?;
        dib.pixels().copy_from_slice(&c.px);
        let (pos, size, zero) = (POINT { x: pos.0, y: pos.1 }, SIZE { cx: c.w, cy: c.h }, POINT::default());
        let blend =
            BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        unsafe {
            let old = SelectObject(self.dc, dib.h.into());
            let r = UpdateLayeredWindow(hwnd, None, Some(&pos), Some(&size), Some(self.dc), Some(&zero), COLORREF(0), Some(&blend), ULW_ALPHA);
            SelectObject(self.dc, old);
            r
        }
    }
}

impl Drop for Gdi {
    fn drop(&mut self) {
        unsafe {
            // first the DC: what is selected into it cannot be deleted
            let _ = DeleteDC(self.dc);
            for f in self.fonts.values() {
                let _ = DeleteObject((*f).into());
            }
        }
    }
}
