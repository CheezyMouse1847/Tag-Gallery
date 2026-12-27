//! Provider registry. Concrete adapters live in sibling modules and implement
//! [`base::Provider`].
//!
//! | id | label | auth | notes |
//! |----|-------|------|-------|
//! | `rule34` | Rule34 | `user_id` + `api_key` (required) | Gelbooru-0.2 DAPI on `api.rule34.xxx` |
//! | `gelbooru` | Gelbooru | `user_id` + `api_key` (required) | DAPI 0.2 JSON |
//! | `e621` | e621 | optional `login` + `api_key` (Basic) | descriptive User-Agent mandatory |
//! | `danbooru` | Danbooru | optional `login` + `api_key` (Basic) | anonymous: max 2 tags per query |
//! | `safebooru` | Safebooru (SFW) | none | safe-only DAPI source |
//! | `konachan` | Konachan | none | moebooru JSON |
//! | `yandere` | Yandere | none | moebooru JSON |
//! | `reddit` | Reddit | optional `client_id` + secret (OAuth) | search JSON API |
//! | `pornhub` | Pornhub | none | unofficial HTML scraping (best-effort) |

pub mod base;
pub mod danbooru;
pub mod dapi;
pub mod e621;
pub mod gelbooru;
pub mod konachan;
pub mod moebooru;
pub mod pornhub;
pub mod reddit;
pub mod rule34;
pub mod safebooru;
pub mod util;
pub mod yandere;

pub use base::{
    ErrorKind, Provider, ProviderError, ProviderPage, ProviderQuery, SAFETY_UPSTREAM_TAGS,
};

use crate::config::Config;
use std::sync::Arc;

/// Build all providers with the current credentials from `config`.
///
/// The order is stable and is also the UI order:
/// `rule34`, `gelbooru`, `e621`, `danbooru`, `safebooru`, `konachan`, `yandere`,
/// `reddit`, `pornhub`.
///
/// All providers are always returned, even when `rule34`/`gelbooru` lack
/// credentials (`configured()` reports `false` so the UI can list them).
pub fn build_providers(config: &Config) -> Vec<Arc<dyn Provider>> {
    vec![
        Arc::new(rule34::provider(config)),
        Arc::new(gelbooru::provider(config)),
        Arc::new(e621::E621Provider::new(config)),
        Arc::new(danbooru::DanbooruProvider::new(config)),
        Arc::new(safebooru::provider(config)),
        Arc::new(konachan::provider(config)),
        Arc::new(yandere::provider(config)),
        Arc::new(reddit::RedditProvider::new(config)),
        Arc::new(pornhub::PornhubProvider::new(config)),
    ]
}
