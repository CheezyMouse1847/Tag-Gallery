//! Reddit adapter (`reddit.com` search JSON API).
//!
//! Unauthenticated `.json` search is rate-limited and often blocked, so
//! when a Client ID + Client Secret are configured (reddit.com/prefs/apps,
//! "script" app) we use an app-only OAuth token against
//! `oauth.reddit.com`; without credentials we fall back to the public
//! search endpoint and surface Reddit's errors as-is.

use crate::config::Config;
use crate::model::{ext_from_url, make_uid, MediaType, Post, Rating, Tag, TagKind, TagSuggestion};
use crate::providers::base::{ErrorKind, Provider, ProviderError, ProviderPage, ProviderQuery};
use crate::providers::util;
use async_trait::async_trait;
use reqwest::Client;
use serde_json::Value;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const ID: &str = "reddit";
pub const LABEL: &str = "Reddit";
pub const HOMEPAGE: &str = "https://www.reddit.com";
pub const NOTES: &str = "Wyszukiwanie postów z Reddita. Opcjonalnie: Client ID + Client Secret z reddit.com/prefs/apps (aplikacja typu script) poprawiają niezawodność (OAuth).";
const USER_AGENT: &str = "TagGallery/1.0 (local booru gallery; +https://local.invalid/tag-gallery)";

type CachedToken = (String, Instant);

pub struct RedditProvider {
    client: Client,
    /// `(client_id, client_secret)` when a Reddit app is configured.
    creds: Option<(String, String)>,
    token: Mutex<Option<CachedToken>>,
}

impl RedditProvider {
    pub fn new(config: &Config) -> Self {
        let c = config.source_creds(ID);
        let user = c.user_id.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let key = c.api_key.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let creds = match (user, key) {
            (Some(u), Some(k)) => Some((u.to_string(), k.to_string())),
            _ => None,
        };
        RedditProvider {
            client: util::build_client(config, USER_AGENT),
            creds,
            token: Mutex::new(None),
        }
    }

    async fn access_token(&self) -> Option<String> {
        let (id, secret) = self.creds.as_ref()?;
        if let Some((tok, exp)) = self.token.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            if *exp > Instant::now() {
                return Some(tok.clone());
            }
        }
        let resp = self
            .client
            .post("https://www.reddit.com/api/v1/access_token")
            .basic_auth(id, Some(secret))
            .form(&[("grant_type", "client_credentials")])
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let body: Value = resp.json().await.ok()?;
        let tok = body.get("access_token")?.as_str()?.to_string();
        let expires = body.get("expires_in").and_then(Value::as_u64).unwrap_or(3600);
        *self.token.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((tok.clone(), Instant::now() + Duration::from_secs(expires.saturating_sub(60))));
        Some(tok)
    }
}

#[async_trait]
impl Provider for RedditProvider {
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
    fn auth_kind(&self) -> &'static str {
        "client_id"
    }
    fn supports_video(&self) -> bool {
        true
    }
    fn notes(&self) -> &'static str {
        NOTES
    }

    async fn search(&self, q: &ProviderQuery) -> Result<ProviderPage, ProviderError> {
        let limit = util::clamp_limit(q.limit) as usize;
        let page = util::clamp_page(q.page) as usize;
        let want = (limit * page).min(100);
        let fetch_limit = want.max(limit) as u32;
        let token = self.access_token().await;
        let url = build_search_url(q, fetch_limit, token.is_some());
        let mut req = self.client.get(&url);
        if let Some(t) = &token {
            req = req.bearer_auth(t);
        }
        let resp = util::send_request(req, LABEL).await?;
        if !util::is_success(resp.status) && token.is_some() {
            // Token rejected/rate-limited: retry once without auth.
            let req2 = self.client.get(build_search_url(q, fetch_limit, false));
            let resp2 = util::send_request(req2, LABEL).await?;
            return finish_search(resp2, limit, page);
        }
        finish_search(resp, limit, page)
    }

    async fn suggest_tags(&self, prefix: &str, limit: usize) -> Result<Vec<TagSuggestion>, ProviderError> {
        let token = self.access_token().await;
        let base = if token.is_some() { "https://oauth.reddit.com" } else { HOMEPAGE };
        let url = format!(
            "{base}/subreddits/search.json?q={}&limit={}",
            urlencoding(prefix),
            util::clamp_tag_limit(limit)
        );
        let mut req = self.client.get(&url);
        if let Some(t) = &token {
            req = req.bearer_auth(t);
        }
        let resp = util::send_request(req, LABEL).await?;
        if !util::is_success(resp.status) {
            return Ok(Vec::new());
        }
        Ok(parse_subreddit_suggestions(&resp.body, limit))
    }
}

fn finish_search(
    resp: util::HttpResponse,
    limit: usize,
    page: usize,
) -> Result<ProviderPage, ProviderError> {
    if !util::is_success(resp.status) {
        return Err(error_for_status(resp.status, &resp.body));
    }
    let offset = (page - 1) * limit;
    let (total, posts) = parse_posts_counted(&resp.body, limit, offset)?;
    Ok(ProviderPage {
        has_more: total >= limit + offset && !posts.is_empty(),
        posts,
    })
}

fn urlencoding(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Build the Reddit search URL. Includes `sort=top` mapped from nothing
/// (ProviderQuery carries no sort; the app re-sorts locally).
pub fn build_search_url(q: &ProviderQuery, fetch_limit: u32, authed: bool) -> String {
    let base = if authed { "https://oauth.reddit.com" } else { HOMEPAGE };
    let raw = q.upstream_tags(false, 0);
    let query = raw.replace('_', " ");
    let query = query.trim();
    format!(
        "{base}/search.json?q={}&limit={}&include_over_18=on&raw_json=1",
        urlencoding(query),
        fetch_limit.min(100)
    )
}

/// Parse a `/search.json` body, returning (usable children count, page slice).
pub fn parse_posts_counted(body: &str, limit: usize, offset: usize) -> Result<(usize, Vec<Post>), ProviderError> {
    let value: Value = serde_json::from_str(body.trim()).map_err(|_| {
        ProviderError::new(
            ErrorKind::Parse,
            format!("{LABEL}: nieoczekiwana odpowiedź serwera"),
        )
    })?;
    let children = value
        .get("data")
        .and_then(|d| d.get("children"))
        .and_then(Value::as_array);
    let Some(children) = children else {
        let msg = value.get("message").and_then(Value::as_str).unwrap_or("");
        return Err(ProviderError::new(
            ErrorKind::Upstream,
            format!("{LABEL}: nieoczekiwana odpowiedź API{}", if msg.is_empty() { String::new() } else { format!(" ({msg})") }),
        ));
    };
    let mut usable = Vec::new();
    // Classify subreddits from the whole sample first: a subreddit counts
    // as NSFW when strictly more than half of its sampled posts are over_18
    // (a tie is not enough — the community is only classified NSFW when a
    // majority of its sampled posts are flagged 18+).
    let nsfw_subs = classify_nsfw_subreddits(children);
    for child in children {
        let data = child.get("data").unwrap_or(&Value::Null);
        if let Some(post) = parse_post(data, &nsfw_subs) {
            usable.push(post);
        }
    }
    let total = usable.len();
    let posts: Vec<Post> = usable.into_iter().skip(offset).take(limit).collect();
    Ok((total, posts))
}

/// Parse a `/search.json` body into posts (page 1 semantics kept simple).
pub fn parse_posts(body: &str) -> Result<Vec<Post>, ProviderError> {
    let (_, posts) = parse_posts_counted(body, 100, 0)?;
    Ok(posts)
}

fn clean_url(raw: &str) -> String {
    util::normalize_url(&util::decode_basic_entities(raw.trim()))
}

/// Decide which subreddits in this sample are NSFW: a subreddit is NSFW
/// when strictly more than half of its sampled posts carry `over_18 = true`
/// (strict majority; a 1-of-2 tie does not classify the subreddit).
/// Returns lower-cased subreddit names classified as NSFW.
pub fn classify_nsfw_subreddits(children: &[Value]) -> std::collections::HashSet<String> {
    let mut counts: std::collections::HashMap<String, (usize, usize)> = std::collections::HashMap::new();
    for child in children {
        let d = child.get("data").unwrap_or(&Value::Null);
        let Some(sub) = util::get_string(d, "subreddit") else { continue };
        let key = sub.to_ascii_lowercase();
        let entry = counts.entry(key).or_insert((0, 0));
        entry.1 += 1;
        if util::get_bool(d, "over_18").unwrap_or(false) {
            entry.0 += 1;
        }
    }
    counts
        .into_iter()
        .filter(|(_, (nsfw, total))| *total > 0 && nsfw * 2 > *total)
        .map(|(name, _)| name)
        .collect()
}

fn parse_post(d: &Value, nsfw_subs: &std::collections::HashSet<String>) -> Option<Post> {
    if !d.is_object() {
        return None;
    }
    let id = util::get_string(d, "id")?;
    if id.is_empty() {
        return None;
    }
    let subreddit = util::get_string(d, "subreddit").unwrap_or_default();
    let permalink = util::get_string(d, "permalink").unwrap_or_default();
    let post_url = if permalink.starts_with('/') {
        format!("{HOMEPAGE}{permalink}")
    } else if permalink.is_empty() {
        format!("{HOMEPAGE}/r/{subreddit}/comments/{id}")
    } else {
        permalink
    };

    // Video (v.redd.it): direct mp4 fallback URL.
    let reddit_video = d.get("media").and_then(|m| m.get("reddit_video"));
    let video_url = reddit_video
        .and_then(|v| util::get_string(v, "fallback_url"))
        .map(|u| clean_url(&u))
        .filter(|u| !u.is_empty());

    // Gallery: first item of media_metadata.
    let gallery_url = {
        let first_media_id = d
            .get("gallery_data")
            .and_then(|g| g.get("items"))
            .and_then(Value::as_array)
            .and_then(|items| items.first())
            .and_then(|it| util::get_string(it, "media_id"));
        match first_media_id {
            Some(mid) => d
                .get("media_metadata")
                .and_then(|m| m.get(&mid))
                .and_then(|m| m.get("s"))
                .and_then(|s| {
                    util::get_string(s, "u")
                        .or_else(|| util::get_string(s, "gif"))
                        .or_else(|| util::get_string(s, "mp4"))
                })
                .map(|u| clean_url(&u)),
            None => None,
        }
    };

    // Preview (i.redd.it full-size source for link/image posts).
    let preview_source = d
        .get("preview")
        .and_then(|p| p.get("images"))
        .and_then(Value::as_array)
        .and_then(|imgs| imgs.first())
        .and_then(|img| img.get("source"))
        .and_then(|s| util::get_string(s, "url"))
        .map(|u| clean_url(&u));

    let direct_url = util::get_string(d, "url").map(|u| clean_url(&u)).filter(|u| !u.is_empty());

    // Pick the downloadable file: direct video mp4 first, then gallery
    // image, then a direct media link, then the full-size preview.
    let chosen: Option<(String, MediaType, Option<u64>, u32, u32)> =
        if let (Some(v), Some(rv)) = (&video_url, reddit_video) {
            let dur = util::get_f64(rv, "duration").and_then(util::seconds_to_ms);
            Some((
                v.clone(),
                MediaType::Video,
                dur,
                util::get_u32(rv, "width").unwrap_or(0),
                util::get_u32(rv, "height").unwrap_or(0),
            ))
        } else if let Some(g) = &gallery_url {
            Some((g.clone(), util::media_type_for(&ext_from_url(g), g), None, 0, 0))
        } else if let Some(u) = direct_url.as_ref().filter(|u| {
            let ext = ext_from_url(u);
            matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "gif" | "webp" | "avif")
                || util::is_video_ext(&ext)
        }) {
            Some((u.clone(), util::media_type_for(&ext_from_url(u), u), None, 0, 0))
        } else {
            preview_source
                .as_ref()
                .map(|p| (p.clone(), MediaType::Image, None, 0, 0))
        };
    let (file_url, media_type, duration_ms, width, height) = chosen?;
    let file_ext = ext_from_url(&file_url);

    let preview_url = util::pick_image_url([
        util::get_string(d, "thumbnail").filter(|u| u.starts_with("http")),
        preview_source.clone(),
        gallery_url.clone(),
        Some(file_url.clone()),
    ])?;

    let mut tags: Vec<Tag> = Vec::new();
    if !subreddit.is_empty() {
        util::push_tag(&mut tags, &subreddit.to_ascii_lowercase(), TagKind::General);
    }
    if util::get_bool(d, "over_18").unwrap_or(false) {
        util::push_tag(&mut tags, "nsfw", TagKind::Meta);
    }
    if nsfw_subs.contains(&subreddit.to_ascii_lowercase()) {
        util::push_tag(&mut tags, "nsfw_subreddit", TagKind::Meta);
    }
    if let Some(flair) = util::get_string(d, "link_flair_text").filter(|s| !s.trim().is_empty()) {
        util::push_tag(&mut tags, &flair, TagKind::General);
    }

    // Reddit source policy: only NSFW content (post flagged over_18 or
    // belonging to a subreddit classified as NSFW by strict majority of the
    // sampled posts). Rating reflects the post's own flag: an SFW post from
    // an NSFW-classified subreddit keeps Rating::Safe but carries the
    // `nsfw_subreddit` meta tag added above.
    let over_18 = util::get_bool(d, "over_18").unwrap_or(false);
    let from_nsfw_sub = nsfw_subs.contains(&subreddit.to_ascii_lowercase());
    if !over_18 && !from_nsfw_sub {
        return None;
    }
    let rating = if over_18 { Rating::Explicit } else { Rating::Safe };
    let created_at = d
        .get("created_utc")
        .and_then(Value::as_f64)
        .and_then(|f| util::unix_to_iso(f as i64));
    let source_url = direct_url
        .clone()
        .filter(|u| u.starts_with("http") && *u != post_url);

    Some(Post {
        uid: make_uid(ID, &id),
        source: ID.to_string(),
        source_label: LABEL.to_string(),
        post_url,
        id,
        file_url,
        preview_url,
        sample_url: None,
        media_type,
        file_ext,
        width,
        height,
        duration_ms: if media_type == MediaType::Video { duration_ms } else { None },
        file_size: None,
        rating,
        score: util::get_i64(d, "score"),
        favorites_count: None,
        tags,
        created_at,
        source_url,
        md5: None,
    })
}

/// Parse a `/subreddits/search.json` body into subreddit suggestions.
pub fn parse_subreddit_suggestions(body: &str, limit: usize) -> Vec<TagSuggestion> {
    let limit = util::clamp_tag_limit(limit);
    let value: Value = match serde_json::from_str(body.trim()) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let Some(children) = value
        .get("data")
        .and_then(|d| d.get("children"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for child in children {
        let d = child.get("data").unwrap_or(&Value::Null);
        let Some(name) = util::get_string(d, "display_name") else { continue };
        let name = name.trim().to_ascii_lowercase();
        if name.is_empty() {
            continue;
        }
        out.push(TagSuggestion {
            name,
            post_count: util::get_i64(d, "subscribers").and_then(|n| u64::try_from(n).ok()),
            kind: Some(TagKind::General),
            source: Some(ID.to_string()),
        });
        if out.len() >= limit {
            break;
        }
    }
    out
}

/// Map a non-2xx HTTP status/body from Reddit to a provider error.
pub fn error_for_status(status: u16, _body: &str) -> ProviderError {
    let hint = "Serwis Reddit mógł zablokować zapytanie (limit/BotBlock). Rozwiązaniem jest własna aplikacja (Client ID + Client Secret) w Ustawieniach.";
    match status {
        401 | 403 => ProviderError::new(
            ErrorKind::Auth,
            format!("{LABEL}: HTTP {status} — brak dostępu. {hint}"),
        ),
        429 => ProviderError::new(
            ErrorKind::RateLimit,
            format!("{LABEL}: HTTP 429 — za dużo zapytań. {hint}"),
        ),
        400..=499 => ProviderError::new(
            ErrorKind::Query,
            format!("{LABEL}: HTTP {status} — nieprawidłowe zapytanie."),
        ),
        _ => ProviderError::new(
            ErrorKind::Upstream,
            format!("{LABEL}: HTTP {status}"),
        ),
    }
}
