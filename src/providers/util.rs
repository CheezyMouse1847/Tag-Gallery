//! Shared helpers for provider adapters: HTTP client construction, defensive
//! JSON value extraction, error classification and tag normalisation helpers.
//!
//! Nothing in here performs I/O at import time; all pure functions are
//! exercised offline by `tests/providers.rs`.

use crate::config::Config;
use crate::model::{ext_from_url, normalize_tag, MediaType, Rating, Tag, TagKind};
use crate::providers::base::ProviderError;
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::Value;
use std::time::Duration;

/// User-Agent for most boorus. Some sites (Cloudflare) reject empty/library UAs.
pub const USER_AGENT: &str =
    "TagGallery/1.0 (local Linux gallery; +https://local.invalid/tag-gallery)";
/// e621 asks for a descriptive UA with app name, version and contact info.
pub const E621_USER_AGENT: &str =
    "TagGallery/1.0 (local Linux gallery; contact: tag-gallery@local.invalid)";

pub const DEFAULT_TIMEOUT_MS: u64 = 15_000;

/// Build the per-provider HTTP client (one client shared by all requests).
pub fn build_client(config: &Config, user_agent: &str) -> reqwest::Client {
    let timeout_ms = if config.file.search.timeout_ms == 0 {
        DEFAULT_TIMEOUT_MS
    } else {
        config.file.search.timeout_ms
    };
    reqwest::Client::builder()
        .user_agent(user_agent)
        .timeout(Duration::from_millis(timeout_ms))
        .connect_timeout(Duration::from_secs(5))
        .gzip(true)
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

// ---------------------------------------------------------------------------
// Limits / pagination
// ---------------------------------------------------------------------------

/// Clamp a page size to the `1..=100` range required by every supported API.
pub fn clamp_limit(limit: u32) -> u32 {
    limit.clamp(1, 100)
}

/// Page numbers are 1-based everywhere in the app.
pub fn clamp_page(page: u32) -> u32 {
    page.max(1)
}

/// Clamp a tag-autocomplete limit to `1..=100`.
pub fn clamp_tag_limit(limit: usize) -> usize {
    limit.clamp(1, 100)
}

// ---------------------------------------------------------------------------
// Defensive JSON value extraction
// ---------------------------------------------------------------------------

/// Convert a JSON scalar (string/number) into a trimmed, non-empty string.
/// Booleans, arrays, objects and null yield `None`. Never panics.
pub fn value_to_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_string())
            }
        }
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// Non-empty string/number field of an object.
pub fn get_string(obj: &Value, key: &str) -> Option<String> {
    obj.get(key).and_then(value_to_string)
}

/// Unsigned integer field accepting numbers and numeric strings (e.g. `"640"`).
pub fn get_u32(obj: &Value, key: &str) -> Option<u32> {
    value_to_u32(obj.get(key)?)
}

pub fn value_to_u32(v: &Value) -> Option<u32> {
    match v {
        Value::Number(n) => n
            .as_u64()
            .and_then(|x| u32::try_from(x).ok())
            .or_else(|| {
                n.as_f64()
                    .filter(|f| f.is_finite() && *f >= 0.0 && *f <= u32::MAX as f64)
                    .map(|f| f.round() as u32)
            }),
        Value::String(s) => {
            let t = s.trim();
            t.parse::<u64>()
                .ok()
                .and_then(|x| u32::try_from(x).ok())
                .or_else(|| {
                    t.parse::<f64>()
                        .ok()
                        .filter(|f| f.is_finite() && *f >= 0.0 && *f <= u32::MAX as f64)
                        .map(|f| f.round() as u32)
                })
        }
        _ => None,
    }
}

/// Signed integer field accepting numbers and numeric strings.
pub fn get_i64(obj: &Value, key: &str) -> Option<i64> {
    let v = obj.get(key)?;
    match v {
        Value::Number(n) => n
            .as_i64()
            .or_else(|| n.as_f64().filter(|f| f.is_finite()).map(|f| f.round() as i64)),
        Value::String(s) => {
            let t = s.trim();
            t.parse::<i64>()
                .ok()
                .or_else(|| t.parse::<f64>().ok().filter(|f| f.is_finite()).map(|f| f.round() as i64))
        }
        _ => None,
    }
}

/// Non-negative integer field accepting numbers and numeric strings.
pub fn get_u64(obj: &Value, key: &str) -> Option<u64> {
    value_to_u64(obj.get(key)?)
}

pub fn value_to_u64(v: &Value) -> Option<u64> {
    match v {
        Value::Number(n) => n.as_u64().or_else(|| {
            n.as_f64()
                .filter(|f| f.is_finite() && *f >= 0.0 && *f < u64::MAX as f64)
                .map(|f| f.round() as u64)
        }),
        Value::String(s) => {
            let t = s.trim();
            t.parse::<u64>().ok().or_else(|| {
                t.parse::<f64>()
                    .ok()
                    .filter(|f| f.is_finite() && *f >= 0.0 && *f < u64::MAX as f64)
                    .map(|f| f.round() as u64)
            })
        }
        _ => None,
    }
}

/// Floating point field accepting numbers and numeric strings.
pub fn value_to_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                None
            } else {
                t.parse::<f64>().ok()
            }
        }
        _ => None,
    }
}

pub fn get_f64(obj: &Value, key: &str) -> Option<f64> {
    obj.get(key).and_then(value_to_f64)
}

/// Convert seconds (`12.5`) to milliseconds (`12500`). Zero/negative/NaN → `None`.
pub fn seconds_to_ms(seconds: f64) -> Option<u64> {
    if seconds.is_finite() && seconds > 0.0 {
        let ms = (seconds * 1000.0).round();
        if ms >= 1.0 && ms < (u64::MAX as f64) {
            Some(ms as u64)
        } else {
            None
        }
    } else {
        None
    }
}

/// Read a duration field expressed in seconds and convert to milliseconds.
pub fn get_duration_ms(obj: &Value, key: &str) -> Option<u64> {
    get_f64(obj, key).and_then(seconds_to_ms)
}

pub fn get_bool(obj: &Value, key: &str) -> Option<bool> {
    obj.get(key).and_then(Value::as_bool)
}

/// Format a unix timestamp (seconds) as ISO-8601 UTC (`2026-12-26T07:14:53Z`).
pub fn unix_to_iso(secs: i64) -> Option<String> {
    if secs < 0 {
        // Negative unix timestamps are never valid booru creation dates.
        return None;
    }
    DateTime::<Utc>::from_timestamp(secs, 0)
        .map(|dt| dt.to_rfc3339_opts(SecondsFormat::Secs, true))
}

/// Normalise a `created_at` value that may be an ISO/legacy string or a unix
/// timestamp (number or numeric string). Returns `None` for missing/empty.
pub fn parse_created_at(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::Number(n) => n
            .as_i64()
            .and_then(unix_to_iso)
            .or_else(|| Some(n.to_string())),
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                None
            } else if t.len() >= 9 && t.chars().all(|c| c.is_ascii_digit()) {
                t.parse::<i64>().ok().and_then(unix_to_iso)
            } else {
                Some(t.to_string())
            }
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// URLs / media helpers
// ---------------------------------------------------------------------------

/// Normalise protocol-relative URLs (`//host/...`) to `https://host/...`.
pub fn normalize_url(raw: &str) -> String {
    let t = raw.trim();
    if let Some(rest) = t.strip_prefix("//") {
        format!("https://{rest}")
    } else {
        t.to_string()
    }
}

/// True for video container extensions (not images/gifs).
pub fn is_video_ext(ext: &str) -> bool {
    matches!(
        ext.trim_start_matches('.').to_ascii_lowercase().as_str(),
        "mp4" | "webm" | "mov" | "mkv" | "m4v" | "avi" | "ogv"
    )
}

/// True when the URL looks like an image (not a video). URLs without an
/// extension are treated as images (servers often omit extensions on CDNs).
pub fn is_image_url(url: &str) -> bool {
    let ext = ext_from_url(url);
    !is_video_ext(&ext)
}

/// Pick the first candidate URL that is non-empty and looks like an image.
/// Returns `None` when every candidate is empty or a video file.
pub fn pick_image_url<I, S>(candidates: I) -> Option<String>
where
    I: IntoIterator<Item = Option<S>>,
    S: AsRef<str>,
{
    for cand in candidates.into_iter().flatten() {
        let u = normalize_url(cand.as_ref());
        if u.is_empty() {
            continue;
        }
        if is_image_url(&u) {
            return Some(u);
        }
    }
    None
}

/// Pick the first candidate URL that differs from `exclude` and looks like an image.
pub fn pick_sample_url<I, S>(candidates: I, exclude: &str) -> Option<String>
where
    I: IntoIterator<Item = Option<S>>,
    S: AsRef<str>,
{
    for cand in candidates.into_iter().flatten() {
        let u = normalize_url(cand.as_ref());
        if u.is_empty() || u == exclude {
            continue;
        }
        if is_image_url(&u) {
            return Some(u);
        }
    }
    None
}

/// Clean up a `source` / `sources[]` value: trim, drop empties and Gelbooru's
/// `"-"` placeholder. Returns the first usable URL.
pub fn first_source_url(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) => clean_source(s),
        Value::Array(items) => items.iter().find_map(|item| match item {
            Value::String(s) => clean_source(s),
            _ => None,
        }),
        _ => None,
    }
}

pub fn clean_source(raw: &str) -> Option<String> {
    let t = raw.trim();
    if t.is_empty() || t == "-" || t.eq_ignore_ascii_case("null") {
        None
    } else {
        Some(t.to_string())
    }
}

// ---------------------------------------------------------------------------
// Tags
// ---------------------------------------------------------------------------

/// Append a normalised tag, skipping empties and collapsing duplicates. If a
/// tag appears twice, a specific category wins over `General`.
pub fn push_tag(tags: &mut Vec<Tag>, name: &str, kind: TagKind) {
    let norm = normalize_tag(name);
    if norm.is_empty() {
        return;
    }
    if let Some(existing) = tags.iter_mut().find(|t| t.name == norm) {
        if existing.kind == TagKind::General && kind != TagKind::General {
            existing.kind = kind;
        }
        return;
    }
    tags.push(Tag::new(norm, kind));
}

/// Append tags from a JSON value that may be an array of strings or a
/// whitespace-separated string.
pub fn push_tags_value(tags: &mut Vec<Tag>, value: Option<&Value>, kind: TagKind) {
    match value {
        Some(Value::Array(items)) => {
            for item in items {
                if let Some(name) = item.as_str() {
                    push_tag(tags, name, kind);
                }
            }
        }
        Some(Value::String(s)) => {
            for name in s.split_whitespace() {
                push_tag(tags, name, kind);
            }
        }
        _ => {}
    }
}

/// Append tags from a JSON list of strings only.
pub fn push_tag_array(tags: &mut Vec<Tag>, value: Option<&Value>, kind: TagKind) {
    if let Some(Value::Array(items)) = value {
        for item in items {
            if let Some(name) = item.as_str() {
                push_tag(tags, name, kind);
            }
        }
    }
}

/// Map an e621 tag category id to [`TagKind`].
/// 0 General, 1 Artist, 3 Copyright, 4 Character, 5 Species, 6/7 Meta, 8 Lore.
pub fn e621_tag_kind(category: i64) -> TagKind {
    match category {
        1 => TagKind::Artist,
        3 => TagKind::Copyright,
        4 => TagKind::Character,
        5 => TagKind::Species,
        6 | 7 => TagKind::Meta,
        8 => TagKind::Lore,
        _ => TagKind::General,
    }
}

/// Map a Danbooru tag category id to [`TagKind`].
/// 0 General, 1 Artist, 3 Copyright, 4 Character, 5 Meta.
pub fn danbooru_tag_kind(category: i64) -> TagKind {
    match category {
        1 => TagKind::Artist,
        3 => TagKind::Copyright,
        4 => TagKind::Character,
        5 => TagKind::Meta,
        _ => TagKind::General,
    }
}

/// Map a Gelbooru/Rule34 tag `type` id to [`TagKind`].
/// 0 General, 1 Artist, 3 Copyright, 4 Character, 5 Meta.
pub fn gelbooru_tag_kind(category: i64) -> TagKind {
    match category {
        1 => TagKind::Artist,
        3 => TagKind::Copyright,
        4 => TagKind::Character,
        5 => TagKind::Meta,
        _ => TagKind::General,
    }
}

/// Map a moebooru tag `type` id to [`TagKind`].
/// 0 General, 1 Artist, 3 Copyright, 4 Character, 5 Meta.
pub fn moebooru_tag_kind(category: i64) -> TagKind {
    match category {
        1 => TagKind::Artist,
        3 => TagKind::Copyright,
        4 => TagKind::Character,
        5 => TagKind::Meta,
        _ => TagKind::General,
    }
}

/// Decode the handful of HTML entities Gelbooru-family APIs occasionally emit
/// inside tag strings (e.g. `&gt;_&lt;` → `>_<`).
pub fn decode_basic_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos..];
        let semi = after.find(';').filter(|&i| i <= 10);
        if let Some(semi) = semi {
            let entity = &after[1..semi];
            let replacement = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some(' '),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    u32::from_str_radix(&entity[2..], 16).ok().and_then(char::from_u32)
                }
                _ if entity.starts_with('#') => {
                    entity[1..].parse::<u32>().ok().and_then(char::from_u32)
                }
                _ => None,
            };
            if let Some(ch) = replacement {
                out.push(ch);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &rest[pos + 1..];
    }
    out.push_str(rest);
    out
}

/// Rating parsing that tolerates numbers and missing values. Unknown strings
/// map to [`Rating::Unknown`] (never panics).
pub fn parse_rating(v: Option<&Value>) -> Rating {
    match v {
        Some(Value::String(s)) => Rating::parse(s),
        Some(Value::Number(n)) => match n.as_i64() {
            Some(0) => Rating::Safe,
            Some(1) => Rating::Questionable,
            Some(2) => Rating::Explicit,
            _ => Rating::Unknown,
        },
        _ => Rating::Unknown,
    }
}

/// Media type from an explicit extension, falling back to the file URL.
pub fn media_type_for(ext: &str, file_url: &str) -> MediaType {
    if !ext.trim().is_empty() {
        crate::model::media_type_from_ext(ext)
    } else {
        crate::model::media_type_from_ext(&ext_from_url(file_url))
    }
}

// ---------------------------------------------------------------------------
// Error classification
// ---------------------------------------------------------------------------

/// True when an upstream text body looks like an authentication failure.
pub fn looks_like_auth_error(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("missing authentication")
        || lower.contains("authentication required")
        || lower.contains("authentication failed")
        || lower.contains("invalid authentication")
        || lower.contains("unauthorized")
        || lower.contains("invalid api key")
        || lower.contains("invalid api_key")
        || lower.contains("api key is required")
        || lower.contains("invalid credentials")
        || lower.contains("access denied")
}

/// Shorten/clean a message for inclusion in an error (single line, max chars).
pub fn truncate_text(s: &str, max_chars: usize) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(max_chars).collect();
        out.push('…');
        out
    }
}

/// Extract a human-readable message from an already-parsed JSON error value.
pub fn extract_upstream_message_from_value(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => {
            let s = s.trim();
            if s.is_empty() {
                None
            } else {
                Some(s.to_string())
            }
        }
        Value::Object(map) => {
            for key in ["message", "error", "detail", "reason"] {
                if let Some(s) = map.get(key).and_then(Value::as_str) {
                    let s = s.trim();
                    if !s.is_empty() {
                        return Some(s.to_string());
                    }
                }
            }
            None
        }
        _ => None,
    }
}

/// Extract a human-readable upstream error message from a JSON error body.
pub fn extract_upstream_message(body: &str) -> Option<String> {
    let t = body.trim();
    if t.is_empty() {
        return None;
    }
    let v: Value = serde_json::from_str(t).ok()?;
    extract_upstream_message_from_value(&v)
}

/// Standard message for non-JSON / blocked / empty responses at HTTP 200.
pub fn unreadable_body(label: &str) -> ProviderError {
    ProviderError::parse(format!(
        "{label}: serwer zwrócił nieczytelną odpowiedź (możliwa blokada lub limit)"
    ))
}

/// Map a non-2xx HTTP status (+ body) to a [`ProviderError`].
///
/// `hint` is appended to `query` errors (used by Danbooru for its 2-tag
/// anonymous limit).
pub fn classify_http_error(
    status: u16,
    body: &str,
    label: &str,
    hint: Option<&str>,
) -> ProviderError {
    let with_hint = |base: String| match hint {
        Some(h) if !h.trim().is_empty() => format!("{base} {}", h.trim()),
        _ => base,
    };
    match status {
        401 | 403 => ProviderError::auth(format!(
            "{label}: brak autoryzacji lub nieprawidłowe dane logowania (HTTP {status}) — sprawdź klucz API w Ustawieniach."
        )),
        429 => ProviderError::rate_limit(format!(
            "{label}: przekroczono limit zapytań (HTTP 429) — odczekaj chwilę i spróbuj ponownie."
        )),
        400 | 422 => {
            if let Some(msg) = extract_upstream_message(body) {
                if looks_like_auth_error(&msg) {
                    return ProviderError::auth(format!(
                        "{label}: {} — sprawdź klucz API w Ustawieniach.",
                        truncate_text(&msg, 200)
                    ));
                }
                ProviderError::query(with_hint(format!("{label}: {}", truncate_text(&msg, 240))))
            } else {
                ProviderError::query(with_hint(format!(
                    "{label}: nieprawidłowe zapytanie (HTTP {status})"
                )))
            }
        }
        500..=599 => ProviderError::upstream(format!(
            "{label}: błąd serwera źródła (HTTP {status})"
        )),
        _ => {
            let base = match extract_upstream_message(body) {
                Some(msg) => format!(
                    "{label}: nieoczekiwana odpowiedź serwera (HTTP {status}): {}",
                    truncate_text(&msg, 160)
                ),
                None => format!("{label}: nieoczekiwana odpowiedź serwera (HTTP {status})"),
            };
            ProviderError::upstream(base)
        }
    }
}

/// Map a `reqwest` transport error to `network` without leaking query strings
/// (some APIs carry credentials in the URL).
pub fn map_reqwest_error(err: reqwest::Error, label: &str) -> ProviderError {
    if err.is_timeout() {
        return ProviderError::network(format!("{label}: przekroczono limit czasu połączenia"));
    }
    if err.is_connect() {
        return ProviderError::network(format!("{label}: nie można połączyć się z serwerem"));
    }
    let detail = err.without_url();
    ProviderError::network(format!("{label}: błąd sieci: {detail}"))
}

/// A compact (status, body) pair returned by [`send_request`].
#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
}

/// Execute a prepared request and read the body as text.
pub async fn send_request(
    req: reqwest::RequestBuilder,
    label: &str,
) -> Result<HttpResponse, ProviderError> {
    let resp = req.send().await.map_err(|e| map_reqwest_error(e, label))?;
    let status = resp.status().as_u16();
    let body = resp
        .text()
        .await
        .map_err(|e| map_reqwest_error(e, label))?;
    Ok(HttpResponse { status, body })
}

/// True for 2xx statuses.
pub fn is_success(status: u16) -> bool {
    (200..300).contains(&status)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn numeric_coercion_is_defensive() {
        let v = json!({"a": "640", "b": 360, "c": " 12.5 ", "d": null, "e": true, "f": [], "g": "abc"});
        assert_eq!(get_u32(&v, "a"), Some(640));
        assert_eq!(get_u32(&v, "b"), Some(360));
        assert_eq!(get_u32(&v, "c"), Some(13));
        assert_eq!(get_u32(&v, "d"), None);
        assert_eq!(get_u32(&v, "e"), None);
        assert_eq!(get_u32(&v, "f"), None);
        assert_eq!(get_u32(&v, "g"), None);
        assert_eq!(get_f64(&v, "c"), Some(12.5));
        assert_eq!(seconds_to_ms(12.5), Some(12_500));
        assert_eq!(seconds_to_ms(0.0), None);
        assert_eq!(seconds_to_ms(-1.0), None);
        assert_eq!(seconds_to_ms(f64::NAN), None);
    }

    #[test]
    fn html_entity_decoding() {
        assert_eq!(decode_basic_entities("&gt;_&lt;"), ">_<");
        assert_eq!(decode_basic_entities("a &amp; b"), "a & b");
        assert_eq!(decode_basic_entities("plain_tag"), "plain_tag");
        assert_eq!(decode_basic_entities("&#039;quote&#039;"), "'quote'");
        assert_eq!(decode_basic_entities("a &unknown; b"), "a &unknown; b");
    }

    #[test]
    fn unix_to_iso_utc() {
        assert_eq!(unix_to_iso(0).as_deref(), Some("1970-01-01T00:00:00Z"));
        assert_eq!(unix_to_iso(1798245293).as_deref(), Some("2026-12-26T00:34:53Z"));
        assert_eq!(unix_to_iso(-1), None);
    }
}
