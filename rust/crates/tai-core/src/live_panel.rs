//! What the desktop panel shows: today in total, the top app, the categories and their hours, and the colours.
//! The numbers are those of the overview page. The shell draws them (`src-tauri/src/live/`).

use std::sync::atomic::Ordering;
use std::time::Duration;

use anyhow::Result;
use chrono::NaiveDate;

use crate::categories::app_display;
use crate::db::Db;
use crate::i18n::tr;
use crate::live_paint::Rgb;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartKey {
    Category(i64),
    Uncategorized,
    /// The small ones together.
    Other,
}

/// A line of the legend, and a colour in the bars.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub key: PartKey,
    /// Empty when it is not a category of the user, see [`Part::label`].
    pub name: String,
    /// As saved, may be empty or anything.
    pub color: String,
    /// Place in the list of categories: gives the colour when there is none.
    pub order: usize,
    pub seconds: i64,
}

impl Part {
    pub fn label(&self) -> &str {
        match self.key {
            PartKey::Category(_) => &self.name,
            PartKey::Uncategorized => tr("live.uncat"),
            PartKey::Other => tr("live.other"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelData {
    pub day: NaiveDate,
    pub total: i64,
    pub apps: i64,
    /// Name and seconds of the app used most.
    pub top: Option<(String, i64)>,
    pub legend: Vec<Part>,
    /// `hours[h][i]` = seconds of `legend[i]`.
    pub hours: [Vec<i64>; 24],
}

/// The most seconds first; at most four, the rest in [`PartKey::Other`].
pub fn legend(mut parts: Vec<Part>) -> Vec<Part> {
    let rank = |k: PartKey| match k {
        PartKey::Category(id) => (0, id),
        PartKey::Uncategorized => (1, 0),
        PartKey::Other => (2, 0),
    };
    parts.retain(|p| p.seconds > 0);
    parts.sort_by_key(|p| (-p.seconds, rank(p.key)));
    if parts.len() > 4 {
        let seconds = parts.drain(3..).map(|p| p.seconds).sum();
        parts.push(Part { key: PartKey::Other, name: String::new(), color: String::new(), order: 0, seconds });
    }
    parts
}

/// Heights of the pieces of one hour's bar, from the bottom up. `height` is a full hour, or all of it when the clock
/// was set back and there is more. Rounded together, so the bar is as high as its sum.
pub fn column(values: &[i64], height: i32) -> Vec<i32> {
    let full = values.iter().sum::<i64>().max(3600);
    let mut sum = 0;
    let mut below = 0;
    values
        .iter()
        .map(|v| {
            sum += v;
            let top = (2 * sum * height as i64 + full) / (2 * full);
            let h = top - below;
            below = top;
            h as i32
        })
        .collect()
}

/// Changes when anything is written, when the content is replaced, or when other apps are left out of the statistics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Version(u64, u64, u64);

impl Db {
    /// None while the database is busy.
    pub fn version(&self) -> Option<Version> {
        let c = self.conn_within(Duration::from_millis(50))?;
        Some(Version(c.total_changes(), self.epoch.load(Ordering::Relaxed), self.stats_gen.load(Ordering::Relaxed)))
    }

    /// Read under one lock: the numbers belong to the same moment.
    pub fn panel_data(&self, day: NaiveDate) -> Result<PanelData> {
        let c = self.conn();
        let cats = self.categories_in(&c)?;
        // records may still name a category that is gone
        let key = |id: i64| if cats.iter().any(|k| k.id == id) { PartKey::Category(id) } else { PartKey::Uncategorized };
        let mut parts: Vec<Part> = Vec::new();
        for t in self.category_totals_in(&c, day, day)? {
            let k = key(t.category_id);
            if let Some(p) = parts.iter_mut().find(|p| p.key == k) {
                p.seconds += t.seconds;
                continue;
            }
            let order = cats.iter().position(|c| c.id == t.category_id);
            let (name, color) = order.map(|i| (cats[i].name.clone(), cats[i].color.clone())).unwrap_or_default();
            parts.push(Part { key: k, name, color, order: order.unwrap_or(0), seconds: t.seconds });
        }
        let legend = legend(parts);
        let mut hours: [Vec<i64>; 24] = std::array::from_fn(|_| vec![0; legend.len()]);
        for (hour, b) in hours.iter_mut().zip(self.category_hourly_in(&c, day)?) {
            for (id, secs) in b.values {
                let at = |k| legend.iter().position(|p| p.key == k);
                if let Some(i) = at(key(id)).or_else(|| at(PartKey::Other)) {
                    hour[i] += secs;
                }
            }
        }
        let top = self.app_usage_in(&c, day, day, Some(1), 0, false)?.pop();
        Ok(PanelData {
            day,
            total: self.total_seconds_in(&c, day, day)?,
            apps: self.app_count_in(&c, day, day)?,
            top: top.map(|u| (app_display(&u.app.name, &u.app.alias, &u.app.description), u.seconds)),
            legend,
            hours,
        })
    }
}

/// `--chart-1` … `--chart-8` of `app/src/style.css`.
const CHART_LIGHT: [u32; 8] = [0xff6a2b, 0x3b3f8f, 0xe8123a, 0xf2b21f, 0x1f9e8a, 0x8b5cf6, 0x2f8fdf, 0x6ba539];
const CHART_DARK: [u32; 8] = [0xff7a3d, 0x7b80e6, 0xff4d6a, 0xffc94d, 0x2ec4b0, 0xa78bfa, 0x5aaaf0, 0x8cc653];

fn rgb(v: u32) -> Rgb {
    ((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

fn parse_hex(s: &str) -> Option<u32> {
    let h = s.strip_prefix('#').filter(|h| matches!(h.len(), 6 | 8) && h.bytes().all(|b| b.is_ascii_hexdigit()))?;
    u32::from_str_radix(&h[..6], 16).ok()
}

/// The colour of a part on the dark or the light plate, the same as on the pages (`lib/charts.ts` `colorForCategory`).
/// The two greys are chosen for the plate.
pub fn mark_color(p: &Part, dark: bool) -> Rgb {
    let chart = if dark { CHART_DARK } else { CHART_LIGHT };
    match p.key {
        PartKey::Uncategorized => rgb(if dark { 0xa1a1aa } else { 0x71717a }),
        PartKey::Other => rgb(if dark { 0xd4d4d8 } else { 0x3f3f46 }),
        PartKey::Category(_) => match parse_hex(&p.color) {
            None => rgb(chart[p.order % 8]),
            Some(c) if chart.contains(&c) => rgb(c),
            Some(c) => readable(rgb(c), dark),
        },
    }
}

fn to_linear(c: u8) -> f64 {
    let x = c as f64 / 255.0;
    if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
}

fn to_oklch((r, g, b): Rgb) -> (f64, f64, f64) {
    let (r, g, b) = (to_linear(r), to_linear(g), to_linear(b));
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    let a = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s;
    let bb = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s;
    (0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s, a.hypot(bb), bb.atan2(a))
}

/// Linear red, green and blue, outside 0..=1 when the screen cannot show it.
fn from_oklch(l: f64, c: f64, h: f64) -> [f64; 3] {
    let (a, b) = (c * h.cos(), c * h.sin());
    let x = (l + 0.3963377774 * a + 0.2158037573 * b).powi(3);
    let y = (l - 0.1055613458 * a - 0.0638541728 * b).powi(3);
    let z = (l - 0.0894841775 * a - 1.291485548 * b).powi(3);
    [
        4.0767416621 * x - 3.3077115913 * y + 0.2309699292 * z,
        -1.2684380046 * x + 2.6097574011 * y - 0.3413193965 * z,
        -0.0041960863 * x - 0.7034186147 * y + 1.707614701 * z,
    ]
}

/// `normalizeColor` of `lib/charts.ts`: the hue stays, too dark, too light and too loud colours are pulled in.
fn readable(c: Rgb, dark: bool) -> Rgb {
    let (l0, c0, h) = to_oklch(c);
    let (lo, hi) = if dark { (0.55, 0.85) } else { (0.45, 0.8) };
    let l = if l0 < lo - 0.004 {
        lo + 0.04 * (l0 / lo).max(0.0)
    } else if l0 > hi + 0.004 {
        hi - 0.04 * ((1.0 - l0) / (1.0 - hi)).max(0.0)
    } else {
        l0
    };
    let mut chroma = c0.min(0.22);
    while chroma > 0.001 && !from_oklch(l, chroma, h).iter().all(|v| (-1e-4..=1.0 + 1e-4).contains(v)) {
        chroma -= 0.004;
    }
    let [r, g, b] = from_oklch(l, chroma.max(0.0), h).map(|x| {
        let v = if x <= 0.0031308 { 12.92 * x } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 };
        (v.clamp(0.0, 1.0) * 255.0).round() as u8
    });
    (r, g, b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Behavior;
    use crate::filter::Filter;
    use crate::models;

    fn part(key: PartKey, seconds: i64) -> Part {
        Part { key, name: String::new(), color: String::new(), order: 0, seconds }
    }

    #[test]
    fn four_lines_at_most() {
        use PartKey::*;
        let l = legend(vec![part(Uncategorized, 600), part(Category(4), 1200), part(Category(1), 11520), part(Category(2), 5400), part(Category(3), 3600)]);
        let v: Vec<_> = l.iter().map(|p| (p.key, p.seconds)).collect();
        assert_eq!(v, [(Category(1), 11520), (Category(2), 5400), (Category(3), 3600), (Other, 1800)]);
        let l = legend(vec![part(Uncategorized, 600), part(Category(2), 600), part(Category(1), 0), part(Category(3), 50), part(Category(4), 7)]);
        assert_eq!(l.iter().map(|p| p.key).collect::<Vec<_>>(), [Category(2), Uncategorized, Category(3), Category(4)]);
        assert!(legend(Vec::new()).is_empty());
    }

    /// The same numbers as on the overview page.
    #[test]
    fn numbers_of_the_day() {
        let db = Db::open_in_memory().unwrap();
        let day = NaiveDate::from_ymd_opt(2026, 1, 5).unwrap();
        let cat = |name: &str, color: &str| {
            db.save_category(&models::Category { name: name.into(), color: color.into(), ..Default::default() }, None, &[]).unwrap().id
        };
        let (work, fun) = (cat("Work", "#000000"), cat("Fun", ""));
        let v0 = db.version().unwrap();
        for (name, about, cat) in [("editor", "The Editor", work), ("game", "", fun), ("lost", "", 99), ("helper", "", 0)] {
            let id = db.ensure_app(name, about, "", "").unwrap().id;
            db.set_app_category(&[id], cat).unwrap();
        }
        for (name, secs, hour) in [("editor", 2400, 10), ("game", 600, 10), ("editor", 1800, 14), ("lost", 60, 14), ("helper", 40, 14)] {
            db.record_app_duration(name, secs, day.and_hms_opt(hour, 0, 0).unwrap()).unwrap();
        }
        let v1 = db.version().unwrap();
        assert_ne!(v0, v1);

        let same = |p: &PanelData| {
            assert_eq!((p.total, p.apps), (db.total_seconds(day, day).unwrap(), db.app_count(day, day).unwrap()));
            assert_eq!(p.top.as_ref().unwrap().1, db.app_usage(day, day, None, 0).unwrap()[0].seconds);
            let hours: Vec<i64> = p.hours.iter().map(|h| h.iter().sum()).collect();
            assert_eq!(hours, db.hourly(day, None).unwrap().iter().map(|b| b.seconds).collect::<Vec<_>>());
            assert_eq!(p.legend.iter().map(|l| l.seconds).sum::<i64>(), p.total);
        };
        let p = db.panel_data(day).unwrap();
        same(&p);
        assert_eq!(p.top, Some(("The Editor".into(), 4200)));
        let lines: Vec<_> = p.legend.iter().map(|l| (l.key, l.label(), l.order, l.seconds)).collect();
        use PartKey::*;
        assert_eq!(lines, [(Category(work), "Work", 0, 4200), (Category(fun), "Fun", 1, 600), (Uncategorized, "未分类", 0, 100)]);
        assert_eq!((&p.hours[10], &p.hours[14]), (&vec![2400, 600, 0], &vec![1800, 0, 100]));
        assert_eq!(db.version(), Some(v1), "reading changes nothing");

        // left out of the statistics: nowhere to be seen
        db.set_stats_filter(Some(Filter::new(&Behavior { ignore_process_list: vec!["editor".into()], ..Default::default() })));
        assert_ne!(db.version(), Some(v1));
        let p = db.panel_data(day).unwrap();
        same(&p);
        assert_eq!((p.total, p.apps, p.top.clone()), (700, 3, Some(("game".into(), 600))));
        assert!(p.legend.iter().all(|l| l.key != Category(work)));

        // more categories than lines
        for (i, secs) in [(1, 500), (2, 400), (3, 300)] {
            let name = format!("app{i}");
            let id = db.ensure_app(&name, "", "", "").unwrap().id;
            db.set_app_category(&[id], cat(&format!("c{i}"), "")).unwrap();
            db.record_app_duration(&name, secs, day.and_hms_opt(20, 0, 0).unwrap()).unwrap();
        }
        let p = db.panel_data(day).unwrap();
        same(&p);
        assert_eq!((p.legend.len(), p.legend[3].key, p.legend[3].seconds), (4, Other, 400));
        assert_eq!(p.hours[20], [0, 500, 400, 300]);

        let empty = db.panel_data(day.succ_opt().unwrap()).unwrap();
        assert_eq!((empty.total, empty.apps, empty.top, empty.legend.len()), (0, 0, None, 0));
    }

    #[test]
    fn columns() {
        for (values, height, want) in [
            (&[2400, 600][..], 104, &[69, 18][..]),
            (&[2400, 600], 130, &[87, 21]),
            (&[3000, 1500], 104, &[69, 35]),
            (&[3600], 130, &[130]),
            (&[20, 20, 20], 104, &[1, 0, 1]),
            (&[10], 104, &[0]),
            (&[], 104, &[]),
        ] {
            assert_eq!(column(values, height), want, "{values:?} {height}");
        }
    }

    #[test]
    fn colours_as_on_the_pages() {
        let at = |color: &str, order, dark| {
            let (r, g, b) = mark_color(&Part { color: color.into(), order, ..part(PartKey::Category(1), 1) }, dark);
            format!("#{r:02X}{g:02X}{b:02X}")
        };
        for (color, light, dark) in [
            ("#000000", "#555555", "#717171"),
            ("#0000A0", "#174AD6", "#316AF7"),
            ("#FF0000", "#F03A2C", "#F03A2C"),
            ("#FFFFFF", "#BEBEBE", "#CECECE"),
            ("#00FF00", "#4BD645", "#5BE454"),
            ("#2F8FDF", "#2F8FDF", "#2F8FDF"),
            ("", "#3B3F8F", "#7B80E6"),
            ("red", "#3B3F8F", "#7B80E6"),
            ("#12345é", "#3B3F8F", "#7B80E6"),
        ] {
            assert_eq!([at(color, 9, false), at(color, 9, true)], [light, dark], "{color}");
        }
        assert_ne!(mark_color(&part(PartKey::Other, 1), true), mark_color(&part(PartKey::Uncategorized, 1), true));
    }
}
