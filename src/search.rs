//! Multi-source search orchestrator.
//!
//! Flow: clean meta tokens (`rating:`, `order:`) → translate query via
//! [`crate::tags::resolve_query`] → fan out to every selected provider
//! concurrently → apply safety / rating / media / resolution / duration /
//! score / exclusion filters locally → merge, sort (round-robin interleave for
//! relevance) and return a [`SearchResponse`].
//!
//! One failing source never breaks the search: its error is reported in
//! `errors` while the remaining sources still contribute results.

use crate::model::{Post, Rating, SearchRequest, SearchResponse, SortBy, SourceError, TagSuggestion};
use crate::providers::{ErrorKind, Provider, ProviderError, ProviderPage, ProviderQuery};
use crate::tags::{
    extract_meta_tokens, post_is_blocked, resolve_query, safety_excludes, suggest_tags, TagCache,
};
use futures::future::join_all;
use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Hard cap for `limit` (items requested per source).
pub const MAX_LIMIT: u32 = 100;
/// Default items requested per source.
pub const DEFAULT_LIMIT: u32 = 40;

fn lock_read<T>(lock: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    lock.read().unwrap_or_else(|e| e.into_inner())
}

/// Thread-safe search engine. Cheap to clone via `Arc`.
pub struct SearchEngine {
    providers: RwLock<Vec<Arc<dyn Provider>>>,
    disabled: RwLock<HashSet<String>>,
    cache: TagCache,
    extra_blocked: Vec<String>,
    max_limit: u32,
    default_limit: u32,
    default_sources: Vec<String>,
}

impl SearchEngine {
    /// Create an engine from providers and settings.
    pub fn new(providers: Vec<Arc<dyn Provider>>, extra_blocked: Vec<String>, cache_ttl: Duration) -> Self {
        SearchEngine {
            providers: RwLock::new(providers),
            disabled: RwLock::new(HashSet::new()),
            cache: TagCache::new(cache_ttl),
            extra_blocked,
            max_limit: MAX_LIMIT,
            default_limit: DEFAULT_LIMIT,
            default_sources: Vec::new(),
        }
    }

    /// Configure default/max limits and an optional default source restriction
    /// (used when `SearchRequest.sources` is empty).
    pub fn with_limits(mut self, default_limit: u32, max_limit: u32, default_sources: Vec<String>) -> Self {
        self.max_limit = max_limit.clamp(1, MAX_LIMIT);
        self.default_limit = default_limit.clamp(1, self.max_limit);
        self.default_sources = default_sources;
        self
    }

    /// Current provider list (cloned handles, ordered).
    pub fn providers(&self) -> Vec<Arc<dyn Provider>> {
        lock_read(&self.providers).clone()
    }

    /// Look up one provider by id (case-insensitive).
    pub fn provider(&self, id: &str) -> Option<Arc<dyn Provider>> {
        lock_read(&self.providers)
            .iter()
            .find(|p| p.id().eq_ignore_ascii_case(id))
            .cloned()
    }

    /// Replace providers (after a configuration change) and drop cached tag lookups.
    pub fn set_providers(&self, providers: Vec<Arc<dyn Provider>>) {
        *self.providers.write().unwrap_or_else(|e| e.into_inner()) = providers;
        self.cache.clear();
    }

    /// Replace the set of source ids disabled in the configuration.
    pub fn set_disabled(&self, ids: Vec<String>) {
        *self.disabled.write().unwrap_or_else(|e| e.into_inner()) =
            ids.into_iter().map(|s| s.to_ascii_lowercase()).collect();
    }

    /// Extra user-configured blocked tags/segments.
    pub fn extra_blocked(&self) -> &[String] {
        &self.extra_blocked
    }

    /// Clear the in-memory tag cache.
    pub fn clear_cache(&self) {
        self.cache.clear();
    }

    /// Maximum accepted `limit` value.
    pub fn max_limit(&self) -> u32 {
        self.max_limit
    }

    /// Translate a raw query without searching (used by `/api/tags/resolve`).
    pub async fn resolve(&self, raw: &str, smart: bool) -> crate::model::ResolvedQueryView {
        let (view, _, _) = self.resolve_internal(raw, smart).await;
        view
    }

    async fn resolve_internal(&self, raw: &str, smart: bool) -> (crate::model::ResolvedQueryView, Vec<Rating>, Vec<Rating>) {
        let raw_trimmed = raw.trim();
        if raw_trimmed.is_empty() {
            return (crate::model::ResolvedQueryView::default(), Vec::new(), Vec::new());
        }
        let (cleaned, inc, exc, mut meta_notes) = extract_meta_tokens(raw_trimmed);
        let providers = self.providers();
        let mut view = resolve_query(&providers, &cleaned, smart, &self.extra_blocked, &self.cache).await;
        view.raw = raw_trimmed.to_string();

        if !inc.is_empty() {
            meta_notes.push(format!(
                "Ocena z zapytania (dozwolone): {}.",
                inc.iter().map(|r| r.as_str()).collect::<Vec<_>>().join(", ")
            ));
        }
        if !exc.is_empty() {
            meta_notes.push(format!(
                "Ocena z zapytania (wykluczone): {}.",
                exc.iter().map(|r| r.as_str()).collect::<Vec<_>>().join(", ")
            ));
        }
        if !meta_notes.is_empty() {
            let existing = std::mem::take(&mut view.notes);
            view.notes = meta_notes;
            view.notes.extend(existing);
        }
        (view, inc, exc)
    }

    /// Aggregate tag autocomplete suggestions from all configured providers.
    pub async fn suggest(&self, q: &str, limit: usize) -> Vec<TagSuggestion> {
        let providers = self.providers();
        suggest_tags(&providers, q, limit, &self.cache).await
    }

    /// Run a full search. `Err` means the request itself is invalid (HTTP 400);
    /// upstream source problems are reported inside the response `errors`.
    pub async fn search(&self, req: &SearchRequest) -> Result<SearchResponse, String> {
        let started = Instant::now();
        let raw = req.q.trim();
        // Empty query = browse mode: show the newest posts from all selected
        // sources (providers are queried with no tags). A non-empty query
        // that resolves to zero tags (e.g. blocked-only) still returns empty.
        let browse_all = raw.is_empty();
        let page = req.page.max(1);
        let limit = req.limit.clamp(1, self.max_limit.max(1));

        // ---- 1. Resolve query text + rating meta tokens ---------------------
        let (mut view, inc_ratings, exc_ratings) = self.resolve_internal(raw, req.smart).await;

        // Effective allowed ratings: explicit request > rating: meta > all three.
        let mut allowed: Vec<Rating> = if !req.ratings.is_empty() {
            req.ratings.clone()
        } else if !inc_ratings.is_empty() {
            inc_ratings.clone()
        } else {
            vec![Rating::Safe, Rating::Questionable, Rating::Explicit]
        };
        allowed.retain(|r| !matches!(r, Rating::Unknown) && !exc_ratings.contains(r));
        allowed.sort_by_key(|r| *r as u8);
        allowed.dedup();

        let started_ms = started.elapsed().as_millis() as u64;
        let empty_response = |view: crate::model::ResolvedQueryView| SearchResponse {
            query: view,
            items: Vec::new(),
            errors: Vec::new(),
            page,
            limit,
            has_more: false,
            took_ms: started.elapsed().as_millis() as u64,
            counts: BTreeMap::new(),
        };

        if allowed.is_empty() {
            view.notes
                .push("Filtr oceny wyklucza wszystkie dopuszczalne oceny — brak wyników.".to_string());
            let mut resp = empty_response(view);
            resp.took_ms = started_ms;
            return Ok(resp);
        }
        if view.tags.is_empty() && !browse_all {
            view.notes.push(
                "Zapytanie nie zawiera żadnych tagów do wyszukania — brak wyników.".to_string(),
            );
            let mut resp = empty_response(view);
            resp.took_ms = started_ms;
            return Ok(resp);
        }
        if browse_all {
            view.notes.push(
                "Puste zapytanie — pokazano najnowsze posty ze wszystkich źródeł (bez tagów)."
                    .to_string(),
            );
        }

        // ---- 2. Select providers --------------------------------------------
        let providers_all = self.providers();
        let selected: Vec<Arc<dyn Provider>> = if req.sources.is_empty() {
            let disabled = lock_read(&self.disabled).clone();
            providers_all
                .iter()
                .filter(|p| {
                    let id = p.id();
                    if !p.configured() || disabled.contains(&id.to_ascii_lowercase()) {
                        return false;
                    }
                    self.default_sources.is_empty()
                        || self.default_sources.iter().any(|s| s.eq_ignore_ascii_case(id))
                })
                .cloned()
                .collect()
        } else {
            let mut wanted: Vec<String> = Vec::new();
            for s in &req.sources {
                let t = s.trim().to_ascii_lowercase();
                if !t.is_empty() && !wanted.contains(&t) {
                    wanted.push(t);
                }
            }
            let known: Vec<&'static str> = providers_all.iter().map(|p| p.id()).collect();
            let unknown: Vec<String> = wanted
                .iter()
                .filter(|w| !known.iter().any(|k| k.eq_ignore_ascii_case(w)))
                .cloned()
                .collect();
            if !unknown.is_empty() {
                return Err(format!(
                    "Nieznane źródła: {}. Dostępne źródła: {}.",
                    unknown.join(", "),
                    known.join(", ")
                ));
            }
            providers_all
                .iter()
                .filter(|p| wanted.iter().any(|w| w.eq_ignore_ascii_case(p.id())))
                .cloned()
                .collect()
        };

        if selected.is_empty() {
            view.notes.push(
                "Brak dostępnych źródeł — skonfiguruj klucz API w Ustawieniach lub włącz źródło."
                    .to_string(),
            );
            let mut resp = empty_response(view);
            resp.took_ms = started_ms;
            return Ok(resp);
        }

        // ---- 3. Fan out to providers concurrently ---------------------------
        let safety = safety_excludes(&self.extra_blocked);
        for p in &selected {
            let mut per: Vec<String> = view.tags.clone();
            for e in &view.exclude_tags {
                if !view.tags.iter().any(|t| t.eq_ignore_ascii_case(e)) {
                    per.push(format!("-{e}"));
                }
            }
            view.per_source.insert(p.id().to_string(), per);
        }

        let futs: Vec<_> = selected
            .iter()
            .map(|p| {
                let p = Arc::clone(p);
                let q = ProviderQuery {
                    tags: view.tags.clone(),
                    exclude_tags: view.exclude_tags.clone(),
                    safety_excludes: safety.clone(),
                    limit,
                    page,
                };
                async move {
                    let id = p.id().to_string();
                    let res = run_provider_search(&p, q).await;
                    (id, res)
                }
            })
            .collect();
        let results = join_all(futs).await;

        // ---- 4. Filter + collect --------------------------------------------
        let mut errors: Vec<SourceError> = Vec::new();
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        let mut lists: Vec<Vec<Post>> = Vec::new();
        let mut list_sources: Vec<String> = Vec::new();
        let mut any_more = false;

        for (id, res) in results {
            match res {
                Ok(page_res) => {
                    any_more |= page_res.has_more;
                    let mut seen: HashSet<String> = HashSet::new();
                    let filtered: Vec<Post> = page_res
                        .posts
                        .into_iter()
                        .filter(|p| self.post_passes(p, &allowed, req, &view.exclude_tags))
                        .filter(|p| seen.insert(p.uid.clone()))
                        .collect();
                    lists.push(filtered);
                    list_sources.push(id);
                }
                Err(e) => {
                    counts.insert(id.clone(), 0);
                    errors.push(SourceError {
                        source: id,
                        kind: e.kind.as_str().to_string(),
                        message: e.message,
                    });
                }
            }
        }

        // ---- 4b. Cross-source MD5 dedupe (A22): same file on several boorus
        // keeps only the best copy (resolution, then size, then score).
        {
            use std::collections::HashMap;
            let mut best: HashMap<String, (usize, usize, u64, u64, i64)> = HashMap::new();
            for (li, list) in lists.iter().enumerate() {
                for (pi, post) in list.iter().enumerate() {
                    let Some(md5) = post.md5.as_deref().filter(|m| !m.is_empty()) else { continue };
                    let cand = (post.width as u64 * post.height as u64, post.file_size.unwrap_or(0), post.score.unwrap_or(i64::MIN));
                    match best.get(md5) {
                        Some(&(_, _, a, sz, sc)) if (a, sz, sc) >= cand => {}
                        _ => { best.insert(md5.to_string(), (li, pi, cand.0, cand.1, cand.2)); }
                    }
                }
            }
            if !best.is_empty() {
                let winners: std::collections::HashSet<(usize, usize)> = best.values().map(|(li, pi, _, _, _)| (*li, *pi)).collect();
                for (li, list) in lists.iter_mut().enumerate() {
                    let mut idx = 0usize;
                    list.retain(|post| {
                        let keep = match post.md5.as_deref().filter(|m| !m.is_empty()) {
                            Some(_) => winners.contains(&(li, idx)),
                            None => true,
                        };
                        idx += 1;
                        keep
                    });
                }
            }
        }
        for (id, list) in list_sources.iter().zip(lists.iter()) {
            counts.insert(id.clone(), list.len());
        }
        for e in &errors {
            counts.entry(e.source.clone()).or_insert(0);
        }

        // ---- 5. Merge + sort --------------------------------------------------
        let items: Vec<Post> = match req.sort {
            SortBy::Relevance => interleave(lists),
            SortBy::Newest => {
                let mut all: Vec<Post> = lists.into_iter().flatten().collect();
                all.sort_by(|a, b| {
                    created_ms(b)
                        .cmp(&created_ms(a))
                        .then_with(|| b.score.cmp(&a.score))
                        .then_with(|| a.uid.cmp(&b.uid))
                });
                all
            }
            SortBy::Score => {
                let mut all: Vec<Post> = lists.into_iter().flatten().collect();
                all.sort_by(|a, b| {
                    b.score
                        .unwrap_or(i64::MIN)
                        .cmp(&a.score.unwrap_or(i64::MIN))
                        .then_with(|| b.favorites_count.cmp(&a.favorites_count))
                        .then_with(|| a.uid.cmp(&b.uid))
                });
                all
            }
            SortBy::Random => {
                let mut all: Vec<Post> = lists.into_iter().flatten().collect();
                let seed = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_nanos() as u64)
                    .unwrap_or(0x9E37_79B9_7F4A_7C15)
                    ^ fnv1a(view.resolved.as_bytes())
                    ^ ((page as u64) << 32);
                shuffle_posts(&mut all, seed);
                all
            }
        };

        // Zero-results fallback: loosen the last tags (max 2 rounds) instead
        // of showing an empty gallery for an over-specific tag combination.
        if items.is_empty() && !browse_all && req.fallback_depth < 2 && view.tags.len() > 2 {
            let reduced: Vec<String> = view.tags[..view.tags.len() - 1].to_vec();
            let dropped: Vec<String> = view.tags[reduced.len()..].to_vec();
            let mut req2 = req.clone();
            req2.q = reduced.join(" ");
            req2.smart = false;
            req2.fallback_depth += 1;
            if let Ok(mut resp2) = Box::pin(self.search(&req2)).await {
                if !resp2.items.is_empty() {
                    resp2.query.notes.insert(
                        0,
                        format!(
                            "Brak wyników dla pełnego zestawu tagów — poluzowano: {}.",
                            dropped.join(" ")
                        ),
                    );
                    return Ok(resp2);
                }
            }
        }

        let took_ms = started.elapsed().as_millis() as u64;
        Ok(SearchResponse {
            query: view,
            items,
            errors,
            page,
            limit,
            has_more: any_more,
            took_ms,
            counts,
        })
    }

    fn post_passes(&self, p: &Post, allowed: &[Rating], req: &SearchRequest, excludes: &[String]) -> bool {
        if p.rating == Rating::Unknown || !allowed.contains(&p.rating) {
            return false;
        }
        // Date bounds apply only to ISO-like timestamps (YYYY-…); legacy
        // sources with free-form dates (e.g. "Sat Dec 26 …") pass through.
        if req.created_after.is_some() || req.created_before.is_some() {
            if let Some(created) = p.created_at.as_deref() {
                let iso_like = created.len() >= 10
                    && created.as_bytes()[4] == b'-'
                    && created[..4].chars().all(|c| c.is_ascii_digit());
                if iso_like {
                    if let Some(after) = &req.created_after {
                        if created < after.as_str() {
                            return false;
                        }
                    }
                    if let Some(before) = &req.created_before {
                        if created >= before.as_str() {
                            return false;
                        }
                    }
                }
            }
        }
        match req.ai_filter {
            crate::model::AiFilter::NoAi => {
                if crate::model::is_ai_generated(p) {
                    return false;
                }
            }
            crate::model::AiFilter::OnlyAi => {
                if !crate::model::is_ai_generated(p) {
                    return false;
                }
            }
            crate::model::AiFilter::All => {}
        }
        if !req.media.allows(p.media_type) {
            return false;
        }
        if post_is_blocked(p, &self.extra_blocked) {
            return false;
        }
        if let Some(v) = req.min_width {
            if p.width < v {
                return false;
            }
        }
        if let Some(v) = req.max_width {
            if p.width > v {
                return false;
            }
        }
        if let Some(v) = req.min_height {
            if p.height < v {
                return false;
            }
        }
        if let Some(v) = req.max_height {
            if p.height > v {
                return false;
            }
        }
        if let Some(v) = req.min_score {
            if p.score.unwrap_or(0) < v {
                return false;
            }
        }
        if let Some(d) = p.duration_ms {
            if let Some(v) = req.min_duration_ms {
                if d < v {
                    return false;
                }
            }
            if let Some(v) = req.max_duration_ms {
                if d > v {
                    return false;
                }
            }
        }
        for ex in excludes {
            if !ex.contains(':') && p.has_tag(ex) {
                return false;
            }
        }
        true
    }
}

// ---------------------------------------------------------------------------
// Provider dispatch helpers
// ---------------------------------------------------------------------------

fn is_tag_limit_error(msg: &str) -> bool {
    let m = msg.to_ascii_lowercase();
    m.contains("more than 2 tags")
        || m.contains("taglimiterror")
        || m.contains("tag limit")
        || m.contains("2 tag")
}

fn reduce_tags(q: &ProviderQuery) -> ProviderQuery {
    let mut positives: Vec<String> = Vec::new();
    let mut metas: Vec<String> = Vec::new();
    for t in &q.tags {
        if t.contains(':') {
            metas.push(t.clone());
        } else if positives.len() < 2 {
            positives.push(t.clone());
        }
    }
    let mut tags = positives;
    tags.extend(metas);
    ProviderQuery {
        tags,
        exclude_tags: Vec::new(),
        safety_excludes: Vec::new(),
        limit: q.limit,
        page: q.page,
    }
}

/// Run one provider search; for Danbooru retry once with at most two regular
/// positive tags when the upstream tag limit error appears.
async fn run_provider_search(p: &Arc<dyn Provider>, q: ProviderQuery) -> Result<ProviderPage, ProviderError> {
    let first = p.as_ref().search(&q).await;
    if p.id() != "danbooru" {
        return first;
    }
    match first {
        Err(e) if e.kind == ErrorKind::Query && is_tag_limit_error(&e.message) => {
            let reduced = reduce_tags(&q);
            if reduced.tags != q.tags || !q.exclude_tags.is_empty() {
                p.as_ref().search(&reduced).await
            } else {
                Err(e)
            }
        }
        other => other,
    }
}

// ---------------------------------------------------------------------------
// Ordering helpers
// ---------------------------------------------------------------------------

/// Round-robin interleave lists (keeps each source's own ordering).
fn interleave(lists: Vec<Vec<Post>>) -> Vec<Post> {
    let total: usize = lists.iter().map(|l| l.len()).sum();
    let mut out: Vec<Post> = Vec::with_capacity(total);
    let mut cursors = vec![0usize; lists.len()];
    loop {
        let mut progressed = false;
        for (li, list) in lists.iter().enumerate() {
            if let Some(p) = list.get(cursors[li]) {
                out.push(p.clone());
                cursors[li] += 1;
                progressed = true;
            }
        }
        if !progressed {
            break;
        }
    }
    out
}

fn created_ms(p: &Post) -> Option<i64> {
    p.created_at
        .as_deref()
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s.trim()).ok())
        .map(|d| d.timestamp_millis())
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn shuffle_posts(items: &mut [Post], seed: u64) {
    let mut state = seed | 1;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    for i in (1..items.len()).rev() {
        let j = (next() % (i as u64 + 1)) as usize;
        items.swap(i, j);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{make_uid, MediaFilter, MediaType, Tag};

    fn post(source: &str, id: &str, rating: Rating, media: MediaType, w: u32, h: u32, tags: &[&str]) -> Post {
        Post {
            uid: make_uid(source, id),
            source: source.to_string(),
            source_label: source.to_string(),
            id: id.to_string(),
            post_url: format!("https://example.test/{id}"),
            file_url: format!("https://example.test/{id}.jpg"),
            preview_url: format!("https://example.test/{id}_p.jpg"),
            sample_url: None,
            media_type: media,
            file_ext: "jpg".into(),
            width: w,
            height: h,
            duration_ms: None,
            file_size: None,
            rating,
            score: Some(1),
            favorites_count: None,
            tags: tags.iter().map(|t| Tag::general(*t)).collect(),
            created_at: None,
            source_url: None,
            md5: None,
        }
    }

    fn engine() -> SearchEngine {
        SearchEngine::new(Vec::new(), Vec::new(), Duration::from_secs(60))
    }

    #[test]
    fn filters_by_rating_media_bounds_and_excludes() {
        let e = engine();
        let req = SearchRequest {
            ratings: vec![Rating::Safe],
            media: MediaFilter::Image,
            min_width: Some(1000),
            max_height: Some(4000),
            min_score: Some(5),
            ..Default::default()
        };
        let allowed = vec![Rating::Safe];
        let ok = {
            let mut p = post("e621", "1", Rating::Safe, MediaType::Image, 2000, 3000, &["red_hair"]);
            p.score = Some(10);
            p
        };
        assert!(e.post_passes(&ok, &allowed, &req, &[]));

        let mut bad_rating = ok.clone();
        bad_rating.rating = Rating::Explicit;
        assert!(!e.post_passes(&bad_rating, &allowed, &req, &[]));

        let unknown_rating = {
            let mut p = ok.clone();
            p.rating = Rating::Unknown;
            p
        };
        assert!(!e.post_passes(&unknown_rating, &allowed, &req, &[]));

        let mut video = ok.clone();
        video.media_type = MediaType::Video;
        assert!(!e.post_passes(&video, &allowed, &req, &[]));

        let mut small = ok.clone();
        small.width = 500;
        assert!(!e.post_passes(&small, &allowed, &req, &[]));

        let mut too_tall = ok.clone();
        too_tall.height = 5000;
        assert!(!e.post_passes(&too_tall, &allowed, &req, &[]));

        let mut low_score = ok.clone();
        low_score.score = Some(1);
        assert!(!e.post_passes(&low_score, &allowed, &req, &[]));

        // exclusion filter
        assert!(!e.post_passes(&ok, &allowed, &req, &["red_hair".to_string()]));
        // meta exclusions don't match plain tags
        assert!(e.post_passes(&ok, &allowed, &req, &["rating:explicit".to_string()]));
    }

    #[test]
    fn filters_blocked_tags_even_if_provider_returned_them() {
        let e = engine();
        let req = SearchRequest::default();
        let allowed = vec![Rating::Safe, Rating::Questionable, Rating::Explicit];
        let p = post("e621", "1", Rating::Safe, MediaType::Image, 100, 100, &["1girl", "loli"]);
        assert!(!e.post_passes(&p, &allowed, &req, &[]));
    }

    #[test]
    fn duration_bounds_apply_only_when_known() {
        let e = engine();
        let req = SearchRequest {
            min_duration_ms: Some(5000),
            max_duration_ms: Some(10000),
            ..Default::default()
        };
        let allowed = vec![Rating::Safe];
        let mut p = post("e621", "1", Rating::Safe, MediaType::Video, 100, 100, &[]);
        p.duration_ms = Some(7000);
        assert!(e.post_passes(&p, &allowed, &req, &[]));
        p.duration_ms = Some(2000);
        assert!(!e.post_passes(&p, &allowed, &req, &[]));
        p.duration_ms = Some(12000);
        assert!(!e.post_passes(&p, &allowed, &req, &[]));
        p.duration_ms = None;
        assert!(e.post_passes(&p, &allowed, &req, &[]));
    }

    #[test]
    fn interleave_round_robin() {
        let a = vec![
            post("e621", "1", Rating::Safe, MediaType::Image, 1, 1, &[]),
            post("e621", "2", Rating::Safe, MediaType::Image, 1, 1, &[]),
            post("e621", "3", Rating::Safe, MediaType::Image, 1, 1, &[]),
        ];
        let b = vec![
            post("danbooru", "10", Rating::Safe, MediaType::Image, 1, 1, &[]),
            post("danbooru", "11", Rating::Safe, MediaType::Image, 1, 1, &[]),
        ];
        let out = interleave(vec![a, b]);
        let uids: Vec<&str> = out.iter().map(|p| p.uid.as_str()).collect();
        assert_eq!(
            uids,
            vec!["e621:1", "danbooru:10", "e621:2", "danbooru:11", "e621:3"]
        );
    }

    #[test]
    fn reduce_tags_keeps_two_positives_and_meta() {
        let q = ProviderQuery {
            tags: vec![
                "red_hair".into(),
                "1girl".into(),
                "blue_eyes".into(),
                "rating:general".into(),
            ],
            exclude_tags: vec!["3d".into()],
            safety_excludes: vec!["loli".into()],
            limit: 40,
            page: 2,
        };
        let r = reduce_tags(&q);
        assert_eq!(r.tags, vec!["red_hair", "1girl", "rating:general"]);
        assert!(r.exclude_tags.is_empty());
        assert!(r.safety_excludes.is_empty());
        assert_eq!(r.limit, 40);
        assert_eq!(r.page, 2);
    }

    #[test]
    fn tag_limit_error_detection() {
        assert!(is_tag_limit_error(
            "You cannot search for more than 2 tags at a time. (Danbooru bez logowania pozwala na maks. 2 tagi w zapytaniu — dodaj klucz API w Ustawieniach lub uprość zapytanie.)"
        ));
        assert!(!is_tag_limit_error("HTTP 500"));
    }

    #[test]
    fn shuffle_is_a_permutation() {
        let mut items: Vec<Post> = (0..50)
            .map(|i| post("e621", &i.to_string(), Rating::Safe, MediaType::Image, 1, 1, &[]))
            .collect();
        let before: HashSet<String> = items.iter().map(|p| p.uid.clone()).collect();
        shuffle_posts(&mut items, 12345);
        let after: HashSet<String> = items.iter().map(|p| p.uid.clone()).collect();
        assert_eq!(before, after);
        assert_eq!(items.len(), 50);
    }

    #[test]
    fn created_range_applies_only_to_iso_dates() {
        let e = engine();
        let allowed = [Rating::Safe];
        let req = SearchRequest {
            created_after: Some("2020-01-01".to_string()),
            created_before: Some("2030-01-01".to_string()),
            ..Default::default()
        };

        let mut recent = post("danbooru", "1", Rating::Safe, MediaType::Image, 1, 1, &[]);
        recent.created_at = Some("2024-05-01T12:00:00Z".to_string());
        assert!(e.post_passes(&recent, &allowed, &req, &[]));

        let mut old = post("danbooru", "2", Rating::Safe, MediaType::Image, 1, 1, &[]);
        old.created_at = Some("2010-05-01T12:00:00Z".to_string());
        assert!(!e.post_passes(&old, &allowed, &req, &[]));

        // Legacy free-form date (Safebooru/R34 style): filter does not drop it.
        let mut legacy = post("safebooru", "3", Rating::Safe, MediaType::Image, 1, 1, &[]);
        legacy.created_at = Some("Sat Dec 26 13:00:52 2025".to_string());
        assert!(e.post_passes(&legacy, &allowed, &req, &[]));
    }

    struct FakeProvider;

    #[async_trait::async_trait]
    impl Provider for FakeProvider {
        fn id(&self) -> &'static str { "fake" }
        fn label(&self) -> &'static str { "Fake" }
        fn homepage(&self) -> &'static str { "https://example.test" }
        async fn search(&self, q: &ProviderQuery) -> Result<ProviderPage, ProviderError> {
            let ok = q.tags.iter().all(|t| t == "aa" || t == "bb");
            Ok(ProviderPage {
                has_more: false,
                posts: if ok {
                    vec![post("fake", "1", Rating::Safe, MediaType::Image, 1, 1, &[])]
                } else {
                    Vec::new()
                },
            })
        }
    }

    #[tokio::test]
    async fn zero_results_fallback_loosens_last_tag() {
        let e = SearchEngine::new(
            vec![Arc::new(FakeProvider)],
            Vec::new(),
            Duration::from_secs(60),
        );
        let req = SearchRequest {
            q: "aa bb cc".to_string(),
            smart: false,
            ..Default::default()
        };
        let resp = e.search(&req).await.unwrap();
        assert_eq!(resp.items.len(), 1);
        assert!(resp.query.tags == ["aa", "bb"]);
        assert!(resp.query.notes.iter().any(|n| n.contains("poluzowano")));
    }

    #[tokio::test]
    async fn empty_query_browses_all_sources() {
        // Empty query is accepted (browse mode); with no providers configured
        // the response is empty but carries both notes and is not an error.
        let e = engine();
        let resp = e
            .search(&SearchRequest::default())
            .await
            .expect("empty query = browse all, not an error");
        assert!(resp.items.is_empty());
        assert!(resp
            .query
            .notes
            .iter()
            .any(|n| n.contains("Puste zapytanie")));
    }

    #[test]
    fn ai_filter_matches_generated_tags() {
        use crate::model::{is_ai_generated, AiFilter};
        let ai = post("danbooru", "1", Rating::Safe, MediaType::Image, 1, 1, &["1girl", "ai_generated"]);
        let mj = post("e621", "2", Rating::Safe, MediaType::Image, 1, 1, &["midjourney"]);
        let human = post("e621", "3", Rating::Safe, MediaType::Image, 1, 1, &["1girl", "red_hair"]);
        assert!(is_ai_generated(&ai) && is_ai_generated(&mj));
        assert!(!is_ai_generated(&human));

        let e = engine();
        let allowed = [Rating::Safe];
        let mut req = SearchRequest::default();
        assert!(e.post_passes(&ai, &allowed, &req, &[]));
        req.ai_filter = AiFilter::NoAi;
        assert!(!e.post_passes(&ai, &allowed, &req, &[]));
        assert!(e.post_passes(&human, &allowed, &req, &[]));
        req.ai_filter = AiFilter::OnlyAi;
        assert!(e.post_passes(&ai, &allowed, &req, &[]));
        assert!(!e.post_passes(&human, &allowed, &req, &[]));
    }

    #[tokio::test]
    async fn query_without_tags_returns_empty_response() {
        let e = engine();
        let req = SearchRequest {
            q: "loli".into(),
            smart: false,
            ..Default::default()
        };
        let resp = e.search(&req).await.unwrap();
        assert!(resp.items.is_empty());
        assert!(resp.query.tags.is_empty());
        assert!(resp.query.notes.iter().any(|n| n.contains("zablokowany")));
    }

    #[tokio::test]
    async fn unknown_source_is_rejected() {
        let e = engine();
        let req = SearchRequest {
            q: "1girl".into(),
            sources: vec!["nope".into()],
            ..Default::default()
        };
        let err = e.search(&req).await.unwrap_err();
        assert!(err.contains("Nieznane"));
    }
}
