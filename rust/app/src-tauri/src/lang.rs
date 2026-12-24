//! Which language the program speaks. `TAI_LANG=<code>` overrides it for tests and screenshots; `qps` is the pages' test
//! language (accented and longer English), with English for the texts of the shell.

use serde::Serialize;
use tai_core::i18n::{self, Lang};

const ENV: &str = "TAI_LANG";
const PSEUDO: &str = "qps";

fn from_env() -> Option<String> {
    std::env::var(ENV).ok().filter(|v| !v.is_empty())
}

fn ui_langid() -> u16 {
    #[cfg(windows)]
    return tai_core::win::ui_langid();
    #[cfg(not(windows))]
    return 0;
}

/// The language for a setting ("" = follow Windows).
pub fn pick(setting: &str) -> Lang {
    match from_env() {
        Some(v) => i18n::resolve(if v == PSEUDO { "en" } else { &v }, ui_langid()),
        None => i18n::resolve(setting, ui_langid()),
    }
}

/// The language of the pages.
pub fn ui_code() -> &'static str {
    if from_env().as_deref() == Some(PSEUDO) { PSEUDO } else { i18n::lang().code() }
}

#[derive(Serialize)]
pub struct LangName {
    code: &'static str,
    name: &'static str,
}

#[derive(Serialize)]
pub struct UiLanguage {
    code: &'static str,
    list: Vec<LangName>,
}

#[tauri::command]
pub fn ui_language() -> UiLanguage {
    UiLanguage { code: ui_code(), list: i18n::LANGS.iter().map(|l| LangName { code: l.code, name: l.name }).collect() }
}
