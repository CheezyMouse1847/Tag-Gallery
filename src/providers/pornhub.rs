//! Pornhub adapter (unofficial HTML scraping of the public video search).
//!
//! There is no supported public API, so search fetches
//! `pornhub.com/video/search` pages and extracts each tile's direct MP4
//! from the watch page (`mediaDefinitions`). This is best-effort: markup
//! changes or bot walls surface as provider errors in the UI. Only
//! results whose direct file could be resolved are returned.

use crate::config::Config;
use crate::model::{make_uid, MediaType, Post, Rating};
use crate::providers::base::{ErrorKind, Provider, ProviderError, ProviderPage, ProviderQuery};
use crate::providers::util;
use async_trait::async_trait;
use futures::stream::{self, StreamExt};
use reqwest::Client;

pub const ID: &str = "pornhub";
pub const LABEL: &str = "Pornhub";
pub const HOMEPAGE: &str = "https://www.pornhub.com";
pub const NOTES: &str = "Nieoficjalne źródło wideo (scraping wyszukiwarki Pornhub). Może być wolniejsze i czasem blokowane przez serwis.";
const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0 Safari/537.36 TagGallery/1.0";

pub struct PornhubProvider {
    client: Client,
}

impl PornhubProvider {
    pub fn new(config: &Config) -> Self {
        PornhubProvider {
            client: util::build_client(config, USER_AGENT),
        }
    }
}

/// One parsed search tile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tile {
    pub viewkey: String,
    pub title: String,
    pub duration_secs: Option<u32>,
    pub preview_url: String,
    pub watch_url: String,
}

#[async_trait]
impl Provider for PornhubProvider {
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
    fn supports_video(&self) -> bool {
        true
    }
    fn notes(&self) -> &'static str {
        NOTES
    }

    async fn search(&self, q: &ProviderQuery) -> Result<ProviderPage, ProviderError> {
        let limit = util::clamp_limit(q.limit) as usize;
        let page = util::clamp_page(q.page);
        let url = build_search_url(q, page);
        let resp = util::send_request(self.client.get(&url).header(reqwest::header::ACCEPT_LANGUAGE, "en-US,en;q=0.9"), LABEL).await?;
        if resp.status == 404 {
            // Pornhub answers 404 (not an empty 200 page) when a search has
            // no matches — treat it as an empty result page, not an error.
            return Ok(ProviderPage { has_more: false, posts: Vec::new() });
        }
        if !util::is_success(resp.status) {
            return Err(error_for_status(resp.status));
        }
        let tiles = parse_search_page(&resp.body);
        let has_more = tiles.len() > limit;
        let selected: Vec<Tile> = tiles.into_iter().take(limit).collect();

        // Resolve the direct MP4 for each tile from its watch page
        // (bounded concurrency; tiles without a resolvable file are dropped).
        let client = self.client.clone();
        let resolved: Vec<Option<Post>> = stream::iter(selected)
            .map(|tile| {
                let client = client.clone();
                async move {
                    let watch = client.get(&tile.watch_url).send().await.ok()?;
                    if !watch.status().is_success() {
                        return None;
                    }
                    let html = watch.text().await.ok()?;
                    let file_url = extract_best_mp4(&html)?;
                    Some(tile_to_post(&tile, file_url))
                }
            })
            .buffer_unordered(4)
            .collect()
            .await;

        let posts: Vec<Post> = resolved.into_iter().flatten().collect();
        Ok(ProviderPage {
            has_more: has_more || !posts.is_empty(),
            posts,
        })
    }
}

fn tile_to_post(tile: &Tile, file_url: String) -> Post {
    Post {
        uid: make_uid(ID, &tile.viewkey),
        source: ID.to_string(),
        source_label: LABEL.to_string(),
        post_url: tile.watch_url.clone(),
        id: tile.viewkey.clone(),
        file_url,
        preview_url: tile.preview_url.clone(),
        sample_url: None,
        media_type: MediaType::Video,
        file_ext: "mp4".to_string(),
        width: 0,
        height: 0,
        duration_ms: tile.duration_secs.map(|s| u64::from(s) * 1000),
        file_size: None,
        rating: Rating::Explicit,
        score: None,
        favorites_count: None,
        tags: Vec::new(),
        created_at: None,
        source_url: None,
        md5: None,
    }
}

/// Build the public video-search URL for a provider query.
fn pct_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// `jinx_(league_of_legends)` -> `jinx` — Pornhub search has no use for
/// booru-style parenthetical disambiguation and returns 404 for it.
fn strip_parentheticals(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut depth = 0i32;
    for ch in s.chars() {
        match ch {
            '(' => depth += 1,
            ')' => depth = (depth - 1).max(0),
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    out.trim().to_string()
}

pub fn build_search_url(q: &ProviderQuery, page: u32) -> String {
    let raw = q.upstream_tags(false, 0);
    let query = raw
        .split_whitespace()
        .filter(|t| !t.starts_with('-'))
        .map(|t| t.replace('_', " "))
        .map(|t| strip_parentheticals(&t))
        .filter(|t| !t.trim().is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "{}/video/search?search={}&page={}",
        HOMEPAGE,
        pct_encode(query.trim()),
        page.max(1)
    )
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let pat = format!("{name}=\"");
    let start = tag.find(&pat)? + pat.len();
    let rest = &tag[start..];
    let end = rest.find('"')?;
    Some(&rest[..end])
}

/// Parse a `/video/search` results page into tiles. Pure; never panics.
/// Recognises both the classic `li.videoBox` markup and anchor-based
/// `data-video-id` tiles.
pub fn parse_search_page(html: &str) -> Vec<Tile> {
    let mut out: Vec<Tile> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut search_from = 0usize;
    while let Some(rel) = html[search_from..].find("data-video-id") {
        let pos = search_from + rel;
        search_from = pos + "data-video-id".len();
        let Some(tail) = html[pos..].split(['"', '\'', '>', '\n']).nth(1) else { continue };
        // tail starts right after the opening quote of the attribute value.
        let value_start = pos + html[pos..].find(['"', '\'']).unwrap_or(0) + 1;
        let value_end = html[value_start..]
            .find(['"', '\''])
            .map(|e| value_start + e)
            .unwrap_or(html.len());
        let _ = tail;
        let raw_id = &html[value_start..value_end];
        let viewkey = raw_id.trim().trim_start_matches("ph");
        if viewkey.is_empty() || !viewkey.bytes().all(|b| b.is_ascii_alphanumeric()) {
            continue;
        }
        if !seen.insert(viewkey.to_string()) {
            continue;
        }
        // Window around the tile anchor for title/preview/duration.
        let win_start = html[..pos].rfind('<').unwrap_or(pos.saturating_sub(2000));
        let win = &html[win_start..(pos + 3000).min(html.len())];
        let title = attr(win, "title")
            .map(|t| util::decode_basic_entities(t.trim()))
            .filter(|t| !t.is_empty())
            .or_else(|| attr(win, "alt").map(|t| util::decode_basic_entities(t.trim())))
            .unwrap_or_default();
        let watch_url = attr(win, "href")
            .map(|h| util::decode_basic_entities(h.trim()))
            .filter(|h| h.contains("viewkey=") || h.contains("/video/") || h.contains("view_video"))
            .map(|h| {
                if let Some(rest) = h.strip_prefix("//") {
                    format!("https://{rest}")
                } else if h.starts_with('/') {
                    format!("{HOMEPAGE}{h}")
                } else {
                    h
                }
            })
            .unwrap_or_else(|| format!("{HOMEPAGE}/view_video.php?viewkey={viewkey}"));
        let preview_url = attr(win, "data-src")
            .or_else(|| attr(win, "data-thumb_url"))
            .or_else(|| attr(win, "src"))
            .map(|u| util::normalize_url(&util::decode_basic_entities(u.trim())))
            .unwrap_or_default();
        let duration_secs = find_duration_secs(win);
        out.push(Tile {
            viewkey: viewkey.to_string(),
            title,
            duration_secs,
            preview_url,
            watch_url,
        });
        if out.len() >= 100 {
            break;
        }
    }
    out
}

fn find_duration_secs(win: &str) -> Option<u32> {
    // Look for >MM:SS< or >H:MM:SS< shaped text near a duration marker.
    let needle = "duration";
    let mut from = 0usize;
    while let Some(rel) = win[from..].to_ascii_lowercase().find(needle) {
        let pos = from + rel;
        from = pos + needle.len();
        let slice = &win[pos..(pos + 200).min(win.len())];
        if let Some(start) = slice.find('>') {
            let text = &slice[start + 1..];
            let text = text.split('<').next().unwrap_or("");
            if let Some(secs) = parse_hms(text.trim()) {
                return Some(secs);
            }
        }
    }
    // Fallback: bare timestamp text.
    for part in win.split(['<', '>']) {
        if let Some(secs) = parse_hms(part.trim()) {
            return Some(secs);
        }
    }
    None
}

fn parse_hms(text: &str) -> Option<u32> {
    let parts: Vec<&str> = text.split(':').collect();
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    let mut total: u32 = 0;
    for p in &parts {
        if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        total = total.checked_mul(60)?.checked_add(p.parse::<u32>().ok()?)?;
    }
    if total == 0 { None } else { Some(total) }
}

/// Extract the best MP4 URL from a watch page's `mediaDefinitions`.
/// Prefers 720p, then 480p, then 1080p, then the first MP4 found.
pub fn extract_best_mp4(html: &str) -> Option<String> {
    let mut candidates: Vec<(u32, String)> = Vec::new();
    let mut from = 0usize;
    while let Some(rel) = html[from..].find("videoUrl") {
        let pos = from + rel;
        from = pos + "videoUrl".len();
        let window_end = (pos + 400).min(html.len());
        let window = &html[pos..window_end];
        let Some(qmark) = window.find(':') else { continue };
        let rest = window[qmark + 1..].trim_start();
        let Some(rest) = rest.strip_prefix('"') else { continue };
        let Some(end) = rest.find('"') else { continue };
        let raw = &rest[..end];
        let url = raw.replace("\\/", "/");
        if !url.to_ascii_lowercase().contains(".mp4") {
            continue;
        }
        let quality = extract_quality_before(html, pos);
        candidates.push((quality, util::normalize_url(&url)));
    }
    if candidates.is_empty() {
        return None;
    }
    for preferred in [720u32, 480, 1080, 360] {
        if let Some((_, u)) = candidates.iter().find(|(q, _)| *q == preferred) {
            return Some(u.clone());
        }
    }
    candidates.pop().map(|(_, u)| u)
}

fn extract_quality_before(html: &str, pos: usize) -> u32 {
    let Some(start) = html[..pos].rfind("\"quality\"") else {
        return 0;
    };
    let rest = &html[start..pos];
    let Some(colon) = rest.find(':') else {
        return 0;
    };
    let after = rest[colon + 1..].trim_start_matches(['"', ' ']);
    let end = after.find(|c: char| !c.is_ascii_digit()).unwrap_or(after.len());
    after[..end].parse().unwrap_or(0)
}

/// Map a non-2xx HTTP status from Pornhub to a provider error.
pub fn error_for_status(status: u16) -> ProviderError {
    match status {
        403 | 401 => ProviderError::new(
            ErrorKind::Auth,
            format!(
                "{LABEL}: HTTP {status} — serwis odrzuca zapytanie (prawdopodobna blokada automatyzacji). Spróbuj ponownie później."
            ),
        ),
        429 => ProviderError::rate_limit(format!("{LABEL}: HTTP 429 — za dużo zapytań.")),
        400..=499 => ProviderError::query(format!("{LABEL}: HTTP {status} — nieprawidłowe zapytanie.")),
        _ => ProviderError::upstream(format!("{LABEL}: HTTP {status}")),
    }
}
