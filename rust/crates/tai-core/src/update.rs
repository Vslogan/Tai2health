//! Check for a newer release (#294): one GET to the GitHub API, only when the user clicks 检查更新 or switched on
//! 启动时检查更新. Nothing is uploaded. The shell opens the download page; Tai never updates itself.

use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

// 本分支的更新检查指向**自己的仓库**（Vslogan/Tai2health）：安装包、更新说明都发在这里。
// 上游（woijfwefw/Tai）的版本号会被我们让开一位：本分支的版本永远是 `x.y.9n`（如上游 2.6.1 → 我们 2.6.91），
// 所以「上游也发布过同号版本」不会让用户以为已经是最新的。
const LATEST: &str = "https://api.github.com/repos/Vslogan/Tai2health/releases/latest";
const RELEASES: &str = "https://github.com/Vslogan/Tai2health/releases";
/// In `Data/`, next to the config.
pub const STATE_FILE: &str = "update-state.json";

/// Longer release notes are cut: they are kept in the state file.
const NOTES_MAX: usize = 20_000;

/// A published release: version without the leading `v`, its page, and what is new (Markdown, both languages).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Release {
    pub version: String,
    pub url: String,
    pub notes: String,
}

/// A release newer than the running version, for the page.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Update {
    #[serde(flatten)]
    pub release: Release,
    /// The running version.
    pub current: String,
    /// The dialog about it was open already: it does not open by itself again.
    pub told: bool,
    /// 跳过这个版本: only 检查更新 still shows it.
    pub skipped: bool,
}

/// The day of the last check and the release it found, so a restart neither asks again nor forgets the answer; and what
/// the user was told or has said about it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct State {
    pub checked: Option<NaiveDate>,
    pub latest: Option<Release>,
    /// The version whose dialog was open.
    pub told: Option<String>,
    /// 跳过这个版本.
    pub skipped: Option<String>,
    /// Tai asked whether to check after starting.
    pub asked: bool,
}

impl State {
    /// A missing or unreadable file means never checked.
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string(self)?)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    /// The release found last, when it is newer than the running version.
    pub fn newer_than(&self, current: &str) -> Option<Update> {
        let release = self.latest.clone().filter(|r| is_newer(&r.version, current))?;
        let is = |v: &Option<String>| v.as_ref() == Some(&release.version);
        let (told, skipped) = (is(&self.told), is(&self.skipped));
        Some(Update { release, current: current.into(), told, skipped })
    }

    /// The same, but nothing about a version the user skipped.
    pub fn to_tell(&self, current: &str) -> Option<Update> {
        self.newer_than(current).filter(|u| !u.skipped)
    }

    /// Whether to ask the user about checking after starting: once, and not somebody who has checked before. They know
    /// the switch, and may have turned it off.
    pub fn ask(&mut self) -> bool {
        !std::mem::replace(&mut self.asked, true) && self.checked.is_none()
    }
}

/// Ask GitHub for the latest release (drafts and pre-releases are never "latest").
pub fn fetch_latest() -> Result<Release> {
    let agent = ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .user_agent("Tai")
            .https_only(true)
            .timeout_connect(Some(Duration::from_secs(5)))
            .timeout_global(Some(Duration::from_secs(10)))
            .build(),
    );
    let mut resp = agent.get(LATEST).header("Accept", "application/vnd.github+json").call()?;
    parse_release(&resp.body_mut().with_config().limit(1024 * 1024).read_to_string()?)
}

fn parse_release(json: &str) -> Result<Release> {
    #[derive(Deserialize)]
    struct Latest {
        tag_name: String,
        #[serde(default)]
        html_url: String,
        body: Option<String>,
    }
    let r: Latest = serde_json::from_str(json).context("unexpected answer")?;
    let version = r.tag_name.trim().trim_start_matches(['v', 'V']).to_string();
    version_key(&version).context("the release tag is not a version")?;
    // This page gets opened in the browser: only ever a GitHub one.
    let url = if r.html_url.starts_with("https://github.com/") { r.html_url } else { RELEASES.into() };
    let notes = r.body.unwrap_or_default().trim().chars().take(NOTES_MAX).collect();
    Ok(Release { version, url, notes })
}

/// `2.1.0` / `v2.1` / `1.5.0.6` / `2.1.0-beta.1` as (numbers, not a pre-release), ordered by version; None = not a
/// version.
fn version_key(v: &str) -> Option<([u64; 4], bool)> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let v = v.split('+').next()?; // build metadata does not count
    let (nums, pre) = v.split_once('-').map_or((v, None), |(n, p)| (n, Some(p)));
    let mut key = [0; 4];
    for (i, part) in nums.split('.').enumerate() {
        *key.get_mut(i)? = part.parse().ok()?;
    }
    Some((key, pre.is_none()))
}

/// Is `latest` a later version than `current`? False when either is not a version.
pub fn is_newer(latest: &str, current: &str) -> bool {
    matches!((version_key(latest), version_key(current)), (Some(l), Some(c)) if l > c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        for (latest, current) in [("2.0.1", "2.0.0"), ("v2.1", "2.0.9"), ("2.10.0", "2.9.0"), ("3", "2.9.9"), ("2.0.0", "2.0.0-beta.1"), ("2.0.0", "1.5.0.6")] {
            assert!(is_newer(latest, current), "{latest} > {current}");
            assert!(!is_newer(current, latest), "{current} < {latest}");
        }
        for (latest, current) in [("2.0.0", "2.0.0"), ("v2.0", "2.0.0"), ("2.0.0+7", "2.0.0"), ("nightly", "2.0.0"), ("", "2.0.0"), ("2.x", "1.0.0"), ("1.2.3.4.5", "1.0.0")] {
            assert!(!is_newer(latest, current), "{latest} is not newer than {current}");
        }
    }

    #[test]
    fn reads_the_answer() {
        let r = parse_release(r#"{"tag_name":"v2.1.0","html_url":"https://github.com/o/r/releases/tag/v2.1.0","assets":[]}"#).unwrap();
        assert_eq!(r, Release { version: "2.1.0".into(), url: "https://github.com/o/r/releases/tag/v2.1.0".into(), notes: String::new() });
        let r = parse_release(r#"{"tag_name":"2.1.0","html_url":"file:///C:/x.exe","body":null}"#).unwrap();
        assert_eq!((r.url.as_str(), r.notes.as_str()), (RELEASES, ""), "only a GitHub page is ever opened");
        let r = parse_release(r###"{"tag_name":"2.1.0","body":"## 新功能\r\n\r\n- **圆角**\r\n"}"###).unwrap();
        assert_eq!(r.notes, "## 新功能\r\n\r\n- **圆角**");
        let long = serde_json::json!({ "tag_name": "2.1.0", "body": "圆".repeat(NOTES_MAX + 5) }).to_string();
        assert_eq!(parse_release(&long).unwrap().notes.chars().count(), NOTES_MAX);
        assert!(parse_release(r#"{"tag_name":"nightly"}"#).is_err());
        assert!(parse_release(r#"{"message":"Not Found"}"#).is_err());
        assert!(parse_release("<html>").is_err());
    }

    #[test]
    fn remembers_the_last_check() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join(STATE_FILE);
        assert_eq!(State::load(&p), State::default());
        let s = State {
            checked: NaiveDate::from_ymd_opt(2026, 1, 5),
            latest: Some(Release { version: "2.1.0".into(), url: RELEASES.into(), notes: "- 圆角".into() }),
            ..State::default()
        };
        s.save(&p).unwrap();
        let back = State::load(&p);
        assert_eq!(back, s);
        assert_eq!(back.newer_than("2.0.0").map(|u| (u.release.version, u.release.notes, u.current)), Some(("2.1.0".into(), "- 圆角".into(), "2.0.0".into())));
        assert_eq!(back.newer_than("2.1.0"), None, "after the update the old answer says nothing");
        std::fs::write(&p, "{bad").unwrap();
        assert_eq!(State::load(&p), State::default());
        // written by 2.5
        std::fs::write(&p, r#"{"checked":"2026-12-20","latest":{"version":"2.6.0","url":"u"}}"#).unwrap();
        let u = State::load(&p).to_tell("2.5.0").unwrap();
        assert_eq!((u.release.notes.as_str(), u.told), ("", false));
    }

    #[test]
    fn a_version_is_told_once_and_can_be_skipped() {
        let release = |v: &str| Some(Release { version: v.into(), ..Release::default() });
        let mut s = State { latest: release("2.6.0"), ..State::default() };
        let told = |s: &State| s.to_tell("2.5.0").map(|u| u.told);
        assert_eq!(told(&s), Some(false));
        s.told = Some("2.6.0".into());
        assert_eq!(told(&s), Some(true));
        s.skipped = Some("2.6.0".into());
        assert_eq!(told(&s), None);
        assert!(s.newer_than("2.5.0").unwrap().skipped, "检查更新 still finds it");
        // the next one is news again
        s.latest = release("2.6.1");
        assert_eq!(told(&s), Some(false));
        assert_eq!(s.to_tell("2.6.1"), None);
        let json = serde_json::to_value(s.to_tell("2.5.0").unwrap()).unwrap();
        assert_eq!(json, serde_json::json!({ "version": "2.6.1", "url": "", "notes": "", "current": "2.5.0", "told": false, "skipped": false }));
    }

    #[test]
    fn asks_once_about_checking() {
        let mut s = State::default();
        assert_eq!((s.ask(), s.ask()), (true, false));
        let mut s = State { checked: NaiveDate::from_ymd_opt(2026, 1, 5), ..State::default() };
        assert!(!s.ask(), "has checked before");
    }

    /// Asks the real GitHub API: `cargo test -p tai-core -- --ignored asks_github`.
    #[test]
    #[ignore]
    fn asks_github() {
        let r = fetch_latest().unwrap();
        assert!(version_key(&r.version).is_some() && r.url.starts_with("https://github.com/"), "{r:?}");
        assert!(!r.notes.is_empty());
        println!("{} {} {} chars", r.version, r.url, r.notes.chars().count());
    }
}
