//! Refusals and failures with a text of their own (`err.<code>` in the language files), see `tai_core::errcode`.

use serde_json::Value;

/// The error for the page. Only the command and the code are logged: `args` can hold names and paths.
pub fn coded(cmd: &'static str, code: &'static str, args: Value) -> String {
    log::info!("{cmd}: {code}");
    tai_core::errcode::json(code, args)
}
