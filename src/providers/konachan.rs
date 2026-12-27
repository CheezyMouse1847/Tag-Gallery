//! Konachan adapter (`konachan.com`, moebooru JSON API).
//!
//! Public API without credentials. See [`crate::providers::moebooru`] for the
//! shared implementation.

use crate::config::Config;
use crate::model::{Post, TagSuggestion};
use crate::providers::base::{ProviderError, ProviderQuery};
use crate::providers::moebooru::{self, MoebooruProvider, MoebooruSite};

/// Static site descriptor for Konachan.
pub const SITE: MoebooruSite = MoebooruSite {
    id: "konachan",
    label: "Konachan",
    homepage: "https://konachan.com",
    base: "https://konachan.com",
    notes: "Publiczne API, bez klucza.",
    tag_budget: 6,
};

/// Build the Konachan provider from configuration.
pub fn provider(config: &Config) -> MoebooruProvider {
    MoebooruProvider::new(&SITE, config)
}

/// Parse a Konachan `/post.json` body. Pure; never panics.
pub fn parse_posts(body: &str) -> Result<Vec<Post>, ProviderError> {
    moebooru::parse_posts(&SITE, body)
}

/// Build the Konachan `/post.json` search URL.
pub fn build_search_url(q: &ProviderQuery) -> String {
    moebooru::build_search_url(&SITE, q)
}

/// Build the Konachan `/tag.json` autocomplete URL.
pub fn build_tag_suggest_url(prefix: &str, limit: usize) -> String {
    moebooru::build_tag_suggest_url(&SITE, prefix, limit)
}

/// Map a non-2xx HTTP status/body from Konachan to a provider error.
pub fn error_for_status(status: u16, body: &str) -> ProviderError {
    moebooru::error_for_status(&SITE, status, body)
}

/// Parse a Konachan `/tag.json` response, filtering fuzzy junk matches.
pub fn parse_tag_suggestions(body: &str, prefix: &str, limit: usize) -> Vec<TagSuggestion> {
    moebooru::parse_tag_suggestions(&SITE, body, prefix, limit)
}
