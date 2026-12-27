//! Shared adapter for moebooru-based sites: Konachan (`konachan.com`) and
//! Yandere (`yande.re`).
//!
//! * Public JSON API, no credentials: `/post.json?tags=...&limit=N&page=P`,
//!   `/tag.json?name=<prefix>&limit=N`.
//! * Query tags: `upstream_tags(true, 6)` (moebooru rejects overly long tag
//!   lists; positives are always kept by the helper).
//! * `created_at` is a unix timestamp in seconds and is converted to ISO-8601
//!   UTC. Ratings are `s`/`q`/`e`. Tags are one space-separated string.
//! * The tag endpoint returns fuzzy substring matches (even odd names such as
//!   `#red_hair` or `red+eyes`); results are filtered by prefix/substring and
//!   ranked with exact and prefix hits first.

use crate::config::Config;
use crate::model::{ext_from_url, make_uid, Post, Tag, TagKind, TagSuggestion};
use crate::providers::base::{Provider, ProviderError, ProviderPage, ProviderQuery};
use crate::providers::util;
use async_trait::async_trait;
use reqwest::Client;
use serde_json::Value;
use std::collections::HashSet;
use url::Url;

/// Static description of one moebooru site.
#[derive(Debug, Clone, Copy)]
pub struct MoebooruSite {
    pub id: &'static str,
    pub label: &'static str,
    pub homepage: &'static str,
    /// Origin, e.g. `https://konachan.com`.
    pub base: &'static str,
    pub notes: &'static str,
    pub tag_budget: usize,
}

impl MoebooruSite {
    pub fn posts_url(&self) -> String {
        format!("{}/post.json", self.base)
    }
    pub fn tags_url(&self) -> String {
        format!("{}/tag.json", self.base)
    }
    pub fn post_url(&self, id: &str) -> String {
        format!("{}/post/show/{}", self.base, id)
    }
}

/// Shared moebooru provider parameterised by a [`MoebooruSite`].
pub struct MoebooruProvider {
    site: &'static MoebooruSite,
    client: Client,
}

impl MoebooruProvider {
    pub fn new(site: &'static MoebooruSite, config: &Config) -> Self {
        MoebooruProvider {
            site,
            client: util::build_client(config, util::USER_AGENT),
        }
    }

    pub fn site(&self) -> &'static MoebooruSite {
        self.site
    }
}

#[async_trait]
impl Provider for MoebooruProvider {
    fn id(&self) -> &'static str {
        self.site.id
    }
    fn label(&self) -> &'static str {
        self.site.label
    }
    fn homepage(&self) -> &'static str {
        self.site.homepage
    }
    fn requires_auth(&self) -> bool {
        false
    }
    fn configured(&self) -> bool {
        true
    }
    fn safe_only(&self) -> bool {
        false
    }
    fn supports_video(&self) -> bool {
        true
    }
    fn notes(&self) -> &'static str {
        self.site.notes
    }
    fn auth_kind(&self) -> &'static str {
        ""
    }

    async fn search(&self, q: &ProviderQuery) -> Result<ProviderPage, ProviderError> {
        let url = build_search_url(self.site, q);
        let resp = util::send_request(self.client.get(url), self.site.label).await?;
        if !util::is_success(resp.status) {
            return Err(error_for_status(self.site, resp.status, &resp.body));
        }
        let posts = parse_posts(self.site, &resp.body)?;
        let limit = util::clamp_limit(q.limit) as usize;
        let has_more = posts.len() >= limit;
        Ok(ProviderPage { posts, has_more })
    }

    async fn suggest_tags(
        &self,
        prefix: &str,
        limit: usize,
    ) -> Result<Vec<TagSuggestion>, ProviderError> {
        let prefix = prefix.trim();
        if prefix.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        let url = build_tag_suggest_url(self.site, prefix, limit);
        let resp = match util::send_request(self.client.get(url), self.site.label).await {
            Ok(r) => r,
            Err(_) => return Ok(Vec::new()),
        };
        if !util::is_success(resp.status) {
            return Ok(Vec::new());
        }
        Ok(parse_tag_suggestions(self.site, &resp.body, prefix, limit))
    }
}

// ---------------------------------------------------------------------------
// Query building (pure)
// ---------------------------------------------------------------------------

/// Build `/post.json?tags=...&limit=N&page=P`.
pub fn build_search_url(site: &MoebooruSite, q: &ProviderQuery) -> String {
    let limit = util::clamp_limit(q.limit);
    let page = util::clamp_page(q.page);
    let tags = q.upstream_tags(true, site.tag_budget);
    let mut url = Url::parse(&site.posts_url()).expect("static moebooru posts URL");
    {
        let mut pairs = url.query_pairs_mut();
        if !tags.is_empty() {
            pairs.append_pair("tags", &tags);
        }
        pairs
            .append_pair("limit", &limit.to_string())
            .append_pair("page", &page.to_string());
    }
    url.to_string()
}

/// Build `/tag.json?name=<prefix>&limit=N`.
pub fn build_tag_suggest_url(site: &MoebooruSite, prefix: &str, limit: usize) -> String {
    let limit = util::clamp_tag_limit(limit);
    let mut url = Url::parse(&site.tags_url()).expect("static moebooru tags URL");
    {
        let mut pairs = url.query_pairs_mut();
        pairs
            .append_pair("name", prefix.trim())
            .append_pair("limit", &limit.to_string());
    }
    url.to_string()
}

// ---------------------------------------------------------------------------
// Error mapping (pure)
// ---------------------------------------------------------------------------

/// Map a non-2xx moebooru HTTP response to a [`ProviderError`].
pub fn error_for_status(site: &MoebooruSite, status: u16, body: &str) -> ProviderError {
    util::classify_http_error(status, body, site.label, None)
}

// ---------------------------------------------------------------------------
// Parsing (pure)
// ---------------------------------------------------------------------------

/// Parse a `/post.json` body. Empty bodies and non-JSON bodies map to errors.
pub fn parse_posts(site: &MoebooruSite, body: &str) -> Result<Vec<Post>, ProviderError> {
    let text = body.trim().trim_start_matches('\u{feff}').trim();
    if text.is_empty() {
        return Err(util::unreadable_body(site.label));
    }
    let value: Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(_) => {
            if util::looks_like_auth_error(text) {
                return Err(ProviderError::auth(format!(
                    "{}: brak autoryzacji lub dostęp zablokowany.",
                    site.label
                )));
            }
            return Err(util::unreadable_body(site.label));
        }
    };
    parse_posts_value(site, &value)
}

/// Parse an already-decoded JSON value from `/post.json`.
pub fn parse_posts_value(site: &MoebooruSite, value: &Value) -> Result<Vec<Post>, ProviderError> {
    match value {
        Value::Array(items) => Ok(items.iter().filter_map(|o| parse_post(site, o)).collect()),
        Value::Object(map) => {
            if let Some(Value::Array(items)) = map.get("posts") {
                Ok(items.iter().filter_map(|o| parse_post(site, o)).collect())
            } else if let Some(msg) = util::extract_upstream_message_from_value(value) {
                if util::looks_like_auth_error(&msg) {
                    Err(ProviderError::auth(format!(
                        "{}: {}",
                        site.label,
                        util::truncate_text(&msg, 200)
                    )))
                } else {
                    Err(ProviderError::query(format!(
                        "{}: {}",
                        site.label,
                        util::truncate_text(&msg, 240)
                    )))
                }
            } else {
                Err(ProviderError::parse(format!(
                    "{}: nieoczekiwana odpowiedź serwera",
                    site.label
                )))
            }
        }
        Value::String(s) => {
            if util::looks_like_auth_error(s) {
                Err(ProviderError::auth(format!(
                    "{}: brak autoryzacji lub dostęp zablokowany.",
                    site.label
                )))
            } else {
                Err(ProviderError::upstream(format!(
                    "{}: nieoczekiwana odpowiedź API: {}",
                    site.label,
                    util::truncate_text(s, 160)
                )))
            }
        }
        _ => Err(ProviderError::parse(format!(
            "{}: nieoczekiwana odpowiedź serwera",
            site.label
        ))),
    }
}

/// Normalise one moebooru post object. Returns `None` when the post has no id,
/// no file URL, or no image thumbnail.
pub fn parse_post(site: &MoebooruSite, obj: &Value) -> Option<Post> {
    if !obj.is_object() {
        return None;
    }
    let id = util::get_string(obj, "id")?;
    let file_url = util::get_string(obj, "file_url")
        .map(|u| util::normalize_url(&u))
        .filter(|u| !u.is_empty())?;

    let file_ext = util::get_string(obj, "file_ext")
        .map(|e| e.trim_start_matches('.').to_ascii_lowercase())
        .filter(|e| !e.is_empty())
        .unwrap_or_else(|| ext_from_url(&file_url));

    let preview_url = util::pick_image_url([
        util::get_string(obj, "preview_url"),
        util::get_string(obj, "sample_url"),
        util::get_string(obj, "jpeg_url"),
        Some(file_url.clone()),
    ])?;

    let sample_url = util::pick_sample_url(
        [
            util::get_string(obj, "sample_url"),
            util::get_string(obj, "jpeg_url"),
        ],
        &file_url,
    );

    let width = util::get_u32(obj, "width").unwrap_or(0);
    let height = util::get_u32(obj, "height").unwrap_or(0);
    let duration_ms = util::get_duration_ms(obj, "duration");
    let file_size = util::get_u64(obj, "file_size");
    let score = util::get_i64(obj, "score");
    let rating = util::parse_rating(obj.get("rating"));
    let md5 = util::get_string(obj, "md5");
    let created_at = util::parse_created_at(obj.get("created_at"));
    let source_url = util::get_string(obj, "source").and_then(|s| util::clean_source(&s));

    let mut tags: Vec<Tag> = Vec::new();
    match obj.get("tags") {
        Some(Value::String(s)) => {
            for name in s.split_whitespace() {
                util::push_tag(&mut tags, name, TagKind::General);
            }
        }
        Some(Value::Array(items)) => {
            for item in items {
                if let Some(name) = item.as_str() {
                    util::push_tag(&mut tags, name, TagKind::General);
                }
            }
        }
        _ => {}
    }

    let media_type = util::media_type_for(&file_ext, &file_url);

    Some(Post {
        uid: make_uid(site.id, &id),
        source: site.id.to_string(),
        source_label: site.label.to_string(),
        post_url: site.post_url(&id),
        id,
        file_url,
        preview_url,
        sample_url,
        media_type,
        file_ext,
        width,
        height,
        duration_ms,
        file_size,
        rating,
        score,
        favorites_count: None,
        tags,
        created_at,
        source_url,
        md5,
    })
}

fn is_clean_tag_name(name: &str) -> bool {
    match name.chars().next() {
        Some(c) if c.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    name.chars().all(|c| {
        c.is_ascii_lowercase()
            || c.is_ascii_digit()
            || matches!(
                c,
                '_' | '(' | ')' | '[' | ']' | '.' | '\'' | ':' | '-' | '/' | '!' | '?' | '&' | '*'
                    | '~' | '=' | '@' | '%' | ',' | ';'
            )
    })
}

/// Parse `/tag.json` (`[{name, count, type}]`). Filters fuzzy junk matches,
/// ranks exact and prefix hits first, then by post count, and truncates to
/// `limit`. Best-effort: returns an empty list for error/unexpected bodies.
pub fn parse_tag_suggestions(
    site: &MoebooruSite,
    body: &str,
    prefix: &str,
    limit: usize,
) -> Vec<TagSuggestion> {
    let limit = util::clamp_tag_limit(limit);
    let needle = prefix.trim().to_lowercase();
    let text = body.trim().trim_start_matches('\u{feff}').trim();
    if text.is_empty() {
        return Vec::new();
    }
    let value: Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let items: &[Value] = match &value {
        Value::Array(items) => items.as_slice(),
        _ => return Vec::new(),
    };
    let mut seen: HashSet<String> = HashSet::new();
    // (rank, count, name, suggestion)
    let mut ranked: Vec<(u8, i64, String, TagSuggestion)> = Vec::new();
    for item in items {
        let Some(raw_name) = item.get("name").and_then(Value::as_str) else {
            continue;
        };
        let name = raw_name.trim().to_lowercase();
        if name.is_empty() || !is_clean_tag_name(&name) {
            continue;
        }
        if !needle.is_empty() && !name.contains(&needle) {
            continue;
        }
        if !seen.insert(name.clone()) {
            continue;
        }
        let rank = if name == needle {
            0u8
        } else if name.starts_with(&needle) {
            1u8
        } else {
            2u8
        };
        let count = util::get_i64(item, "count").unwrap_or(0);
        let type_id = util::get_i64(item, "type").unwrap_or(0);
        ranked.push((
            rank,
            count,
            name.clone(),
            TagSuggestion {
                name,
                post_count: if count >= 0 { Some(count as u64) } else { None },
                kind: Some(util::moebooru_tag_kind(type_id)),
                source: Some(site.id.to_string()),
            },
        ));
    }
    ranked.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.2.cmp(&b.2))
    });
    ranked
        .into_iter()
        .take(limit)
        .map(|(_, _, _, suggestion)| suggestion)
        .collect()
}
