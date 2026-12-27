//! Tag Gallery – library crate.
//!
//! Modules:
//! * [`config`] – XDG paths, `config.toml`, env overrides, credentials
//! * [`model`] – shared data model (Post, SearchRequest/Response, Job, ...)
//! * [`providers`] – booru adapters (Rule34, Gelbooru, e621, Danbooru, Safebooru, Konachan, Yandere)
//! * [`tags`] – keyword → canonical tag translation, safety blocklist
//! * [`search`] – concurrent multi-source search, filtering, sorting, caching
//! * [`store`] – persistent favorites + library index
//! * [`downloads`] – download queue, allow-listed hosts, streaming, progress
//! * [`server`] – axum HTTP API + embedded frontend
//! * [`mcp`] – Model Context Protocol server over stdio for chat clients
//! * [`tag_data`] – curated alias dictionaries and safety list

pub mod config;
pub mod downloads;
pub mod mcp;
#[cfg(feature = "native-window")]
pub mod native_window;
pub mod model;
pub mod providers;
pub mod search;
pub mod server;
pub mod store;
pub mod tag_data;
pub mod tags;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
