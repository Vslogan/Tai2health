//! Errors for the user cross to the pages as a code, `{"code":"nameTaken","args":{}}`; the page shows the text of
//! `err.<code>` in its language (app/src/lib/err.ts). `args` can hold names: they never go to the log.

use serde_json::{json, Value};

pub fn json(code: &str, args: Value) -> String {
    json!({ "code": code, "args": args }).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_back() {
        let v: Value = serde_json::from_str(&json("importRestoreFailed", json!({ "backup": r"D:\a b\x.db" }))).unwrap();
        assert_eq!((v["code"].as_str(), v["args"]["backup"].as_str()), (Some("importRestoreFailed"), Some(r"D:\a b\x.db")));
    }
}
