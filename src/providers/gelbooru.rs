//! Gelbooru adapter (`gelbooru.com`, DAPI 0.2 JSON).
//!
//! Requires `user_id` + `api_key` from the account settings. Without them
//! `configured()` is `false` and `search()` fails fast with
//! [`ErrorKind::Auth`] without hitting the network. Gelbooru itself answers
//! unauthenticated requests with HTTP 401 and an empty body.

use crate::config::Config;
use crate::model::{Post, TagSuggestion};
use crate::providers::base::{ProviderError, ProviderQuery};
use crate::providers::dapi::{self, DapiProvider, DapiSite};

/// Static site descriptor for Gelbooru.
pub const SITE: DapiSite = DapiSite {
    id: "gelbooru",
    label: "Gelbooru",
    homepage: "https://gelbooru.com",
    api_base: "https://gelbooru.com/index.php",
    cdn_base: "https://img3.gelbooru.com",
    post_url_prefix: "https://gelbooru.com/index.php?page=post&s=view&id=",
    tag_budget: 20,
    requires_auth: true,
    safe_only: false,
    notes: "Wymaga klucza API i ID użytkownika: na gelbooru.com załóż konto, w opcjach konta (API Access) znajdziesz swój user_id i klucz API.",
    auth_hint: "Gelbooru wymaga klucza API i ID użytkownika z ustawień konta — dodaj je w Ustawieniach.",
};

/// Build the Gelbooru provider from configuration (credentials optional).
pub fn provider(config: &Config) -> DapiProvider {
    DapiProvider::new(&SITE, config)
}

/// Parse a Gelbooru post-search response body (`{"post":[...]}` or array). Pure.
pub fn parse_posts(body: &str) -> Result<Vec<Post>, ProviderError> {
    dapi::parse_posts(body, &SITE)
}

/// Build the Gelbooru post search URL. Credentials are appended only if given.
pub fn build_search_url(q: &ProviderQuery, creds: Option<(&str, &str)>) -> String {
    dapi::build_search_url(&SITE, q, creds)
}

/// Build the Gelbooru tag autocomplete URL. Credentials are appended only if given.
pub fn build_tag_url(prefix: &str, limit: usize, creds: Option<(&str, &str)>) -> String {
    dapi::build_tag_url(&SITE, prefix, limit, creds)
}

/// Map a non-2xx HTTP status/body from Gelbooru to a provider error.
pub fn error_for_status(status: u16, body: &str) -> ProviderError {
    dapi::classify_http_error(&SITE, status, body)
}

/// Parse a Gelbooru tag autocomplete response (empty on XML/HTML/unparseable).
pub fn parse_tag_suggestions(body: &str, prefix: &str, limit: usize) -> Vec<TagSuggestion> {
    dapi::parse_tag_suggestions(body, prefix, limit, &SITE)
}
