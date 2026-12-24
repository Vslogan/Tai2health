//! Plain data types shared by the core and the UI (serialized camelCase for the frontend).

use serde::{Deserialize, Serialize, Serializer};

/// Description shown instead of the stored one for processes whose own file description misleads. #408: WSLg windows
/// (Linux GUI apps under WSL) run inside `msrdc`, the Remote Desktop client, so they showed up as "远程桌面" for people
/// who never used Remote Desktop. #161: WeChat runs its mini programs in `WeChatAppEx`, which says nothing to anybody.
/// Display only: never written to the database (1.x keeps reading the real one).
pub fn description_hint(process: &str) -> Option<&'static str> {
    if process.eq_ignore_ascii_case("msrdc") {
        Some(crate::i18n::tr("rs.hint.wsl"))
    } else if process.eq_ignore_ascii_case("WeChatAppEx") {
        Some(crate::i18n::tr("rs.hint.miniPrograms"))
    } else {
        None
    }
}

/// Serialized with [`description_hint`] applied to `description` (see the manual `Serialize` impl below).
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct App {
    pub id: i64,
    pub name: String,
    pub alias: String,
    pub description: String,
    pub file: String,
    pub category_id: i64,
    pub icon_file: String,
    pub total_time: i64,
}

impl App {
    /// The description to show: [`description_hint`] when there is one, else the stored description.
    pub fn shown_description(&self) -> &str {
        description_hint(&self.name).unwrap_or(&self.description)
    }

    /// Display name: alias, then description, then process name (same order as the C# UI).
    pub fn display_name(&self) -> &str {
        if !self.alias.is_empty() {
            &self.alias
        } else if !self.shown_description().is_empty() {
            self.shown_description()
        } else {
            &self.name
        }
    }
}

impl Serialize for App {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Out<'a> {
            id: i64,
            name: &'a str,
            alias: &'a str,
            description: &'a str,
            file: &'a str,
            category_id: i64,
            icon_file: &'a str,
            total_time: i64,
        }
        Out {
            id: self.id,
            name: &self.name,
            alias: &self.alias,
            description: self.shown_description(),
            file: &self.file,
            category_id: self.category_id,
            icon_file: &self.icon_file,
            total_time: self.total_time,
        }
        .serialize(s)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Category {
    pub id: i64,
    pub name: String,
    pub icon_file: String,
    pub color: String,
    pub is_directory_match: bool,
    pub directories: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WebSite {
    pub id: i64,
    pub title: String,
    pub domain: String,
    pub alias: String,
    pub category_id: i64,
    pub icon_file: String,
    pub duration: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WebCategory {
    pub id: i64,
    pub name: String,
    pub icon_file: String,
    pub color: String,
}

/// An app with its total seconds in some range.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUsage {
    pub app: App,
    pub seconds: i64,
    /// 后台程序 (`filter::is_background_app`), so the UI does not re-implement the rule.
    #[serde(default)]
    pub background: bool,
}

impl AppUsage {
    pub fn new(app: App, seconds: i64) -> Self {
        let background = crate::filter::is_background_app(&app.name, &app.description, app.total_time);
        AppUsage { app, seconds, background }
    }
}

/// What [`crate::Db::clear_ignored`] removes (or removed): apps matched by the ignore list that have recorded time,
/// and sites with browse rows of URLs matched by the user's URL ignore list. Seconds are capped like every read.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IgnoredData {
    pub apps: usize,
    pub app_seconds: i64,
    pub sites: usize,
    pub site_seconds: i64,
    /// The URL ignore list has usable rules (sites are part of the clear).
    pub url_rules: bool,
}

/// First and last day, both included; None = all time.
pub type DateRange = Option<(chrono::NaiveDate, chrono::NaiveDate)>;

/// What to clear. The range must be complete: a forgotten argument never means "everything".
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ClearScope {
    All,
    Range { start: chrono::NaiveDate, end: chrono::NaiveDate },
}

impl ClearScope {
    pub fn range(&self) -> anyhow::Result<DateRange> {
        match *self {
            ClearScope::All => Ok(None),
            ClearScope::Range { start, end } if start <= end => Ok(Some((start, end))),
            ClearScope::Range { .. } => anyhow::bail!("the range ends before it starts"),
        }
    }
}

/// What [`crate::Db::clear_app`] removed, counted like on the app's page.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppClear {
    pub seconds: i64,
    /// Time credited through a 关联 group.
    pub link_seconds: i64,
    /// Days with time.
    pub days: i64,
}

/// What [`crate::Db::clear_site`] removed, counted like on the website's page.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteClear {
    pub seconds: i64,
    /// The website first, then its sub-domains.
    pub site_ids: Vec<i64>,
    /// Sub-domains with time.
    pub subdomains: i64,
}

/// A website with its total seconds in some range.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteUsage {
    pub site: WebSite,
    pub seconds: i64,
    /// 本机地址 (`filter::is_local_site`), so the UI does not re-implement the rule.
    #[serde(default)]
    pub local: bool,
}

impl SiteUsage {
    pub fn new(site: WebSite, seconds: i64) -> Self {
        let local = crate::filter::is_local_site(&site.domain);
        SiteUsage { site, seconds, local }
    }
}

/// One bucket of a time series (hour / day / month), keyed by its start.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Bucket {
    /// `yyyy-MM-dd HH:mm:ss` start of the bucket.
    pub time: String,
    pub seconds: i64,
}

/// Seconds per category for one bucket (stacked charts).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryBucket {
    pub time: String,
    /// `(category_id, seconds)`; category 0 is "uncategorized".
    pub values: Vec<(i64, i64)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryTotal {
    pub category_id: i64,
    pub seconds: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageVisit {
    pub url: String,
    pub title: String,
    pub log_time: String,
    pub seconds: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #408: msrdc shows the WSL hint (serialized and as display name) but keeps its stored description; an alias
    /// still wins; other apps are untouched.
    #[test]
    fn msrdc_gets_a_description_hint() {
        let a = App { id: 1, name: "msrdc".into(), description: "Remote Desktop".into(), ..Default::default() };
        assert_eq!(a.display_name(), "WSL 或远程桌面窗口");
        let v = serde_json::to_value(&a).unwrap();
        assert_eq!(v["description"], "WSL 或远程桌面窗口");
        assert_eq!(v["categoryId"], 0);
        assert_eq!(v["totalTime"], 0);
        assert_eq!(a.description, "Remote Desktop", "the stored value is unchanged");
        let aliased = App { alias: "Ubuntu".into(), ..a.clone() };
        assert_eq!(aliased.display_name(), "Ubuntu");
        let other = App { name: "mstsc".into(), description: "远程桌面连接".into(), ..Default::default() };
        assert_eq!(serde_json::to_value(&other).unwrap()["description"], "远程桌面连接");
        assert_eq!(description_hint("MSRDC"), Some("WSL 或远程桌面窗口"));
        assert_eq!(description_hint("WeChatAppEx"), Some("微信小程序"));
        // round trip through the frontend shape
        let back: App = serde_json::from_value(v).unwrap();
        assert_eq!(back.name, "msrdc");
    }
}
