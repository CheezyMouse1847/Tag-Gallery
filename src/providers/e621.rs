//! e621 adapter (`e621.net`).
//!
//! * Works anonymously; optional `login` + `api_key` (HTTP Basic auth) raise
//!   rate limits. `configured()` is always `true`.
//! * A descriptive, non-generic `User-Agent` is mandatory (e621 answers 403 to
//!   curl/reqwest default UAs).
//! * The live API (verified 2026-12-26) returns a **bare JSON array** of posts
//!   with the new `files` object and a flat `tags` string array. The legacy
//!   `{"posts":[...]}` wrapper with categorised `tags` and `file`/`preview`/
//!   `sample` objects is still supported by the parser.
//! * Query tags: `upstream_tags(true, 10)`.

use crate::config::Config;
use crate::model::{ext_from_url, make_uid, normalize_tag, Post, Tag, TagKind, TagSuggestion};
use crate::providers::base::{Provider, ProviderError, ProviderPage, ProviderQuery};
use crate::providers::util;
use async_trait::async_trait;
use reqwest::Client;
use serde_json::Value;
use std::collections::HashSet;
use url::Url;

pub const ID: &str = "e621";
pub const LABEL: &str = "e621";
pub const HOMEPAGE: &str = "https://e621.net";
pub const NOTES: &str = "Działa bez konta (limit 8 tagów). Opcjonalnie: login + klucz API z ustawień konta e621 (wyższe limity).";
pub const TAG_BUDGET: usize = 10;

pub const POSTS_URL: &str = "https://e621.net/posts.json";
pub const TAGS_URL: &str = "https://e621.net/tags.json";
pub const ALIASES_URL: &str = "https://e621.net/tag_aliases.json";

fn auth_message() -> String {
    "e621: brak autoryzacji (HTTP 401/403) — sprawdź nagłówek User-Agent lub klucz API w Ustawieniach."
        .to_string()
}

/// e621 provider. Cheap to clone/share behind `Arc<dyn Provider>`.
pub struct E621Provider {
    client: Client,
    /// `Some((login, api_key))` when both are configured (optional on e621).
    creds: Option<(String, String)>,
}

impl E621Provider {
    pub fn new(config: &Config) -> Self {
        let c = config.source_creds(ID);
        let login = c
            .effective_login()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let key = c
            .effective_api_key()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let creds = match (login, key) {
            (Some(l), Some(k)) => Some((l, k)),
            _ => None,
        };
        E621Provider {
            client: util::build_client(config, util::E621_USER_AGENT),
            creds,
        }
    }

    pub fn creds(&self) -> Option<(&str, &str)> {
        self.creds
            .as_ref()
            .map(|(l, k)| (l.as_str(), k.as_str()))
    }

    fn with_auth(&self, mut req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        if let Some((login, key)) = &self.creds {
            req = req.basic_auth(login, Some(key));
        }
        req
    }
}

#[async_trait]
impl Provider for E621Provider {
    fn id(&self) -> &'static str {
        ID
    }
    fn label(&self) -> &'static str {
        LABEL
    }
    fn homepage(&self) -> &'static str {
        HOMEPAGE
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
        NOTES
    }
    fn auth_kind(&self) -> &'static str {
        "login"
    }

    async fn search(&self, q: &ProviderQuery) -> Result<ProviderPage, ProviderError> {
        let req = build_search_request(&self.client, q, self.creds());
        let resp = util::send_request(req, LABEL).await?;
        if !util::is_success(resp.status) {
            return Err(error_for_status(resp.status, &resp.body));
        }
        let posts = parse_posts(&resp.body)?;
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
        let url = build_tag_suggest_url(prefix, limit);
        let req = self.with_auth(self.client.get(url));
        let resp = match util::send_request(req, LABEL).await {
            Ok(r) => r,
            Err(_) => return Ok(Vec::new()),
        };
        if !util::is_success(resp.status) {
            return Ok(Vec::new());
        }
        Ok(parse_tag_suggestions(&resp.body, limit))
    }

    async fn resolve_alias(&self, term: &str) -> Result<Option<String>, ProviderError> {
        let term = term.trim();
        if term.is_empty() {
            return Ok(None);
        }
        let url = build_alias_url(term);
        let req = self.with_auth(self.client.get(url));
        let resp = match util::send_request(req, LABEL).await {
            Ok(r) => r,
            Err(_) => return Ok(None),
        };
        if !util::is_success(resp.status) {
            return Ok(None);
        }
        Ok(parse_alias(&resp.body, term))
    }
}

// ---------------------------------------------------------------------------
// Query building (pure)
// ---------------------------------------------------------------------------

/// Build the `/posts.json` URL. Safety exclusions are appended within a budget
/// of 10 tags; unknown extras are trimmed, positives are always kept.
pub fn build_search_url(q: &ProviderQuery) -> String {
    let limit = util::clamp_limit(q.limit);
    let page = util::clamp_page(q.page);
    let tags = q.upstream_tags(true, TAG_BUDGET);
    let mut url = Url::parse(POSTS_URL).expect("static e621 posts URL");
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

/// Build the HTTP request for a search, applying HTTP Basic auth when
/// credentials are provided. Credentials never appear in the URL.
pub fn build_search_request(
    client: &Client,
    q: &ProviderQuery,
    creds: Option<(&str, &str)>,
) -> reqwest::RequestBuilder {
    let mut req = client.get(build_search_url(q));
    if let Some((login, api_key)) = creds {
        req = req.basic_auth(login, Some(api_key));
    }
    req
}

/// Build the tag autocomplete URL (`search[name_matches]=<prefix>*&search[order]=count`).
pub fn build_tag_suggest_url(prefix: &str, limit: usize) -> String {
    let limit = util::clamp_tag_limit(limit);
    let mut url = Url::parse(TAGS_URL).expect("static e621 tags URL");
    {
        let mut pairs = url.query_pairs_mut();
        pairs
            .append_pair("search[name_matches]", &format!("{}*", prefix.trim()))
            .append_pair("search[order]", "count")
            .append_pair("limit", &limit.to_string());
    }
    url.to_string()
}

/// Build the alias lookup URL.
///
/// Live probe (2026-12-26): `search[antecedent_name]` + `search[status]=active`
/// returns the exact active alias; `search[antecedent_name_matches]` without a
/// wildcard unexpectedly returned unrelated recent pending aliases, so the
/// exact-match parameter is used instead.
pub fn build_alias_url(term: &str) -> String {
    let cleaned = normalize_tag(term.trim().trim_start_matches('-'));
    let needle = if cleaned.is_empty() {
        term.trim().to_string()
    } else {
        cleaned
    };
    let mut url = Url::parse(ALIASES_URL).expect("static e621 aliases URL");
    {
        let mut pairs = url.query_pairs_mut();
        pairs
            .append_pair("search[antecedent_name]", &needle)
            .append_pair("search[status]", "active")
            .append_pair("limit", "25");
    }
    url.to_string()
}

// ---------------------------------------------------------------------------
// Error mapping (pure)
// ---------------------------------------------------------------------------

/// Map a non-2xx e621 HTTP response to a [`ProviderError`].
pub fn error_for_status(status: u16, body: &str) -> ProviderError {
    let err = util::classify_http_error(status, body, LABEL, None);
    if err.kind == crate::providers::base::ErrorKind::Auth {
        ProviderError::auth(format!(
            "{} {}",
            err.message.trim(),
            "e621 wymaga opisowego nagłówka User-Agent; sprawdź też klucz API w Ustawieniach."
        ))
    } else {
        err
    }
}

// ---------------------------------------------------------------------------
// Parsing (pure)
// ---------------------------------------------------------------------------

/// Parse a `/posts.json` body: bare array (current API), `{"posts":[...]}`
/// wrapper (legacy) or a JSON error object/string.
pub fn parse_posts(body: &str) -> Result<Vec<Post>, ProviderError> {
    let text = body.trim().trim_start_matches('\u{feff}').trim();
    if text.is_empty() {
        return Err(util::unreadable_body(LABEL));
    }
    let value: Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(_) => {
            if util::looks_like_auth_error(text) {
                return Err(ProviderError::auth(auth_message()));
            }
            return Err(util::unreadable_body(LABEL));
        }
    };
    parse_posts_value(&value)
}

/// Parse an already-decoded JSON value from `/posts.json`.
pub fn parse_posts_value(value: &Value) -> Result<Vec<Post>, ProviderError> {
    match value {
        Value::Array(items) => Ok(items.iter().filter_map(parse_post).collect()),
        Value::Object(map) => {
            if let Some(Value::Array(items)) = map.get("posts") {
                Ok(items.iter().filter_map(parse_post).collect())
            } else if let Some(msg) = util::extract_upstream_message_from_value(value) {
                if util::looks_like_auth_error(&msg) {
                    Err(ProviderError::auth(auth_message()))
                } else {
                    Err(ProviderError::query(format!(
                        "{LABEL}: {}",
                        util::truncate_text(&msg, 240)
                    )))
                }
            } else {
                Err(ProviderError::parse(format!(
                    "{LABEL}: nieoczekiwana odpowiedź serwera"
                )))
            }
        }
        Value::String(s) => {
            if util::looks_like_auth_error(s) {
                Err(ProviderError::auth(auth_message()))
            } else {
                Err(ProviderError::upstream(format!(
                    "{LABEL}: nieoczekiwana odpowiedź API: {}",
                    util::truncate_text(s, 160)
                )))
            }
        }
        _ => Err(ProviderError::parse(format!(
            "{LABEL}: nieoczekiwana odpowiedź serwera"
        ))),
    }
}

/// Normalise one e621 post (new `files` shape or legacy shape).
pub fn parse_post(obj: &Value) -> Option<Post> {
    if !obj.is_object() {
        return None;
    }
    let id = util::get_string(obj, "id")?;
    if obj.get("files").map(Value::is_object).unwrap_or(false) {
        parse_post_new(obj, &id)
    } else if obj.get("file").map(Value::is_object).unwrap_or(false) {
        parse_post_legacy(obj, &id)
    } else {
        None
    }
}

fn extract_score(obj: &Value) -> Option<i64> {
    if let Some(stats) = obj.get("stats").filter(|v| v.is_object()) {
        if let Some(score_obj) = stats.get("score") {
            if let Some(total) = util::get_i64(score_obj, "total") {
                return Some(total);
            }
        }
        if let Some(total) = util::get_i64(stats, "score") {
            return Some(total);
        }
    }
    if let Some(score_val) = obj.get("score") {
        if let Some(total) = util::get_i64(score_val, "total") {
            return Some(total);
        }
        if let Some(total) = util::get_i64(obj, "score") {
            return Some(total);
        }
    }
    None
}

fn parse_tags_into(tags: &mut Vec<Tag>, value: Option<&Value>) {
    match value {
        // Current API: flat array of strings, categories are not exposed.
        Some(Value::Array(items)) => {
            for item in items {
                if let Some(name) = item.as_str() {
                    util::push_tag(tags, name, TagKind::General);
                }
            }
        }
        // Legacy API: object keyed by category.
        Some(Value::Object(map)) => {
            const CATEGORIES: [(&str, TagKind); 7] = [
                ("general", TagKind::General),
                ("species", TagKind::Species),
                ("character", TagKind::Character),
                ("copyright", TagKind::Copyright),
                ("artist", TagKind::Artist),
                ("meta", TagKind::Meta),
                ("lore", TagKind::Lore),
            ];
            for (key, kind) in CATEGORIES {
                util::push_tags_value(tags, map.get(key), kind);
            }
            for (key, value) in map {
                if !CATEGORIES.iter().any(|(k, _)| k == key) {
                    util::push_tags_value(tags, Some(value), TagKind::General);
                }
            }
        }
        Some(Value::String(s)) => {
            for name in s.split_whitespace() {
                util::push_tag(tags, name, TagKind::General);
            }
        }
        _ => {}
    }
}

fn sample_enabled(sample: &Value) -> bool {
    // New API may send `has_sample`, legacy sends `has`; explicit false wins.
    util::get_bool(sample, "has_sample")
        .or_else(|| util::get_bool(sample, "has"))
        .unwrap_or(true)
}

fn parse_post_new(obj: &Value, id: &str) -> Option<Post> {
    let files = obj.get("files")?;
    let meta = files.get("meta").unwrap_or(&Value::Null);
    let original = files.get("original").unwrap_or(&Value::Null);
    let preview = files.get("preview").unwrap_or(&Value::Null);
    let sample = files.get("sample").unwrap_or(&Value::Null);
    let video_original = files.get("video").and_then(|v| v.get("original"));

    let file_url = util::get_string(original, "url")
        .map(|u| util::normalize_url(&u))
        .or_else(|| {
            video_original
                .and_then(|v| util::get_string(v, "url"))
                .map(|u| util::normalize_url(&u))
        })
        .filter(|u| !u.is_empty())?;

    let file_ext = util::get_string(meta, "ext")
        .map(|e| e.trim_start_matches('.').to_ascii_lowercase())
        .filter(|e| !e.is_empty())
        .or_else(|| {
            util::get_string(original, "ext")
                .map(|e| e.trim_start_matches('.').to_ascii_lowercase())
                .filter(|e| !e.is_empty())
        })
        .unwrap_or_else(|| ext_from_url(&file_url));

    let preview_url = util::pick_image_url([
        util::get_string(preview, "jpg"),
        util::get_string(preview, "webp"),
        util::get_string(preview, "url"),
        if sample_enabled(sample) { util::get_string(sample, "jpg") } else { None },
        if sample_enabled(sample) { util::get_string(sample, "webp") } else { None },
        if sample_enabled(sample) { util::get_string(sample, "url") } else { None },
        Some(file_url.clone()),
    ])?;

    let sample_url = if sample_enabled(sample) {
        util::pick_sample_url(
            [
                util::get_string(sample, "jpg"),
                util::get_string(sample, "webp"),
                util::get_string(sample, "url"),
            ],
            &file_url,
        )
    } else {
        None
    };

    let width = util::get_u32(original, "width")
        .or_else(|| video_original.and_then(|v| util::get_u32(v, "width")))
        .unwrap_or(0);
    let height = util::get_u32(original, "height")
        .or_else(|| video_original.and_then(|v| util::get_u32(v, "height")))
        .unwrap_or(0);

    let duration_ms = util::get_duration_ms(meta, "duration")
        .or_else(|| util::get_duration_ms(obj, "duration"));
    let file_size = util::get_u64(meta, "size")
        .or_else(|| util::get_u64(original, "size"))
        .or_else(|| video_original.and_then(|v| util::get_u64(v, "size")));
    let md5 = util::get_string(meta, "md5").or_else(|| util::get_string(obj, "md5"));
    let favorites_count = obj
        .get("stats")
        .and_then(|stats| util::get_u64(stats, "fav_count"));

    let mut tags: Vec<Tag> = Vec::new();
    parse_tags_into(&mut tags, obj.get("tags"));

    let rating = util::parse_rating(obj.get("rating"));
    let score = extract_score(obj);
    let created_at = util::parse_created_at(obj.get("created_at"));
    let source_url = util::first_source_url(obj.get("sources"));
    let media_type = util::media_type_for(&file_ext, &file_url);

    Some(Post {
        uid: make_uid(ID, id),
        source: ID.to_string(),
        source_label: LABEL.to_string(),
        id: id.to_string(),
        post_url: format!("{HOMEPAGE}/posts/{id}"),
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

fn parse_post_legacy(obj: &Value, id: &str) -> Option<Post> {
    let file = obj.get("file")?;
    let preview = obj.get("preview").unwrap_or(&Value::Null);
    let sample = obj.get("sample").unwrap_or(&Value::Null);

    let file_url = util::get_string(file, "url")
        .map(|u| util::normalize_url(&u))
        .filter(|u| !u.is_empty())?;

    let file_ext = util::get_string(file, "ext")
        .map(|e| e.trim_start_matches('.').to_ascii_lowercase())
        .filter(|e| !e.is_empty())
        .unwrap_or_else(|| ext_from_url(&file_url));

    let preview_url = util::pick_image_url([
        util::get_string(preview, "url"),
        if sample_enabled(sample) { util::get_string(sample, "url") } else { None },
        Some(file_url.clone()),
    ])?;

    let sample_url = if sample_enabled(sample) {
        util::pick_sample_url([util::get_string(sample, "url")], &file_url)
    } else {
        None
    };

    let width = util::get_u32(file, "width").unwrap_or(0);
    let height = util::get_u32(file, "height").unwrap_or(0);
    let duration_ms = util::get_duration_ms(obj, "duration")
        .or_else(|| util::get_duration_ms(file, "duration"));
    let file_size = util::get_u64(file, "size");
    let md5 = util::get_string(file, "md5").or_else(|| util::get_string(obj, "md5"));

    let mut tags: Vec<Tag> = Vec::new();
    parse_tags_into(&mut tags, obj.get("tags"));

    let rating = util::parse_rating(obj.get("rating"));
    let score = extract_score(obj);
    let created_at = util::parse_created_at(obj.get("created_at"));
    let source_url = util::first_source_url(obj.get("sources"));
    let media_type = util::media_type_for(&file_ext, &file_url);

    Some(Post {
        uid: make_uid(ID, id),
        source: ID.to_string(),
        source_label: LABEL.to_string(),
        id: id.to_string(),
        post_url: format!("{HOMEPAGE}/posts/{id}"),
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

/// Parse a `/tags.json` autocomplete response (`[{name, post_count, category}]`).
/// Returns an empty list on unexpected/error bodies (best-effort autocomplete).
pub fn parse_tag_suggestions(body: &str, limit: usize) -> Vec<TagSuggestion> {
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
        Value::Object(map) => match map.get("tags") {
            Some(Value::Array(items)) => items.as_slice(),
            _ => return Vec::new(),
        },
        _ => return Vec::new(),
    };
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<TagSuggestion> = Vec::new();
    for item in items {
        let Some(raw_name) = item.get("name").and_then(Value::as_str) else {
            continue;
        };
        let name = raw_name.trim().to_lowercase();
        if name.is_empty() || !seen.insert(name.clone()) {
            continue;
        }
        let count = util::get_i64(item, "post_count").unwrap_or(0);
        let category = util::get_i64(item, "category").unwrap_or(0);
        out.push(TagSuggestion {
            name,
            post_count: if count >= 0 { Some(count as u64) } else { None },
            kind: Some(util::e621_tag_kind(category)),
            source: Some(ID.to_string()),
        });
        if out.len() >= limit {
            break;
        }
    }
    out
}

/// Parse a `/tag_aliases.json` response and return the consequent of the
/// active alias whose antecedent matches `term`. Best-effort (`None` on junk).
pub fn parse_alias(body: &str, term: &str) -> Option<String> {
    let raw_clean = term.trim().trim_start_matches('-');
    let needle_raw = raw_clean.to_ascii_lowercase();
    let needle_norm = normalize_tag(raw_clean).to_ascii_lowercase();
    if needle_raw.is_empty() {
        return None;
    }
    let value: Value = serde_json::from_str(body.trim()).ok()?;
    let items: &[Value] = match &value {
        Value::Array(items) => items.as_slice(),
        Value::Object(map) => match map.get("tag_aliases") {
            Some(Value::Array(items)) => items.as_slice(),
            _ => return None,
        },
        _ => return None,
    };
    for item in items {
        let status = item.get("status").and_then(Value::as_str).unwrap_or("");
        if !status.eq_ignore_ascii_case("active") {
            continue;
        }
        let Some(antecedent) = item.get("antecedent_name").and_then(Value::as_str) else {
            continue;
        };
        let a = antecedent.trim().to_ascii_lowercase();
        if a == needle_raw || a == needle_norm {
            if let Some(consequent) = item.get("consequent_name").and_then(Value::as_str) {
                let c = consequent.trim().to_ascii_lowercase();
                if !c.is_empty() && c != a {
                    return Some(c);
                }
            }
        }
    }
    None
}
