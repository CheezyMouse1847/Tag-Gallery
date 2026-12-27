//! Rule34 adapter (`api.rule34.xxx`, Gelbooru-0.2-style DAPI).
//!
//! Requires a free account: `user_id` + `api_key` are sent as `user_id` and
//! `api_key` query parameters. Without both credentials `configured()` is
//! `false` and `search()` fails fast with [`ErrorKind::Auth`] without any
//! network request. Rule34 answers unauthenticated requests with HTTP 200 and
//! the JSON string `"Missing authentication. Go to api.rule34.xxx ..."`, which
//! is mapped to [`ErrorKind::Auth`] as well.

use crate::config::Config;
use crate::model::{Post, TagSuggestion};
use crate::providers::base::{ProviderError, ProviderQuery};
use crate::providers::dapi::{self, DapiProvider, DapiSite};

/// Static site descriptor for Rule34.
pub const SITE: DapiSite = DapiSite {
    id: "rule34",
    label: "Rule34",
    homepage: "https://rule34.xxx",
    api_base: "https://api.rule34.xxx/index.php",
    cdn_base: "https://api-cdn.rule34.xxx",
    post_url_prefix: "https://rule34.xxx/index.php?page=post&s=view&id=",
    tag_budget: 20,
    requires_auth: true,
    safe_only: false,
    notes: "Wymaga darmowego konta i klucza API: załóż konto na rule34.xxx, na stronie konta wygeneruj klucz API (sekcja API) i podaj go razem z ID użytkownika.",
    auth_hint: "Rule34 wymaga darmowego konta i klucza API (api.rule34.xxx) — dodaj ID użytkownika i klucz API w Ustawieniach.",
};

/// Build the Rule34 provider from configuration (credentials optional).
pub fn provider(config: &Config) -> DapiProvider {
    DapiProvider::new(&SITE, config)
}

/// Parse a Rule34 post-search response body. Pure; never panics.
pub fn parse_posts(body: &str) -> Result<Vec<Post>, ProviderError> {
    dapi::parse_posts(body, &SITE)
}

/// Build the Rule34 post search URL. Credentials are appended only if given.
pub fn build_search_url(q: &ProviderQuery, creds: Option<(&str, &str)>) -> String {
    dapi::build_search_url(&SITE, q, creds)
}

/// Build the Rule34 tag autocomplete URL. Credentials are appended only if given.
pub fn build_tag_url(prefix: &str, limit: usize, creds: Option<(&str, &str)>) -> String {
    dapi::build_tag_url(&SITE, prefix, limit, creds)
}

/// Map a non-2xx HTTP status/body from Rule34 to a provider error.
pub fn error_for_status(status: u16, body: &str) -> ProviderError {
    dapi::classify_http_error(&SITE, status, body)
}

/// Parse a Rule34 tag autocomplete response (empty on XML/HTML/unparseable).
pub fn parse_tag_suggestions(body: &str, prefix: &str, limit: usize) -> Vec<TagSuggestion> {
    dapi::parse_tag_suggestions(body, prefix, limit, &SITE)
}
