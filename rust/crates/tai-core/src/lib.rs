//! Tai core: usage tracking, storage and statistics. UI-agnostic; the Tauri app
//! (or any other front end) drives it through these modules.

pub mod config;
pub mod db;
pub mod diag;
pub mod export;
pub mod filter;
pub mod catalog;
pub mod categories;
pub mod detail;
pub mod insights;
pub mod legacy;
pub mod web_insights;
pub mod models;
pub mod session;
pub mod store;
pub mod timeutil;
pub mod tracker;
pub mod presence;
pub mod reminders;
pub mod alarms;
pub mod url;
pub mod web;
pub mod webserver;
#[cfg(windows)]
pub mod win;

pub use config::Config;
pub use db::Db;
