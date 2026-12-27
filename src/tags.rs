//! Query translation (Polish/English free text → canonical booru tags),
//! tag autocomplete aggregation and the hard safety filter.
//!
//! Translation pipeline for `resolve_query`:
//! 1. Lex the raw query into comma-separated groups of tokens (quotes keep
//!    phrases together, a leading `-` marks exclusions).
//! 2. Greedy longest-match the tokens against the curated dictionaries in
//!    [`crate::tag_data`] (diacritics-insensitive, so `wlosy` == `włosy`).
//! 3. For dictionary values with several alternatives, ask the providers'
//!    tag databases which one really exists.
//! 4. For unknown plain words, ask the providers for an exact tag or an active
//!    alias (`redhead` → `red_hair`); ASCII words of unknown meaning are passed
//!    through as tags (so rare source-specific tags keep working), natural
//!    language words that cannot be translated are dropped with a note.
//! 5. Anything that looks like a booru tag already (`red_hair`, `score:>10`,
//!    `1girl`, `foo*`) is passed through untouched.

use crate::model::{
    normalize_tag, Post, Rating, ResolvedQueryView, Tag, TagCandidate, TagKind, TagResolution,
    TagSuggestion,
};
use crate::providers::{Provider, SAFETY_UPSTREAM_TAGS};
use crate::tag_data;
use futures::future::join_all;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

// ---------------------------------------------------------------------------
// Safety filter
// ---------------------------------------------------------------------------

/// Extra safety exclusions (without `-`) sent upstream when a provider has tag
/// budget to spare. The authoritative filter is [`post_is_blocked`].
pub fn safety_excludes(extra_blocked: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |raw: &str| {
        let t = normalize_tag(raw);
        let t = t.trim_start_matches('-').to_string();
        if !t.is_empty() && !out.iter().any(|x| x.eq_ignore_ascii_case(&t)) {
            out.push(t);
        }
    };
    for t in SAFETY_UPSTREAM_TAGS {
        push(t);
    }
    for t in tag_data::BLOCKED_TAGS {
        push(t);
    }
    for (t, _) in tag_data::BLOCKED_PHRASES {
        push(t);
    }
    for t in extra_blocked {
        push(t);
    }
    out
}

/// Returns `true` when a single tag is on the hard blocklist (minor-related
/// content, plus user-configured extra tags/segments).
pub fn is_blocked_tag(tag: &str, extra_blocked: &[String]) -> bool {
    let norm = normalize_tag(tag);
    let t = norm.trim_start_matches('-');
    if t.is_empty() {
        return false;
    }
    if tag_data::BLOCKED_TAGS.contains(&t) {
        return true;
    }
    if tag_data::BLOCKED_PHRASES.iter().any(|(p, _)| *p == t) {
        return true;
    }
    let segments: Vec<&str> = t.split('_').filter(|s| !s.is_empty()).collect();
    if segments.iter().any(|seg| tag_data::BLOCKED_SEGMENTS.contains(seg)) {
        return true;
    }
    for raw_extra in extra_blocked {
        let e = normalize_tag(raw_extra);
        let e = e.trim_start_matches('-');
        if e.is_empty() {
            continue;
        }
        if e == t || segments.contains(&e) {
            return true;
        }
    }
    false
}

/// True when any tag of the post is blocked.
pub fn post_is_blocked(post: &Post, extra_blocked: &[String]) -> bool {
    post.tags.iter().any(|t| is_blocked_tag(&t.name, extra_blocked))
}

/// Remove every post that carries a blocked tag.
pub fn filter_blocked_posts(posts: Vec<Post>, extra_blocked: &[String]) -> Vec<Post> {
    posts
        .into_iter()
        .filter(|p| !post_is_blocked(p, extra_blocked))
        .collect()
}

// ---------------------------------------------------------------------------
// Diacritics folding & alias tables
// ---------------------------------------------------------------------------

/// Fold common diacritics to their ASCII base (Polish + a few Latin ones).
pub fn fold_diacritics(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.to_lowercase().chars() {
        match ch {
            'ą' => out.push('a'),
            'ć' => out.push('c'),
            'ę' => out.push('e'),
            'ł' => out.push('l'),
            'ń' => out.push('n'),
            'ó' => out.push('o'),
            'ś' => out.push('s'),
            'ź' | 'ż' => out.push('z'),
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => out.push('a'),
            'é' | 'è' | 'ê' | 'ë' => out.push('e'),
            'í' | 'ì' | 'î' | 'ï' => out.push('i'),
            'ò' | 'ô' | 'ö' | 'õ' | 'ø' => out.push('o'),
            'ú' | 'ù' | 'û' | 'ü' => out.push('u'),
            'ç' => out.push('c'),
            'ñ' => out.push('n'),
            _ => out.extend(ch.to_lowercase()),
        }
    }
    out
}

fn collapse_spaces(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Normalised dictionary lookup key: lowercase, diacritics folded, single spaces.
fn fold_key(s: &str) -> String {
    collapse_spaces(&fold_diacritics(s))
}

/// Function words (folded, diacritic-free) dropped from queries instead of
/// passing through as (meaningless) tags, e.g. Polish "z dildem w dupie".
const STOPWORDS: &[&str] = &[
    "z", "ze", "w", "na", "i", "do", "od", "po", "za", "przy", "nad", "pod", "przed", "miedzy",
    "sie", "nie", "jest", "to", "oraz", "lub", "albo", "the", "a", "an", "in", "on", "at", "of",
    "with", "by", "to", "and", "or", "is", "are",
];

struct AliasTables {
    map: HashMap<String, Vec<String>>,
    max_words: usize,
}

fn parse_value(raw: &str) -> Vec<String> {
    raw.split_whitespace()
        .map(|t| t.trim().to_lowercase())
        .filter(|t| !t.is_empty())
        .collect()
}

fn alias_tables() -> &'static AliasTables {
    static TABLES: OnceLock<AliasTables> = OnceLock::new();
    TABLES.get_or_init(|| {
        let mut map: HashMap<String, Vec<String>> = HashMap::new();
        for (key, value) in tag_data::POLISH_ALIASES
            .iter()
            .chain(tag_data::ENGLISH_ALIASES.iter())
            .chain(tag_data::CURATED_PL2_ALIASES.iter())
            .chain(tag_data::GENERATED_ALIASES.iter())
        {
            let folded = fold_key(key);
            if folded.is_empty() {
                continue;
            }
            let cands = parse_value(value);
            if cands.is_empty() {
                continue;
            }
            map.entry(folded).or_insert(cands);
        }
        let max_words = map
            .keys()
            .map(|k| k.split(' ').count())
            .max()
            .unwrap_or(1)
            .clamp(1, 6);
        AliasTables { map, max_words }
    })
}

fn alias_lookup(folded_key: &str) -> Option<&'static [String]> {
    alias_tables().map.get(folded_key).map(|v| v.as_slice())
}

// ---------------------------------------------------------------------------
// Caches
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct LookupResult {
    candidates: Vec<TagCandidate>,
    /// Canonical name when an exact tag exists.
    exact: Option<String>,
    /// Canonical name when an active alias maps the word to another tag.
    alias: Option<String>,
}

#[derive(Debug, Clone)]
struct CacheEntry<T> {
    at: Instant,
    value: T,
}

/// In-memory TTL cache for tag lookups and autocomplete suggestions.
pub struct TagCache {
    ttl: Duration,
    lookups: Mutex<HashMap<String, CacheEntry<LookupResult>>>,
    exact: Mutex<HashMap<String, CacheEntry<Option<TagCandidate>>>>,
    suggestions: Mutex<HashMap<String, CacheEntry<Vec<TagSuggestion>>>>,
}

impl Default for TagCache {
    fn default() -> Self {
        TagCache::new(Duration::from_secs(600))
    }
}

impl TagCache {
    pub fn new(ttl: Duration) -> Self {
        TagCache {
            ttl,
            lookups: Mutex::new(HashMap::new()),
            exact: Mutex::new(HashMap::new()),
            suggestions: Mutex::new(HashMap::new()),
        }
    }

    pub fn clear(&self) {
        if let Ok(mut m) = self.lookups.lock() {
            m.clear();
        }
        if let Ok(mut m) = self.exact.lock() {
            m.clear();
        }
        if let Ok(mut m) = self.suggestions.lock() {
            m.clear();
        }
    }

    fn lookup_get(&self, key: &str) -> Option<LookupResult> {
        let guard = self.lookups.lock().ok()?;
        let entry = guard.get(key)?;
        if entry.at.elapsed() <= self.ttl {
            Some(entry.value.clone())
        } else {
            None
        }
    }

    fn lookup_put(&self, key: String, value: LookupResult) {
        if let Ok(mut guard) = self.lookups.lock() {
            if guard.len() > 2048 {
                guard.clear();
            }
            guard.insert(
                key,
                CacheEntry {
                    at: Instant::now(),
                    value,
                },
            );
        }
    }

    fn exact_get(&self, key: &str) -> Option<Option<TagCandidate>> {
        let guard = self.exact.lock().ok()?;
        let entry = guard.get(key)?;
        if entry.at.elapsed() <= self.ttl {
            Some(entry.value.clone())
        } else {
            None
        }
    }

    fn exact_put(&self, key: String, value: Option<TagCandidate>) {
        if let Ok(mut guard) = self.exact.lock() {
            if guard.len() > 4096 {
                guard.clear();
            }
            guard.insert(
                key,
                CacheEntry {
                    at: Instant::now(),
                    value,
                },
            );
        }
    }

    fn suggestions_get(&self, key: &str) -> Option<Vec<TagSuggestion>> {
        let guard = self.suggestions.lock().ok()?;
        let entry = guard.get(key)?;
        if entry.at.elapsed() <= self.ttl {
            Some(entry.value.clone())
        } else {
            None
        }
    }

    fn suggestions_put(&self, key: String, value: Vec<TagSuggestion>) {
        if let Ok(mut guard) = self.suggestions.lock() {
            if guard.len() > 1024 {
                guard.clear();
            }
            guard.insert(
                key,
                CacheEntry {
                    at: Instant::now(),
                    value,
                },
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Provider tag lookups
// ---------------------------------------------------------------------------

fn merge_candidate(map: &mut HashMap<String, TagCandidate>, name: &str, post_count: Option<u64>, kind: Option<TagKind>, source: &str) {
    let name = normalize_tag(name);
    if name.is_empty() || is_blocked_tag(&name, &[]) {
        return;
    }
    let entry = map.entry(name.clone()).or_insert_with(|| TagCandidate {
        name,
        post_count: None,
        kind: None,
        sources: Vec::new(),
    });
    if let Some(c) = post_count {
        entry.post_count = Some(entry.post_count.map_or(c, |old| old.max(c)));
    }
    if entry.kind.is_none() {
        entry.kind = kind;
    }
    if !entry.sources.iter().any(|s| s == source) {
        entry.sources.push(source.to_string());
    }
}

/// Ask all tag-capable providers about `needle` (exact tag, active alias and
/// substring suggestions) concurrently. Never fails; errors are ignored.
async fn lookup_word(
    providers: &[Arc<dyn Provider>],
    cache: &TagCache,
    needle: &str,
    extra_blocked: &[String],
) -> LookupResult {
    let needle = normalize_tag(needle);
    if needle.is_empty() {
        return LookupResult {
            candidates: Vec::new(),
            exact: None,
            alias: None,
        };
    }
    if let Some(hit) = cache.lookup_get(&needle) {
        return hit;
    }

    let usable: Vec<&Arc<dyn Provider>> = providers
        .iter()
        .filter(|p| p.configured())
        .collect();

    let suggest_futs = usable.iter().map(|p| {
        let p = Arc::clone(p);
        let needle = needle.clone();
        async move {
            let id = p.id().to_string();
            // Tag lookups are best-effort: never let one slow source stall the query.
            let res = tokio::time::timeout(Duration::from_millis(4500), p.suggest_tags(&needle, 8))
                .await
                .ok()
                .and_then(|r| r.ok())
                .unwrap_or_default();
            (id, res)
        }
    });
    let alias_futs = usable.iter().map(|p| {
        let p = Arc::clone(p);
        let needle = needle.clone();
        async move {
            let id = p.id().to_string();
            let res = tokio::time::timeout(Duration::from_millis(4500), p.resolve_alias(&needle))
                .await
                .ok()
                .and_then(|r| r.ok())
                .flatten();
            (id, res)
        }
    });

    let (suggest_batches, alias_batches) = tokio::join!(
        join_all(suggest_futs),
        join_all(alias_futs)
    );

    let mut map: HashMap<String, TagCandidate> = HashMap::new();
    let mut alias: Option<String> = None;

    for (id, aliases) in alias_batches {
        if let Some(target) = aliases {
            let t = normalize_tag(&target);
            if !t.is_empty() && !is_blocked_tag(&t, extra_blocked) {
                if alias.is_none() {
                    alias = Some(t.clone());
                }
                merge_candidate(&mut map, &t, None, None, &id);
            }
        }
    }

    for (id, suggestions) in suggest_batches {
        for s in suggestions {
            if is_blocked_tag(&s.name, extra_blocked) {
                continue;
            }
            merge_candidate(&mut map, &s.name, s.post_count, s.kind, &id);
        }
    }

    // Exact tag wins (only if it has posts, or unknown count).
    let exact = map
        .get(&needle)
        .filter(|c| c.post_count.map(|n| n > 0).unwrap_or(true))
        .map(|c| c.name.clone());

    let mut candidates: Vec<TagCandidate> = map.into_values().collect();
    let alias_ref = alias.as_deref();
    let exact_ref = exact.as_deref();
    candidates.sort_by(|a, b| {
        let rank = |c: &TagCandidate| -> u8 {
            if Some(c.name.as_str()) == exact_ref {
                0
            } else if Some(c.name.as_str()) == alias_ref {
                1
            } else if c.name.starts_with(&needle) {
                2
            } else {
                3
            }
        };
        rank(a)
            .cmp(&rank(b))
            .then_with(|| b.post_count.unwrap_or(0).cmp(&a.post_count.unwrap_or(0)))
            .then_with(|| a.name.cmp(&b.name))
    });
    candidates.truncate(10);

    let result = LookupResult {
        candidates,
        exact,
        alias,
    };
    cache.lookup_put(needle, result.clone());
    result
}

/// Check whether a specific canonical tag exists (used to choose between
/// dictionary alternatives). Returns the tag candidate when verified.
async fn tag_exists(
    providers: &[Arc<dyn Provider>],
    cache: &TagCache,
    name: &str,
    extra_blocked: &[String],
) -> Option<TagCandidate> {
    let name = normalize_tag(name);
    if name.is_empty() || is_blocked_tag(&name, extra_blocked) {
        return None;
    }
    if let Some(hit) = cache.exact_get(&name) {
        return hit;
    }
    let lookup = lookup_word(providers, cache, &name, extra_blocked).await;
    let found = lookup
        .candidates
        .iter()
        .find(|c| c.name == name && c.post_count.map(|n| n > 0).unwrap_or(true))
        .cloned();
    cache.exact_put(name, found.clone());
    found
}

/// Aggregate tag autocomplete suggestions from all configured providers.
pub async fn suggest_tags(
    providers: &[Arc<dyn Provider>],
    prefix: &str,
    limit: usize,
    cache: &TagCache,
) -> Vec<TagSuggestion> {
    let limit = limit.clamp(1, 25);
    let raw = prefix.trim();
    if raw.chars().count() < 2 {
        return Vec::new();
    }
    let needle = normalize_tag(&fold_diacritics(&raw.to_lowercase()));
    if needle.is_empty() {
        return Vec::new();
    }
    let key = format!("{}|{}", needle, limit);
    if let Some(hit) = cache.suggestions_get(&key) {
        return hit;
    }

    let usable: Vec<&Arc<dyn Provider>> = providers.iter().filter(|p| p.configured()).collect();
    let futs = usable.into_iter().map(|p| {
        let p = Arc::clone(p);
        let needle = needle.clone();
        async move {
            let id = p.id().to_string();
            let res = tokio::time::timeout(Duration::from_millis(3500), p.suggest_tags(&needle, limit.max(10)))
                .await
                .ok()
                .and_then(|r| r.ok())
                .unwrap_or_default();
            (id, res)
        }
    });
    let batches = join_all(futs).await;

    let mut merged: HashMap<String, TagSuggestion> = HashMap::new();
    for (id, suggestions) in batches {
        for mut s in suggestions {
            s.name = normalize_tag(&s.name);
            if s.name.is_empty() || is_blocked_tag(&s.name, &[]) {
                continue;
            }
            // Prefer the variant with the highest known post count.
            match merged.get(&s.name) {
                Some(existing)
                    if existing.post_count.unwrap_or(0) >= s.post_count.unwrap_or(0) => {}
                _ => {
                    if s.source.is_none() {
                        s.source = Some(id.clone());
                    }
                    if s.kind.is_none() {
                        s.kind = merged.get(&s.name).and_then(|e| e.kind);
                    }
                    merged.insert(s.name.clone(), s);
                }
            }
        }
    }

    let mut list: Vec<TagSuggestion> = merged.into_values().collect();
    let needle_ref = needle.as_str();
    list.sort_by(|a, b| {
        let a_exact = a.name == needle_ref;
        let b_exact = b.name == needle_ref;
        let a_prefix = a.name.starts_with(needle_ref);
        let b_prefix = b.name.starts_with(needle_ref);
        b_exact
            .cmp(&a_exact)
            .then_with(|| b_prefix.cmp(&a_prefix))
            .then_with(|| b.post_count.unwrap_or(0).cmp(&a.post_count.unwrap_or(0)))
            .then_with(|| a.name.cmp(&b.name))
    });
    list.truncate(limit);
    cache.suggestions_put(key, list.clone());
    list
}

// ---------------------------------------------------------------------------
// Query lexer
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexToken {
    pub word: String,
    pub negated: bool,
    pub quoted: bool,
}

/// Lex a raw query into comma-separated groups of tokens.
///
/// * commas and whitespace outside quotes separate tokens/groups,
/// * `"..."` keeps whitespace and commas inside one token,
/// * a leading `-` outside quotes marks the token as an exclusion.
pub fn lex_groups(raw: &str) -> Vec<Vec<LexToken>> {
    let mut groups: Vec<Vec<LexToken>> = vec![Vec::new()];
    let mut cur = String::new();
    let mut started = false;
    let mut in_quote = false;
    let mut quoted = false;
    let mut negated = false;

    let flush = |groups: &mut Vec<Vec<LexToken>>,
                 cur: &mut String,
                 started: &mut bool,
                 quoted: &mut bool,
                 negated: &mut bool| {
        if *started {
            let word = cur.trim().to_string();
            if !word.is_empty() {
                groups.last_mut().unwrap().push(LexToken {
                    word,
                    negated: *negated,
                    quoted: *quoted,
                });
            }
        }
        cur.clear();
        *started = false;
        *quoted = false;
        *negated = false;
    };

    for ch in raw.chars() {
        if in_quote {
            if ch == '"' {
                in_quote = false;
            } else {
                cur.push(ch);
            }
            continue;
        }
        match ch {
            '"' => {
                in_quote = true;
                started = true;
                quoted = true;
            }
            ',' => {
                flush(&mut groups, &mut cur, &mut started, &mut quoted, &mut negated);
                if !groups.last().map(|g| g.is_empty()).unwrap_or(true) {
                    groups.push(Vec::new());
                }
            }
            c if c.is_whitespace() => {
                flush(&mut groups, &mut cur, &mut started, &mut quoted, &mut negated);
            }
            '-' if !started => {
                // Leading minus negates the token/phrase that follows.
                negated = true;
                started = true;
            }
            _ => {
                started = true;
                cur.push(ch);
            }
        }
    }
    flush(&mut groups, &mut cur, &mut started, &mut quoted, &mut negated);
    groups.retain(|g| !g.is_empty());
    groups
}

fn is_tag_like(word: &str) -> bool {
    word.chars()
        .any(|c| c.is_ascii_digit() || matches!(c, '_' | '~' | '*' | ':' | '(' | ')' | '/' | '\\' | '.' | '\'' | '#'))
}

fn has_non_ascii(word: &str) -> bool {
    !word.is_ascii()
}

fn meta_key(word: &str) -> Option<&str> {
    let (key, _) = word.split_once(':')?;
    Some(key)
}

// ---------------------------------------------------------------------------
// Meta token extraction (rating: / order:)
// ---------------------------------------------------------------------------

/// Extract `rating:` and `order:` meta tokens from a raw query so the search
/// engine can map them onto its own filters. Returns
/// `(cleaned_query, rating_include, rating_exclude, notes)`.
pub fn extract_meta_tokens(raw: &str) -> (String, Vec<Rating>, Vec<Rating>, Vec<String>) {
    let mut kept: Vec<String> = Vec::new();
    let mut include: Vec<Rating> = Vec::new();
    let mut exclude: Vec<Rating> = Vec::new();
    let mut notes: Vec<String> = Vec::new();

    // Split on whitespace honouring double quotes.
    let mut tokens: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut in_quote = false;
    for ch in raw.chars() {
        if ch == '"' {
            in_quote = !in_quote;
            cur.push(ch);
        } else if ch.is_whitespace() && !in_quote {
            if !cur.is_empty() {
                tokens.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }

    for tok in tokens {
        if tok.starts_with('"') {
            kept.push(tok);
            continue;
        }
        let (neg, body) = match tok.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, tok.as_str()),
        };
        let lower = body.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("rating:") {
            for part in rest.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                let rating = Rating::parse(part);
                if rating == Rating::Unknown {
                    notes.push(format!("Nieznana ocena w zapytaniu: {part} (pominięto)"));
                } else if neg {
                    if !exclude.contains(&rating) {
                        exclude.push(rating);
                    }
                } else if !include.contains(&rating) {
                    include.push(rating);
                }
            }
            continue;
        }
        if lower.starts_with("order:") {
            notes.push("Sortowanie z zapytania (order:) pominięto — użyj filtra sortowania.".to_string());
            continue;
        }
        kept.push(tok);
    }

    (kept.join(" "), include, exclude, notes)
}

// ---------------------------------------------------------------------------
// Main resolver
// ---------------------------------------------------------------------------

async fn resolve_dictionary_candidates(
    providers: &[Arc<dyn Provider>],
    cache: &TagCache,
    cands: &[String],
    extra_blocked: &[String],
) -> (String, Vec<TagCandidate>) {
    if cands.is_empty() {
        return (String::new(), Vec::new());
    }
    // Conjunctive candidate ("tag_a+tag_b"): every part applies at once.
    // Space-separated candidates remain alternatives (first verified wins).
    if cands.len() == 1 && cands[0].contains('+') {
        let parts: Vec<String> = cands[0]
            .split('+')
            .map(normalize_tag)
            .filter(|n| !n.is_empty() && !is_blocked_tag(n, extra_blocked))
            .collect();
        if parts.is_empty() {
            return (String::new(), Vec::new());
        }
        let chosen = parts.join(" ");
        let cands_out = parts
            .into_iter()
            .map(|name| TagCandidate { name, post_count: None, kind: None, sources: Vec::new() })
            .collect();
        return (chosen, cands_out);
    }
    if cands.len() == 1 {
        let name = normalize_tag(&cands[0]);
        return (
            name.clone(),
            vec![TagCandidate {
                name,
                post_count: None,
                kind: None,
                sources: Vec::new(),
            }],
        );
    }
    let mut verified: Vec<TagCandidate> = Vec::new();
    for cand in cands {
        if is_blocked_tag(cand, extra_blocked) {
            continue;
        }
        if let Some(hit) = tag_exists(providers, cache, cand, extra_blocked).await {
            let chosen = hit.name.clone();
            verified.insert(0, hit);
            return (chosen, verified);
        }
    }
    // None verified online: fall back to the first non-blocked candidate.
    for cand in cands {
        if !is_blocked_tag(cand, extra_blocked) {
            let name = normalize_tag(cand);
            return (
                name.clone(),
                vec![TagCandidate {
                    name,
                    post_count: None,
                    kind: None,
                    sources: Vec::new(),
                }],
            );
        }
    }
    (String::new(), Vec::new())
}

/// Translate a raw user query into canonical tags. Never fails; unknown or
/// blocked fragments are reported in `notes`.
pub async fn resolve_query(
    providers: &[Arc<dyn Provider>],
    raw: &str,
    smart: bool,
    extra_blocked: &[String],
    cache: &TagCache,
) -> ResolvedQueryView {
    let raw_trimmed = raw.trim();
    let mut view = ResolvedQueryView {
        raw: raw_trimmed.to_string(),
        ..Default::default()
    };
    if raw_trimmed.is_empty() {
        return view;
    }

    let mut included: Vec<String> = Vec::new();
    let mut excluded: Vec<String> = Vec::new();

    let groups = lex_groups(raw_trimmed);

    for group in &groups {
        let mut i = 0usize;
        while i < group.len() {
            let tok = &group[i];
            let word = tok.word.trim();

            // --- rating:/order: meta tokens (dropped here; search.rs handles them earlier)
            if let Some(key) = meta_key(word) {
                let k = key.to_ascii_lowercase();
                if k == "rating" || k == "order" {
                    view.notes.push(format!(
                        "Token meta '{}' pominięto — użyj filtrów wyszukiwania.",
                        word
                    ));
                    i += 1;
                    continue;
                }
            }

            // --- Quoted phrase: dictionary or pass-through tag
            if tok.quoted {
                let folded = fold_key(word);
                let (chosen, cands) = if smart {
                    if let Some(dict_cands) = alias_lookup(&folded) {
                        resolve_dictionary_candidates(providers, cache, dict_cands, extra_blocked).await
                    } else {
                        let name = normalize_tag(word);
                        (
                            name.clone(),
                            vec![TagCandidate {
                                name,
                                post_count: None,
                                kind: None,
                                sources: Vec::new(),
                            }],
                        )
                    }
                } else {
                    let name = normalize_tag(word);
                    (
                        name.clone(),
                        vec![TagCandidate {
                            name,
                            post_count: None,
                            kind: None,
                            sources: Vec::new(),
                        }],
                    )
                };

                if chosen.is_empty() || is_blocked_tag(&chosen, extra_blocked) {
                    if !chosen.is_empty() {
                        view.notes.push(format!(
                            "Pominięto zablokowany tag „{}” (filtr bezpieczeństwa).",
                            chosen
                        ));
                    }
                    i += 1;
                    continue;
                }
                for part in chosen.split_whitespace() {
                    push_resolved(
                        &mut view,
                        &mut included,
                        &mut excluded,
                        word,
                        part.to_string(),
                        cands.clone(),
                        tok.negated,
                    );
                }
                i += 1;
                continue;
            }

            // Stopwords are skipped below, after greedy phrase matching:
            // dictionary phrases may themselves start with a stopword
            // (e.g. "od tyłu", "na stojąco").

            // --- Greedy dictionary phrase matching (longest first)
            if smart {
                let max_len = alias_tables().max_words.min(group.len() - i);
                let first_is_stop = !tok.negated
                    && STOPWORDS.contains(&fold_key(&tok.word).as_str());
                let mut matched: Option<(usize, Vec<String>)> = None;
                for len in (1..=max_len).rev() {
                    // A stopword may only start a multi-word dictionary phrase.
                    if first_is_stop && len < 2 {
                        continue;
                    }
                    let slice = &group[i..i + len];
                    if slice.iter().skip(1).any(|t| t.negated || t.quoted) {
                        continue;
                    }
                    if slice.iter().skip(1).any(|t| meta_key(&t.word).is_some()) {
                        continue;
                    }
                    let key = slice
                        .iter()
                        .map(|t| t.word.as_str())
                        .collect::<Vec<_>>()
                        .join(" ");
                    let folded = fold_key(&key);
                    if let Some(cands) = alias_lookup(&folded) {
                        matched = Some((len, cands.to_vec()));
                        break;
                    }
                }
                if let Some((len, dict_cands)) = matched {
                    let input_text = group[i..i + len]
                        .iter()
                        .map(|t| t.word.as_str())
                        .collect::<Vec<_>>()
                        .join(" ");
                    let (chosen, cands) =
                        resolve_dictionary_candidates(providers, cache, &dict_cands, extra_blocked).await;
                    if !chosen.is_empty() && is_blocked_tag(&chosen, extra_blocked) {
                        view.notes.push(format!(
                            "Pominięto zablokowany tag „{}” (filtr bezpieczeństwa).",
                            chosen
                        ));
                    } else if !chosen.is_empty() {
                        for part in chosen.split_whitespace() {
                            push_resolved(
                                &mut view,
                                &mut included,
                                &mut excluded,
                                &input_text,
                                part.to_string(),
                                cands.clone(),
                                tok.negated,
                            );
                        }
                    }
                    i += len;
                    continue;
                }
            }

            if !tok.negated && STOPWORDS.contains(&fold_key(&tok.word).as_str()) {
                i += 1;
                continue;
            }

            // --- Single token
            let single = word.to_string();
            let folded = fold_key(&single);

            if is_tag_like(&single) {
                // Looks like a booru tag/meta already → pass through.
                let norm = normalize_tag(&single);
                let bare = norm.trim_start_matches('-').to_string();
                if is_blocked_tag(&bare, extra_blocked) {
                    // Excluding a blocked tag is harmless; including it is refused.
                    if !tok.negated {
                        view.notes.push(format!(
                            "Pominięto zablokowany tag „{}” (filtr bezpieczeństwa).",
                            bare
                        ));
                    }
                    i += 1;
                    continue;
                }
                let resolved = if tok.negated { format!("-{bare}") } else { bare.clone() };
                if tok.negated {
                    if !excluded.iter().any(|t| t.eq_ignore_ascii_case(&bare)) {
                        excluded.push(bare);
                    }
                } else if !included.iter().any(|t| t.eq_ignore_ascii_case(&bare)) {
                    included.push(bare);
                }
                view.chunks.push(TagResolution {
                    input: if tok.negated { format!("-{single}") } else { single.clone() },
                    tags: Vec::new(),
                    passthrough: true,
                    resolved,
                });
                i += 1;
                continue;
            }

            if !smart {
                let norm = normalize_tag(&single);
                let bare = norm.trim_start_matches('-').to_string();
                if is_blocked_tag(&bare, extra_blocked) {
                    if !tok.negated {
                        view.notes.push(format!(
                            "Pominięto zablokowany tag „{}” (filtr bezpieczeństwa).",
                            bare
                        ));
                    }
                    i += 1;
                    continue;
                }
                if tok.negated {
                    if !excluded.iter().any(|t| t.eq_ignore_ascii_case(&bare)) {
                        excluded.push(bare.clone());
                    }
                } else if !included.iter().any(|t| t.eq_ignore_ascii_case(&bare)) {
                    included.push(bare.clone());
                }
                view.chunks.push(TagResolution {
                    input: if tok.negated { format!("-{single}") } else { single.clone() },
                    tags: Vec::new(),
                    passthrough: true,
                    resolved: if tok.negated { format!("-{bare}") } else { bare },
                });
                i += 1;
                continue;
            }

            // Dictionary single word (covers folded phrases that were not matched above).
            if let Some(dict_cands) = alias_lookup(&folded) {
                let (chosen, cands) =
                    resolve_dictionary_candidates(providers, cache, dict_cands, extra_blocked).await;
                if !chosen.is_empty() && is_blocked_tag(&chosen, extra_blocked) {
                    view.notes.push(format!(
                        "Pominięto zablokowany tag „{}” (filtr bezpieczeństwa).",
                        chosen
                    ));
                } else if !chosen.is_empty() {
                    push_resolved(
                        &mut view,
                        &mut included,
                        &mut excluded,
                        &single,
                        chosen,
                        cands,
                        tok.negated,
                    );
                }
                i += 1;
                continue;
            }

            if !tok.negated && STOPWORDS.contains(&folded.as_str()) {
                i += 1;
                continue;
            }

            // Unknown plain word: consult the providers' tag DBs for exact matches / aliases.
            let needle = normalize_tag(&folded);
            let lookup = lookup_word(providers, cache, &needle, extra_blocked).await;
            let chosen_opt = lookup
                .exact
                .clone()
                .or_else(|| lookup.alias.clone());

            if let Some(chosen) = chosen_opt {
                if is_blocked_tag(&chosen, extra_blocked) {
                    if !tok.negated {
                        view.notes.push(format!(
                            "Pominięto zablokowany tag „{}” (filtr bezpieczeństwa).",
                            chosen
                        ));
                    }
                } else {
                    push_resolved(
                        &mut view,
                        &mut included,
                        &mut excluded,
                        &single,
                        chosen,
                        lookup.candidates,
                        tok.negated,
                    );
                }
                i += 1;
                continue;
            }

            // Still unknown.
            if has_non_ascii(&single) || folded != single.to_ascii_lowercase() {
                view.notes.push(format!(
                    "Nie rozpoznano słowa „{}” — pominięto. Spróbuj wpisać angielski tag.",
                    single
                ));
            } else {
                // ASCII word: pass through unchanged so rare source-specific tags still work.
                let bare = normalize_tag(&single);
                if is_blocked_tag(&bare, extra_blocked) {
                    if !tok.negated {
                        view.notes.push(format!(
                            "Pominięto zablokowany tag „{}” (filtr bezpieczeństwa).",
                            bare
                        ));
                    }
                } else {
                    if tok.negated {
                        if !excluded.iter().any(|t| t.eq_ignore_ascii_case(&bare)) {
                            excluded.push(bare.clone());
                        }
                    } else if !included.iter().any(|t| t.eq_ignore_ascii_case(&bare)) {
                        included.push(bare.clone());
                    }
                    view.chunks.push(TagResolution {
                        input: if tok.negated { format!("-{single}") } else { single.clone() },
                        tags: Vec::new(),
                        passthrough: true,
                        resolved: if tok.negated { format!("-{bare}") } else { bare },
                    });
                }
            }
            i += 1;
        }
    }

    // An exclusion of something that is also included is redundant: inclusion wins.
    excluded.retain(|e| !included.iter().any(|i| i.eq_ignore_ascii_case(e)));

    // Duplicate chunks for identical input/resolved pairs are kept (user wrote them);
    // the final resolved string is deduplicated.
    view.tags = included.clone();
    view.exclude_tags = excluded.clone();
    let mut parts: Vec<String> = included.clone();
    for e in &excluded {
        parts.push(format!("-{e}"));
    }
    view.resolved = parts.join(" ");
    view
}

#[allow(clippy::too_many_arguments)]
fn push_resolved(
    view: &mut ResolvedQueryView,
    included: &mut Vec<String>,
    excluded: &mut Vec<String>,
    input: &str,
    chosen: String,
    mut candidates: Vec<TagCandidate>,
    negated: bool,
) {
    // Put the chosen tag first in the candidate display list.
    if let Some(pos) = candidates.iter().position(|c| c.name == chosen) {
        let c = candidates.remove(pos);
        candidates.insert(0, c);
    } else {
        candidates.insert(
            0,
            TagCandidate {
                name: chosen.clone(),
                post_count: None,
                kind: None,
                sources: Vec::new(),
            },
        );
    }
    candidates.truncate(5);

    let resolved = if negated {
        if !excluded.iter().any(|t| t.eq_ignore_ascii_case(&chosen)) {
            excluded.push(chosen.clone());
        }
        format!("-{chosen}")
    } else {
        if !included.iter().any(|t| t.eq_ignore_ascii_case(&chosen)) {
            included.push(chosen.clone());
        }
        chosen
    };
    view.chunks.push(TagResolution {
        input: input.to_string(),
        tags: candidates,
        passthrough: false,
        resolved,
    });
}

/// Build a simple `Vec<Tag>` from tag names (helper for tests and callers).
pub fn tags_from_names(names: &[&str]) -> Vec<Tag> {
    names.iter().map(|n| Tag::general(normalize_tag(n))).collect()
}

/// Deduplicate tag candidates by name while keeping order.
pub fn dedupe_candidates(candidates: Vec<TagCandidate>) -> Vec<TagCandidate> {
    let mut seen: HashSet<String> = HashSet::new();
    candidates
        .into_iter()
        .filter(|c| seen.insert(c.name.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lexer_handles_quotes_commas_and_negation() {
        let groups = lex_groups("czerwone włosy, \"school uniform\" -3d 1girl");
        assert_eq!(groups.len(), 2);
        let g0: Vec<&str> = groups[0].iter().map(|t| t.word.as_str()).collect();
        assert_eq!(g0, vec!["czerwone", "włosy"]);
        let g1 = &groups[1];
        assert_eq!(g1.len(), 3);
        assert_eq!(g1[0].word, "school uniform");
        assert!(g1[0].quoted);
        assert_eq!(g1[1].word, "3d");
        assert!(g1[1].negated);
        assert_eq!(g1[2].word, "1girl");
    }

    #[test]
    fn lexer_unclosed_quote_still_emits_token() {
        let groups = lex_groups("\"red hair");
        assert_eq!(groups[0][0].word, "red hair");
        assert!(groups[0][0].quoted);
    }

    #[test]
    fn meta_extraction() {
        let (q, inc, exc, notes) = extract_meta_tokens("1girl rating:explicit,safe -rating:questionable order:score blue_eyes");
        assert_eq!(q, "1girl blue_eyes");
        assert_eq!(inc, vec![Rating::Explicit, Rating::Safe]);
        assert_eq!(exc, vec![Rating::Questionable]);
        assert_eq!(notes.len(), 1);
    }

    #[test]
    fn blocklist_basics() {
        assert!(is_blocked_tag("loli", &[]));
        assert!(is_blocked_tag("lolicon", &[]));
        assert!(is_blocked_tag("little_girl", &[]));
        assert!(is_blocked_tag("some_loli_tag", &[]));
        assert!(is_blocked_tag("shota", &[]));
        assert!(is_blocked_tag("underage", &[]));
        assert!(!is_blocked_tag("school_uniform", &[]));
        assert!(!is_blocked_tag("flat_chest", &[]));
        assert!(is_blocked_tag("custom_bad", &["custom_bad".to_string()]));
    }

    async fn test_resolve(raw: &str, smart: bool) -> ResolvedQueryView {
        let cache = TagCache::new(Duration::from_secs(60));
        // No providers → dictionary + lexer paths only (no network).
        resolve_query(&[], raw, smart, &[], &cache).await
    }

    #[tokio::test]
    async fn resolves_polish_dictionary_phrases_without_network() {
        let v = test_resolve("czerwone włosy 1girl", true).await;
        assert_eq!(v.tags, vec!["red_hair", "1girl"]);
        assert_eq!(v.resolved, "red_hair 1girl");
        assert_eq!(v.chunks.len(), 2);
        assert_eq!(v.chunks[0].input, "czerwone włosy");
    }

    #[test]
    fn dictionary_has_at_least_100k_phrases() {
        let n = alias_tables().map.len();
        assert!(n >= 100_000, "dictionary keys: {n}");
    }

    #[tokio::test]
    async fn resolves_descriptive_phrase_to_multiple_tags() {
        let v = test_resolve("jinx z dildem w dupie oblana spermą", true).await;
        assert_eq!(
            v.tags,
            vec!["jinx_(league_of_legends)", "dildo", "anal", "cum", "covered_in_cum"]
        );
        assert_eq!(v.resolved, "jinx_(league_of_legends) dildo anal cum covered_in_cum");
    }

    #[tokio::test]
    async fn resolves_zalana_variants() {
        // "zalana spermą" (za- prefix, not "oblana") must not leak "zalana" as a tag.
        let v = test_resolve("jinx zalana spermą z dildem w dupie", true).await;
        assert_eq!(
            v.tags,
            vec!["jinx_(league_of_legends)", "cum", "covered_in_cum", "dildo", "anal"]
        );
        assert!(!v.tags.iter().any(|t| t == "zalana"));
    }

    #[tokio::test]
    async fn resolves_futanari_example() {
        let v = test_resolve(
            "futanari d.va zalana spermą leżąca w kałuży spermy z dildosem w tyłku",
            true,
        )
        .await;
        assert_eq!(
            v.tags,
            vec![
                "futanari",
                "d.va_(overwatch)",
                "cum",
                "covered_in_cum",
                "lying",
                "cum_puddle",
                "dildo",
                "anal"
            ]
        );
    }

    #[tokio::test]
    async fn resolves_stopword_initial_phrase() {
        let v = test_resolve("dziewczyna od tyłu", true).await;
        assert_eq!(v.tags, vec!["1girl", "sex_from_behind"]);
    }

    #[test]
    fn normalize_tag_keeps_hyphen() {
        assert_eq!(normalize_tag("see-through_clothes"), "see-through_clothes");
    }

    #[tokio::test]
    async fn resolves_without_diacritics() {
        let v = test_resolve("czerwone wlosy -3d", true).await;
        assert_eq!(v.tags, vec!["red_hair"]);
        assert_eq!(v.exclude_tags, vec!["3d"]);
        assert_eq!(v.resolved, "red_hair -3d");
    }

    #[tokio::test]
    async fn blocked_positive_is_dropped_with_note() {
        let v = test_resolve("loli 1girl", true).await;
        assert_eq!(v.tags, vec!["1girl"]);
        assert!(v.notes.iter().any(|n| n.contains("zablokowany")));
    }

    #[tokio::test]
    async fn passthrough_tags_keep_syntax() {
        let v = test_resolve("red_hair score:>10 -3d", false).await;
        assert_eq!(v.tags, vec!["red_hair", "score:>10"]);
        assert_eq!(v.exclude_tags, vec!["3d"]);
    }

    #[tokio::test]
    async fn unicode_unknown_words_are_dropped_with_note() {
        let v = test_resolve("żółć", true).await;
        assert!(v.tags.is_empty());
        assert!(!v.notes.is_empty());
    }
}
