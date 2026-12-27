//! Core data model shared by providers, search, downloader, HTTP API, CLI and MCP.
//!
//! Everything that crosses a module or process boundary is defined here so the
//! JSON shapes stay stable and documented in `API.md`.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// Stable identifier for a post across sources: `"<source>:<source post id>"`.
pub fn make_uid(source: &str, id: &str) -> String {
    format!("{source}:{id}")
}

// ---------------------------------------------------------------------------
// Ratings / media types / tags
// ---------------------------------------------------------------------------

/// Content rating normalised across all boorus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Rating {
    Safe,
    Questionable,
    Explicit,
    Unknown,
}

impl Rating {
    pub fn as_str(self) -> &'static str {
        match self {
            Rating::Safe => "safe",
            Rating::Questionable => "questionable",
            Rating::Explicit => "explicit",
            Rating::Unknown => "unknown",
        }
    }

    /// Parse the various source spellings:
    /// `s`/`safe`/`g`/`general` → safe,
    /// `q`/`sensitive`/`questionable` → questionable,
    /// `e`/`explicit` → explicit.
    pub fn parse(raw: &str) -> Rating {
        match raw.trim().to_ascii_lowercase().as_str() {
            "s" | "safe" | "g" | "general" => Rating::Safe,
            "q" | "sensitive" | "questionable" => Rating::Questionable,
            "e" | "explicit" => Rating::Explicit,
            _ => Rating::Unknown,
        }
    }

    pub fn label_pl(self) -> &'static str {
        match self {
            Rating::Safe => "Bezpieczna",
            Rating::Questionable => "Wątpliwa",
            Rating::Explicit => "18+",
            Rating::Unknown => "Nieznana",
        }
    }
}

impl fmt::Display for Rating {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Kind of media a post contains.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaType {
    Image,
    Gif,
    Video,
}

impl MediaType {
    pub fn as_str(self) -> &'static str {
        match self {
            MediaType::Image => "image",
            MediaType::Gif => "gif",
            MediaType::Video => "video",
        }
    }

    pub fn is_animated(self) -> bool {
        matches!(self, MediaType::Gif | MediaType::Video)
    }
}

/// Detect the media type from a file extension (without the leading dot).
pub fn media_type_from_ext(ext: &str) -> MediaType {
    match ext.trim_start_matches('.').to_ascii_lowercase().as_str() {
        "gif" => MediaType::Gif,
        "mp4" | "webm" | "mov" | "mkv" | "m4v" | "avi" | "ogv" => MediaType::Video,
        _ => MediaType::Image,
    }
}

/// Extract a lowercase file extension (without dot) from a URL or path,
/// ignoring query string and fragment.
pub fn ext_from_url(url: &str) -> String {
    let no_frag = url.split('#').next().unwrap_or(url);
    let no_query = no_frag.split('?').next().unwrap_or(no_frag);
    let last = no_query.rsplit('/').next().unwrap_or(no_query);
    match last.rsplit_once('.') {
        Some((_, ext)) if !ext.is_empty() && ext.len() <= 6 => ext.to_ascii_lowercase(),
        _ => String::new(),
    }
}

/// Tag category, loosely following Danbooru/e621 conventions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TagKind {
    #[default]
    General,
    Artist,
    Character,
    Copyright,
    Species,
    Meta,
    Lore,
}

impl TagKind {
    pub fn as_str(self) -> &'static str {
        match self {
            TagKind::General => "general",
            TagKind::Artist => "artist",
            TagKind::Character => "character",
            TagKind::Copyright => "copyright",
            TagKind::Species => "species",
            TagKind::Meta => "meta",
            TagKind::Lore => "lore",
        }
    }
}

/// A single tag with its category.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tag {
    pub name: String,
    #[serde(default)]
    pub kind: TagKind,
}

impl Tag {
    pub fn general(name: impl Into<String>) -> Self {
        Tag {
            name: name.into(),
            kind: TagKind::General,
        }
    }

    pub fn new(name: impl Into<String>, kind: TagKind) -> Self {
        Tag {
            name: name.into(),
            kind,
        }
    }
}

// ---------------------------------------------------------------------------
// Post
// ---------------------------------------------------------------------------

/// A normalised gallery item coming from any source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Post {
    /// `"<source>:<id>"`, e.g. `"e621:6959376"`.
    pub uid: String,
    /// Provider id (`rule34`, `gelbooru`, `e621`, `danbooru`, `safebooru`, `konachan`, `yandere`).
    pub source: String,
    /// Human readable source name.
    pub source_label: String,
    /// Post id as a string (some boorus use numeric ids).
    pub id: String,
    /// Web page of the original post.
    pub post_url: String,
    /// Direct URL of the original image/video file.
    pub file_url: String,
    /// Direct URL of the thumbnail (always an image, also for videos).
    pub preview_url: String,
    /// Optional larger preview / sample image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample_url: Option<String>,
    /// Image, Gif or Video.
    pub media_type: MediaType,
    /// Original file extension without dot (`jpg`, `png`, `gif`, `mp4`, `webm`, ...).
    #[serde(default)]
    pub file_ext: String,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    /// Duration in milliseconds for videos/GIFs when the source reports it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    /// File size in bytes when reported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_size: Option<u64>,
    pub rating: Rating,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub favorites_count: Option<u64>,
    /// All tags of the post, normalised to lowercase with underscores.
    #[serde(default)]
    pub tags: Vec<Tag>,
    /// ISO-8601 creation time when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// Original artist/source link reported by the booru (not the post URL).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub md5: Option<String>,
}

impl Post {
    /// Iterate over tag names.
    pub fn tag_names(&self) -> impl Iterator<Item = &str> {
        self.tags.iter().map(|t| t.name.as_str())
    }

    /// True when the post carries exactly this tag.
    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.iter().any(|t| t.name == tag)
    }

    /// True when one of the tags is of the given kind (e.g. artist).
    pub fn tags_of_kind(&self, kind: TagKind) -> Vec<&str> {
        self.tags
            .iter()
            .filter(|t| t.kind == kind)
            .map(|t| t.name.as_str())
            .collect()
    }

    /// Shortest aspect-ratio description used by the UI.
    pub fn orientation(&self) -> &'static str {
        if self.width == 0 || self.height == 0 {
            "square"
        } else if self.width * 10 > self.height * 11 {
            "landscape"
        } else if self.height * 10 > self.width * 11 {
            "portrait"
        } else {
            "square"
        }
    }
}

// ---------------------------------------------------------------------------
// Search request / response
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaFilter {
    #[default]
    All,
    Image,
    Gif,
    Video,
    /// GIFs and videos only.
    Animated,
}

impl MediaFilter {
    pub fn allows(self, media: MediaType) -> bool {
        match self {
            MediaFilter::All => true,
            MediaFilter::Image => matches!(media, MediaType::Image),
            MediaFilter::Gif => matches!(media, MediaType::Gif),
            MediaFilter::Video => matches!(media, MediaType::Video),
            MediaFilter::Animated => media.is_animated(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortBy {
    /// Round-robin between sources keeping each source's own ordering.
    #[default]
    Relevance,
    Newest,
    Score,
    Random,
}

pub fn default_page() -> u32 {
    1
}

pub fn default_limit() -> u32 {
    40
}

fn default_true() -> bool {
    true
}

/// AI-content filter for search results (tag-based heuristic, see
/// [`is_ai_generated`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AiFilter {
    /// Keep everything (default).
    #[default]
    All,
    /// Drop posts tagged as AI-generated.
    NoAi,
    /// Keep only posts tagged as AI-generated.
    OnlyAi,
}

impl AiFilter {
    pub fn as_str(self) -> &'static str {
        match self {
            AiFilter::All => "all",
            AiFilter::NoAi => "noai",
            AiFilter::OnlyAi => "onlyai",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "all" | "" => Ok(AiFilter::All),
            "noai" | "no_ai" | "hide_ai" | "bezai" => Ok(AiFilter::NoAi),
            "onlyai" | "only_ai" | "ai_only" | "tylkoai" => Ok(AiFilter::OnlyAi),
            _ => Err(format!(
                "Nieprawidłowy filtr AI: '{raw}' (dozwolone: all, noai, onlyai)."
            )),
        }
    }
}

/// Tag set (normalised: lowercase, spaces/hyphens → underscores) that marks
/// a post as AI-generated on the source boorus.
pub const AI_GENERATED_TAGS: &[&str] = &[
    "ai_generated",
    "ai_generated_art",
    "ai_generated_artwork",
    "ai_generated_image",
    "ai_generated_content",
    "ai_art",
    "ai_created",
    "generated_by_ai",
    "midjourney",
    "stable_diffusion",
    "stablediffusion",
    "novelai",
    "novel_ai",
    "dalle",
    "dalle_2",
    "dalle_3",
];

/// Heuristic: a post counts as AI-generated when any of its tags is in
/// [`AI_GENERATED_TAGS`]. This is a tag filter, not image analysis — posts
/// AI-generated but untagged by their source will not match.
pub fn is_ai_generated(post: &Post) -> bool {
    post.tag_names().any(|t| {
        let n = t.trim().to_ascii_lowercase().replace([' ', '-'], "_");
        AI_GENERATED_TAGS.contains(&n.as_str())
    })
}

/// Fully typed search request used by the search engine, CLI and MCP.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchRequest {
    /// Raw user query, e.g. `"czerwone włosy anime girl"` or `"red_hair 1girl -3d"`.
    #[serde(default)]
    pub q: String,
    /// Source ids to query; empty means all enabled sources.
    #[serde(default)]
    pub sources: Vec<String>,
    /// Allowed ratings; empty means all ratings. `unknown` results are always dropped.
    #[serde(default)]
    pub ratings: Vec<Rating>,
    #[serde(default)]
    pub media: MediaFilter,
    #[serde(default)]
    pub min_width: Option<u32>,
    #[serde(default)]
    pub min_height: Option<u32>,
    #[serde(default)]
    pub max_width: Option<u32>,
    #[serde(default)]
    pub max_height: Option<u32>,
    /// Minimum video/GIF duration in milliseconds.
    #[serde(default)]
    pub min_duration_ms: Option<u64>,
    /// Maximum video/GIF duration in milliseconds.
    #[serde(default)]
    pub max_duration_ms: Option<u64>,
    #[serde(default)]
    pub min_score: Option<i64>,
    #[serde(default)]
    pub sort: SortBy,
    #[serde(default = "default_page")]
    pub page: u32,
    #[serde(default = "default_limit")]
    pub limit: u32,
    /// When true (default) free-form words are translated/expanded to canonical booru tags.
    #[serde(default = "default_true")]
    pub smart: bool,
    /// ISO date bounds (inclusive lower, exclusive upper), compared
    /// lexicographically against the post's ISO `created_at`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_after: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_before: Option<String>,
    /// AI-content filter: all (default) / noai (hide AI-tagged) / onlyai.
    #[serde(default, rename = "ai")]
    pub ai_filter: AiFilter,
    /// Internal: how many times the zero-results fallback already loosened
    /// the tag set (not part of the public API).
    #[serde(default, skip_serializing)]
    pub fallback_depth: u32,
}

impl Default for SearchRequest {
    fn default() -> Self {
        SearchRequest {
            q: String::new(),
            sources: Vec::new(),
            ratings: Vec::new(),
            media: MediaFilter::All,
            min_width: None,
            min_height: None,
            max_width: None,
            max_height: None,
            min_duration_ms: None,
            max_duration_ms: None,
            min_score: None,
            sort: SortBy::Relevance,
            page: 1,
            limit: default_limit(),
            smart: true,
            ai_filter: AiFilter::All,
            created_after: None,
            created_before: None,
            fallback_depth: 0,
        }
    }
}

/// One candidate tag found for a user word/phrase.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TagCandidate {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_count: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<TagKind>,
    /// Sources that know this tag (for display).
    #[serde(default)]
    pub sources: Vec<String>,
}

/// Result of translating one chunk of the user query.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TagResolution {
    /// Original text as typed by user (e.g. `"czerwone włosy"`).
    pub input: String,
    /// Canonical tag(s) chosen as replacement. Empty for pass-through chunks.
    pub tags: Vec<TagCandidate>,
    /// `true` if the chunk was passed through untouched (meta-tag / unknown single word).
    pub passthrough: bool,
    /// Final tag text used for search (underscores, `-` prefix for exclusions, `rating:` meta…).
    pub resolved: String,
}

/// How the query was interpreted.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ResolvedQueryView {
    pub raw: String,
    /// Final canonical query (space separated, includes `-excluded` tags).
    pub resolved: String,
    /// All included tags after translation.
    pub tags: Vec<String>,
    /// All excluded tags (without the leading `-`).
    pub exclude_tags: Vec<String>,
    /// Per-chunk translation details.
    pub chunks: Vec<TagResolution>,
    /// Per-source query strings actually sent to providers (useful for debugging).
    pub per_source: BTreeMap<String, Vec<String>>,
    /// Warnings, e.g. unknown words or dropped meta tags.
    #[serde(default)]
    pub notes: Vec<String>,
}

/// Error returned by one source while other sources still produced results.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SourceError {
    pub source: String,
    pub kind: String,
    pub message: String,
}

/// Aggregated search result returned by `/api/search`, CLI and MCP.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResponse {
    pub query: ResolvedQueryView,
    pub items: Vec<Post>,
    pub errors: Vec<SourceError>,
    pub page: u32,
    pub limit: u32,
    pub has_more: bool,
    pub took_ms: u64,
    /// Number of items returned per source (after filtering).
    #[serde(default)]
    pub counts: BTreeMap<String, usize>,
}

/// Tag autocomplete entry.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TagSuggestion {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_count: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<TagKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// Result of `/api/tags/resolve`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolveResponse {
    pub query: ResolvedQueryView,
}

// ---------------------------------------------------------------------------
// Sources
// ---------------------------------------------------------------------------

/// Public description of a provider (never contains secrets).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceInfo {
    pub id: String,
    pub label: String,
    pub homepage: String,
    pub requires_auth: bool,
    pub configured: bool,
    pub enabled: bool,
    pub safe_only: bool,
    pub supports_video: bool,
    pub notes: String,
    /// For credential forms: `user_id` / `api_key` or `login` / `api_key`.
    #[serde(default)]
    pub auth_kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_id_hint: Option<String>,
    #[serde(default)]
    pub has_api_key: bool,
}

// ---------------------------------------------------------------------------
// Downloads / jobs / library
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobStatus {
    Queued,
    Running,
    Done,
    Failed,
    Canceled,
}

impl JobStatus {
    pub fn is_terminal(self) -> bool {
        matches!(self, JobStatus::Done | JobStatus::Failed | JobStatus::Canceled)
    }
    pub fn as_str(self) -> &'static str {
        match self {
            JobStatus::Queued => "queued",
            JobStatus::Running => "running",
            JobStatus::Done => "done",
            JobStatus::Failed => "failed",
            JobStatus::Canceled => "canceled",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Job {
    pub id: String,
    pub uid: String,
    pub source: String,
    pub status: JobStatus,
    pub bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_bytes: Option<u64>,
    /// Size estimate from source metadata before the download starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
    /// Small preview of the post (title-ish info) for the UI queue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_url: Option<String>,
    #[serde(default)]
    pub media_type: Option<MediaType>,
}

/// A file that lives in the local download library.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DownloadedItem {
    pub uid: String,
    pub source: String,
    pub source_label: String,
    pub post_id: String,
    /// File name relative to the downloads directory (never absolute).
    pub filename: String,
    pub bytes: u64,
    pub media_type: MediaType,
    pub file_ext: String,
    pub width: u32,
    pub height: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    pub post_url: String,
    pub file_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_url: Option<String>,
    pub downloaded_at: String,
    pub rating: Rating,
    #[serde(default)]
    pub tags: Vec<Tag>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub md5: Option<String>,
}

impl DownloadedItem {
    /// URL under which the embedded HTTP server serves this file.
    pub fn local_url(&self) -> String {
        format!("/api/files/{}", self.filename)
    }
}

/// Request body for `POST /api/download` and `POST /api/download/batch`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadRequest {
    #[serde(flatten)]
    pub item: Post,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadBatchRequest {
    pub items: Vec<Post>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobListResponse {
    pub jobs: Vec<Job>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryResponse {
    pub items: Vec<DownloadedItem>,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FavoritesResponse {
    pub items: Vec<Post>,
}

// ---------------------------------------------------------------------------
// Health / settings
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthResponse {
    pub status: String,
    pub version: String,
    pub name: String,
    /// `true` when the server requires an API token.
    pub auth_required: bool,
    /// `true` when UI should show the 18+ gate.
    pub age_gate: bool,
    pub downloads_dir: String,
    pub sources_configured: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingsResponse {
    pub version: String,
    pub auth_required: bool,
    pub age_gate: bool,
    pub downloads_dir: String,
    pub max_file_mb: u64,
    pub default_limit: u32,
    pub sources: Vec<SourceInfo>,
    #[serde(default)]
    pub inbox_watch: bool,
    #[serde(default)]
    pub wallpaper: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub led_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CredentialsUpdate {
    #[serde(default)]
    pub user_id: Option<String>,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorResponse {
    pub error: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl ErrorResponse {
    pub fn new(msg: impl Into<String>) -> Self {
        ErrorResponse {
            error: msg.into(),
            detail: None,
        }
    }
}

// ---------------------------------------------------------------------------
// Tag helpers
// ---------------------------------------------------------------------------

/// Normalise a tag the way boorus do: lowercase, whitespace → `_`, trim
/// redundant underscores and control characters.
///
/// Meta tags with `:` (`rating:explicit`, `score:>10`) and a leading `-`
/// exclusion marker are preserved.
pub fn normalize_tag(raw: &str) -> String {
    let raw = raw.trim();
    if raw.is_empty() {
        return String::new();
    }
    let (neg, rest) = match raw.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, raw),
    };
    let lowered = rest.trim().to_lowercase();
    // Keep meta tags intact (only compact whitespace around ':')
    if let Some((key, value)) = lowered.split_once(':') {
        let key = key.trim();
        let value = value.trim().replace(' ', "_");
        let out = format!("{}:{}", key, value);
        return if neg { format!("-{out}") } else { out };
    }
    let mut out = String::with_capacity(lowered.len());
    let mut prev_us = false;
    for ch in lowered.chars() {
        let mapped = match ch {
            '_' | ' ' | '\t' | '\n' | '\r' => {
                if prev_us {
                    continue;
                }
                prev_us = true;
                '_'
            }
            c if c.is_alphanumeric()
                || matches!(
                    c,
                    '(' | ')' | '[' | ']' | '.' | '\'' | '!' | '?' | '&' | '+' | '/' | ':' | '*'
                        | '~' | '=' | '<' | '>' | '@' | '#' | '%' | '$' | '|' | '"' | ';' | ',' | '-'
                ) =>
            {
                prev_us = false;
                c
            }
            _ => continue,
        };
        out.push(mapped);
    }
    let trimmed = out.trim_matches('_').to_string();
    if neg {
        format!("-{trimmed}")
    } else {
        trimmed
    }
}

/// Strip the leading `-` from an exclusion tag.
pub fn strip_negation(tag: &str) -> &str {
    tag.strip_prefix('-').unwrap_or(tag)
}

/// Split a raw tag string (like Gelbooru's `tags` field) into `Tag` list.
pub fn split_tags(raw: &str) -> Vec<Tag> {
    raw.split_whitespace()
        .map(normalize_tag)
        .filter(|t| !t.is_empty())
        .map(Tag::general)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rating_parsing() {
        assert_eq!(Rating::parse("s"), Rating::Safe);
        assert_eq!(Rating::parse("GENERAL"), Rating::Safe);
        assert_eq!(Rating::parse("sensitive"), Rating::Questionable);
        assert_eq!(Rating::parse("e"), Rating::Explicit);
        assert_eq!(Rating::parse("???"), Rating::Unknown);
    }

    #[test]
    fn ext_and_media_detection() {
        assert_eq!(ext_from_url("https://x/y/abc.MP4?x=1"), "mp4");
        assert_eq!(media_type_from_ext("webm"), MediaType::Video);
        assert_eq!(media_type_from_ext("GIF"), MediaType::Gif);
        assert_eq!(media_type_from_ext("png"), MediaType::Image);
    }

    #[test]
    fn tag_normalization() {
        assert_eq!(normalize_tag("  Red Hair "), "red_hair");
        assert_eq!(normalize_tag("big__breasts"), "big_breasts");
        assert_eq!(normalize_tag("-Loli"), "-loli");
        assert_eq!(normalize_tag("Rating: Explicit"), "rating:explicit");
        assert_eq!(normalize_tag("foo-bar"), "foo-bar");
        assert_eq!(strip_negation("-loli"), "loli");
    }

    #[test]
    fn uid_has_source_prefix() {
        assert_eq!(make_uid("e621", "42"), "e621:42");
    }
}
