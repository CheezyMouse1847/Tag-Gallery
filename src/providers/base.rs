//! Provider interface shared by all booru adapters.
//!
//! Concrete adapters live in sibling modules and are wired up in
//! `providers::build_providers`. This file is owned by the core and should not
//! be changed when adding a source.

use crate::model::TagSuggestion;
use async_trait::async_trait;
use std::fmt;

/// Query handed to a single provider.
#[derive(Debug, Clone)]
pub struct ProviderQuery {
    /// Positive tags for this provider (already translated to canonical booru
    /// tags). May contain meta tags such as `rating:...`; providers pass them
    /// through untouched.
    pub tags: Vec<String>,
    /// User-requested exclusions without the leading `-`.
    pub exclude_tags: Vec<String>,
    /// Built-in child-safety exclusions. A provider may append them to the
    /// upstream query when its tag budget allows, but the search engine always
    /// applies the same filter locally to every returned post as well.
    pub safety_excludes: Vec<String>,
    /// Maximum number of items the provider should return (1..=100).
    pub limit: u32,
    /// 1-based page number.
    pub page: u32,
}

impl ProviderQuery {
    /// Compose the upstream tag string: positive tags, user exclusions,
    /// optionally safety exclusions, respecting `budget` total tags (0 = no limit).
    ///
    /// The returned string never contains `-`-less safety exclusions as
    /// positives; every exclusion is emitted as `-tag`.
    pub fn upstream_tags(&self, include_safety: bool, budget: usize) -> String {
        let mut parts: Vec<String> = Vec::new();
        let push_unique = |parts: &mut Vec<String>, raw: String| {
            let t = raw.trim().to_string();
            if t.is_empty() {
                return;
            }
            if !parts.iter().any(|p| p.eq_ignore_ascii_case(&t)) {
                parts.push(t);
            }
        };
        for t in &self.tags {
            push_unique(&mut parts, t.clone());
        }
        for t in &self.exclude_tags {
            let clean = t.trim().trim_start_matches('-');
            if clean.is_empty() {
                continue;
            }
            // Do not negate something the user explicitly asked to include.
            if parts.iter().any(|p| !p.starts_with('-') && p.eq_ignore_ascii_case(clean)) {
                continue;
            }
            push_unique(&mut parts, format!("-{clean}"));
        }
        if include_safety {
            for t in &self.safety_excludes {
                let clean = t.trim().trim_start_matches('-');
                if clean.is_empty() {
                    continue;
                }
                if parts.iter().any(|p| !p.starts_with('-') && p.eq_ignore_ascii_case(clean)) {
                    continue;
                }
                let neg = format!("-{clean}");
                if let Some(pos) = parts.iter().position(|p| p.eq_ignore_ascii_case(&neg)) {
                    // keep existing position
                    let _ = pos;
                    continue;
                }
                parts.push(neg);
            }
        }
        if budget > 0 && parts.len() > budget {
            // Keep every positive tag; only trim trailing exclusions to fit the budget.
            let positives = parts.iter().filter(|p| !p.starts_with('-')).count();
            let keep = budget.max(positives);
            parts.truncate(keep);
        }
        parts.join(" ")
    }
}

/// A single page of normalised posts returned by a provider.
#[derive(Debug, Clone, Default)]
pub struct ProviderPage {
    pub posts: Vec<crate::model::Post>,
    /// Heuristic: provider returned a full page, so another page probably exists.
    pub has_more: bool,
}

/// Error category used to build helpful messages in the API/UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    Auth,
    RateLimit,
    Query,
    Network,
    Parse,
    Upstream,
    Unsupported,
}

impl ErrorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ErrorKind::Auth => "auth",
            ErrorKind::RateLimit => "rate_limit",
            ErrorKind::Query => "query",
            ErrorKind::Network => "network",
            ErrorKind::Parse => "parse",
            ErrorKind::Upstream => "upstream",
            ErrorKind::Unsupported => "unsupported",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ProviderError {
    pub kind: ErrorKind,
    pub message: String,
}

impl ProviderError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        ProviderError {
            kind,
            message: message.into(),
        }
    }
    pub fn auth(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Auth, message)
    }
    pub fn rate_limit(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::RateLimit, message)
    }
    pub fn query(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Query, message)
    }
    pub fn network(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Network, message)
    }
    pub fn parse(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Parse, message)
    }
    pub fn upstream(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Upstream, message)
    }
}

impl fmt::Display for ProviderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ProviderError {}

/// Adapter for one booru / gallery site.
#[async_trait]
pub trait Provider: Send + Sync {
    /// Stable identifier (`rule34`, `gelbooru`, `e621`, `danbooru`, `safebooru`, `konachan`, `yandere`).
    fn id(&self) -> &'static str;
    /// Display name.
    fn label(&self) -> &'static str;
    /// Public homepage of the site.
    fn homepage(&self) -> &'static str;
    /// Whether the source requires an account/API key to search.
    fn requires_auth(&self) -> bool {
        false
    }
    /// Whether the source is fully usable right now (credentials present).
    fn configured(&self) -> bool {
        true
    }
    /// True for sources that only contain safe/general content (e.g. Safebooru).
    fn safe_only(&self) -> bool {
        false
    }
    fn supports_video(&self) -> bool {
        true
    }
    /// Short note shown in settings (Polish UI).
    fn notes(&self) -> &'static str {
        ""
    }
    /// Kind of credential form: `"user_id"`, `"login"` or `""`.
    fn auth_kind(&self) -> &'static str {
        ""
    }

    /// Fetch one page of posts matching the query.
    async fn search(&self, q: &ProviderQuery) -> Result<ProviderPage, ProviderError>;

    /// Tag autocomplete for a prefix / substring.
    async fn suggest_tags(&self, _prefix: &str, _limit: usize) -> Result<Vec<TagSuggestion>, ProviderError> {
        Ok(Vec::new())
    }

    /// Resolve an alias (e.g. `redhead` → `red_hair`) to its canonical tag.
    async fn resolve_alias(&self, _term: &str) -> Result<Option<String>, ProviderError> {
        Ok(None)
    }
}

/// The built-in exclusion list sent upstream when a provider has tag budget to spare.
/// The authoritative safety filter lives in `crate::tags::is_blocked_post`.
pub const SAFETY_UPSTREAM_TAGS: &[&str] = &[
    "loli",
    "lolicon",
    "shota",
    "shotacon",
    "child",
    "underage",
    "preteen",
    "toddler",
    "infant",
    "cub",
];

#[cfg(test)]
mod tests {
    use super::*;

    fn q() -> ProviderQuery {
        ProviderQuery {
            tags: vec!["red_hair".into(), "1girl".into()],
            exclude_tags: vec!["3d".into(), "red_hair".into()],
            safety_excludes: SAFETY_UPSTREAM_TAGS.iter().map(|s| s.to_string()).collect(),
            limit: 40,
            page: 1,
        }
    }

    #[test]
    fn upstream_without_safety() {
        let s = q().upstream_tags(false, 0);
        assert_eq!(s, "red_hair 1girl -3d");
    }

    #[test]
    fn upstream_with_safety_and_budget() {
        let s = q().upstream_tags(true, 6);
        let parts: Vec<&str> = s.split(' ').collect();
        assert_eq!(parts.len(), 6);
        assert_eq!(parts[0], "red_hair");
        assert_eq!(parts[1], "1girl");
        assert_eq!(parts[2], "-3d");
        assert!(parts[3].starts_with("-loli"));
    }

    #[test]
    fn does_not_negate_positive() {
        let mut query = q();
        // Try to exclude a tag that is also a positive: it must stay positive,
        // while the other exclusion (`-3d`) is still kept.
        query.exclude_tags = vec!["1girl".into(), "3d".into()];
        assert_eq!(query.upstream_tags(false, 0), "red_hair 1girl -3d");
    }
}
