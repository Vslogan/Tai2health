//! Texts the core and the shell show themselves (tray, notifications, exports), from the same files as the pages:
//! `app/locales/<code>.json`, of which only the keys `rs.*`, `dur.*` and `live.*` are kept here. The log stays English.
//!
//! A new language: add the file, a line in [`LANGS`], and run `node rust/scripts/check-i18n.mjs`.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

pub struct LangDef {
    /// Name of the file, and what the settings store.
    pub code: &'static str,
    /// The language's own name, for the list in the settings.
    pub name: &'static str,
    /// Primary language id of Windows (`langid & 0x3ff`).
    pub primary: u16,
    /// Full ids that mean exactly this one, before `primary` is compared.
    pub langids: &'static [u16],
    /// CLDR plural category of a whole number (`one`, `other`, …), as `Intl.PluralRules` has it.
    pub plural: fn(i64) -> &'static str,
    json: &'static str,
    table: OnceLock<HashMap<String, String>>,
}

const ZH: usize = 0;
const EN: usize = 1;

pub static LANGS: [LangDef; 2] = [
    LangDef {
        code: "zh-CN",
        name: "简体中文",
        primary: 0x04,
        langids: &[0x0804, 0x1004],
        plural: |_| "other",
        json: include_str!("../../../app/locales/zh-CN.json"),
        table: OnceLock::new(),
    },
    LangDef {
        code: "en",
        name: "English",
        primary: 0x09,
        langids: &[],
        plural: |n| if n == 1 { "one" } else { "other" },
        json: include_str!("../../../app/locales/en.json"),
        table: OnceLock::new(),
    },
];

impl LangDef {
    fn get(&'static self, key: &str) -> Option<&'static str> {
        let table = self.table.get_or_init(|| {
            let all: HashMap<String, String> = serde_json::from_str(self.json).unwrap_or_else(|e| {
                log::error!("language file {}: {e}", self.code);
                HashMap::new()
            });
            all.into_iter().filter(|(k, _)| ["rs.", "dur.", "live."].iter().any(|p| k.starts_with(p))).collect()
        });
        table.get(key).map(String::as_str)
    }
}

/// One of [`LANGS`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Lang(u8);

impl Lang {
    pub fn code(self) -> &'static str {
        self.def().code
    }

    fn def(self) -> &'static LangDef {
        &LANGS[self.0 as usize]
    }
}

/// The language for a setting ("" or an unknown code = follow Windows, whose UI language is `langid`). Neither known:
/// English.
pub fn resolve(setting: &str, langid: u16) -> Lang {
    let i = LANGS
        .iter()
        .position(|l| l.code == setting)
        .or_else(|| LANGS.iter().position(|l| l.langids.contains(&langid)))
        .or_else(|| LANGS.iter().position(|l| l.primary == langid & 0x3ff))
        .unwrap_or(EN);
    Lang(i as u8)
}

static CURRENT: AtomicU8 = AtomicU8::new(ZH as u8);

/// Switch the texts of this process; true when that changed something.
pub fn set_lang(l: Lang) -> bool {
    CURRENT.swap(l.0, Ordering::Relaxed) != l.0
}

pub fn lang() -> Lang {
    #[cfg(test)]
    if let Some(l) = TEST_LANG.get() {
        return l;
    }
    Lang(CURRENT.load(Ordering::Relaxed))
}

/// The text of a key. What a third language lacks shows in English.
pub fn tr(key: &'static str) -> &'static str {
    find(key).unwrap_or(key)
}

fn find(key: &str) -> Option<&'static str> {
    lang().def().get(key).or_else(|| LANGS[EN].get(key)).or_else(|| LANGS[ZH].get(key))
}

/// [`tr`] with the `{name}` placeholders filled in.
pub fn trf(key: &'static str, args: &[(&str, &dyn Display)]) -> String {
    fill(tr(key), args)
}

/// The plural form of `base` for `n`; `{n}` is n unless `args` has its own.
pub fn trn(base: &'static str, n: i64, args: &[(&str, &dyn Display)]) -> String {
    let form = (lang().def().plural)(n);
    let text = find(&format!("{base}_{form}")).or_else(|| find(&format!("{base}_other"))).unwrap_or(base);
    let mut all: Vec<(&str, &dyn Display)> = args.to_vec();
    all.push(("n", &n));
    fill(text, &all)
}

/// Tooltip of the tray icon. `today` = seconds recorded today, None when they could not be read.
pub fn tray_tooltip(paused: bool, today: Option<i64>) -> String {
    let dur = today.map(crate::timeutil::dur_text);
    match (paused, dur) {
        (false, None) => "Tai".into(),
        (true, None) => tr("rs.tip.paused").into(),
        (false, Some(dur)) => trf("rs.tip.today", &[("dur", &dur)]),
        (true, Some(dur)) => trf("rs.tip.pausedToday", &[("dur", &dur)]),
    }
}

/// One pass over the template, so braces inside a value stay as they are. Unknown placeholders are kept.
fn fill(text: &str, args: &[(&str, &dyn Display)]) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        rest = &rest[open..];
        let Some(close) = rest.find('}') else { break };
        match args.iter().find(|(k, _)| *k == &rest[1..close]) {
            Some((_, v)) => out.push_str(&v.to_string()),
            None => out.push_str(&rest[..=close]),
        }
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
thread_local! {
    static TEST_LANG: std::cell::Cell<Option<Lang>> = const { std::cell::Cell::new(None) };
}

/// Run `f` in a language, on this thread only: tests run side by side.
#[cfg(test)]
pub fn with_lang<T>(code: &str, f: impl FnOnce() -> T) -> T {
    struct Back(Option<Lang>);
    impl Drop for Back {
        fn drop(&mut self) {
            TEST_LANG.set(self.0);
        }
    }
    let l = LANGS.iter().position(|l| l.code == code).expect("a known language");
    let _back = Back(TEST_LANG.replace(Some(Lang(l as u8))));
    f()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn follows_the_setting_then_windows() {
        let cases = [
            ("", 0x0804, "zh-CN"),
            ("", 0x1004, "zh-CN"),
            ("", 0x0404, "zh-CN"), // Traditional: closer than English
            ("fr", 0x0804, "zh-CN"),
            ("", 0x0409, "en"),
            ("", 0x0809, "en"),
            ("", 0x0411, "en"),
            ("en", 0x0804, "en"),
            ("zh-CN", 0x0409, "zh-CN"),
        ];
        for (setting, langid, code) in cases {
            assert_eq!(resolve(setting, langid).code(), code, "{setting:?} {langid:#06x}");
        }
    }

    fn placeholders(s: &str) -> BTreeSet<&str> {
        s.split('{').skip(1).filter_map(|p| p.split_once('}')).map(|(k, _)| k).collect()
    }

    /// The keys of a language without the plural endings, and the placeholders of each.
    fn keys(l: &'static LangDef) -> Vec<(String, BTreeSet<&'static str>)> {
        l.get("");
        let mut v: Vec<_> = l.table.get().unwrap().iter().map(|(k, s)| (k.trim_end_matches("_one").trim_end_matches("_other").to_string(), placeholders(s))).collect();
        v.sort();
        v.dedup();
        v
    }

    #[test]
    fn languages_have_the_same_texts() {
        let zh = keys(&LANGS[ZH]);
        assert!(zh.len() >= 7, "{zh:?}");
        for l in &LANGS {
            assert_eq!(keys(l), zh, "{}", l.code);
        }
    }

    #[test]
    fn fills_and_counts() {
        assert_eq!(fill("{a} and {b}, {c}", &[("a", &"{b}"), ("b", &2)]), "{b} and 2, {c}");
        assert_eq!(fill("open { end", &[]), "open { end");
        assert_eq!(tr("rs.no.such.key"), "rs.no.such.key");
        with_lang("en", || {
            assert_eq!(trn("rs.remind.body", 1, &[]), "Your reminder: 1 minute a day");
            assert_eq!(trn("rs.remind.body", 60, &[]), "Your reminder: 60 minutes a day");
        });
        assert_eq!(trn("rs.remind.body", 1, &[]), "你设的提醒是每天 1 分钟");
    }

    #[test]
    fn tooltip_of_the_tray() {
        let all = || [tray_tooltip(false, None), tray_tooltip(true, None), tray_tooltip(false, Some(11520)), tray_tooltip(true, Some(11520))];
        assert_eq!(all(), ["Tai", "Tai · 已暂停", "Tai · 今天 3小时 12分", "Tai · 已暂停 · 今天 3小时 12分"]);
        assert_eq!(with_lang("en", all), ["Tai", "Tai · Paused", "Tai · 3h 12m today", "Tai · Paused · 3h 12m today"]);
    }
}
