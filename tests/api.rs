//! Integration tests for the HTTP server (offline: no external network needed).
//!
//! They exercise routing, auth, validation, persistence, file serving and the
//! embedded frontend assets through the real axum router.

use axum::body::{Body, Bytes};
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tag_gallery::config::Config;
use tag_gallery::model::{
    make_uid, DownloadedItem, MediaType, Post, Rating, SourceInfo, Tag, TagKind,
};
use tag_gallery::server::{app, AppState};
use tower::ServiceExt;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn test_state(dir: &std::path::Path) -> AppState {
    AppState::new(Config::for_tests(dir)).expect("AppState::new")
}

fn get(path: &str) -> Request<Body> {
    Request::builder()
        .method(Method::GET)
        .uri(path)
        .body(Body::empty())
        .unwrap()
}

fn get_with(path: &str, header_name: &str, header_value: &str) -> Request<Body> {
    Request::builder()
        .method(Method::GET)
        .uri(path)
        .header(header_name, header_value)
        .body(Body::empty())
        .unwrap()
}

fn json_req(method: Method, path: &str, body: &Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn json_req_with(method: Method, path: &str, body: &Value, header_name: &str, header_value: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header_name, header_value)
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn empty_req(method: Method, path: &str) -> Request<Body> {
    Request::builder().method(method).uri(path).body(Body::empty()).unwrap()
}

async fn send_raw(state: &AppState, req: Request<Body>) -> (StatusCode, HeaderMap, Bytes) {
    let resp = app(state.clone()).oneshot(req).await.expect("oneshot");
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = resp
        .into_body()
        .collect()
        .await
        .expect("collect body")
        .to_bytes();
    (status, headers, bytes)
}

async fn send_json(state: &AppState, req: Request<Body>) -> (StatusCode, HeaderMap, Value) {
    let (status, headers, bytes) = send_raw(state, req).await;
    let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, headers, value)
}

fn sample_post(uid: &str) -> Post {
    let (source, id) = uid.split_once(':').unwrap_or(("e621", uid));
    Post {
        uid: make_uid(source, id),
        source: source.to_string(),
        source_label: source.to_string(),
        id: id.to_string(),
        post_url: format!("https://e621.net/posts/{id}"),
        file_url: format!("https://static1.e621.net/data/aa/bb/sample_{id}.jpg"),
        preview_url: format!("https://static1.e621.net/data/preview/aa/bb/sample_{id}.jpg"),
        sample_url: None,
        media_type: MediaType::Image,
        file_ext: "jpg".to_string(),
        width: 1200,
        height: 1600,
        duration_ms: None,
        file_size: Some(123_456),
        rating: Rating::Safe,
        score: Some(25),
        favorites_count: Some(3),
        tags: vec![
            Tag::general("1girl"),
            Tag::new("some_artist", TagKind::Artist),
        ],
        created_at: Some("2026-12-26T10:00:00Z".to_string()),
        source_url: None,
        md5: Some("0123456789abcdef0123456789abcdef".to_string()),
    }
}

fn sample_library_item(uid: &str, filename: &str, bytes: u64) -> DownloadedItem {
    let post = sample_post(uid);
    DownloadedItem {
        uid: post.uid.clone(),
        source: post.source.clone(),
        source_label: post.source_label.clone(),
        post_id: post.id.clone(),
        filename: filename.to_string(),
        bytes,
        media_type: post.media_type,
        file_ext: post.file_ext.clone(),
        width: post.width,
        height: post.height,
        duration_ms: None,
        post_url: post.post_url.clone(),
        file_url: post.file_url.clone(),
        preview_url: Some(post.preview_url.clone()),
        downloaded_at: "2026-12-26T12:00:00.000Z".to_string(),
        rating: post.rating,
        tags: post.tags.clone(),
        md5: post.md5.clone(),
    }
}

// ---------------------------------------------------------------------------
// Public endpoints & static assets
// ---------------------------------------------------------------------------

#[tokio::test]
async fn health_is_public_and_reports_sources() {
    let dir = tempfile::tempdir().unwrap();
    let state = test_state(dir.path());
    let (status, headers, body) = send_json(&state, get("/api/health")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "ok");
    assert_eq!(body["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(body["auth_required"], false);
    assert_eq!(body["age_gate"], true);
    // Loopback without token → downloads dir is shown.
    assert!(body["downloads_dir"].as_str().unwrap().ends_with("downloads"));
    let configured: Vec<&str> = body["sources_configured"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    for id in ["e621", "danbooru", "safebooru", "konachan", "yandere"] {
        assert!(configured.contains(&id), "missing configured source {id}");
    }
    assert!(!configured.contains(&"rule34"));
    assert!(!configured.contains(&"gelbooru"));
    assert!(headers.get("x-content-type-options").is_some());
    assert!(headers.get("content-security-policy").is_some());
    assert_eq!(headers.get(header::CACHE_CONTROL).unwrap(), "no-store");
}

#[tokio::test]
async fn static_assets_are_served_with_security_headers() {
    let dir = tempfile::tempdir().unwrap();
    let state = test_state(dir.path());

    let cases: [(&str, &str); 6] = [
        ("/", "text/html"),
        ("/app.js", "text/javascript"),
        ("/styles.css", "text/css"),
        ("/manifest.webmanifest", "application/manifest+json"),
        ("/icon.svg", "image/svg+xml"),
        ("/favicon.ico", "image/svg+xml"),
    ];
    for (path, ct) in cases {
        let (status, headers, bytes) = send_raw(&state, get(path)).await;
        assert_eq!(status, StatusCode::OK, "GET {path}");
        let content_type = headers.get(header::CONTENT_TYPE).unwrap().to_str().unwrap();
        assert!(content_type.starts_with(ct), "GET {path}: content-type {content_type}");
        assert!(!bytes.is_empty(), "GET {path}: empty body");
        assert_eq!(headers.get("x-content-type-options").unwrap(), "nosniff");
        assert_eq!(headers.get("x-frame-options").unwrap(), "DENY");
        let csp = headers.get("content-security-policy").unwrap().to_str().unwrap();
        assert!(csp.contains("default-src 'self'"));
        assert!(csp.contains("script-src 'self'"));
    }

    let (_, _, index) = send_raw(&state, get("/")).await;
    let html = String::from_utf8_lossy(&index);
    assert!(html.contains("Tag Gallery"));
    // No inline scripts allowed by CSP.
    assert!(!html.to_lowercase().contains("<script>"));
}

#[tokio::test]
async fn sources_and_settings_list_all_eight_providers() {
    let dir = tempfile::tempdir().unwrap();
    let state = test_state(dir.path());

    let (status, _, body) = send_json(&state, get("/api/sources")).await;
    assert_eq!(status, StatusCode::OK);
    let sources: Vec<SourceInfo> = serde_json::from_value(body["sources"].clone()).unwrap();
    let ids: Vec<&str> = sources.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(
        ids,
        vec!["rule34", "gelbooru", "e621", "danbooru", "safebooru", "konachan", "yandere", "pornhub"]
    );
    let rule34 = &sources[0];
    assert!(rule34.requires_auth && !rule34.configured);
    assert_eq!(rule34.auth_kind, "user_id");
    let e621 = sources.iter().find(|s| s.id == "e621").unwrap();
    assert!(e621.configured && !e621.requires_auth);
    assert_eq!(e621.auth_kind, "login");
    let safebooru = sources.iter().find(|s| s.id == "safebooru").unwrap();
    assert!(safebooru.safe_only);
    let serialized = body.to_string();
    assert!(!serialized.contains("api_key\":\""));

    let (status, _, settings) = send_json(&state, get("/api/settings")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(settings["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(settings["auth_required"], false);
    assert_eq!(settings["age_gate"], true);
    assert_eq!(settings["max_file_mb"], 500);
    assert_eq!(settings["default_limit"], 40);
    assert!(settings["downloads_dir"].as_str().unwrap().ends_with("downloads"));
    assert_eq!(settings["sources"].as_array().unwrap().len(), 8);
}

// ---------------------------------------------------------------------------
// Search validation & offline tag resolution
// ---------------------------------------------------------------------------

#[tokio::test]
async fn search_get_rejects_invalid_parameters() {
    let dir = tempfile::tempdir().unwrap();
    let state = test_state(dir.path());
    let bad_uris = [
        "/api/search?q=1girl&ai=weird",
        "/api/search?q=1girl&limit=0",
        "/api/search?q=1girl&limit=101",
        "/api/search?q=1girl&limit=abc",
        "/api/search?q=1girl&page=0",
        "/api/search?q=1girl&rating=weird",
        "/api/search?q=1girl&media=weird",
        "/api/search?q=1girl&sort=weird",
        "/api/search?q=1girl&min_width=abc",
        "/api/search?q=1girl&min_width=100&max_width=50",
        "/api/search?q=1girl&min_height=100&max_height=50",
        "/api/search?q=1girl&min_duration=10&max_duration=5",
        "/api/search?q=1girl&min_duration=-1",
        "/api/search?q=1girl&min_score=abc",
    ];
    for uri in bad_uris {
        let (status, _, body) = send_json(&state, get(uri)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "URI {uri}");
        assert!(body["error"].as_str().map(|s| !s.is_empty()).unwrap_or(false), "URI {uri} body {body}");
    }
}

#[tokio::test]
async fn search_post_validation_and_blocked_queries_need_no_network() {
    let dir = tempfile::tempdir().unwrap();
    let state = test_state(dir.path());

    // Empty q is browse mode (not an error): with an unknown source it still
    // reaches source validation → 400 "Nieznane źródła", never a q error.
    let (status, _, body) = send_json(
        &state,
        json_req(Method::POST, "/api/search", &json!({"q": "   ", "sources": ["nope"]})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].as_str().unwrap().contains("Nieznane"));

    // Broken JSON → 400 with JSON error body.
    let broken = Request::builder()
        .method(Method::POST)
        .uri("/api/search")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{not json"))
        .unwrap();
    let (status, _, body) = send_json(&state, broken).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].is_string());

    // Unknown source → 400 (validated before any network access).
    let (status, _, body) = send_json(
        &state,
        json_req(Method::POST, "/api/search", &json!({"q": "1girl", "sources": ["nope"]})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].as_str().unwrap().contains("Nieznane"));

    // Blocked-only query resolves to zero tags → empty 200, no network.
    let (status, _, body) = send_json(
        &state,
        json_req(Method::POST, "/api/search", &json!({"q": "loli", "smart": false, "sources": ["e621"]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["items"].as_array().unwrap().len(), 0);
    assert_eq!(body["has_more"], false);
    assert!(body["query"]["notes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n.as_str().unwrap().contains("zablokowany")));

    // Rating filter with an unknown source id is still rejected before any network call.
    let (status, _, body) = send_json(
        &state,
        json_req(
            Method::POST,
            "/api/search",
            &json!({"q": "1girl", "ratings": ["safe"], "sources": ["nope"]}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].as_str().unwrap().contains("Nieznane"));
}

#[tokio::test]
async fn tags_resolve_translates_polish_offline() {
    let dir = tempfile::tempdir().unwrap();
    let state = test_state(dir.path());
    let (status, _, body) = send_json(
        &state,
        json_req(
            Method::POST,
            "/api/tags/resolve",
            &json!({"q": "czerwone włosy 1girl -3d"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let q = &body["query"];
    assert_eq!(q["raw"], "czerwone włosy 1girl -3d");
    assert_eq!(q["resolved"], "red_hair 1girl -3d");
    assert_eq!(q["tags"], json!(["red_hair", "1girl"]));
    assert_eq!(q["exclude_tags"], json!(["3d"]));
    let chunks = q["chunks"].as_array().unwrap();
    assert_eq!(chunks.len(), 3);
    assert_eq!(chunks[0]["input"], "czerwone włosy");
    assert_eq!(chunks[0]["resolved"], "red_hair");
    assert_eq!(chunks[0]["passthrough"], false);
    assert_eq!(chunks[2]["resolved"], "-3d");

    // Flexible POST body parsing failures → 400 JSON.
    let (status, _, body) = send_json(&state, json_req(Method::POST, "/api/tags/resolve", &json!({"q": ""}))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].is_string());

    // Suggest with a too-short query → empty list (no network).
    let (status, _, body) = send_json(&state, get("/api/tags/suggest?q=a")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["suggestions"], json!([]));
}

// ---------------------------------------------------------------------------
// Favorites
// ---------------------------------------------------------------------------

#[tokio::test]
async fn favorites_crud_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let state = test_state(dir.path());

    let (status, _, body) = send_json(&state, get("/api/favorites")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["items"], json!([]));

    let post1 = sample_post("e621:1");
    let post2 = sample_post("e621:2");

    // uid mismatch → 400.
    let (status, _, _) = send_json(
        &state,
        json_req(Method::PUT, "/api/favorites/e621:2", &serde_json::to_value(&post1).unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _, body) = send_json(
        &state,
        json_req(Method::PUT, "/api/favorites/e621:1", &serde_json::to_value(&post1).unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({"ok": true, "favorite": true}));

    let (status, _, _) = send_json(
        &state,
        json_req(Method::PUT, "/api/favorites/e621:2", &serde_json::to_value(&post2).unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (_, _, body) = send_json(&state, get("/api/favorites")).await;
    let uids: Vec<&str> = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["uid"].as_str().unwrap())
        .collect();
    assert_eq!(uids, vec!["e621:2", "e621:1"], "newest added first");

    // Upsert moves to front without duplicating.
    let (status, _, _) = send_json(
        &state,
        json_req(Method::PUT, "/api/favorites/e621:1", &serde_json::to_value(&post1).unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, _, body) = send_json(&state, get("/api/favorites")).await;
    let uids: Vec<&str> = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["uid"].as_str().unwrap())
        .collect();
    assert_eq!(uids, vec!["e621:1", "e621:2"]);
    assert_eq!(body["items"][0]["tags"][1]["kind"], "artist");

    let (status, _, body) = send_json(&state, empty_req(Method::DELETE, "/api/favorites/e621:1")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({"ok": true, "favorite": false}));
    // Deleting again is idempotent.
    let (status, _, body) = send_json(&state, empty_req(Method::DELETE, "/api/favorites/e621:1")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["favorite"], false);

    // Persisted to disk → a fresh state sees the remaining favorite.
    let state2 = test_state(dir.path());
    let (_, _, body) = send_json(&state2, get("/api/favorites")).await;
    let uids: Vec<&str> = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["uid"].as_str().unwrap())
        .collect();
    assert_eq!(uids, vec!["e621:2"]);
}

// ---------------------------------------------------------------------------
// Downloads & jobs
// ---------------------------------------------------------------------------

#[tokio::test]
async fn download_endpoint_rejects_invalid_items_with_400() {
    let dir = tempfile::tempdir().unwrap();
    let state = test_state(dir.path());

    // http scheme (not allowed in production policy).
    let mut post = sample_post("e621:1");
    post.file_url = "http://static1.e621.net/data/aa/bb/x.jpg".to_string();
    let (status, _, body) = send_json(
        &state,
        json_req(Method::POST, "/api/download", &serde_json::to_value(&post).unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].is_string());

    // Disallowed host.
    let mut post = sample_post("e621:2");
    post.file_url = "https://evil.example.com/x.jpg".to_string();
    let (status, _, body) = send_json(
        &state,
        json_req(Method::POST, "/api/download", &serde_json::to_value(&post).unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].is_string());

    // Not a JSON object.
    let (status, _, body) = send_json(&state, json_req(Method::POST, "/api/download", &json!("nope"))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].is_string());
}

#[tokio::test]
async fn download_batch_validation_and_failed_jobs() {
    let dir = tempfile::tempdir().unwrap();
    let state = test_state(dir.path());

    // Empty batch → 400.
    let (status, _, body) = send_json(
        &state,
        json_req(Method::POST, "/api/download/batch", &json!({"items": []})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].is_string());

    // Too many items → 400.
    let too_many: Vec<Value> = (0..101)
        .map(|i| serde_json::to_value(sample_post(&format!("e621:{i}"))).unwrap())
        .collect();
    let (status, _, body) = send_json(
        &state,
        json_req(Method::POST, "/api/download/batch", &json!({ "items": too_many })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].is_string());

    // Invalid items become failed jobs (never network: hosts are rejected first).
    let mut bad1 = sample_post("e621:10");
    bad1.file_url = "ftp://static1.e621.net/x.jpg".to_string();
    let mut bad2 = sample_post("e621:11");
    bad2.file_url = "https://not-allowed.example/x.jpg".to_string();
    let (status, _, body) = send_json(
        &state,
        json_req(
            Method::POST,
            "/api/download/batch",
            &json!({"items": [serde_json::to_value(&bad1).unwrap(), serde_json::to_value(&bad2).unwrap()]}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let jobs = body["jobs"].as_array().unwrap();
    assert_eq!(jobs.len(), 2);
    for j in jobs {
        assert_eq!(j["status"], "failed");
        assert!(j["error"].as_str().map(|s| !s.is_empty()).unwrap_or(false));
        assert!(j["finished_at"].is_string());
    }

    let (status, _, body) = send_json(&state, get("/api/jobs")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["jobs"].as_array().unwrap().len(), 2);

    // Library stays empty.
    let (_, _, lib) = send_json(&state, get("/api/library")).await;
    assert_eq!(lib["items"], json!([]));
    assert_eq!(lib["total_bytes"], 0);

    // Cancelling an unknown job → 404.
    let (status, _, body) = send_json(&state, json_req(Method::POST, "/api/jobs/job_nope/cancel", &json!({}))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body["error"].is_string());
}

// ---------------------------------------------------------------------------
// Library & local file serving
// ---------------------------------------------------------------------------

#[tokio::test]
async fn library_open_validates_app_and_file() {
    let dir = tempfile::tempdir().unwrap();
    let state = test_state(dir.path());
    // Unknown viewer binary -> 400 (never spawns anything).
    let (status, _, body) = send_json(
        &state,
        json_req(Method::POST, "/api/library/open", &json!({"filename": "x.jpg", "app": "evil"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].as_str().unwrap().contains("Nieznana aplikacja"));
    // Unknown library file -> 404.
    let (status, _, body) = send_json(
        &state,
        json_req(Method::POST, "/api/library/open", &json!({"filename": "nope.jpg", "app": "default"})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body["error"].is_string());
}

#[tokio::test]
async fn library_hidden_flag_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let state = test_state(dir.path());
    let downloads = dir.path().join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    std::fs::write(downloads.join("e621_7.jpg"), vec![7u8; 128]).unwrap();
    state
        .store
        .add_library_item(sample_library_item("e621:7", "e621_7.jpg", 128))
        .unwrap();

    // Unknown uid -> 404.
    let (status, _, _) = send_json(
        &state,
        json_req(Method::PUT, "/api/library/e621:nope/hidden", &json!({"hidden": true})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Hide it; the library listing reports hidden=true.
    let (status, _, body) = send_json(
        &state,
        json_req(Method::PUT, "/api/library/e621:7/hidden", &json!({"hidden": true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["hidden"], true);
    let (status, _, body) = send_json(&state, get("/api/library")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["items"][0]["hidden"], true);

    // Unhide; listing reports hidden=false again.
    let (status, _, body) = send_json(
        &state,
        json_req(Method::PUT, "/api/library/e621:7/hidden", &json!({"hidden": false})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["hidden"], false);
    let (status, _, body) = send_json(&state, get("/api/library")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["items"][0]["hidden"], false);
}

#[tokio::test]
async fn inbox_watcher_imports_dropped_files() {
    let dir = tempfile::tempdir().unwrap();
    let state = test_state(dir.path());

    // Disabled by default: scan is a no-op.
    assert_eq!(tag_gallery::server::scan_inbox_once(&state).await, 0);

    // Enable via the features endpoint (persisted in config).
    let (status, _, body) = send_json(
        &state,
        json_req(Method::POST, "/api/settings/features", &json!({"inbox_watch": true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["inbox_watch"], true);

    // Drop a file into <parent-of-downloads>/inbox and scan.
    let inbox = dir.path().join("inbox");
    std::fs::create_dir_all(&inbox).unwrap();
    std::fs::write(inbox.join("wakacje.jpg"), vec![9u8; 2048]).unwrap();
    assert_eq!(tag_gallery::server::scan_inbox_once(&state).await, 1);
    assert!(!inbox.join("wakacje.jpg").exists(), "source file moved");
    let lib = state.store.library();
    assert_eq!(lib.len(), 1);
    assert_eq!(lib[0].source, "import");
    assert!(lib[0].filename.contains("wakacje"), "{}", lib[0].filename);
    assert!(lib[0].tags.iter().any(|t| t.name == "inbox_import"));
    // Second scan finds nothing new.
    assert_eq!(tag_gallery::server::scan_inbox_once(&state).await, 0);
}

#[tokio::test]
async fn library_bunkier_garden_and_breath() {
    let dir = tempfile::tempdir().unwrap();
    let state = test_state(dir.path());
    let downloads = dir.path().join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let content = vec![42u8; 2048];
    std::fs::write(downloads.join("e621_1.jpg"), &content).unwrap();
    std::fs::write(downloads.join("e621_2.jpg"), &content).unwrap();
    let mut big = sample_library_item("e621:1", "e621_1.jpg", 2048);
    big.width = 2000;
    let mut small = sample_library_item("e621:2", "e621_2.jpg", 2048);
    small.width = 100;
    state.store.add_library_item(big).unwrap();
    state.store.add_library_item(small).unwrap();

    // Bunkier dry-run: one group, smaller copy is the duplicate.
    let (status, _, body) = send_json(
        &state,
        json_req(Method::POST, "/api/library/bunkier", &json!({"apply": false})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["moved"], 0);
    assert_eq!(body["groups"].as_array().unwrap().len(), 1);
    assert_eq!(body["groups"][0]["keep"], "e621:1");
    assert_eq!(body["groups"][0]["duplicates"][0], "e621:2");

    // Garden dry-run: both items are from 2026-12-26 (sample), cutoff 365d
    // before "now" in the test env may or may not include them; assert shape only.
    let (status, _, body) = send_json(
        &state,
        json_req(Method::POST, "/api/library/garden", &json!({"apply": false, "days": 3650})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["moved"], 0);
    assert!(body["candidates"].is_array());

    // Breath: favorite with a tag absent from the library -> suggested.
    let mut fav = sample_post("e621:9");
    fav.tags = vec![Tag::general("xylophone_missing_tag")];
    state.store.add_favorite(fav).unwrap();
    let (status, _, body) = send_json(&state, get("/api/library/breath")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["query"].as_str().unwrap().contains("xylophone_missing_tag"));

    // LED without configured URL -> 400.
    let (status, _, body) = send_json(
        &state,
        json_req(Method::POST, "/api/settings/led", &json!({"color": [255, 0, 0]})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].as_str().unwrap().contains("LED"));
}

#[tokio::test]
async fn window_minimize_restore_endpoints_ok() {
    let dir = tempfile::tempdir().unwrap();
    let state = test_state(dir.path());
    for (path, payload) in [
        ("/api/window/minimize", json!({})),
        ("/api/window/restore", json!({})),
        ("/api/window/sober", json!({"on": true})),
        ("/api/window/sober", json!({"on": false})),
    ] {
        let (status, _, body) = send_json(&state, json_req(Method::POST, path, &payload)).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        assert_eq!(body["ok"], true);
    }
}

#[tokio::test]
async fn hr_endpoint_modes_and_validation() {
    let dir = tempfile::tempdir().unwrap();
    let state = test_state(dir.path());
    let (status, _, body) = send_json(&state, get("/api/settings/hr")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["mode"], "normal");
    assert_eq!(body["rotation_ms"], 2000);

    let (status, _, body) = send_json(
        &state,
        json_req(Method::POST, "/api/settings/hr", &json!({"bpm": 135})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["mode"], "excited");
    assert_eq!(body["rotation_ms"], 700);

    let (status, _, body) = send_json(
        &state,
        json_req(Method::POST, "/api/settings/hr", &json!({"bpm": 55})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["mode"], "calm");
    assert_eq!(body["rotation_ms"], 4000);

    let (status, _, _) = send_json(
        &state,
        json_req(Method::POST, "/api/settings/hr", &json!({"bpm": 999})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn library_listing_and_delete() {
    let dir = tempfile::tempdir().unwrap();
    let state = test_state(dir.path());
    let downloads = dir.path().join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let content = vec![7u8; 4096];
    std::fs::write(downloads.join("e621_42.jpg"), &content).unwrap();
    state
        .store
        .add_library_item(sample_library_item("e621:42", "e621_42.jpg", content.len() as u64))
        .unwrap();

    let (status, _, body) = send_json(&state, get("/api/library")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["items"].as_array().unwrap().len(), 1);
    assert_eq!(body["total_bytes"], 4096);
    assert_eq!(body["items"][0]["filename"], "e621_42.jpg");
    assert_eq!(body["items"][0]["uid"], "e621:42");

    let (status, _, body) = send_json(&state, empty_req(Method::DELETE, "/api/library/e621:42")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({"ok": true}));
    assert!(!downloads.join("e621_42.jpg").exists(), "file must be deleted from disk");

    let (_, _, body) = send_json(&state, get("/api/library")).await;
    assert_eq!(body["items"], json!([]));
    let (status, _, _) = send_json(&state, empty_req(Method::DELETE, "/api/library/e621:42")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn files_endpoint_supports_range_and_blocks_traversal() {
    let dir = tempfile::tempdir().unwrap();
    let state = test_state(dir.path());
    let downloads = dir.path().join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let data: Vec<u8> = (0..=255u8).collect();
    std::fs::write(downloads.join("e621_7.jpg"), &data).unwrap();
    // Secret file outside the downloads dir must never be reachable.
    std::fs::write(dir.path().join("config.toml"), b"secret = true").unwrap();

    // Full file.
    let (status, headers, bytes) = send_raw(&state, get("/api/files/e621_7.jpg")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes.to_vec(), data);
    assert_eq!(headers.get(header::CONTENT_TYPE).unwrap(), "image/jpeg");
    assert_eq!(headers.get(header::ACCEPT_RANGES).unwrap(), "bytes");
    assert_eq!(headers.get(header::CONTENT_LENGTH).unwrap(), "256");
    assert!(headers
        .get(header::CONTENT_DISPOSITION)
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("inline"));

    // Range 10-19.
    let (status, headers, bytes) = send_raw(&state, get_with("/api/files/e621_7.jpg", "range", "bytes=10-19")).await;
    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(bytes.to_vec(), data[10..=19].to_vec());
    assert_eq!(headers.get(header::CONTENT_RANGE).unwrap(), "bytes 10-19/256");
    assert_eq!(headers.get(header::CONTENT_LENGTH).unwrap(), "10");

    // Open-ended range.
    let (status, headers, bytes) = send_raw(&state, get_with("/api/files/e621_7.jpg", "range", "bytes=250-")).await;
    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(bytes.to_vec(), data[250..].to_vec());
    assert_eq!(headers.get(header::CONTENT_RANGE).unwrap(), "bytes 250-255/256");

    // Suffix range.
    let (status, headers, bytes) = send_raw(&state, get_with("/api/files/e621_7.jpg", "range", "bytes=-5")).await;
    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(bytes.to_vec(), data[251..].to_vec());
    assert_eq!(headers.get(header::CONTENT_RANGE).unwrap(), "bytes 251-255/256");

    // End clamped to file size.
    let (status, headers, bytes) = send_raw(&state, get_with("/api/files/e621_7.jpg", "range", "bytes=200-9999")).await;
    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(bytes.to_vec(), data[200..].to_vec());
    assert_eq!(headers.get(header::CONTENT_RANGE).unwrap(), "bytes 200-255/256");

    // Unsatisfiable range → 416.
    let (status, headers, _) = send_raw(&state, get_with("/api/files/e621_7.jpg", "range", "bytes=300-400")).await;
    assert_eq!(status, StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(headers.get(header::CONTENT_RANGE).unwrap(), "bytes */256");

    // Missing file → 404 JSON.
    let (status, _, body) = send_json(&state, get("/api/files/nope.jpg")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body["error"].is_string());

    // Path traversal attempts → 404.
    for path in [
        "/api/files/..%2Fconfig.toml",
        "/api/files/%2e%2e%2fconfig.toml",
        "/api/files/..%5Cconfig.toml",
        "/api/files/.hidden",
    ] {
        let (status, _, _) = send_raw(&state, get(path)).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "path {path}");
    }
}

// ---------------------------------------------------------------------------
// Credentials
// ---------------------------------------------------------------------------

#[tokio::test]
async fn credentials_update_is_persisted_and_hot_reloaded() {
    let dir = tempfile::tempdir().unwrap();
    let state = test_state(dir.path());

    // Save Rule34 credentials.
    let (status, _, body) = send_json(
        &state,
        json_req(
            Method::PUT,
            "/api/sources/rule34/credentials",
            &json!({"user_id": "12345", "api_key": "super-secret-key"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["source"]["id"], "rule34");
    assert_eq!(body["source"]["configured"], true);
    assert_eq!(body["source"]["has_api_key"], true);
    assert_eq!(body["source"]["user_id_hint"], "12345");
    assert!(
        !body.to_string().contains("super-secret-key"),
        "secret must never be returned"
    );

    // Health/settings/sources see the change immediately.
    let (_, _, health) = send_json(&state, get("/api/health")).await;
    let configured: Vec<&str> = health["sources_configured"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(configured.contains(&"rule34"));

    let (_, _, sources) = send_json(&state, get("/api/sources")).await;
    let rule34 = sources["sources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "rule34")
        .unwrap();
    assert_eq!(rule34["configured"], true);
    assert!(!sources.to_string().contains("super-secret-key"));

    // Config file on disk contains the credentials with 0600 permissions.
    let cfg_path = dir.path().join("config.toml");
    let text = std::fs::read_to_string(&cfg_path).unwrap();
    assert!(text.contains("super-secret-key"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&cfg_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    // Disable e621.
    let (status, _, body) = send_json(
        &state,
        json_req(Method::PUT, "/api/sources/e621/credentials", &json!({"enabled": false})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["source"]["enabled"], false);
    assert_eq!(body["source"]["configured"], true, "credentials are still present");
    let (_, _, health) = send_json(&state, get("/api/health")).await;
    let configured: Vec<&str> = health["sources_configured"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(!configured.contains(&"e621"));

    // Clear Rule34 credentials with empty strings.
    let (status, _, body) = send_json(
        &state,
        json_req(
            Method::PUT,
            "/api/sources/rule34/credentials",
            &json!({"user_id": "", "api_key": ""}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["source"]["configured"], false);
    assert_eq!(body["source"]["has_api_key"], false);
    assert!(body["source"]["user_id_hint"].is_null());

    let text = std::fs::read_to_string(&cfg_path).unwrap();
    assert!(!text.contains("super-secret-key"), "cleared secret must be removed from disk");

    // Unknown source → 404.
    let (status, _, body) = send_json(
        &state,
        json_req(Method::PUT, "/api/sources/nope/credentials", &json!({"api_key": "x"})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body["error"].is_string());
}

// ---------------------------------------------------------------------------
// Token authentication
// ---------------------------------------------------------------------------

#[tokio::test]
async fn token_protects_api_but_not_health_or_static_files() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = Config::for_tests(dir.path());
    cfg.file.server.token = Some("tajny-token-123".to_string());
    let state = AppState::new(cfg).unwrap();

    // Health is public and hides the downloads path when a token is required.
    let (status, _, health) = send_json(&state, get("/api/health")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(health["auth_required"], true);
    assert_eq!(health["downloads_dir"], "");

    // Static files are public.
    let (status, _, _) = send_raw(&state, get("/")).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = send_raw(&state, get("/app.js")).await;
    assert_eq!(status, StatusCode::OK);

    // API without token → 401 JSON + WWW-Authenticate.
    for path in ["/api/settings", "/api/sources", "/api/favorites", "/api/library", "/api/files/x.jpg", "/api/search?q=1girl"] {
        let (status, headers, body) = send_json(&state, get(path)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "GET {path}");
        assert_eq!(body, json!({"error": "unauthorized"}));
        assert_eq!(headers.get(header::WWW_AUTHENTICATE).unwrap(), "Bearer");
    }

    // Wrong token / wrong scheme → 401.
    let (status, _, _) = send_json(&state, get_with("/api/settings", "authorization", "Bearer zle")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _, _) = send_json(&state, get_with("/api/settings", "authorization", "Basic tajny-token-123")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _, _) = send_json(&state, get_with("/api/settings", "authorization", "Bearer tajny-token-12")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Correct token (case-insensitive scheme) → 200.
    let (status, _, settings) = send_json(&state, get_with("/api/settings", "authorization", "Bearer tajny-token-123")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(settings["auth_required"], true);
    let (status, _, _) = send_json(&state, get_with("/api/settings", "authorization", "bearer tajny-token-123")).await;
    assert_eq!(status, StatusCode::OK);

    // Mutating endpoints are protected too.
    let post = sample_post("e621:1");
    let (status, _, _) = send_json(
        &state,
        json_req(Method::PUT, "/api/favorites/e621:1", &serde_json::to_value(&post).unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _, body) = send_json(
        &state,
        json_req_with(
            Method::PUT,
            "/api/favorites/e621:1",
            &serde_json::to_value(&post).unwrap(),
            "authorization",
            "Bearer tajny-token-123",
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["favorite"], true);
}

#[tokio::test]
async fn stats_endpoint_reports_counts() {
    let dir = tempfile::tempdir().unwrap();
    let state = test_state(dir.path());
    let (status, _, body) = send_json(&state, get("/api/stats")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["favorites"], 0);
    assert_eq!(body["library_items"], 0);
    assert_eq!(body["library_bytes"], 0);
    assert_eq!(body["jobs_active"], 0);
    assert!(body["sources_configured"].as_u64().unwrap() >= 5);
    assert!(body["blocklist_size"].as_u64().unwrap() > 0);
}

#[tokio::test]
async fn media_proxy_blocks_trackers_and_unknown_hosts() {
    let dir = tempfile::tempdir().unwrap();
    let state = test_state(dir.path());

    // Missing url parameter -> 400.
    let (status, _, _) = send_raw(&state, get("/api/proxy/media")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Known tracker host -> 403 from the built-in blocker.
    let (status, _, _) = send_raw(
        &state,
        get("/api/proxy/media?url=https%3A%2F%2Fwww.google-analytics.com%2Fcollect"),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Host outside the booru CDN allow-list -> 403.
    let (status, _, _) = send_raw(
        &state,
        get("/api/proxy/media?url=https%3A%2F%2Fexample.com%2Fx.jpg"),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Plain http on an allowed host -> 403 (proxy is https-only).
    let (status, _, _) = send_raw(
        &state,
        get("/api/proxy/media?url=http%3A%2F%2Fsafebooru.org%2Fx.jpg"),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Garbage URL -> 400.
    let (status, _, _) = send_raw(&state, get("/api/proxy/media?url=not-a-url")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}
