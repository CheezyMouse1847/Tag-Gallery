//! Safebooru adapter (`safebooru.org`, SFW-only Gelbooru-0.2-style DAPI).
//!
//! No credentials are needed and the site only hosts general/safe content.
//! `json=1` returns a JSON array (or an empty 200 body when nothing matches).
//! The tag endpoint ignores `json=1` and answers with XML, so tag autocomplete
//! degrades gracefully to an empty list.

use crate::config::Config;
use crate::model::{Post, TagSuggestion};
use crate::providers::base::{ProviderError, ProviderQuery};
use crate::providers::dapi::{self, DapiProvider, DapiSite};

/// Static site descriptor for Safebooru.
pub const SITE: DapiSite = DapiSite {
    id: "safebooru",
    label: "Safebooru (SFW)",
    homepage: "https://safebooru.org",
    api_base: "https://safebooru.org/index.php",
    cdn_base: "https://safebooru.org",
    post_url_prefix: "https://safebooru.org/index.php?page=post&s=view&id=",
    tag_budget: 20,
    requires_auth: false,
    safe_only: true,
    notes: "Serwis tylko z treściami SFW (bez 18+).",
    auth_hint: "",
};

/// Build the Safebooru provider from configuration.
pub fn provider(config: &Config) -> DapiProvider {
    DapiProvider::new(&SITE, config)
}

/// Parse a Safebooru post-search response body. Pure; never panics.
pub fn parse_posts(body: &str) -> Result<Vec<Post>, ProviderError> {
    dapi::parse_posts(body, &SITE)
}

/// Build the Safebooru post search URL (no credentials are ever sent).
pub fn build_search_url(q: &ProviderQuery) -> String {
    dapi::build_search_url(&SITE, q, None)
}

/// Map a non-2xx HTTP status/body from Safebooru to a provider error.
pub fn error_for_status(status: u16, body: &str) -> ProviderError {
    dapi::classify_http_error(&SITE, status, body)
}

/// Best-effort tag autocomplete parser. Safebooru currently answers with XML
/// even when `json=1` is requested, so this returns an empty list for it.
pub fn parse_tag_suggestions(body: &str, prefix: &str, limit: usize) -> Vec<TagSuggestion> {
    dapi::parse_tag_suggestions(body, prefix, limit, &SITE)
}
