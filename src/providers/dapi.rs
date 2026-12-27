//! Shared adapter for Gelbooru-0.2-style DAPI sources: Rule34, Gelbooru and
//! Safebooru. They all use `index.php?page=dapi&s=post&q=index&json=1`.
//!
//! The pure functions here (`parse_posts`, `build_search_url`, ...) are public
//! so `tests/providers.rs` can exercise them offline against fixtures.

use crate::config::Config;
use crate::model::{ext_from_url, make_uid, split_tags, Post, Tag, TagKind, TagSuggestion};
use crate::providers::base::{Provider, ProviderError, ProviderPage, ProviderQuery};
use crate::providers::util;
use async_trait::async_trait;
use reqwest::Client;
use serde_json::Value;
use std::collections::HashSet;
use url::Url;

/// Static description of one Gelbooru-like site.
#[derive(Debug, Clone, Copy)]
pub struct DapiSite {
    /// Provider id (`rule34`, `gelbooru`, `safebooru`).
    pub id: &'static str,
    /// Human readable label.
    pub label: &'static str,
    /// Public homepage.
    pub homepage: &'static str,
    /// DAPI endpoint, e.g. `https://gelbooru.com/index.php`.
    pub api_base: &'static str,
    /// Image CDN base used only when a post lacks `file_url` (directory/image fallback).
    pub cdn_base: &'static str,
    /// Prefix for the web page of a post; the id is appended verbatim.
    pub post_url_prefix: &'static str,
    /// Total upstream tag budget passed to [`ProviderQuery::upstream_tags`].
    pub tag_budget: usize,
    /// Whether the source requires `user_id` + `api_key` to search.
    pub requires_auth: bool,
    /// True for safe-only sites (Safebooru).
    pub safe_only: bool,
    /// Polish helper text shown in settings.
    pub notes: &'static str,
    /// Polish message used whenever credentials are missing/rejected.
    pub auth_hint: &'static str,
}

impl DapiSite {
    pub fn post_url(&self, id: &str) -> String {
        format!("{}{}", self.post_url_prefix, id)
    }

    pub fn auth_message(&self) -> String {
        if self.auth_hint.is_empty() {
            format!("{}: wymagane uwierzytelnienie (klucz API).", self.label)
        } else {
            self.auth_hint.to_string()
        }
    }
}

/// Shared DAPI provider implementation parameterised by a [`DapiSite`].
pub struct DapiProvider {
    site: &'static DapiSite,
    client: Client,
    /// `Some((user_id, api_key))` when both credentials are configured.
    creds: Option<(String, String)>,
}

impl DapiProvider {
    pub fn new(site: &'static DapiSite, config: &Config) -> Self {
        let c = config.source_creds(site.id);
        let user = c
            .user_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let key = c
            .api_key
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let creds = match (user, key) {
            // Never send credentials to sites that do not require them
            // (e.g. Safebooru is guest-only); stray config entries stay inert.
            (Some(u), Some(k)) if site.requires_auth => Some((u.to_string(), k.to_string())),
            _ => None,
        };
        DapiProvider {
            site,
            client: util::build_client(config, util::USER_AGENT),
            creds,
        }
    }

    pub fn site(&self) -> &'static DapiSite {
        self.site
    }

    pub fn creds(&self) -> Option<(&str, &str)> {
        self.creds
            .as_ref()
            .map(|(u, k)| (u.as_str(), k.as_str()))
    }
}

#[async_trait]
impl Provider for DapiProvider {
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
        self.site.requires_auth
    }
    fn configured(&self) -> bool {
        !self.site.requires_auth || self.creds.is_some()
    }
    fn safe_only(&self) -> bool {
        self.site.safe_only
    }
    fn supports_video(&self) -> bool {
        true
    }
    fn notes(&self) -> &'static str {
        self.site.notes
    }
    fn auth_kind(&self) -> &'static str {
        if self.site.requires_auth {
            "user_id"
        } else {
            ""
        }
    }

    async fn search(&self, q: &ProviderQuery) -> Result<ProviderPage, ProviderError> {
        let creds = self.creds();
        if self.site.requires_auth && creds.is_none() {
            return Err(ProviderError::auth(self.site.auth_message()));
        }
        let url = build_search_url(self.site, q, creds);
        let resp = util::send_request(self.client.get(url), self.site.label).await?;
        if !util::is_success(resp.status) {
            return Err(classify_http_error(self.site, resp.status, &resp.body));
        }
        let posts = parse_posts(&resp.body, self.site)?;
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
        if self.site.requires_auth && self.creds.is_none() {
            return Ok(Vec::new());
        }
        let url = build_tag_url(self.site, prefix, limit, self.creds());
        let resp = match util::send_request(self.client.get(url), self.site.label).await {
            Ok(r) => r,
            Err(_) => return Ok(Vec::new()),
        };
        if !util::is_success(resp.status) {
            return Ok(Vec::new());
        }
        Ok(parse_tag_suggestions(&resp.body, prefix, limit, self.site))
    }
}

// ---------------------------------------------------------------------------
// Query building (pure)
// ---------------------------------------------------------------------------

/// Build the DAPI post search URL. `pid` is zero-based (`page - 1`).
/// Credentials are only appended when `creds` is `Some`.
pub fn build_search_url(site: &DapiSite, q: &ProviderQuery, creds: Option<(&str, &str)>) -> String {
    let limit = util::clamp_limit(q.limit);
    let page = util::clamp_page(q.page);
    let tags = q.upstream_tags(true, site.tag_budget);
    let mut url = Url::parse(site.api_base).expect("static DAPI endpoint is a valid URL");
    {
        let mut pairs = url.query_pairs_mut();
        pairs
            .append_pair("page", "dapi")
            .append_pair("s", "post")
            .append_pair("q", "index")
            .append_pair("json", "1")
            .append_pair("limit", &limit.to_string())
            .append_pair("pid", &(page - 1).to_string());
        if !tags.is_empty() {
            pairs.append_pair("tags", &tags);
        }
        if let Some((user_id, api_key)) = creds {
            pairs.append_pair("user_id", user_id);
            pairs.append_pair("api_key", api_key);
        }
    }
    url.to_string()
}

/// Build the DAPI tag autocomplete URL (`s=tag&q=index&name_pattern=%prefix%`).
pub fn build_tag_url(
    site: &DapiSite,
    prefix: &str,
    limit: usize,
    creds: Option<(&str, &str)>,
) -> String {
    let limit = util::clamp_tag_limit(limit);
    let mut url = Url::parse(site.api_base).expect("static DAPI endpoint is a valid URL");
    {
        let mut pairs = url.query_pairs_mut();
        pairs
            .append_pair("page", "dapi")
            .append_pair("s", "tag")
            .append_pair("q", "index")
            .append_pair("json", "1")
            .append_pair("limit", &limit.to_string())
            .append_pair("name_pattern", &format!("%{}%", prefix.trim()));
        if let Some((user_id, api_key)) = creds {
            pairs.append_pair("user_id", user_id);
            pairs.append_pair("api_key", api_key);
        }
    }
    url.to_string()
}

// ---------------------------------------------------------------------------
// Error classification (pure)
// ---------------------------------------------------------------------------

/// Map a non-2xx DAPI HTTP response to a [`ProviderError`].
pub fn classify_http_error(site: &DapiSite, status: u16, body: &str) -> ProviderError {
    let err = util::classify_http_error(status, body, site.label, None);
    if err.kind == crate::providers::base::ErrorKind::Auth {
        ProviderError::auth(
            format!("{} {}", err.message.trim(), site.auth_hint.trim())
                .trim()
                .to_string(),
        )
    } else {
        err
    }
}

// ---------------------------------------------------------------------------
// Parsing (pure)
// ---------------------------------------------------------------------------

/// Parse a DAPI post-search response body (JSON array, `{"post":[...]}`
/// wrapper, `{"@attributes":...}` empty result, empty body, or Rule34's
/// `"Missing authentication..."` JSON string).
pub fn parse_posts(body: &str, site: &DapiSite) -> Result<Vec<Post>, ProviderError> {
    let text = body.trim().trim_start_matches('\u{feff}').trim();
    if text.is_empty() {
        // DAPI sources return an empty 200 body when nothing matches (or the
        // query was silently rejected).
        return Ok(Vec::new());
    }
    let value: Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(_) => {
            if util::looks_like_auth_error(text) {
                return Err(ProviderError::auth(site.auth_message()));
            }
            return Err(util::unreadable_body(site.label));
        }
    };
    parse_posts_value(&value, site)
}

/// Parse an already-decoded JSON value from a DAPI post response.
pub fn parse_posts_value(value: &Value, site: &DapiSite) -> Result<Vec<Post>, ProviderError> {
    match value {
        Value::Array(items) => Ok(items.iter().filter_map(|o| parse_post(o, site)).collect()),
        Value::String(s) => {
            if util::looks_like_auth_error(s) {
                Err(ProviderError::auth(site.auth_message()))
            } else {
                Err(ProviderError::upstream(format!(
                    "{}: nieoczekiwana odpowiedź API: {}",
                    site.label,
                    util::truncate_text(s, 160)
                )))
            }
        }
        Value::Object(map) => {
            if let Some(posts) = map.get("post") {
                match posts {
                    Value::Array(items) => {
                        Ok(items.iter().filter_map(|o| parse_post(o, site)).collect())
                    }
                    Value::Object(_) => Ok(parse_post(posts, site).into_iter().collect()),
                    Value::Null => Ok(Vec::new()),
                    Value::String(s) if s.trim().is_empty() => Ok(Vec::new()),
                    _ => Err(ProviderError::parse(format!(
                        "{}: nieoczekiwana struktura odpowiedzi (pole post)",
                        site.label
                    ))),
                }
            } else if map.contains_key("@attributes") {
                // `{"@attributes":{...}}` with no posts means zero results.
                Ok(Vec::new())
            } else if let Some(Value::Array(items)) = map.get("posts") {
                Ok(items.iter().filter_map(|o| parse_post(o, site)).collect())
            } else if let Some(msg) = util::extract_upstream_message_from_value(value) {
                if util::looks_like_auth_error(&msg) {
                    Err(ProviderError::auth(site.auth_message()))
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
        _ => Err(ProviderError::parse(format!(
            "{}: nieoczekiwana odpowiedź serwera",
            site.label
        ))),
    }
}

/// Normalise one DAPI post object. Returns `None` when the object has no id
/// or no usable file/thumbnail URL (never panics on odd remote JSON).
pub fn parse_post(obj: &Value, site: &DapiSite) -> Option<Post> {
    if !obj.is_object() {
        return None;
    }
    let id = util::get_string(obj, "id")?;
    let image = util::get_string(obj, "image");

    let mut file_url = util::get_string(obj, "file_url").map(|u| util::normalize_url(&u));
    if file_url.is_none() {
        // Some DAPI payloads omit file_url and only expose directory + image.
        if let (Some(dir), Some(img)) = (util::get_string(obj, "directory"), image.as_deref()) {
            file_url = Some(format!(
                "{}/images/{}/{}",
                site.cdn_base.trim_end_matches('/'),
                dir,
                img
            ));
        }
    }
    let file_url = file_url?;
    if file_url.is_empty() {
        return None;
    }

    let file_ext = util::get_string(obj, "file_ext")
        .map(|e| e.trim_start_matches('.').to_ascii_lowercase())
        .filter(|e| !e.is_empty())
        .or_else(|| {
            image
                .as_deref()
                .map(ext_from_url)
                .filter(|e| !e.is_empty())
        })
        .unwrap_or_else(|| ext_from_url(&file_url));

    let sample_raw = util::get_string(obj, "sample_url")
        .map(|u| util::normalize_url(&u))
        .filter(|u| !u.is_empty());

    // preview_url must always be an image, also for video posts.
    let preview_url = util::pick_image_url([
        util::get_string(obj, "preview_url"),
        sample_raw.clone(),
        Some(file_url.clone()),
    ])?;
    let sample_url = util::pick_sample_url([sample_raw], &file_url);

    let width = util::get_u32(obj, "width").unwrap_or(0);
    let height = util::get_u32(obj, "height").unwrap_or(0);
    let duration_ms = util::get_duration_ms(obj, "duration");
    let file_size = util::get_u64(obj, "file_size");
    let rating = util::parse_rating(obj.get("rating"));
    let score = util::get_i64(obj, "score");
    let favorites_count =
        util::get_u64(obj, "favorites_count").or_else(|| util::get_u64(obj, "fav_count"));
    let md5 = util::get_string(obj, "md5").or_else(|| util::get_string(obj, "hash"));
    let created_at = util::parse_created_at(obj.get("created_at"));
    let source_url = util::first_source_url(obj.get("source"));

    let mut tags: Vec<Tag> = Vec::new();
    match obj.get("tags") {
        Some(Value::String(s)) => {
            let decoded = util::decode_basic_entities(s);
            for t in split_tags(&decoded) {
                util::push_tag(&mut tags, &t.name, TagKind::General);
            }
        }
        Some(Value::Array(items)) => {
            for item in items {
                if let Some(s) = item.as_str() {
                    let decoded = util::decode_basic_entities(s);
                    for t in split_tags(&decoded) {
                        util::push_tag(&mut tags, &t.name, TagKind::General);
                    }
                }
            }
        }
        _ => {}
    }
    util::push_tags_value(&mut tags, obj.get("tag_string"), TagKind::General);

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
        favorites_count,
        tags,
        created_at,
        source_url,
        md5,
    })
}

/// Parse a DAPI `s=tag&json=1` response (bare array or `{"tag":[...]}`).
/// Returns an empty list on XML/HTML/unparseable bodies (best-effort autocomplete).
pub fn parse_tag_suggestions(
    body: &str,
    prefix: &str,
    limit: usize,
    site: &DapiSite,
) -> Vec<TagSuggestion> {
    let limit = util::clamp_tag_limit(limit);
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
        Value::Object(map) => match map.get("tag") {
            Some(Value::Array(items)) => items.as_slice(),
            _ => return Vec::new(),
        },
        _ => return Vec::new(),
    };
    let needle = prefix.trim().to_lowercase();
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<TagSuggestion> = Vec::new();
    for item in items {
        let Some(raw_name) = util::get_string(item, "name") else {
            continue;
        };
        let name = raw_name.trim().to_lowercase();
        if name.is_empty() {
            continue;
        }
        if !needle.is_empty() && !name.contains(&needle) {
            continue;
        }
        if !seen.insert(name.clone()) {
            continue;
        }
        let count = util::get_i64(item, "count").unwrap_or(0);
        let kind = util::gelbooru_tag_kind(util::get_i64(item, "type").unwrap_or(0));
        out.push(TagSuggestion {
            name,
            post_count: if count >= 0 { Some(count as u64) } else { None },
            kind: Some(kind),
            source: Some(site.id.to_string()),
        });
        if out.len() >= limit {
            break;
        }
    }
    out
}
