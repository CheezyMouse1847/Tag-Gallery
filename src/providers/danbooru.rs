//! Danbooru adapter (`danbooru.donmai.us`).
//!
//! * Works anonymously; optional `login` + `api_key` are sent via HTTP Basic
//!   auth (never in the URL). `configured()` is always `true`.
//! * Anonymous searches are limited to **2 tags** (meta tags such as
//!   `rating:g` do not count). A third tag yields HTTP 422
//!   `PostQuery::TagLimitError`; the error message includes the upstream
//!   `message` plus a Polish hint. With credentials the limit is higher (6).
//!   Because of the anonymous limit the upstream query is built with
//!   `upstream_tags(false, 0)` (no safety exclusions appended; the search
//!   engine post-filters safety locally).
//! * Video/animated posts expose `file_ext` mp4/webm, `preview_file_url` (jpg)
//!   and `media_asset.duration` in seconds.

use crate::config::Config;
use crate::model::{
    ext_from_url, make_uid, normalize_tag, Post, Tag, TagKind, TagSuggestion,
};
use crate::providers::base::{Provider, ProviderError, ProviderPage, ProviderQuery};
use crate::providers::util;
use async_trait::async_trait;
use reqwest::Client;
use serde_json::Value;
use std::collections::HashSet;
use url::Url;

pub const ID: &str = "danbooru";
pub const LABEL: &str = "Danbooru";
pub const HOMEPAGE: &str = "https://danbooru.donmai.us";
pub const NOTES: &str = "Działa bez logowania, ale limit to 2 tagi w zapytaniu. Login + klucz API z ustawień konta Danbooru zwiększa limit tagów.";

pub const POSTS_URL: &str = "https://danbooru.donmai.us/posts.json";
pub const TAGS_URL: &str = "https://danbooru.donmai.us/tags.json";
pub const ALIASES_URL: &str = "https://danbooru.donmai.us/tag_aliases.json";

/// Polish hint appended to anonymous HTTP 422 errors.
pub const ANON_TAG_LIMIT_HINT: &str =
    "Danbooru bez logowania pozwala na maks. 2 tagi w zapytaniu — dodaj klucz API w Ustawieniach lub uprość zapytanie.";
/// Hint for authenticated 422 errors (e.g. more than 6 tags).
pub const AUTH_TAG_LIMIT_HINT: &str =
    "Sprawdź składnię tagów lub zmniejsz ich liczbę.";

/// Danbooru provider. Cheap to share behind `Arc<dyn Provider>`.
pub struct DanbooruProvider {
    client: Client,
    /// `Some((login, api_key))` when both are configured (optional).
    creds: Option<(String, String)>,
}

impl DanbooruProvider {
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
        DanbooruProvider {
            client: util::build_client(config, util::USER_AGENT),
            creds,
        }
    }

    pub fn creds(&self) -> Option<(&str, &str)> {
        self.creds
            .as_ref()
            .map(|(l, k)| (l.as_str(), k.as_str()))
    }

    pub fn is_authenticated(&self) -> bool {
        self.creds.is_some()
    }

    fn with_auth(&self, mut req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        if let Some((login, key)) = &self.creds {
            req = req.basic_auth(login, Some(key));
        }
        req
    }
}

#[async_trait]
impl Provider for DanbooruProvider {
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
            return Err(error_for_status(resp.status, &resp.body, self.is_authenticated()));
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

/// Build the `/posts.json` URL.
///
/// `upstream_tags(false, 0)` keeps user exclusions but never appends the
/// safety list, because anonymous Danbooru rejects more than 2 tags.
pub fn build_search_url(q: &ProviderQuery) -> String {
    let limit = util::clamp_limit(q.limit);
    let page = util::clamp_page(q.page);
    let tags = q.upstream_tags(false, 0);
    let mut url = Url::parse(POSTS_URL).expect("static Danbooru posts URL");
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

/// Build the tag autocomplete URL (`search[name_matches]=*prefix*&search[order]=count`).
pub fn build_tag_suggest_url(prefix: &str, limit: usize) -> String {
    let limit = util::clamp_tag_limit(limit);
    let mut url = Url::parse(TAGS_URL).expect("static Danbooru tags URL");
    {
        let mut pairs = url.query_pairs_mut();
        pairs
            .append_pair("search[name_matches]", &format!("*{}*", prefix.trim()))
            .append_pair("search[order]", "count")
            .append_pair("limit", &limit.to_string());
    }
    url.to_string()
}

/// Build the alias lookup URL (`search[antecedent_name_matches]=<term>`).
pub fn build_alias_url(term: &str) -> String {
    let cleaned = normalize_tag(term.trim().trim_start_matches('-'));
    let needle = if cleaned.is_empty() {
        term.trim().to_string()
    } else {
        cleaned
    };
    let mut url = Url::parse(ALIASES_URL).expect("static Danbooru aliases URL");
    {
        let mut pairs = url.query_pairs_mut();
        pairs
            .append_pair("search[antecedent_name_matches]", &needle)
            .append_pair("limit", "25");
    }
    url.to_string()
}

// ---------------------------------------------------------------------------
// Error mapping (pure)
// ---------------------------------------------------------------------------

/// Map a non-2xx Danbooru HTTP response to a [`ProviderError`].
/// `authenticated` selects the hint appended to HTTP 422 query errors.
pub fn error_for_status(status: u16, body: &str, authenticated: bool) -> ProviderError {
    let hint = if status == 422 {
        Some(if authenticated {
            AUTH_TAG_LIMIT_HINT
        } else {
            ANON_TAG_LIMIT_HINT
        })
    } else {
        None
    };
    util::classify_http_error(status, body, LABEL, hint)
}

/// Convenience wrapper matching the anonymous error mapping (used in tests).
pub fn error_for_status_anon(status: u16, body: &str) -> ProviderError {
    error_for_status(status, body, false)
}

// ---------------------------------------------------------------------------
// Parsing (pure)
// ---------------------------------------------------------------------------

/// Parse a Danbooru `/posts.json` body (JSON array, error object or string).
pub fn parse_posts(body: &str) -> Result<Vec<Post>, ProviderError> {
    let text = body.trim().trim_start_matches('\u{feff}').trim();
    if text.is_empty() {
        return Err(util::unreadable_body(LABEL));
    }
    let value: Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(_) => {
            if util::looks_like_auth_error(text) {
                return Err(ProviderError::auth(format!(
                    "{LABEL}: brak autoryzacji (HTTP 401/403) — sprawdź dane logowania w Ustawieniach."
                )));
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
                    Err(ProviderError::auth(format!(
                        "{LABEL}: {} — sprawdź dane logowania w Ustawieniach.",
                        util::truncate_text(&msg, 200)
                    )))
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
                Err(ProviderError::auth(format!(
                    "{LABEL}: brak autoryzacji — sprawdź dane logowania w Ustawieniach."
                )))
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

fn variant_url(media_asset: &Value, type_name: &str) -> Option<String> {
    let variants = media_asset.get("variants")?.as_array()?;
    variants
        .iter()
        .find(|v| v.get("type").and_then(Value::as_str) == Some(type_name))
        .and_then(|v| v.get("url").and_then(Value::as_str))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

fn variant_dimension(media_asset: &Value, type_name: &str, key: &str) -> Option<u32> {
    let variants = media_asset.get("variants")?.as_array()?;
    variants
        .iter()
        .find(|v| v.get("type").and_then(Value::as_str) == Some(type_name))
        .and_then(|v| util::get_u32(v, key))
}

/// Normalise one Danbooru post. Returns `None` when the post has no usable
/// file URL (restricted/deleted posts) or no image thumbnail.
pub fn parse_post(obj: &Value) -> Option<Post> {
    if !obj.is_object() {
        return None;
    }
    let id = util::get_string(obj, "id")?;
    let empty = Value::Null;
    let media_asset = obj.get("media_asset").filter(|v| v.is_object()).unwrap_or(&empty);

    // Usable file URL: file_url -> large_file_url -> media_asset original variant.
    let file_url = util::get_string(obj, "file_url")
        .or_else(|| util::get_string(obj, "large_file_url"))
        .or_else(|| variant_url(media_asset, "original"))
        .map(|u| util::normalize_url(&u))
        .filter(|u| !u.is_empty())?;

    let file_ext = util::get_string(obj, "file_ext")
        .or_else(|| util::get_string(media_asset, "file_ext"))
        .map(|e| e.trim_start_matches('.').to_ascii_lowercase())
        .filter(|e| !e.is_empty())
        .unwrap_or_else(|| ext_from_url(&file_url));

    // preview_url must always be an image. Prefer preview_file_url, then small
    // media_asset image variants (180x180/360x360/720x720), then sample/image.
    let preview_url = util::pick_image_url([
        util::get_string(obj, "preview_file_url"),
        variant_url(media_asset, "180x180"),
        variant_url(media_asset, "360x360"),
        variant_url(media_asset, "720x720"),
        variant_url(media_asset, "sample"),
        util::get_string(obj, "large_file_url"),
        Some(file_url.clone()),
    ])?;

    let sample_url = util::pick_sample_url(
        [
            variant_url(media_asset, "sample"),
            util::get_string(obj, "large_file_url"),
        ],
        &file_url,
    );

    let width = util::get_u32(obj, "image_width")
        .or_else(|| util::get_u32(media_asset, "image_width"))
        .or_else(|| variant_dimension(media_asset, "original", "width"))
        .unwrap_or(0);
    let height = util::get_u32(obj, "image_height")
        .or_else(|| util::get_u32(media_asset, "image_height"))
        .or_else(|| variant_dimension(media_asset, "original", "height"))
        .unwrap_or(0);

    // `media_asset.duration` is the live location (seconds); tolerate a
    // top-level `duration` as well.
    let duration_ms = util::get_duration_ms(media_asset, "duration")
        .or_else(|| util::get_duration_ms(obj, "duration"));
    let file_size = util::get_u64(obj, "file_size").or_else(|| util::get_u64(media_asset, "file_size"));
    let score = util::get_i64(obj, "score");
    let favorites_count = util::get_u64(obj, "fav_count");
    let rating = util::parse_rating(obj.get("rating"));
    let md5 = util::get_string(obj, "md5").or_else(|| util::get_string(media_asset, "md5"));
    let created_at = util::parse_created_at(obj.get("created_at"));
    let source_url = util::get_string(obj, "source").and_then(|s| util::clean_source(&s));

    // Tag categories. Current API: tag_string is the union of all categories
    // and tag_string_general holds only general tags. Older payloads may only
    // have tag_string, so categorised names are subtracted in that case.
    let mut tags: Vec<Tag> = Vec::new();
    if obj
        .get("tag_string_general")
        .and_then(Value::as_str)
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false)
    {
        util::push_tags_value(&mut tags, obj.get("tag_string_general"), TagKind::General);
    } else if let Some(all) = obj.get("tag_string").and_then(Value::as_str) {
        let mut excluded: HashSet<String> = HashSet::new();
        for key in [
            "tag_string_artist",
            "tag_string_character",
            "tag_string_copyright",
            "tag_string_species",
            "tag_string_meta",
        ] {
            if let Some(s) = obj.get(key).and_then(Value::as_str) {
                for name in s.split_whitespace() {
                    let n = normalize_tag(name);
                    if !n.is_empty() {
                        excluded.insert(n);
                    }
                }
            }
        }
        for name in all.split_whitespace() {
            let n = normalize_tag(name);
            if n.is_empty() || excluded.contains(&n) {
                continue;
            }
            util::push_tag(&mut tags, &n, TagKind::General);
        }
    }
    util::push_tags_value(&mut tags, obj.get("tag_string_artist"), TagKind::Artist);
    util::push_tags_value(&mut tags, obj.get("tag_string_character"), TagKind::Character);
    util::push_tags_value(&mut tags, obj.get("tag_string_copyright"), TagKind::Copyright);
    util::push_tags_value(&mut tags, obj.get("tag_string_species"), TagKind::Species);
    util::push_tags_value(&mut tags, obj.get("tag_string_meta"), TagKind::Meta);

    let media_type = util::media_type_for(&file_ext, &file_url);

    Some(Post {
        uid: make_uid(ID, &id),
        source: ID.to_string(),
        source_label: LABEL.to_string(),
        id: id.clone(),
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

/// Parse a Danbooru `/tags.json` autocomplete response. Best-effort: returns
/// an empty list for error/unexpected bodies.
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
            kind: Some(util::danbooru_tag_kind(category)),
            source: Some(ID.to_string()),
        });
        if out.len() >= limit {
            break;
        }
    }
    out
}

/// Parse a Danbooru `/tag_aliases.json` response and return the consequent of
/// the active alias whose antecedent matches `term`. Best-effort.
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
