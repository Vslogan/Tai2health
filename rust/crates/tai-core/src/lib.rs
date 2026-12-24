//! Tai core: usage tracking, storage and statistics. UI-agnostic; the Tauri app
//! (or any other front end) drives it through these modules.

pub mod app_merge;
pub mod app_names;
pub mod autostart;
pub mod backup;
mod cat_add;
pub mod cat_io;
pub mod cleared;
pub mod config;
pub mod db;
pub mod diag;
pub mod errcode;
pub mod export;
pub mod filter;
pub mod catalog;
pub mod categories;
pub mod detail;
pub mod i18n;
pub mod insights;
pub mod ledger;
pub mod legacy;
pub mod live;
pub mod live_paint;
pub mod live_panel;
pub mod live_place;
mod merge;
pub(crate) mod pending;
pub mod web_insights;
pub mod models;
pub mod reminders;
pub mod rules;
pub mod session;
pub mod site_share;
pub mod store;
pub mod timeutil;
pub mod title_store;
pub mod titles;
pub mod tracker;
pub mod update;
pub mod presence;
pub mod health;
pub mod alarms;
pub mod url;
pub mod web;
mod web_gate;
pub mod webserver;
#[cfg(windows)]
pub mod screens;
#[cfg(windows)]
pub mod win;
pub mod window_rules;

pub use config::Config;
pub use db::Db;
