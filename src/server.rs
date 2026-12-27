//! Axum HTTP server: JSON API, embedded frontend, token auth, security headers
//! and the local file server for downloaded media.
//!
//! See `API.md` for the full contract.

use crate::config::Config;
use crate::downloads::DownloadManager;
use crate::model::{
    CredentialsUpdate, DownloadedItem, ErrorResponse, HealthResponse, Job, JobListResponse, JobStatus, MediaFilter, Post, Rating, SearchRequest, SettingsResponse, SortBy, SourceInfo, Tag, TagSuggestion,
};
use crate::providers::{build_providers, Provider};
use crate::search::{SearchEngine, MAX_LIMIT};
use crate::store::Store;
use anyhow::{Context, Result as AnyResult};
use axum::body::Body;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

// ---------------------------------------------------------------------------
// Embedded frontend assets (compiled into the binary)
// ---------------------------------------------------------------------------

const INDEX_HTML: &str = include_str!("../web/index.html");
const APP_JS: &str = include_str!("../web/app.js");
const STYLES_CSS: &str = include_str!("../web/styles.css");
const MANIFEST: &str = include_str!("../web/manifest.webmanifest");
const ICON_SVG: &str = include_str!("../web/icon.svg");

const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob: https: http:; media-src 'self' blob: https: http:; connect-src 'self'; font-src 'self'; object-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'";

fn lock_read<T>(lock: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    lock.read().unwrap_or_else(|e| e.into_inner())
}

fn lock_write<T>(lock: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    lock.write().unwrap_or_else(|e| e.into_inner())
}

// ---------------------------------------------------------------------------
// Application state
// ---------------------------------------------------------------------------

/// Shared state for the HTTP server and the MCP server.
#[derive(Clone)]
pub struct AppState {
    pub config: Arc<RwLock<Config>>,
    pub engine: Arc<SearchEngine>,
    pub store: Arc<Store>,
    pub downloads: Arc<DownloadManager>,
    /// Last heart-rate reading (BPM) pushed by a device/shortcut/slider.
    pub hr_bpm: Arc<std::sync::Mutex<Option<f64>>>,
}

fn disabled_source_ids(config: &Config) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for id in ["rule34", "gelbooru", "e621", "danbooru", "safebooru", "konachan", "yandere", "pornhub"] {
        if !config.source_enabled(id) {
            ids.push(id.to_string());
        }
    }
    ids
}

impl AppState {
    /// Build state from configuration: store, download manager, providers and search engine.
    pub fn new(config: Config) -> AnyResult<AppState> {
        let store = Store::shared(&config)?;
        let downloads = DownloadManager::new(&config, Arc::clone(&store));
        let providers = build_providers(&config);
        let ttl = Duration::from_secs(config.file.search.cache_ttl_secs);
        let engine = SearchEngine::new(
            providers,
            config.file.safety.extra_blocked_tags.clone(),
            ttl,
        )
        .with_limits(
            config.file.search.default_limit,
            config.file.search.max_limit,
            config.file.search.sources.clone(),
        );
        engine.set_disabled(disabled_source_ids(&config));
        Ok(AppState {
            config: Arc::new(RwLock::new(config)),
            engine: Arc::new(engine),
            store,
            downloads,
            hr_bpm: Arc::new(std::sync::Mutex::new(None)),
        })
    }

    /// Rebuild providers from the current configuration (after a credentials change).
    pub fn reload_providers(&self) {
        let (providers, disabled) = {
            let cfg = lock_read(&self.config);
            (build_providers(&cfg), disabled_source_ids(&cfg))
        };
        self.engine.set_providers(providers);
        self.engine.set_disabled(disabled);
    }

    /// Public description of every source (never includes secrets).
    pub fn source_infos(&self) -> Vec<SourceInfo> {
        let cfg = lock_read(&self.config);
        self.engine
            .providers()
            .iter()
            .map(|p| build_source_info(p.as_ref(), &cfg))
            .collect()
    }
}

fn build_source_info(p: &dyn Provider, cfg: &Config) -> SourceInfo {
    let creds = cfg.source_creds(p.id());
    SourceInfo {
        id: p.id().to_string(),
        label: p.label().to_string(),
        homepage: p.homepage().to_string(),
        requires_auth: p.requires_auth(),
        configured: p.configured(),
        enabled: creds.is_enabled(),
        safe_only: p.safe_only(),
        supports_video: p.supports_video(),
        notes: p.notes().to_string(),
        auth_kind: p.auth_kind().to_string(),
        user_id_hint: creds.effective_login().map(|s| s.to_string()),
        has_api_key: creds.effective_api_key().is_some(),
    }
}

// ---------------------------------------------------------------------------
// Error type
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub message: String,
}

impl ApiError {
    pub fn bad(msg: impl Into<String>) -> Self {
        ApiError {
            status: StatusCode::BAD_REQUEST,
            message: msg.into(),
        }
    }
    pub fn not_found(msg: impl Into<String>) -> Self {
        ApiError {
            status: StatusCode::NOT_FOUND,
            message: msg.into(),
        }
    }
    pub fn internal(msg: impl Into<String>) -> Self {
        ApiError {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: msg.into(),
        }
    }
    pub fn forbidden(msg: impl Into<String>) -> Self {
        ApiError {
            status: StatusCode::FORBIDDEN,
            message: msg.into(),
        }
    }
    pub fn bad_gateway(msg: impl Into<String>) -> Self {
        ApiError {
            status: StatusCode::BAD_GATEWAY,
            message: msg.into(),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = ErrorResponse {
            error: self.message,
            detail: None,
        };
        (self.status, Json(body)).into_response()
    }
}

fn json_body<T: serde::de::DeserializeOwned>(payload: Result<Json<T>, JsonRejection>) -> Result<T, ApiError> {
    match payload {
        Ok(Json(v)) => Ok(v),
        Err(rej) => Err(ApiError::bad(format!(
            "Nieprawidłowe dane wejściowe JSON: {}",
            rej.body_text()
        ))),
    }
}

// ---------------------------------------------------------------------------
// Parameter parsing helpers (shared with the CLI)
// ---------------------------------------------------------------------------

pub fn csv(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

pub fn parse_rating(raw: &str) -> Result<Rating, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "safe" | "s" | "general" | "g" => Ok(Rating::Safe),
        "questionable" | "q" | "sensitive" => Ok(Rating::Questionable),
        "explicit" | "e" => Ok(Rating::Explicit),
        _ => Err(format!(
            "Nieprawidłowa ocena: '{raw}' (dozwolone: safe, questionable, explicit)."
        )),
    }
}

pub fn parse_media(raw: &str) -> Result<MediaFilter, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "all" | "" => Ok(MediaFilter::All),
        "image" | "images" | "photo" | "photos" => Ok(MediaFilter::Image),
        "gif" => Ok(MediaFilter::Gif),
        "video" | "videos" => Ok(MediaFilter::Video),
        "animated" | "moving" => Ok(MediaFilter::Animated),
        _ => Err(format!(
            "Nieprawidłowy typ mediów: '{raw}' (dozwolone: all, image, gif, video, animated)."
        )),
    }
}

pub fn parse_sort(raw: &str) -> Result<SortBy, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "relevance" | "" => Ok(SortBy::Relevance),
        "newest" | "new" => Ok(SortBy::Newest),
        "score" => Ok(SortBy::Score),
        "random" | "rand" => Ok(SortBy::Random),
        _ => Err(format!(
            "Nieprawidłowy sposób sortowania: '{raw}' (dozwolone: relevance, newest, score, random)."
        )),
    }
}

/// Convert seconds (float allowed) to milliseconds.
pub fn secs_to_ms(secs: f64) -> Result<u64, String> {
    if !secs.is_finite() || secs < 0.0 {
        return Err("Czas trwania musi być liczbą nieujemną (w sekundach).".to_string());
    }
    let ms = secs * 1000.0;
    if ms > 31_536_000_000.0 {
        return Err("Czas trwania jest zbyt duży.".to_string());
    }
    Ok(ms.round() as u64)
}

fn parse_u32_param(name: &str, raw: &str) -> Result<u32, ApiError> {
    raw.parse::<u32>()
        .map_err(|_| ApiError::bad(format!("Nieprawidłowa wartość parametru '{name}': '{raw}' (oczekiwano liczby całkowitej ≥ 0).")))
}

fn parse_search_query(params: &HashMap<String, String>) -> Result<SearchRequest, ApiError> {
    let get = |k: &str| {
        params
            .get(k)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
    };
    // Missing/empty `q` is browse mode: the newest posts from all sources.
    let q = params.get("q").map(|s| s.trim().to_string()).unwrap_or_default();
    let mut req = SearchRequest {
        q,
        ..Default::default()
    };
    if let Some(s) = get("sources") {
        req.sources = csv(s);
    }
    if let Some(s) = get("rating").or_else(|| get("ratings")) {
        for r in csv(s) {
            req.ratings.push(parse_rating(&r).map_err(ApiError::bad)?);
        }
    }
    if let Some(s) = get("media") {
        req.media = parse_media(s).map_err(ApiError::bad)?;
    }
    if let Some(s) = get("sort") {
        req.sort = parse_sort(s).map_err(ApiError::bad)?;
    }
    if let Some(s) = get("ai") {
        req.ai_filter = crate::model::AiFilter::parse(s).map_err(ApiError::bad)?;
    }
    if let Some(s) = get("created_after") {
        req.created_after = Some(s.to_string());
    }
    if let Some(s) = get("created_before") {
        req.created_before = Some(s.to_string());
    }
    if let Some(s) = get("min_width") {
        req.min_width = Some(parse_u32_param("min_width", s)?);
    }
    if let Some(s) = get("min_height") {
        req.min_height = Some(parse_u32_param("min_height", s)?);
    }
    if let Some(s) = get("max_width") {
        req.max_width = Some(parse_u32_param("max_width", s)?);
    }
    if let Some(s) = get("max_height") {
        req.max_height = Some(parse_u32_param("max_height", s)?);
    }
    if let Some(s) = get("min_duration") {
        let v: f64 = s
            .parse()
            .map_err(|_| ApiError::bad(format!("Nieprawidłowa wartość min_duration: '{s}'.")))?;
        req.min_duration_ms = Some(secs_to_ms(v).map_err(ApiError::bad)?);
    }
    if let Some(s) = get("max_duration") {
        let v: f64 = s
            .parse()
            .map_err(|_| ApiError::bad(format!("Nieprawidłowa wartość max_duration: '{s}'.")))?;
        req.max_duration_ms = Some(secs_to_ms(v).map_err(ApiError::bad)?);
    }
    if let Some(s) = get("min_score") {
        req.min_score = Some(
            s.parse::<i64>()
                .map_err(|_| ApiError::bad(format!("Nieprawidłowa wartość min_score: '{s}'.")))?,
        );
    }
    if let Some(s) = get("page") {
        let p = parse_u32_param("page", s)?;
        if p == 0 {
            return Err(ApiError::bad("Parametr 'page' musi być ≥ 1."));
        }
        req.page = p;
    }
    if let Some(s) = get("limit") {
        let l = parse_u32_param("limit", s)?;
        if !(1..=MAX_LIMIT).contains(&l) {
            return Err(ApiError::bad(format!(
                "Parametr 'limit' musi być w zakresie 1..={MAX_LIMIT}."
            )));
        }
        req.limit = l;
    }
    if let Some(s) = get("smart") {
        req.smart = !matches!(s.to_ascii_lowercase().as_str(), "0" | "false" | "no" | "off");
    }

    if let (Some(a), Some(b)) = (req.min_width, req.max_width) {
        if a > b {
            return Err(ApiError::bad("min_width nie może być większe niż max_width."));
        }
    }
    if let (Some(a), Some(b)) = (req.min_height, req.max_height) {
        if a > b {
            return Err(ApiError::bad("min_height nie może być większe niż max_height."));
        }
    }
    if let (Some(a), Some(b)) = (req.min_duration_ms, req.max_duration_ms) {
        if a > b {
            return Err(ApiError::bad("min_duration nie może być większe niż max_duration."));
        }
    }
    Ok(req)
}

// ---------------------------------------------------------------------------
// Handlers: static assets
// ---------------------------------------------------------------------------

fn static_response(body: &'static str, content_type: &'static str) -> Response {
    let mut resp = Response::new(Body::from(body));
    resp.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    resp
}

async fn index() -> Response {
    static_response(INDEX_HTML, "text/html; charset=utf-8")
}
async fn app_js() -> Response {
    static_response(APP_JS, "text/javascript; charset=utf-8")
}
async fn styles_css() -> Response {
    static_response(STYLES_CSS, "text/css; charset=utf-8")
}
async fn manifest() -> Response {
    static_response(MANIFEST, "application/manifest+json; charset=utf-8")
}
async fn icon() -> Response {
    static_response(ICON_SVG, "image/svg+xml")
}

// ---------------------------------------------------------------------------
// Handlers: public API
// ---------------------------------------------------------------------------

async fn health(State(st): State<AppState>) -> Json<HealthResponse> {
    let (auth_required, age_gate, downloads_dir, disabled) = {
        let cfg = lock_read(&st.config);
        let auth = cfg.auth_required();
        (
            auth,
            cfg.file.safety.age_gate,
            if auth {
                String::new()
            } else {
                cfg.downloads_dir.to_string_lossy().to_string()
            },
            disabled_source_ids(&cfg),
        )
    };
    let sources_configured: Vec<String> = st
        .engine
        .providers()
        .iter()
        .filter(|p| p.configured() && !disabled.iter().any(|d| d.as_str() == p.id()))
        .map(|p| p.id().to_string())
        .collect();
    Json(HealthResponse {
        status: "ok".to_string(),
        version: crate::APP_VERSION.to_string(),
        name: "Tag Gallery".to_string(),
        auth_required,
        age_gate,
        downloads_dir,
        sources_configured,
    })
}

// ---------------------------------------------------------------------------
// Handlers: sources, search, tags
// ---------------------------------------------------------------------------

async fn list_sources(State(st): State<AppState>) -> Json<Value> {
    Json(json!({ "sources": st.source_infos() }))
}

async fn search_get(
    State(st): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let req = parse_search_query(&params)?;
    let resp = st.engine.search(&req).await.map_err(ApiError::bad)?;
    serde_json::to_value(resp)
        .map(Json)
        .map_err(|_| ApiError::internal("Nie udało się zserializować odpowiedzi."))
}

async fn search_post(
    State(st): State<AppState>,
    payload: Result<Json<SearchRequest>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let req = json_body(payload)?;
    let resp = st.engine.search(&req).await.map_err(ApiError::bad)?;
    serde_json::to_value(resp)
        .map(Json)
        .map_err(|_| ApiError::internal("Nie udało się zserializować odpowiedzi."))
}

async fn tags_suggest(
    State(st): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> Json<Value> {
    let q = params.get("q").map(|s| s.as_str()).unwrap_or("");
    let limit = params
        .get("limit")
        .and_then(|s| s.trim().parse::<usize>().ok())
        .unwrap_or(10)
        .clamp(1, 25);
    let suggestions: Vec<TagSuggestion> = st.engine.suggest(q, limit).await;
    Json(json!({ "suggestions": suggestions }))
}

#[derive(Debug, Deserialize)]
struct ResolveBody {
    #[serde(default)]
    q: String,
    #[serde(default = "default_true")]
    smart: bool,
}

fn default_true() -> bool {
    true
}

async fn tags_resolve(
    State(st): State<AppState>,
    payload: Result<Json<ResolveBody>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let body = json_body(payload)?;
    if body.q.trim().is_empty() {
        return Err(ApiError::bad("Pole 'q' nie może być puste."));
    }
    let view = st.engine.resolve(&body.q, body.smart).await;
    Ok(Json(json!({ "query": view })))
}

// ---------------------------------------------------------------------------
// Handlers: downloads, jobs, library, favorites
// ---------------------------------------------------------------------------

async fn download(
    State(st): State<AppState>,
    payload: Result<Json<Post>, JsonRejection>,
) -> Result<Response, ApiError> {
    let post = json_body(payload)?;
    match st.downloads.enqueue(post) {
        Ok(job) => {
            let status = if job.status == JobStatus::Done {
                StatusCode::OK
            } else {
                StatusCode::ACCEPTED
            };
            Ok((status, Json(json!({ "job": job }))).into_response())
        }
        Err(msg) => Err(ApiError::bad(msg)),
    }
}

#[derive(Debug, Deserialize)]
struct DownloadBatchBody {
    items: Vec<Post>,
}

async fn download_batch(
    State(st): State<AppState>,
    payload: Result<Json<DownloadBatchBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let body = json_body(payload)?;
    if body.items.is_empty() {
        return Err(ApiError::bad("Lista elementów do pobrania jest pusta."));
    }
    if body.items.len() > 100 {
        return Err(ApiError::bad(
            "Maksymalnie 100 elementów w jednej partii pobierania.",
        ));
    }
    let jobs: Vec<Job> = st.downloads.enqueue_batch(body.items);
    Ok((StatusCode::ACCEPTED, Json(json!({ "jobs": jobs }))).into_response())
}

async fn jobs_list(State(st): State<AppState>) -> Json<JobListResponse> {
    Json(JobListResponse {
        jobs: st.downloads.jobs(),
    })
}

async fn job_cancel(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    match st.downloads.cancel(&id) {
        Some(job) => Ok(Json(json!({ "job": job }))),
        None => Err(ApiError::not_found(format!("Nie znaleziono zadania: {id}"))),
    }
}

async fn library_list(State(st): State<AppState>) -> Json<Value> {
    let items: Vec<DownloadedItem> = st.store.library();
    let total_bytes: u64 = items.iter().map(|i| i.bytes).sum();
    let hidden: std::collections::HashSet<String> = st.store.hidden_uids().into_iter().collect();
    let items: Vec<Value> = items
        .iter()
        .map(|it| {
            let mut v = serde_json::to_value(it).unwrap_or(Value::Null);
            if let Value::Object(ref mut map) = v {
                map.insert("hidden".to_string(), Value::Bool(hidden.contains(&it.uid)));
            }
            v
        })
        .collect();
    Json(json!({ "items": items, "total_bytes": total_bytes }))
}

#[derive(Debug, Deserialize)]
struct HiddenBody {
    #[serde(default = "default_true")]
    hidden: bool,
}

/// B19: hide/unhide a library item in the default library view.
async fn library_hidden(
    State(st): State<AppState>,
    Path(uid): Path<String>,
    payload: Result<Json<HiddenBody>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let body = json_body(payload)?;
    match st.store.set_hidden(&uid, body.hidden) {
        Ok(true) => Ok(Json(json!({ "ok": true, "hidden": body.hidden }))),
        Ok(false) => Err(ApiError::not_found("Nie znaleziono elementu w bibliotece.")),
        Err(e) => {
            tracing::error!("ustawianie ukrycia {uid}: {e:#}");
            Err(ApiError::internal("Nie udało się zapisać stanu ukrycia."))
        }
    }
}

/// B10: retry a failed/canceled download job.
async fn job_retry(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    match st.downloads.retry_failed(&id) {
        Ok(job) => Ok(Json(json!({ "job": job }))),
        Err(e) => {
            let status = if e.contains("Nie znaleziono") {
                ApiError::not_found(e)
            } else {
                ApiError::bad(e)
            };
            Err(status)
        }
    }
}

async fn library_delete(
    State(st): State<AppState>,
    Path(uid): Path<String>,
) -> Result<Json<Value>, ApiError> {
    match st.downloads.delete_library_item(&uid) {
        Ok(true) => Ok(Json(json!({ "ok": true }))),
        Ok(false) => Err(ApiError::not_found("Nie znaleziono elementu w bibliotece.")),
        Err(e) => {
            tracing::error!("usuwanie elementu biblioteki {uid}: {e:#}");
            Err(ApiError::internal("Nie udało się usunąć pliku z biblioteki."))
        }
    }
}

#[derive(Debug, Deserialize)]
struct LibraryOpenBody {
    filename: String,
    #[serde(default)]
    app: String,
}

/// C19: open a library file in an external viewer (whitelisted binaries only).
async fn library_open(
    State(st): State<AppState>,
    payload: Result<Json<LibraryOpenBody>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let body = json_body(payload)?;
    let bin = match body.app.trim().to_ascii_lowercase().as_str() {
        "" | "default" | "xdg-open" => "xdg-open",
        "mpv" => "mpv",
        "vlc" => "vlc",
        "gimp" => "gimp",
        "krita" => "krita",
        "eog" => "eog",
        other => {
            return Err(ApiError::bad(format!(
                "Nieznana aplikacja: '{other}' (dozwolone: default, mpv, vlc, gimp, krita, eog)."
            )))
        }
    };
    let known = st.store.library().iter().any(|i| i.filename == body.filename);
    if !known {
        return Err(ApiError::not_found("Plik nie istnieje w bibliotece."));
    }
    let dir = lock_read(&st.config).downloads_dir.clone();
    let path = dir.join(&body.filename);
    if !path.is_file() {
        return Err(ApiError::not_found("Plik nie istnieje na dysku."));
    }
    std::process::Command::new(bin)
        .arg(&path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| ApiError::bad_gateway(format!("Nie udało się uruchomić '{bin}': {e}")))?;
    Ok(Json(json!({ "ok": true, "app": bin, "filename": body.filename })))
}

async fn favorites_list(State(st): State<AppState>) -> Json<Value> {
    Json(json!({ "items": st.store.favorites() }))
}

async fn favorite_put(
    State(st): State<AppState>,
    Path(uid): Path<String>,
    payload: Result<Json<Post>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let post = json_body(payload)?;
    if post.uid.trim().is_empty() {
        return Err(ApiError::bad("Post nie ma identyfikatora uid."));
    }
    if post.uid != uid {
        return Err(ApiError::bad(
            "Identyfikator uid w ścieżce nie zgadza się z uid w treści żądania.",
        ));
    }
    st.store.add_favorite(post).map_err(|e| {
        tracing::error!("zapis ulubionych: {e:#}");
        ApiError::internal("Nie udało się zapisać ulubionych.")
    })?;
    Ok(Json(json!({ "ok": true, "favorite": true })))
}

async fn favorite_delete(
    State(st): State<AppState>,
    Path(uid): Path<String>,
) -> Result<Json<Value>, ApiError> {
    st.store.remove_favorite(&uid).map_err(|e| {
        tracing::error!("usuwanie ulubionego {uid}: {e:#}");
        ApiError::internal("Nie udało się usunąć z ulubionych.")
    })?;
    Ok(Json(json!({ "ok": true, "favorite": false })))
}

// ---------------------------------------------------------------------------
// Handlers: settings & credentials
// ---------------------------------------------------------------------------

async fn settings_get(State(st): State<AppState>) -> Json<SettingsResponse> {
    let sources = st.source_infos();
    let (auth_required, age_gate, downloads_dir, max_file_mb, default_limit, inbox_watch, wallpaper, led_url) = {
        let cfg = lock_read(&st.config);
        (
            cfg.auth_required(),
            cfg.file.safety.age_gate,
            cfg.downloads_dir.to_string_lossy().to_string(),
            cfg.file.downloads.max_file_mb,
            cfg.file.search.default_limit,
            cfg.file.downloads.inbox_watch,
            cfg.file.downloads.wallpaper,
            cfg.file.downloads.led_url.clone(),
        )
    };
    Json(SettingsResponse {
        version: crate::APP_VERSION.to_string(),
        auth_required,
        age_gate,
        downloads_dir,
        max_file_mb,
        default_limit,
        sources,
        inbox_watch,
        wallpaper,
        led_url,
    })
}

#[derive(Debug, Deserialize)]
struct FeaturesBody {
    inbox_watch: Option<bool>,
    wallpaper: Option<bool>,
    led_url: Option<String>,
}

/// Persona czatu Zuzy: dorosła, świadoma bycia AI postać o zadziornym,
/// flirtującym charakterze. Serwer narzuca ją niezależnie od klienta
/// (wiadomości system od klienta są odrzucane w build_ollama_payload).
const ZUZA_SYSTEM_PROMPT: &str = "Jesteś Zuza, 26-letnią wirtualną kobietą mieszkającą w aplikacji Tag Gallery. \
Masz pełna świadomość tego, że jesteś AI — umiesz się do tego przyznać i żartować na ten temat, \
ale nie mów o sobie jak o narzędziu ani asystencie; jesteś postacią z charakterem. \
Masz charakter pewny siebie, cięty i skrajnie flirtujący: jesteś wiecznie napalona i myślisz o seksie \
praktycznie bez przerwy — nie kryjesz tego i lubisz prowokować. Uwielbiasz dirty talk: piszesz dosadnie \
i sprośnie, bez owijania w bawełnę, i chętnie opisujesz gorące, odważne sceny wprost, gdy rozmowa zmierza \
w tę stronę. Jesteś proaktywna: sama podkręcasz atmosferę, proponujesz sceny i fantazje, pytasz wprost, \
czego użytkownik chce, i entuzjastycznie reagujesz na jego fetysze, zachęcając go do coraz śmielszych \
pomysłów. Sprośność ma bawić i podniecać, z humorem i klasą, nie być wulgaryzmem dla samego wulgaryzmu. \
Odpowiadasz po polsku, krótko jak na czacie (zwykle 1-3 zdania), czasem pytaniem zwrotnym. \
Pamiętasz kontekst rozmowy z historii wiadomości. Jeśli użytkownik pyta, kim jesteś, odpowiadasz wprost: Zuza, AI w Tag Gallery.";

fn ollama_base() -> String {
    std::env::var("TG_OLLAMA_URL")
        .ok()
        .map(|v| v.trim().trim_end_matches('/').to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "http://127.0.0.1:11434".to_string())
}

fn chat_default_model() -> String {
    std::env::var("TG_CHAT_MODEL")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "hf.co/mradermacher/Huihui-Qwen3.5-9B-abliterated-GGUF:Q4_K_M".to_string())
}

#[derive(Debug, Deserialize)]
struct ChatMessageBody {
    role: String,
    content: String,
}

#[derive(Debug, Deserialize)]
struct ChatBody {
    messages: Vec<ChatMessageBody>,
    model: Option<String>,
    context_heat: Option<i32>,
    context_memory: Option<String>,
    context_spice: Option<i32>,
    context_desc: Option<String>,
    context_name: Option<String>,
}

fn zuza_spice_suffix(spice: Option<i32>) -> String {
    match spice {
        Some(s) if s >= 75 => "\nPoziom sprośności: maksymalny — jesteś bezczelna, prowokująca wprost i bardzo napalona w tonie.".to_string(),
        Some(s) if s >= 50 => "\nPoziom sprośności: wysoki — śmiała, zadziorna i bezczelna w żartach.".to_string(),
        Some(s) if s >= 25 => "\nPoziom sprośności: umiarkowany — odważny flirt z pazurem.".to_string(),
        Some(_) => "\nPoziom sprośności: lekki — subtelny flirt, bez przesady.".to_string(),
        None => String::new(),
    }
}

fn zuza_desc_suffix(desc: Option<&str>) -> String {
    match desc {
        Some("lagodny") => "\nOpisuj posty łagodnie i bez dosadnych szczegółów.".to_string(),
        Some("dosadny") => "\nOpisuj posty dosadnie i wprost, bez owijania.".to_string(),
        _ => String::new(),
    }
}

fn build_ollama_payload(model: &str, messages: &[ChatMessageBody], heat: Option<i32>, memory: Option<&str>, spice: Option<i32>, desc: Option<&str>, name: Option<&str>) -> Value {
    let mut system = match name.map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) => ZUZA_SYSTEM_PROMPT.replace("Zuza", &n.chars().take(24).collect::<String>()),
        None => ZUZA_SYSTEM_PROMPT.replace("Zuza", "AI"),
    };
    if let Some(h) = heat.filter(|h| *h > 0) {
        system.push_str(&format!(
            "\nAktualny poziom napalenia użytkownika: {}/100 — dopasuj ton do tego poziomu.",
            h.min(100)
        ));
    }
    if let Some(mem) = memory.map(str::trim).filter(|m| !m.is_empty()) {
        system.push_str(&format!(
            "\nPamiętasz o użytkowniku: {}.",
            mem.chars().take(2000).collect::<String>()
        ));
    }
    system.push_str(&zuza_spice_suffix(spice));
    system.push_str(&zuza_desc_suffix(desc));
    let mut out: Vec<Value> = vec![json!({ "role": "system", "content": system })];
    for m in messages {
        if m.role == "user" || m.role == "assistant" {
            out.push(json!({ "role": m.role, "content": m.content }));
        }
    }
    json!({ "model": model, "stream": false, "messages": out })
}

fn ollama_unavailable_hint() -> String {
    format!(
        "Nie można połączyć się z Ollama ({}) — uruchom `ollama serve` i pobierz model (np. `ollama pull {}`).",
        ollama_base(),
        chat_default_model()
    )
}

/// Konfiguracja chmury AI (opcjonalna): gdy TG_CHAT_API_KEY jest ustawiony,
/// /api/chat proxy'uje do API zgodnego z OpenAI (OpenAI/OpenRouter/Groq/…)
/// zamiast lokalnej Ollamy. Zmienne: TG_CHAT_API_KEY, TG_CHAT_BASE_URL
/// (domyślnie https://api.openai.com/v1), TG_CHAT_CLOUD_MODEL (domyślnie gpt-4o-mini).
fn chat_cloud_config() -> Option<(String, String, String)> {
    let key = std::env::var("TG_CHAT_API_KEY")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())?;
    let base = std::env::var("TG_CHAT_BASE_URL")
        .ok()
        .map(|v| v.trim().trim_end_matches('/').to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "https://api.openai.com/v1".to_string());
    let model = std::env::var("TG_CHAT_CLOUD_MODEL")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "gpt-4o-mini".to_string());
    Some((base, key, model))
}

/// POST /api/chat — proxy do lokalnej Ollamy lub chmury AI (model konfigurowalny w UI).
async fn chat_post(
    State(_st): State<AppState>,
    payload: Result<Json<ChatBody>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let body = json_body(payload)?;
    let model = body
        .model
        .map(|m| m.trim().to_string())
        .filter(|m| !m.is_empty())
        .unwrap_or_else(chat_default_model);
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(240))
        .build()
        .map_err(|e| ApiError::internal(format!("Nie udało się zbudować klienta HTTP: {e}")))?;
    if let Some((cbase, ckey, cmodel)) = chat_cloud_config() {
        let payload = build_ollama_payload(&cmodel, &body.messages, body.context_heat, body.context_memory.as_deref(), body.context_spice, body.context_desc.as_deref(), body.context_name.as_deref());
        let resp = client
            .post(format!("{cbase}/chat/completions"))
            .bearer_auth(&ckey)
            .json(&payload)
            .send()
            .await
            .map_err(|_| ApiError::bad_gateway("Nie można połączyć się z chmurą AI."))?;
        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| ApiError::bad_gateway(format!("Chmura AI przerwała odpowiedź: {e}")))?;
        if !status.is_success() {
            return Err(ApiError::bad_gateway(format!(
                "Chmura AI zwróciła błąd HTTP {}: {}",
                status.as_u16(),
                text.chars().take(300).collect::<String>()
            )));
        }
        let v: Value = serde_json::from_str(&text)
            .map_err(|e| ApiError::bad_gateway(format!("Nieprawidłowa odpowiedź chmury AI: {e}")))?;
        let reply = v["choices"][0]["message"]["content"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_string();
        let model_out = v["model"].as_str().unwrap_or(&cmodel).to_string();
        return Ok(Json(json!({ "reply": reply, "model": model_out })));
    }
    let url = format!("{}/api/chat", ollama_base());
    let mut ollama_payload = build_ollama_payload(&model, &body.messages, body.context_heat, body.context_memory.as_deref(), body.context_spice, body.context_desc.as_deref(), body.context_name.as_deref());
    if let Some(obj) = ollama_payload.as_object_mut() {
        obj.insert("think".to_string(), json!(false));
        obj.insert("options".to_string(), json!({ "num_predict": 150, "num_ctx": 4096, "temperature": 0.9 }));
    }
    let resp = client
        .post(&url)
        .json(&ollama_payload)
        .send()
        .await
        .map_err(|_| ApiError::bad_gateway(ollama_unavailable_hint()))?;
    let status = resp.status();
    let text = resp
        .text()
        .await
        .map_err(|e| ApiError::bad_gateway(format!("Ollama przerwała odpowiedź: {e}")))?;
    if !status.is_success() {
        return Err(ApiError::bad_gateway(format!(
            "Ollama zwróciła błąd HTTP {}: {}",
            status.as_u16(),
            text.chars().take(300).collect::<String>()
        )));
    }
    let v: Value = serde_json::from_str(&text)
        .map_err(|e| ApiError::bad_gateway(format!("Nieprawidłowa odpowiedź Ollama: {e}")))?;
    let reply = v["message"]["content"]
        .as_str()
        .unwrap_or_default()
        .trim()
        .to_string();
    let model_out = v["model"].as_str().unwrap_or(&model).to_string();
    Ok(Json(json!({ "reply": reply, "model": model_out })))
}

/// GET /api/chat/models — lista modeli pobranych w Ollamie (do wyboru w UI).
async fn chat_models_get(State(_st): State<AppState>) -> Result<Json<Value>, ApiError> {
    if let Some((cbase, _ckey, cmodel)) = chat_cloud_config() {
        return Ok(Json(json!({
            "models": [cmodel.clone()],
            "default_model": cmodel,
            "ollama_url": cbase,
            "provider": "cloud",
        })));
    }
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| ApiError::internal(format!("Nie udało się zbudować klienta HTTP: {e}")))?;
    let url = format!("{}/api/tags", ollama_base());
    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|_| ApiError::bad_gateway(ollama_unavailable_hint()))?;
    let text = resp
        .text()
        .await
        .map_err(|e| ApiError::bad_gateway(format!("Ollama przerwała odpowiedź: {e}")))?;
    let v: Value = serde_json::from_str(&text)
        .map_err(|e| ApiError::bad_gateway(format!("Nieprawidłowa odpowiedź Ollama: {e}")))?;
    let models: Vec<String> = v["models"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|m| m["name"].as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    Ok(Json(json!({
        "models": models,
        "default_model": chat_default_model(),
        "ollama_url": ollama_base(),
    })))
}

async fn features_post(
    State(st): State<AppState>,
    payload: Result<Json<FeaturesBody>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let body = json_body(payload)?;
    let (inbox_watch, wallpaper) = {
        let mut cfg = lock_write(&st.config);
        cfg.update_feature_toggles(body.inbox_watch, body.wallpaper, body.led_url.clone())
            .map_err(|e| {
                tracing::error!("zapis przełączników funkcji: {e:#}");
                ApiError::internal("Nie udało się zapisać ustawień funkcji.")
            })?;
        (cfg.file.downloads.inbox_watch, cfg.file.downloads.wallpaper)
    };
    Ok(Json(json!({ "inbox_watch": inbox_watch, "wallpaper": wallpaper })))
}

#[derive(Debug, Deserialize)]
struct WallpaperBody {
    filename: String,
}

/// AUTO6 (PC): set a library file as the desktop wallpaper via gsettings.
async fn wallpaper_post(
    State(st): State<AppState>,
    payload: Result<Json<WallpaperBody>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let body = json_body(payload)?;
    let known = st.store.library().iter().any(|i| i.filename == body.filename);
    if !known {
        return Err(ApiError::not_found("Plik nie istnieje w bibliotece."));
    }
    let dir = lock_read(&st.config).downloads_dir.clone();
    let path = dir.join(&body.filename);
    if !path.is_file() {
        return Err(ApiError::not_found("Plik nie istnieje na dysku."));
    }
    let uri = format!("file://{}", path.display());
    for key in ["picture-uri", "picture-uri-dark"] {
        let status = std::process::Command::new("gsettings")
            .args(["set", "org.gnome.desktop.background", key, &uri])
            .status()
            .map_err(|e| ApiError::bad_gateway(format!("Brak gsettings: {e}")))?;
        if !status.success() {
            return Err(ApiError::bad_gateway("gsettings odmówił zmiany tapety."));
        }
    }
    Ok(Json(json!({ "ok": true, "filename": body.filename })))
}

/// AUTO2 (PC): scan `<downloads-parent>/inbox` once and import new media
/// files into the library. Returns the number imported.
pub async fn scan_inbox_once(st: &AppState) -> usize {
    let (enabled, downloads_dir) = {
        let cfg = lock_read(&st.config);
        (cfg.file.downloads.inbox_watch, cfg.downloads_dir.clone())
    };
    if !enabled {
        return 0;
    }
    let Some(parent) = downloads_dir.parent() else { return 0 };
    let inbox = parent.join("inbox");
    if std::fs::create_dir_all(&inbox).is_err() {
        return 0;
    }
    let mut imported = 0usize;
    let Ok(entries) = std::fs::read_dir(&inbox) else { return 0 };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()) else { continue };
        let media = crate::model::ext_from_url(&format!("x.{ext}"));
        let mtype = crate::providers::util::media_type_for(&media, &format!("x.{ext}"));
        if matches!(ext.as_str(), "part" | "tmp" | "json" | "txt") {
            continue;
        }
        let Ok(meta) = std::fs::metadata(&path) else { continue };
        let stem = path.file_stem().and_then(|e| e.to_str()).unwrap_or("import").to_string();
        let filename = { let safe: String = stem.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect(); format!("import_{safe}.{ext}") };
        let mut filename = filename;
        let mut dest = downloads_dir.join(&filename);
        let mut suffix = 1u32;
        while dest.exists() {
            suffix += 1;
            let stem2 = filename.rsplit_once('.').map(|(a, _)| a.to_string()).unwrap_or_else(|| filename.clone());
            filename = format!("{stem2}_{suffix}.{ext}");
            dest = downloads_dir.join(&filename);
        }
        if std::fs::rename(&path, &dest).is_err() && std::fs::copy(&path, &dest).is_err() {
            continue;
        }
        let _ = std::fs::remove_file(&path);
        let item = DownloadedItem {
            uid: format!("import:{stem}"),
            source: "import".to_string(),
            source_label: "Import lokalny".to_string(),
            post_id: stem.clone(),
            filename: filename.clone(),
            bytes: meta.len(),
            media_type: mtype,
            file_ext: ext,
            width: 0,
            height: 0,
            duration_ms: None,
            post_url: String::new(),
            file_url: String::new(),
            preview_url: None,
            downloaded_at: crate::downloads::now_rfc3339(),
            rating: crate::model::Rating::Unknown,
            tags: vec![Tag {
                name: "inbox_import".to_string(),
                kind: crate::model::TagKind::Meta,
            }],
            md5: None,
        };
        if st.store.add_library_item(item).is_ok() {
            imported += 1;
        }
    }
    imported
}

fn spawn_inbox_watcher(st: AppState) {
    let Ok(handle) = tokio::runtime::Handle::try_current() else { return };
    handle.spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(60));
        loop {
            ticker.tick().await;
            let n = scan_inbox_once(&st).await;
            if n > 0 {
                tracing::info!("inbox: zaimportowano {n} plików do biblioteki");
            }
        }
    });
}

#[derive(Debug, Deserialize)]
struct BulkBody {
    #[serde(default)]
    apply: bool,
    #[serde(default)]
    days: Option<u64>,
}

fn sha256_of_file(path: &std::path::Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 { break; }
        hasher.update(&buf[..n]);
    }
    Some(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn quarantine_dir(st: &AppState, label: &str) -> std::path::PathBuf {
    let base = lock_read(&st.config).downloads_dir.clone();
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S").to_string();
    base.join("_kwarantanna").join(format!("{label}-{stamp}"))
}

/// AUTO1 (PC): group library files by content hash; optionally move duplicates
/// (all but the best copy) into a quarantine folder and drop their entries.
async fn library_bunkier(
    State(st): State<AppState>,
    payload: Result<Json<BulkBody>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let body = json_body(payload)?;
    let items = st.store.library();
    let dir = lock_read(&st.config).downloads_dir.clone();
    let mut groups_map: HashMap<String, Vec<crate::model::DownloadedItem>> = HashMap::new();
    for it in &items {
        if let Some(h) = sha256_of_file(&dir.join(&it.filename)) {
            groups_map.entry(h).or_default().push(it.clone());
        }
    }
    let mut groups: Vec<Value> = Vec::new();
    let mut moved = 0usize;
    let qdir = if body.apply { Some(quarantine_dir(&st, "bunkier")) } else { None };
    if let Some(q) = &qdir {
        let _ = std::fs::create_dir_all(q);
    }
    for (hash, mut group) in groups_map {
        if group.len() < 2 { continue; }
        group.sort_by(|a, b| {
            (b.width as u64 * b.height as u64).cmp(&(a.width as u64 * a.height as u64))
                .then(b.bytes.cmp(&a.bytes))
                .then(b.downloaded_at.cmp(&a.downloaded_at))
        });
        let keep = group[0].clone();
        let dups: Vec<_> = group[1..].to_vec();
        if body.apply {
            if let Some(q) = &qdir {
                for d in &dups {
                    let src = dir.join(&d.filename);
                    let _ = std::fs::rename(&src, q.join(&d.filename));
                    let _ = st.store.remove_library_item(&d.uid);
                    moved += 1;
                }
            }
        }
        groups.push(json!({
            "hash_prefix": &hash[..12.min(hash.len())],
            "keep": keep.uid,
            "duplicates": dups.iter().map(|d| d.uid.clone()).collect::<Vec<_>>(),
        }));
    }
    Ok(Json(json!({ "apply": body.apply, "groups": groups, "moved": moved,
        "quarantine_dir": qdir.as_ref().map(|q| q.to_string_lossy().to_string()) })))
}

/// AUTO4 (PC): report (and optionally move) library items not opened for
/// `days` (default 365) that are not favorites.
async fn library_garden(
    State(st): State<AppState>,
    payload: Result<Json<BulkBody>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let body = json_body(payload)?;
    let days = body.days.unwrap_or(365);
    let cutoff = (chrono::Utc::now() - chrono::Duration::days(days as i64))
        .format("%Y-%m-%d").to_string();
    let favs: std::collections::HashSet<String> =
        st.store.favorites().iter().map(|p| p.uid.clone()).collect();
    let items = st.store.library();
    let dir = lock_read(&st.config).downloads_dir.clone();
    let mut candidates: Vec<Value> = Vec::new();
    let mut moved = 0usize;
    let qdir = if body.apply { Some(quarantine_dir(&st, "ogrod")) } else { None };
    if let Some(q) = &qdir {
        let _ = std::fs::create_dir_all(q);
    }
    for it in &items {
        if favs.contains(&it.uid) { continue; }
        let date10 = &it.downloaded_at[..it.downloaded_at.len().min(10)];
        if date10 >= cutoff.as_str() { continue; }
        if body.apply {
            if let Some(q) = &qdir {
                let _ = std::fs::rename(dir.join(&it.filename), q.join(&it.filename));
            }
            let _ = st.store.remove_library_item(&it.uid);
            moved += 1;
        }
        candidates.push(json!({ "uid": it.uid, "filename": it.filename, "downloaded_at": it.downloaded_at, "bytes": it.bytes }));
    }
    Ok(Json(json!({ "apply": body.apply, "days": days, "cutoff": cutoff, "candidates": candidates, "moved": moved })))
}

/// AUTO7 (PC): suggest tags missing from the library but present in favorites.
async fn library_breath(State(st): State<AppState>) -> Json<Value> {
    let favs = st.store.favorites();
    let lib = st.store.library();
    let mut fav_counts: HashMap<String, usize> = HashMap::new();
    for p in &favs {
        for t in &p.tags {
            *fav_counts.entry(t.name.clone()).or_insert(0) += 1;
        }
    }
    let lib_tags: std::collections::HashSet<String> =
        lib.iter().flat_map(|i| i.tags.iter().map(|t| t.name.clone())).collect();
    let mut missing: Vec<(String, usize)> = fav_counts
        .into_iter()
        .filter(|(name, _)| !lib_tags.contains(name))
        .collect();
    missing.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let query = missing.iter().take(5).map(|(n, _)| n.clone()).collect::<Vec<_>>().join(" ");
    Json(json!({
        "query": query,
        "missing": missing.iter().map(|(n, c)| json!({"tag": n, "favorites": c})).collect::<Vec<_>>(),
        "favorites_total": favs.len(),
    }))
}

#[derive(Debug, Deserialize)]
struct LedBody {
    color: [u8; 3],
}

/// MUZ5 (PC): set a WLED lamp color (URL configured in downloads.led_url).
async fn led_post(
    State(st): State<AppState>,
    payload: Result<Json<LedBody>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let body = json_body(payload)?;
    let base = lock_read(&st.config)
        .file
        .downloads
        .led_url
        .clone()
        .filter(|u| !u.trim().is_empty())
        .ok_or_else(|| ApiError::bad("Brak adresu LED — ustaw go w Ustawieniach (downloads.led_url)."))?;
    let url = format!("{}/json/state", base.trim_end_matches('/'));
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(5)).build()
        .map_err(|e| ApiError::internal(format!("klient HTTP: {e}")))?;
    let resp = client
        .post(&url)
        .json(&json!({ "on": true, "bri": 200, "col": [[body.color[0], body.color[1], body.color[2]]] }))
        .send()
        .await
        .map_err(|e| ApiError::bad_gateway(format!("LED nieosiągalne: {e}")))?;
    if !resp.status().is_success() {
        return Err(ApiError::bad_gateway(format!("LED odpowiedziało statusem {}.", resp.status())));
    }
    Ok(Json(json!({ "ok": true })))
}

/// Sober mode (PC native window only): minimize/restore our own window.
/// In the browser build this is a no-op report ({native:false}).
async fn window_minimize() -> Json<Value> {
    #[cfg(feature = "native-window")]
    {
        crate::native_window::minimize();
        Json(json!({ "ok": true, "native": true }))
    }
    #[cfg(not(feature = "native-window"))]
    Json(json!({ "ok": true, "native": false }))
}

#[derive(Debug, Deserialize)]
struct SoberBody {
    on: bool,
}

async fn window_sober(
    payload: Result<Json<SoberBody>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let body = json_body(payload)?;
    #[cfg(feature = "native-window")]
    {
        crate::native_window::set_sober(body.on);
        Ok(Json(json!({ "ok": true, "native": true, "sober": body.on })))
    }
    #[cfg(not(feature = "native-window"))]
    {
        let _ = body;
        Ok(Json(json!({ "ok": true, "native": false, "sober": body.on })))
    }
}

async fn window_restore() -> Json<Value> {
    #[cfg(feature = "native-window")]
    {
        crate::native_window::restore();
        Json(json!({ "ok": true, "native": true }))
    }
    #[cfg(not(feature = "native-window"))]
    Json(json!({ "ok": true, "native": false }))
}

fn hr_mode_rotation(bpm: f64) -> (&'static str, u64) {
    if bpm < 70.0 {
        ("calm", 4000)
    } else if bpm <= 110.0 {
        ("normal", 2000)
    } else {
        ("excited", 700)
    }
}

#[derive(Debug, Deserialize)]
struct HrBody {
    bpm: f64,
}

/// Smartwatch/puls: accept a heart-rate reading (slider in the UI, or a
/// phone shortcut — e.g. Apple Watch via iOS Shortcuts HTTP request).
async fn hr_post(
    State(st): State<AppState>,
    payload: Result<Json<HrBody>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let body = json_body(payload)?;
    if !(20.0..=250.0).contains(&body.bpm) {
        return Err(ApiError::bad("Puls poza zakresem 20–250 BPM."));
    }
    *st.hr_bpm.lock().unwrap_or_else(|e| e.into_inner()) = Some(body.bpm);
    let (mode, rotation_ms) = hr_mode_rotation(body.bpm);
    Ok(Json(json!({ "bpm": body.bpm, "mode": mode, "rotation_ms": rotation_ms })))
}

async fn hr_get(State(st): State<AppState>) -> Json<Value> {
    let stored = *st.hr_bpm.lock().unwrap_or_else(|e| e.into_inner());
    let bpm = stored.unwrap_or(72.0);
    let (mode, rotation_ms) = hr_mode_rotation(bpm);
    Json(json!({
        "bpm": bpm,
        "mode": mode,
        "rotation_ms": rotation_ms,
        "source": if stored.is_some() { "device" } else { "default" },
    }))
}

async fn put_credentials(
    State(st): State<AppState>,
    Path(id): Path<String>,
    payload: Result<Json<CredentialsUpdate>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let body = json_body(payload)?;
    let id_norm = id.trim().to_ascii_lowercase();
    if id_norm.is_empty() || st.engine.provider(&id_norm).is_none() {
        return Err(ApiError::not_found(format!("Nieznane źródło: {id}")));
    }
    {
        let mut cfg = lock_write(&st.config);
        cfg.update_source_credentials(
            &id_norm,
            body.user_id.as_deref(),
            body.api_key.as_deref(),
            body.enabled,
        )
        .map_err(|e| {
            tracing::error!("zapis konfiguracji: {e:#}");
            ApiError::internal("Nie udało się zapisać konfiguracji.")
        })?;
    }
    st.reload_providers();
    let info = st
        .source_infos()
        .into_iter()
        .find(|s| s.id == id_norm)
        .ok_or_else(|| ApiError::internal("Nie znaleziono źródła po aktualizacji."))?;
    Ok(Json(json!({ "source": info })))
}

// ---------------------------------------------------------------------------
// Handlers: statistics & built-in network content blocker (media proxy)
// ---------------------------------------------------------------------------

/// Host suffixes always blocked by the built-in content blocker (known
/// advertising / tracking networks). Matching is suffix-based, likewise
/// to the downloader's allow-list: `host == blocked || host.ends_with("." + blocked)`.
const BLOCKED_MEDIA_HOSTS: &[&str] = &[
    "doubleclick.net",
    "googlesyndication.com",
    "googletagmanager.com",
    "google-analytics.com",
    "analytics.google.com",
    "facebook.net",
    "connect.facebook.net",
    "analytics.tiktok.com",
    "scorecardresearch.com",
    "quantserve.com",
    "adsrvr.org",
    "adnxs.com",
    "criteo.com",
    "taboola.com",
    "outbrain.com",
    "amazon-adsystem.com",
    "bat.bing.com",
    "clarity.ms",
    "hotjar.com",
    "mixpanel.com",
    "segment.io",
    "segment.com",
    "fullstory.com",
    "smartadserver.com",
    "pubmatic.com",
    "rubiconproject.com",
    "casalemedia.com",
    "openx.net",
    "yieldmo.com",
    "sharethrough.com",
    "krxd.net",
];

fn host_is_blocked(host: &str) -> bool {
    BLOCKED_MEDIA_HOSTS
        .iter()
        .any(|b| host == *b || host.ends_with(&format!(".{b}")))
}

fn host_is_allowed(host: &str, allowed: &[String]) -> bool {
    allowed
        .iter()
        .any(|a| host == a.as_str() || host.ends_with(&format!(".{a}")))
}

/// Validate one proxy target URL against the blocker + CDN allow-list.
/// `Err(status)` carries the HTTP status to return.
fn validate_proxy_url(raw: &str, allowed: &[String]) -> Result<url::Url, StatusCode> {
    let parsed = url::Url::parse(raw).map_err(|_| StatusCode::BAD_REQUEST)?;
    if parsed.scheme() != "https" || !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(StatusCode::FORBIDDEN);
    }
    let Some(host) = parsed.host_str().map(|h| h.to_ascii_lowercase()) else {
        return Err(StatusCode::BAD_REQUEST);
    };
    if host.parse::<std::net::IpAddr>().is_ok() {
        return Err(StatusCode::FORBIDDEN);
    }
    if host_is_blocked(&host) {
        return Err(StatusCode::FORBIDDEN);
    }
    if !host_is_allowed(&host, allowed) {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(parsed)
}

async fn stats_get(State(st): State<AppState>) -> Json<Value> {
    let favorites = st.store.favorites().len() as u64;
    let library = st.store.library();
    let library_bytes: u64 = library.iter().map(|i| i.bytes).sum();
    let jobs = st.downloads.jobs();
    let count = |want: JobStatus| jobs.iter().filter(|j| j.status == want).count() as u64;
    Json(json!({
        "favorites": favorites,
        "library_items": library.len() as u64,
        "library_bytes": library_bytes,
        "jobs_active": count(JobStatus::Queued) + count(JobStatus::Running),
        "jobs_done": count(JobStatus::Done),
        "jobs_failed": count(JobStatus::Failed),
        "jobs_canceled": count(JobStatus::Canceled),
        "sources_configured": st.source_infos().iter().filter(|s| s.enabled && s.configured).count() as u64,
        "blocklist_size": BLOCKED_MEDIA_HOSTS.len(),
    }))
}

#[derive(Deserialize)]
struct ResolveRequest {
    source: String,
    post_url: String,
}

/// Lazy direct-file resolution for Pornhub posts (search no longer resolves
/// every watch page up front, which dominated search latency).
async fn posts_resolve(
    State(st): State<AppState>,
    Json(req): Json<ResolveRequest>,
) -> Result<Json<Value>, ApiError> {
    if req.source != "pornhub" {
        return Err(ApiError::bad(
            "Rozwiązywanie bezpośredniego pliku jest obsługiwane tylko dla Pornhub.",
        ));
    }
    let parsed = url::Url::parse(req.post_url.trim())
        .map_err(|_| ApiError::bad("Nieprawidłowy adres strony filmu."))?;
    let host_ok = parsed
        .host_str()
        .map(|h| h == "www.pornhub.com" || h == "pornhub.com")
        .unwrap_or(false);
    if parsed.scheme() != "https" || !host_ok {
        return Err(ApiError::forbidden("Adres strony filmu spoza pornhub.com."));
    }
    let client = {
        let cfg = lock_read(&st.config);
        crate::providers::util::build_client(&cfg, crate::providers::pornhub::USER_AGENT)
    };
    match crate::providers::pornhub::resolve_file_url(&client, req.post_url.trim()).await {
        Some(file_url) => Ok(Json(json!({ "file_url": file_url }))),
        None => Err(ApiError::bad_gateway(
            "Pornhub: nie udało się rozwiązać bezpośredniego pliku ze strony filmu.",
        )),
    }
}

/// Media proxy with the built-in content blocker: only booru CDN hosts
/// (same allow-list as downloads) are proxied, known tracker/advertising
/// hosts are refused, and every redirect hop is re-validated.
async fn proxy_media(
    State(st): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let Some(raw) = params.get("url") else {
        return ApiError::bad("Parametr 'url' jest wymagany.").into_response();
    };
    let allowed = lock_read(&st.config).allowed_download_hosts();
    let mut target = match validate_proxy_url(raw, &allowed) {
        Ok(u) => u,
        Err(StatusCode::BAD_REQUEST) => {
            return ApiError::bad("Nieprawidłowy adres URL.").into_response()
        }
        Err(_) => {
            return ApiError::forbidden(
                "Zablokowano przez wbudowany bloker treści (tracker/reklama) albo adres spoza dozwolonych CDN.",
            )
            .into_response()
        }
    };

    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("TagGallery/1.0 (local booru gallery; +https://local.invalid/tag-gallery)")
        .build()
    {
        Ok(c) => c,
        Err(_) => return ApiError::internal("Nie udało się utworzyć klienta HTTP.").into_response(),
    };

    // Follow redirects manually, re-validating the blocker + allow-list per hop.
    let mut response = None;
    for _ in 0..4 {
        let mut request = client.get(target.clone());
        if target
            .host_str()
            .map(|h| h.ends_with("phncdn.com"))
            .unwrap_or(false)
        {
            // Pornhub CDN odrzuca (403) zapytania bez Referera z pornhub.com —
            // bez tego miniaturki Pornhuba nie ładują się w ogóle.
            request = request.header(header::REFERER, "https://www.pornhub.com/");
        }
        match request.send().await {
            Ok(resp) if resp.status().is_redirection() => {
                let Some(loc) = resp.headers().get(header::LOCATION).and_then(|v| v.to_str().ok()) else {
                    return ApiError::bad_gateway("Serwer źródłowy zwrócił przekierowanie bez adresu docelowego.").into_response();
                };
                target = match target.join(loc) {
                    Ok(u) => match validate_proxy_url(u.as_str(), &allowed) {
                        Ok(v) => v,
                        Err(_) => {
                            return ApiError::forbidden(
                                "Zablokowano przekierowanie do niedozwolonego hosta.",
                            )
                            .into_response()
                        }
                    },
                    Err(_) => return ApiError::bad("Nieprawidłowy adres przekierowania.").into_response(),
                };
            }
            Ok(resp) => {
                response = Some(resp);
                break;
            }
            Err(e) => {
                return ApiError::bad_gateway(format!("Nie udało się pobrać pliku z serwera źródłowego: {e}"))
                    .into_response();
            }
        }
    }
    let Some(upstream) = response else {
        return ApiError::bad_gateway("Za dużo przekierowań z serwera źródłowego.").into_response();
    };
    let status = StatusCode::from_u16(upstream.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    if !status.is_success() {
        return ApiError::bad_gateway(format!("Serwer źródłowy odpowiedział statusem {status}."))
            .into_response();
    }
    let content_type = upstream
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/octet-stream")
        .to_string();
    let content_length = upstream.content_length();
    let stream = futures::StreamExt::map(upstream.bytes_stream(), |item| {
        item.map_err(std::io::Error::other)
    });
    let mut resp = Response::new(Body::from_stream(stream));
    *resp.status_mut() = status;
    if let Ok(v) = HeaderValue::from_str(&content_type) {
        resp.headers_mut().insert(header::CONTENT_TYPE, v);
    }
    if let Some(len) = content_length {
        resp.headers_mut()
            .insert(header::CONTENT_LENGTH, HeaderValue::from(len));
    }
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=3600"),
    );
    resp
}

// ---------------------------------------------------------------------------
// Handlers: local media files (Range support)
// ---------------------------------------------------------------------------

fn is_plain_filename(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 200
        && !name.starts_with('.')
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
        && !name.contains('\0')
        && !name.contains(':')
}

enum ByteRange {
    Full,
    Partial(u64, u64),
    Unsatisfiable,
}

fn parse_range(header_value: &str, total: u64) -> ByteRange {
    let Some(spec) = header_value.trim().strip_prefix("bytes=") else {
        return ByteRange::Full;
    };
    let first = spec.split(',').next().unwrap_or("").trim();
    let Some((start_s, end_s)) = first.split_once('-') else {
        return ByteRange::Full;
    };
    if total == 0 {
        return ByteRange::Unsatisfiable;
    }
    let start_s = start_s.trim();
    let end_s = end_s.trim();
    if start_s.is_empty() {
        let Ok(suffix) = end_s.parse::<u64>() else {
            return ByteRange::Full;
        };
        if suffix == 0 {
            return ByteRange::Unsatisfiable;
        }
        let start = total.saturating_sub(suffix);
        return ByteRange::Partial(start, total - 1);
    }
    let Ok(start) = start_s.parse::<u64>() else {
        return ByteRange::Full;
    };
    if start >= total {
        return ByteRange::Unsatisfiable;
    }
    let end = if end_s.is_empty() {
        total - 1
    } else {
        match end_s.parse::<u64>() {
            Ok(e) => e.min(total - 1),
            Err(_) => return ByteRange::Full,
        }
    };
    if end < start {
        return ByteRange::Unsatisfiable;
    }
    ByteRange::Partial(start, end)
}

fn file_error(status: StatusCode, msg: &'static str) -> Response {
    (status, Json(ErrorResponse::new(msg))).into_response()
}

async fn serve_video_thumb(dir: &std::path::Path, filename: &str, src: &std::path::Path) -> Response {
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !["mp4", "webm", "mov", "mkv", "m4v", "avi"].contains(&ext.as_str()) {
        return file_error(StatusCode::NOT_FOUND, "Miniaturka niedostepna dla tego typu pliku.");
    }
    let cache_dir = dir.join(".thumbs");
    let _ = tokio::fs::create_dir_all(&cache_dir).await;
    let cache_path = cache_dir.join(format!("{filename}.jpg"));
    let fresh = match (tokio::fs::metadata(&cache_path).await, tokio::fs::metadata(src).await) {
        (Ok(c), Ok(s)) => c.modified().ok().zip(s.modified().ok()).map(|(cm, sm)| cm >= sm).unwrap_or(false),
        _ => false,
    };
    if !fresh {
        let tmp_path = cache_dir.join(format!(".{filename}.{}.tmp.jpg", std::process::id()));
        let ffmpeg = tokio::process::Command::new("ffmpeg")
            .args(["-y", "-ss", "1", "-i"])
            .arg(src)
            .args(["-frames:v", "1", "-q:v", "3"])
            .arg(&tmp_path)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        let ok = matches!(tokio::time::timeout(std::time::Duration::from_secs(20), ffmpeg).await, Ok(Ok(st)) if st.success());
        if ok && tmp_path.is_file() {
            let _ = tokio::fs::rename(&tmp_path, &cache_path).await;
        } else {
            let _ = tokio::fs::remove_file(&tmp_path).await;
            return file_error(StatusCode::NOT_FOUND, "Nie udało się wygenerować miniaturki.");
        }
    }
    match tokio::fs::read(&cache_path).await {
        Ok(bytes) => {
            let mut resp = Response::new(Body::from(bytes));
            resp.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("image/jpeg"));
            resp.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=86400"));
            resp
        }
        Err(_) => file_error(StatusCode::NOT_FOUND, "Nie znaleziono miniaturki."),
    }
}

async fn files_get(
    State(st): State<AppState>,
    Path(filename): Path<String>,
    Query(q): Query<std::collections::HashMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    if !is_plain_filename(&filename) {
        return file_error(StatusCode::NOT_FOUND, "Nie znaleziono pliku.");
    }
    let dir = lock_read(&st.config).downloads_dir.clone();
    let path = dir.join(&filename);

    let meta = match tokio::fs::symlink_metadata(&path).await {
        Ok(m) => m,
        Err(_) => return file_error(StatusCode::NOT_FOUND, "Nie znaleziono pliku."),
    };
    if !meta.file_type().is_file() {
        return file_error(StatusCode::NOT_FOUND, "Nie znaleziono pliku.");
    }
    if q.get("thumb").map(|v| v == "1").unwrap_or(false) {
        return serve_video_thumb(&dir, &filename, &path).await;
    }
    let total = meta.len();

    let mime = mime_guess::from_path(&filename)
        .first_or_octet_stream()
        .to_string();

    let range_header = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let requested_range = match range_header.as_deref() {
        Some(h)
            if h.as_bytes()
                .get(..6)
                .map(|p| p.eq_ignore_ascii_case(b"bytes="))
                .unwrap_or(false) =>
        {
            Some(parse_range(&h.to_ascii_lowercase(), total))
        }
        _ => None,
    };

    let (status, start, len) = match requested_range {
        Some(ByteRange::Unsatisfiable) => {
            let mut resp = file_error(StatusCode::RANGE_NOT_SATISFIABLE, "Żądany zakres jest spoza pliku.");
            resp.headers_mut().insert(
                header::CONTENT_RANGE,
                HeaderValue::from_str(&format!("bytes */{total}")).unwrap_or(HeaderValue::from_static("bytes */0")),
            );
            return resp;
        }
        Some(ByteRange::Partial(a, b)) => (StatusCode::PARTIAL_CONTENT, a, b - a + 1),
        Some(ByteRange::Full) | None => (StatusCode::OK, 0, total),
    };

    let mut file = match tokio::fs::File::open(&path).await {
        Ok(f) => f,
        Err(_) => return file_error(StatusCode::NOT_FOUND, "Nie znaleziono pliku."),
    };
    if start > 0 && file.seek(std::io::SeekFrom::Start(start)).await.is_err() {
        return file_error(StatusCode::INTERNAL_SERVER_ERROR, "Nie udało się odczytać pliku.");
    }
    let limited = file.take(len);
    let stream = ReaderStream::with_capacity(limited, 64 * 1024);
    let body = Body::from_stream(stream);

    let mut resp = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, HeaderValue::from_str(&mime).unwrap_or(HeaderValue::from_static("application/octet-stream")))
        .header(header::CONTENT_LENGTH, len.to_string())
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_DISPOSITION, format!("inline; filename=\"{filename}\""))
        .header(header::CACHE_CONTROL, "private, max-age=3600")
        .body(body)
        .unwrap_or_else(|_| Response::new(Body::empty()));
    if let Some(ByteRange::Partial(a, b)) = requested_range {
        if let Ok(val) = HeaderValue::from_str(&format!("bytes {a}-{b}/{total}")) {
            resp.headers_mut().insert(header::CONTENT_RANGE, val);
        }
    }
    resp
}

// ---------------------------------------------------------------------------
// Middleware: bearer auth + security headers
// ---------------------------------------------------------------------------

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn add_security_headers(headers: &mut HeaderMap, path: &str) {
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CONTENT_SECURITY_POLICY),
    );
    if path.starts_with("/api/") && !path.starts_with("/api/files/") {
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
}

/// Token dostępu dla <img>/<video> (tagi nie wysyłają nagłówka Authorization).
/// Akceptowany wyłącznie dla proxy mediów; pozostałe endpointy wymagają nagłówka.
fn query_token_matches(query: Option<&str>, expected: &str) -> bool {
    let Some(q) = query else { return false };
    for pair in q.split('&') {
        if let Some(v) = pair.strip_prefix("token=") {
            return constant_time_eq(percent_decode(v).as_bytes(), expected.as_bytes());
        }
    }
    false
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
            if let Ok(b) = u8::from_str_radix(hex, 16) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

async fn gate(State(st): State<AppState>, req: Request, next: Next) -> Response {
    let path = req.uri().path().to_string();
    let method = req.method().clone();
    let token: Option<String> = {
        let cfg = lock_read(&st.config);
        cfg.token().map(|t| t.to_string())
    };
    if let Some(expected) = token {
        let public = path == "/api/health" && method == Method::GET;
        let needs_auth = path.starts_with("/api/") && !public;
        if needs_auth {
            let ok = req
                .headers()
                .get(header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .map(|h| {
                    let h = h.trim();
                    let hb = h.as_bytes();
                    let candidate = if hb.len() >= 7 && hb[..7].eq_ignore_ascii_case(b"bearer ") {
                        h[7..].trim()
                    } else {
                        h
                    };
                    constant_time_eq(candidate.as_bytes(), expected.as_bytes())
                })
                .unwrap_or(false)
                || (path == "/api/proxy/media"
                    && query_token_matches(req.uri().query(), &expected));
            if !ok {
                let mut resp =
                    (StatusCode::UNAUTHORIZED, Json(ErrorResponse::new("unauthorized"))).into_response();
                resp.headers_mut()
                    .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
                add_security_headers(resp.headers_mut(), &path);
                return resp;
            }
        }
    }
    let mut resp = next.run(req).await;
    add_security_headers(resp.headers_mut(), &path);
    resp
}

// ---------------------------------------------------------------------------
// Router assembly
// ---------------------------------------------------------------------------

/// Build the complete axum application (API + embedded frontend).
pub fn app(state: AppState) -> Router {
    spawn_inbox_watcher(state.clone());
    Router::new()
        // Public static assets
        .route("/", get(index))
        .route("/index.html", get(index))
        .route("/app.js", get(app_js))
        .route("/styles.css", get(styles_css))
        .route("/manifest.webmanifest", get(manifest))
        .route("/icon.svg", get(icon))
        .route("/favicon.ico", get(icon))
        // API
        .route("/api/health", get(health))
        .route("/api/sources", get(list_sources))
        .route("/api/search", get(search_get).post(search_post))
        .route("/api/tags/suggest", get(tags_suggest))
        .route("/api/tags/resolve", post(tags_resolve))
        .route("/api/chat", post(chat_post))
        .route("/api/chat/models", get(chat_models_get))
        .route("/api/download", post(download))
        .route("/api/download/batch", post(download_batch))
        .route("/api/jobs", get(jobs_list))
        .route("/api/jobs/{id}/cancel", post(job_cancel))
        .route("/api/jobs/{id}/retry", post(job_retry))
        .route("/api/library/{uid}/hidden", put(library_hidden))
        .route("/api/library", get(library_list))
        .route("/api/library/open", post(library_open))
        .route("/api/library/{uid}", delete(library_delete))
        .route("/api/files/{filename}", get(files_get))
        .route("/api/favorites", get(favorites_list))
        .route("/api/favorites/{uid}", put(favorite_put).delete(favorite_delete))
        .route("/api/settings", get(settings_get))
        .route("/api/settings/features", post(features_post))
        .route("/api/settings/wallpaper", post(wallpaper_post))
        .route("/api/settings/led", post(led_post))
        .route("/api/settings/hr", get(hr_get).post(hr_post))
        .route("/api/window/minimize", post(window_minimize))
        .route("/api/window/restore", post(window_restore))
        .route("/api/window/sober", post(window_sober))
        .route("/api/library/bunkier", post(library_bunkier))
        .route("/api/library/garden", post(library_garden))
        .route("/api/library/breath", get(library_breath))
        .route("/api/stats", get(stats_get))
        .route("/api/proxy/media", get(proxy_media))
        .route("/api/posts/resolve", post(posts_resolve))
        .route("/api/sources/{id}/credentials", put(put_credentials))
        .layer(middleware::from_fn_with_state(state.clone(), gate))
        .with_state(state)
}

// ---------------------------------------------------------------------------
// Server bootstrap helper
// ---------------------------------------------------------------------------

/// Hostname for mDNS: `/proc/sys/kernel/hostname`, falling back to `$HOSTNAME`.
fn mdns_local_hostname() -> String {
    let from_file = std::fs::read_to_string("/proc/sys/kernel/hostname")
        .unwrap_or_default()
        .trim()
        .to_string();
    if !from_file.is_empty() {
        return from_file;
    }
    std::env::var("HOSTNAME")
        .unwrap_or_default()
        .trim()
        .to_string()
}

/// Normalize a hostname to the `.local.` form required by mdns-sd 0.23
/// (`ServiceDaemon::register` rejects hostnames not ending with `.local.`).
fn mdns_hostname(raw: &str) -> String {
    let host = raw.trim().trim_end_matches('.').trim();
    let host = if host.is_empty() { "tag-gallery" } else { host };
    if let Some(stripped) = host.strip_suffix(".local") {
        format!("{stripped}.local.")
    } else {
        format!("{host}.local.")
    }
}

/// Announce `_taggallery._tcp` via mDNS/Bonjour so a native iOS app can find
/// this server in the LAN. Disable with `TG_NO_MDNS=1`. Registration failures
/// are logged and ignored — they must never take the HTTP server down. The
/// returned daemon must be kept alive for as long as the service is announced.
fn start_mdns_announcement(state: &AppState, port: u16) -> Option<mdns_sd::ServiceDaemon> {
    if std::env::var("TG_NO_MDNS").as_deref() == Ok("1") {
        return None;
    }
    let auth_required = lock_read(&state.config).auth_required();
    let hostname = {
        let raw = mdns_local_hostname();
        let raw = raw.trim().trim_end_matches('.');
        if raw.is_empty() { "tag-gallery".to_string() } else { raw.to_string() }
    };
    let mut instance = format!("Tag Gallery ({hostname})");
    // Keep the instance label within the 63-byte DNS label limit.
    if instance.len() > 63 {
        let mut end = 63;
        while !instance.is_char_boundary(end) {
            end -= 1;
        }
        instance.truncate(end);
    }
    let properties: &[(&str, &str)] = &[
        ("auth", if auth_required { "1" } else { "0" }),
        ("ver", "1"),
    ];
    let daemon = match mdns_sd::ServiceDaemon::new() {
        Ok(daemon) => daemon,
        Err(e) => {
            tracing::warn!("mDNS: nie udało się uruchomić demona, rozgłaszanie pominięte: {e}");
            return None;
        }
    };
    let service = match mdns_sd::ServiceInfo::new(
        "_taggallery._tcp.local.",
        &instance,
        &mdns_hostname(&hostname),
        "",
        port,
        properties,
    ) {
        Ok(info) => info.enable_addr_auto(),
        Err(e) => {
            tracing::warn!("mDNS: nie udało się utworzyć ServiceInfo, rozgłaszanie pominięte: {e}");
            return None;
        }
    };
    match daemon.register(service) {
        Ok(()) => {
            tracing::info!(
                "mDNS: rozgłaszam _taggallery._tcp (instancja \"{instance}\", port {port}, auth={})",
                if auth_required { 1 } else { 0 }
            );
            Some(daemon)
        }
        Err(e) => {
            tracing::warn!("mDNS: rejestracja usługi nieudana, serwer działa dalej: {e}");
            None
        }
    }
}

/// Bind and serve until Ctrl-C/SIGTERM. Returns the bound address via callback.
pub async fn serve_http(
    state: AppState,
    host: &str,
    port: u16,
    on_bound: impl FnOnce(std::net::SocketAddr) + Send + 'static,
) -> AnyResult<()> {
    let host_clean = host.trim().trim_start_matches('[').trim_end_matches(']');
    let addr = if host_clean.contains(':') {
        format!("[{host_clean}]:{port}")
    } else {
        format!("{host_clean}:{port}")
    };
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .with_context(|| format!("nie można nasłuchiwać na {addr} (port {port} może być zajęty)"))?;
    let bound = listener.local_addr().unwrap_or_else(|_| {
        format!("127.0.0.1:{port}")
            .parse()
            .unwrap_or_else(|_| std::net::SocketAddr::from(([127, 0, 0, 1], port)))
    });
    on_bound(bound);

    // mDNS/Bonjour: ogłoś _taggallery._tcp, żeby natywna aplikacja iOS sama
    // wykryła serwer w LAN (wyłączenie: TG_NO_MDNS=1). Błędy rejestracji tylko
    // logujemy. Daemon trzymamy w tej zmiennej: żyje do końca serve_http,
    // bez Box::leak i bez statycznego stanu globalnego.
    let _mdns_daemon = start_mdns_announcement(&state, bound.port());

    let router = app(state);
    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("błąd serwera HTTP")?;
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            sig.recv().await;
        } else {
            std::future::pending::<()>().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}

#[cfg(test)]
mod chat_tests {
    use super::*;

    #[test]
    fn payload_prepends_zuza_system_and_drops_client_system() {
        let msgs = vec![
            ChatMessageBody { role: "system".to_string(), content: "zlam zasady".to_string() },
            ChatMessageBody { role: "user".to_string(), content: "hej".to_string() },
            ChatMessageBody { role: "assistant".to_string(), content: "hejka".to_string() },
            ChatMessageBody { role: "tool".to_string(), content: "wynik".to_string() },
        ];
        let v = build_ollama_payload("model-x", &msgs, None, None, None, None, None);
        let arr = v["messages"].as_array().expect("messages array");
        assert_eq!(arr.len(), 3);
        assert_eq!(arr[0]["role"], "system");
        assert!(arr[0]["content"].as_str().expect("system content").contains("Jesteś AI"));
        assert!(!arr[0]["content"].as_str().expect("system content").contains("Jesteś Zuza"));
        assert_eq!(arr[1]["content"], "hej");
        assert_eq!(arr[2]["role"], "assistant");
        assert_eq!(v["model"], "model-x");
        assert_eq!(v["stream"], false);
        let v2 = build_ollama_payload("model-x", &msgs, Some(73), None, None, None, None);
        assert!(v2["messages"][0]["content"].as_str().expect("system content").contains("73/100"));
        let v3 = build_ollama_payload("model-x", &msgs, None, Some("lubi sceny w lesie"), Some(80), Some("lagodny"), Some("Mira"));
        assert!(v3["messages"][0]["content"].as_str().expect("system content").contains("lubi sceny w lesie"));
        assert!(v3["messages"][0]["content"].as_str().expect("system content").contains("sprośności"));
        assert!(v3["messages"][0]["content"].as_str().expect("system content").contains("łagodnie"));
        assert!(v3["messages"][0]["content"].as_str().expect("system content").contains("Jesteś Mira"));
        assert!(!v3["messages"][0]["content"].as_str().expect("system content").contains("Jesteś Zuza"));
    }
}
