//! Integration tests for `store` (persistent favorites + library) and
//! `downloads` (validation, streaming queue, cancellation, dedupe, deletion).

use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tag_gallery::config::Config;
use tag_gallery::downloads::DownloadManager;
use tag_gallery::model::{DownloadedItem, Job, JobStatus, MediaType, Post, Rating, Tag, TagKind};
use tag_gallery::store::Store;
use tempfile::tempdir;
use tokio::task::JoinHandle;

// ---------------------------------------------------------------------------
// Local mock CDN (axum, bound to 127.0.0.1:0)
// ---------------------------------------------------------------------------

const OK_LEN: usize = 200 * 1024;
/// `max_file_mb = 1` → 1 MiB limit; this is larger than that.
const BIG_LEN: usize = 1024 * 1024 + 5_000;
const SLOW_CHUNKS: usize = 20;
const SLOW_CHUNK_LEN: usize = 20_000;
const SLOW_TOTAL: u64 = (SLOW_CHUNKS * SLOW_CHUNK_LEN) as u64;
const NO_LENGTH_BODY: &[u8] = b"abcdefghijklmnop";
const VIDEO_BODY: &[u8] = b"fake-webm-video-bytes";

fn ok_bytes() -> Vec<u8> {
    (0..OK_LEN).map(|i| ((i * 31 + 7) % 251) as u8).collect()
}

async fn ok_jpg() -> Response {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "image/jpeg")],
        ok_bytes(),
    )
        .into_response()
}

async fn counted_jpg(State(counter): State<Arc<AtomicUsize>>) -> Response {
    counter.fetch_add(1, Ordering::SeqCst);
    ok_jpg().await
}

async fn big_bin() -> Response {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/octet-stream")],
        vec![b'B'; BIG_LEN],
    )
        .into_response()
}

async fn big_chunked() -> Response {
    // 12 × 100 KiB = 1.2 MB streamed without Content-Length.
    let chunk = Bytes::from(vec![b'C'; 100 * 1024]);
    let stream = futures::stream::iter(
        (0..12).map(move |_| Ok::<Bytes, std::io::Error>(chunk.clone())),
    );
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .body(Body::from_stream(stream))
        .unwrap()
}

async fn page_html() -> Response {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        "<!doctype html><html><body>to nie jest obrazek</body></html>".to_string(),
    )
        .into_response()
}

async fn json_body() -> Response {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json")],
        r#"{"error":"nope"}"#.to_string(),
    )
        .into_response()
}

async fn video_webm() -> Response {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "video/webm")],
        VIDEO_BODY.to_vec(),
    )
        .into_response()
}

async fn slow_bin() -> Response {
    let stream = futures::stream::unfold(0usize, |idx| async move {
        if idx >= SLOW_CHUNKS {
            return None;
        }
        if idx > 0 {
            tokio::time::sleep(Duration::from_millis(60)).await;
        }
        Some((
            Ok::<Bytes, std::io::Error>(Bytes::from(vec![b'S'; SLOW_CHUNK_LEN])),
            idx + 1,
        ))
    });
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::CONTENT_LENGTH, SLOW_TOTAL.to_string())
        .body(Body::from_stream(stream))
        .unwrap()
}

async fn redirect_ok() -> Response {
    Response::builder()
        .status(StatusCode::FOUND)
        .header(header::LOCATION, "/ok.jpg")
        .body(Body::empty())
        .unwrap()
}

async fn redirect_bad() -> Response {
    Response::builder()
        .status(StatusCode::FOUND)
        .header(header::LOCATION, "http://example.invalid/x.jpg")
        .body(Body::empty())
        .unwrap()
}

async fn redirect_ftp() -> Response {
    Response::builder()
        .status(StatusCode::FOUND)
        .header(header::LOCATION, "ftp://e621.net/x.jpg")
        .body(Body::empty())
        .unwrap()
}

async fn no_length() -> Response {
    let stream = futures::stream::iter(vec![
        Ok::<Bytes, std::io::Error>(Bytes::from_static(&NO_LENGTH_BODY[..3])),
        Ok::<Bytes, std::io::Error>(Bytes::from_static(&NO_LENGTH_BODY[3..8])),
        Ok::<Bytes, std::io::Error>(Bytes::from_static(&NO_LENGTH_BODY[8..])),
    ]);
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "image/png")
        .body(Body::from_stream(stream))
        .unwrap()
}

async fn not_found() -> Response {
    (StatusCode::NOT_FOUND, "nie ma takiego pliku").into_response()
}

struct TestServer {
    base: String,
    handle: JoinHandle<()>,
    counted: Arc<AtomicUsize>,
}

impl TestServer {
    async fn start() -> TestServer {
        let counted = Arc::new(AtomicUsize::new(0));
        let app = Router::new()
            .route("/ok.jpg", get(ok_jpg))
            .route("/counted.jpg", get(counted_jpg))
            .route("/big.bin", get(big_bin))
            .route("/big-chunked", get(big_chunked))
            .route("/page.html", get(page_html))
            .route("/json", get(json_body))
            .route("/video.webm", get(video_webm))
            .route("/slow.bin", get(slow_bin))
            .route("/redirect", get(redirect_ok))
            .route("/redirect-bad", get(redirect_bad))
            .route("/redirect-ftp", get(redirect_ftp))
            .route("/no-length", get(no_length))
            .route("/not-found", get(not_found))
            .with_state(counted.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        TestServer {
            base: format!("http://127.0.0.1:{}", addr.port()),
            handle,
            counted,
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base, path)
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

// ---------------------------------------------------------------------------
// Fixtures / helpers
// ---------------------------------------------------------------------------

fn make_post(source: &str, id: &str, file_url: String) -> Post {
    Post {
        uid: format!("{source}:{id}"),
        source: source.to_string(),
        source_label: format!("{source} label"),
        id: id.to_string(),
        post_url: format!("https://example.test/{source}/posts/{id}"),
        preview_url: format!("https://static1.e621.net/preview/{id}.jpg"),
        file_url,
        sample_url: None,
        media_type: MediaType::Image,
        file_ext: "jpg".to_string(),
        width: 1200,
        height: 800,
        duration_ms: None,
        file_size: None,
        rating: Rating::Safe,
        score: Some(42),
        favorites_count: None,
        tags: vec![
            Tag::general("red_hair"),
            Tag::new("some_artist", TagKind::Artist),
        ],
        created_at: None,
        source_url: None,
        md5: Some("d41d8cd98f00b204e9800998ecf8427e".to_string()),
    }
}

fn test_post(id: &str, file_url: String) -> Post {
    make_post("e621", id, file_url)
}

fn lib_item(source: &str, id: &str, filename: &str, bytes: u64) -> DownloadedItem {
    DownloadedItem {
        uid: format!("{source}:{id}"),
        source: source.to_string(),
        source_label: format!("{source} label"),
        post_id: id.to_string(),
        filename: filename.to_string(),
        bytes,
        media_type: MediaType::Image,
        file_ext: "jpg".to_string(),
        width: 640,
        height: 480,
        duration_ms: None,
        post_url: format!("https://example.test/{source}/posts/{id}"),
        file_url: format!("https://static1.e621.net/{filename}"),
        preview_url: Some(format!("https://static1.e621.net/prev/{id}.jpg")),
        downloaded_at: format!("2026-01-01T00:00:{:02}.000Z", bytes % 60),
        rating: Rating::Safe,
        tags: vec![Tag::general("tag")],
        md5: None,
    }
}

fn dir_entries(dir: &Path) -> Vec<String> {
    match std::fs::read_dir(dir) {
        Ok(rd) => rd
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect(),
        Err(_) => Vec::new(),
    }
}

fn backup_files(dir: &Path) -> Vec<String> {
    dir_entries(dir)
        .into_iter()
        .filter(|n| n.starts_with("state.json.corrupt-"))
        .collect()
}

async fn wait_terminal(mgr: &DownloadManager, id: &str) -> Job {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(job) = mgr.job(id) {
            if job.status.is_terminal() {
                return job;
            }
        }
        if tokio::time::Instant::now() >= deadline {
            panic!(
                "zadanie {id} nie osiągnęło stanu końcowego w ciągu 10 s (ostatni stan: {:?})",
                mgr.job(id)
            );
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
}

async fn wait_until<F: FnMut() -> bool>(what: &str, mut cond: F) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        if cond() {
            return;
        }
        if tokio::time::Instant::now() >= deadline {
            panic!("warunek nie został spełniony w ciągu 10 s: {what}");
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

// ---------------------------------------------------------------------------
// Store tests
// ---------------------------------------------------------------------------

#[test]
fn store_is_send_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Store>();
    assert_send_sync::<DownloadManager>();
}

#[test]
fn store_missing_file_starts_empty_without_creating_files() {
    let dir = tempdir().unwrap();
    let cfg = Config::for_tests(dir.path());
    let store = Store::load(&cfg).unwrap();
    assert!(store.favorites().is_empty());
    assert!(store.library().is_empty());
    assert!(store.favorite("e621:1").is_none());
    assert!(store.library_item("e621:1").is_none());
    assert!(!cfg.data_dir.join("state.json").exists());
    assert!(backup_files(&cfg.data_dir).is_empty());
}

#[test]
fn store_favorites_crud_ordering_upsert_and_reload() {
    let dir = tempdir().unwrap();
    let cfg = Config::for_tests(dir.path());
    let store = Store::load(&cfg).unwrap();

    let a = make_post("e621", "1", "https://static1.e621.net/a.jpg".into());
    let b = make_post("e621", "2", "https://static1.e621.net/b.jpg".into());
    let c = make_post("e621", "3", "https://static1.e621.net/c.jpg".into());

    assert!(!cfg.data_dir.join("state.json").exists(), "load alone must not write");
    store.add_favorite(a.clone()).unwrap();
    assert!(cfg.data_dir.join("state.json").exists());
    store.add_favorite(b.clone()).unwrap();
    store.add_favorite(c.clone()).unwrap();

    // Newest added first.
    let uids = |list: &[Post]| list.iter().map(|p| p.uid.clone()).collect::<Vec<_>>();
    assert_eq!(uids(&store.favorites()), vec!["e621:3", "e621:2", "e621:1"]);
    assert_eq!(store.favorite("e621:2"), Some(b.clone()));
    assert!(store.favorite("e621:999").is_none());

    // Upsert replaces the existing entry and moves it to the front.
    let mut a2 = a.clone();
    a2.tags = vec![Tag::general("updated_tag")];
    a2.rating = Rating::Explicit;
    store.add_favorite(a2.clone()).unwrap();
    assert_eq!(uids(&store.favorites()), vec!["e621:1", "e621:3", "e621:2"]);
    assert_eq!(store.favorites().len(), 3);
    assert_eq!(store.favorite("e621:1").unwrap().tags, a2.tags);
    assert_eq!(store.favorite("e621:1").unwrap().rating, Rating::Explicit);

    // Remove.
    assert!(store.remove_favorite("e621:1").unwrap());
    assert!(!store.remove_favorite("e621:1").unwrap());
    assert_eq!(uids(&store.favorites()), vec!["e621:3", "e621:2"]);

    // On-disk shape: versioned JSON, atomic tmp file gone, 0600 permissions.
    let raw = std::fs::read_to_string(cfg.data_dir.join("state.json")).unwrap();
    let json: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(json["version"], 1);
    let arr = json["favorites"].as_array().unwrap();
    assert_eq!(arr.len(), 2);
    assert_eq!(arr[0]["uid"], "e621:3");
    assert_eq!(arr[1]["uid"], "e621:2");
    assert!(json["library"].as_array().unwrap().is_empty());
    assert!(!cfg.data_dir.join("state.json.tmp").exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(cfg.data_dir.join("state.json"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }

    // Persistence across reload.
    let reloaded = Store::load(&cfg).unwrap();
    assert_eq!(reloaded.favorites(), store.favorites());
    assert_eq!(reloaded.favorite("e621:1"), None);
}

#[test]
fn store_library_crud_ordering_upsert_and_reload() {
    let dir = tempdir().unwrap();
    let cfg = Config::for_tests(dir.path());
    let store = Store::load(&cfg).unwrap();

    let a = lib_item("e621", "a", "e621_a.jpg", 100);
    let b = lib_item("e621", "b", "e621_b.png", 200);
    let c = lib_item("e621", "c", "e621_c.gif", 300);

    store.add_library_item(a.clone()).unwrap();
    store.add_library_item(b.clone()).unwrap();
    store.add_library_item(c.clone()).unwrap();

    let uids = |list: &[DownloadedItem]| list.iter().map(|i| i.uid.clone()).collect::<Vec<_>>();
    assert_eq!(uids(&store.library()), vec!["e621:c", "e621:b", "e621:a"]);
    assert_eq!(store.library_item("e621:b"), Some(b.clone()));
    assert!(store.library_item("e621:zzz").is_none());

    // Upsert b: replaces fields and moves to front.
    let b2 = lib_item("e621", "b", "e621_b_v2.webp", 250);
    store.add_library_item(b2.clone()).unwrap();
    assert_eq!(uids(&store.library()), vec!["e621:b", "e621:c", "e621:a"]);
    assert_eq!(store.library().len(), 3);
    assert_eq!(store.library_item("e621:b"), Some(b2.clone()));
    assert_eq!(store.library()[0].filename, "e621_b_v2.webp");

    // Remove returns the removed entry; second call returns None.
    assert_eq!(store.remove_library_item("e621:c").unwrap(), Some(c.clone()));
    assert_eq!(store.remove_library_item("e621:c").unwrap(), None);
    assert_eq!(uids(&store.library()), vec!["e621:b", "e621:a"]);

    // Persisted state.
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(cfg.data_dir.join("state.json")).unwrap())
            .unwrap();
    assert_eq!(json["version"], 1);
    let arr = json["library"].as_array().unwrap();
    assert_eq!(arr.len(), 2);
    assert_eq!(arr[0]["uid"], "e621:b");
    assert_eq!(arr[0]["bytes"], 250);
    assert_eq!(arr[1]["uid"], "e621:a");

    let reloaded = Store::load(&cfg).unwrap();
    assert_eq!(reloaded.library(), vec![b2, a]);
    assert!(reloaded.favorites().is_empty());
}

#[test]
fn store_corrupt_file_is_backed_up_and_recovered() {
    let dir = tempdir().unwrap();
    let cfg = Config::for_tests(dir.path());
    std::fs::create_dir_all(&cfg.data_dir).unwrap();
    let state_path = cfg.data_dir.join("state.json");

    // --- Invalid JSON ---
    let corrupt_v1 = "{ to nie jest json }}}";
    std::fs::write(&state_path, corrupt_v1).unwrap();

    let store = Store::load(&cfg).expect("corrupt state must not crash load");
    assert!(store.favorites().is_empty());
    assert!(store.library().is_empty());
    assert!(!state_path.exists(), "corrupt file should have been moved aside");

    let backups = backup_files(&cfg.data_dir);
    assert_eq!(backups.len(), 1, "backups: {backups:?}");
    assert!(
        backups[0].starts_with("state.json.corrupt-"),
        "unexpected backup name: {}",
        backups[0]
    );
    let ts_part = backups[0].trim_start_matches("state.json.corrupt-");
    assert!(
        ts_part.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false),
        "backup name lacks unix timestamp: {}",
        backups[0]
    );
    assert_eq!(
        std::fs::read_to_string(cfg.data_dir.join(&backups[0])).unwrap(),
        corrupt_v1
    );

    // The store is usable afterwards and writes a fresh valid state file.
    let fav = make_post("e621", "77", "https://static1.e621.net/77.jpg".into());
    store.add_favorite(fav.clone()).unwrap();
    assert!(std::fs::read_to_string(state_path.as_path()).unwrap().contains("e621:77"));
    let reloaded = Store::load(&cfg).unwrap();
    assert_eq!(reloaded.favorites(), vec![fav]);

    // --- Valid JSON with the wrong shape is also treated as corrupt ---
    let corrupt_v2 = r#"{"version":1,"favorites":"nie-lista","library":[]}"#;
    std::fs::write(&state_path, corrupt_v2).unwrap();
    let store2 = Store::load(&cfg).unwrap();
    assert!(store2.favorites().is_empty());
    assert!(!state_path.exists());
    let backups2 = backup_files(&cfg.data_dir);
    assert_eq!(backups2.len(), 2, "second corrupt file must get its own backup");
    let contents: BTreeSet<String> = backups2
        .iter()
        .map(|n| std::fs::read_to_string(cfg.data_dir.join(n)).unwrap())
        .collect();
    assert!(contents.contains(corrupt_v1));
    assert!(contents.contains(corrupt_v2));
}

#[test]
fn store_persist_failure_rolls_back_memory_and_io_errors_propagate() {
    let dir = tempdir().unwrap();
    let cfg = Config::for_tests(dir.path());
    let store = Store::load(&cfg).unwrap();

    let a = make_post("e621", "1", "https://static1.e621.net/a.jpg".into());
    let b = make_post("e621", "2", "https://static1.e621.net/b.jpg".into());
    store.add_favorite(a.clone()).unwrap();

    // Block the temp path with a directory so persistence fails (works even as root).
    let blocker = cfg.data_dir.join("state.json.tmp");
    std::fs::create_dir(&blocker).unwrap();
    let err = store.add_favorite(b.clone()).unwrap_err();
    assert!(format!("{err:#}").contains("state.json.tmp"), "err: {err:#}");
    // In-memory state must be unchanged after a failed persist.
    assert_eq!(store.favorites(), vec![a.clone()]);
    assert!(store.favorite("e621:2").is_none());
    // The original state file is untouched and still valid.
    assert_eq!(Store::load(&cfg).unwrap().favorites(), vec![a.clone()]);
    // A failed removal must not lose anything either.
    assert!(store.remove_favorite("e621:1").is_err());
    assert_eq!(store.favorites(), vec![a.clone()]);

    // Unblock: operations work again.
    std::fs::remove_dir(&blocker).unwrap();
    store.add_favorite(b.clone()).unwrap();
    assert_eq!(
        store.favorites().iter().map(|p| p.uid.as_str()).collect::<Vec<_>>(),
        vec!["e621:2", "e621:1"]
    );
    assert!(!blocker.exists());
    assert_eq!(Store::load(&cfg).unwrap().favorites(), vec![b, a]);

    // A data_dir that is actually a regular file is a real I/O error, not "missing".
    let broken = tempdir().unwrap();
    let mut bad_cfg = Config::for_tests(broken.path());
    let file_as_dir = broken.path().join("not_a_dir");
    std::fs::write(&file_as_dir, b"x").unwrap();
    bad_cfg.data_dir = file_as_dir;
    assert!(Store::load(&bad_cfg).is_err());
}

#[test]
fn store_unsupported_future_version_is_rejected_without_touching_file() {
    let dir = tempdir().unwrap();
    let cfg = Config::for_tests(dir.path());
    std::fs::create_dir_all(&cfg.data_dir).unwrap();
    let future = r#"{"version":99,"favorites":[],"library":[]}"#;
    std::fs::write(cfg.data_dir.join("state.json"), future).unwrap();
    assert!(Store::load(&cfg).is_err(), "future state version must not be silently downgraded");
    assert_eq!(
        std::fs::read_to_string(cfg.data_dir.join("state.json")).unwrap(),
        future
    );
    assert!(backup_files(&cfg.data_dir).is_empty());
}

#[test]
fn store_concurrent_access_keeps_all_items_and_persists() {
    let dir = tempdir().unwrap();
    let cfg = Config::for_tests(dir.path());
    let store = Store::shared(&cfg).unwrap();

    const THREADS: usize = 8;
    const PER_THREAD: usize = 15;
    let mut handles = Vec::new();
    for t in 0..THREADS {
        let store = store.clone();
        handles.push(std::thread::spawn(move || {
            for i in 0..PER_THREAD {
                let id = format!("t{t}_i{i}");
                let fav = make_post("e621", &id, format!("https://static1.e621.net/{id}.jpg"));
                // Occasionally add twice (upsert) and remove a scratch entry.
                store.add_favorite(fav.clone()).unwrap();
                if i % 5 == 0 {
                    store.add_favorite(fav).unwrap();
                }
                let item = lib_item("e621", &id, &format!("e621_{id}.jpg"), (t * 100 + i) as u64);
                store.add_library_item(item).unwrap();
                if i % 7 == 0 {
                    assert!(!store.remove_favorite(&format!("e621:missing_{t}_{i}")).unwrap());
                    store.remove_favorite("e621:never_added").unwrap();
                }
            }
        }));
    }
    for h in handles {
        h.join().expect("thread panicked");
    }

    let total = THREADS * PER_THREAD;
    assert_eq!(store.favorites().len(), total);
    assert_eq!(store.library().len(), total);
    for t in 0..THREADS {
        for i in 0..PER_THREAD {
            let uid = format!("e621:t{t}_i{i}");
            assert!(store.favorite(&uid).is_some(), "missing favorite {uid}");
            let item = store.library_item(&uid).expect("missing library item");
            assert_eq!(item.bytes, (t * 100 + i) as u64);
        }
    }

    // No leftover temp file and the on-disk state has every item.
    assert!(!cfg.data_dir.join("state.json.tmp").exists());
    let reloaded = Store::load(&cfg).unwrap();
    assert_eq!(reloaded.favorites().len(), total);
    assert_eq!(reloaded.library().len(), total);
    assert_eq!(reloaded.library().len(), store.library().len());
}

// ---------------------------------------------------------------------------
// Validation tests
// ---------------------------------------------------------------------------

#[tokio::test]
async fn validate_item_enforces_url_and_identifier_policy() {
    let dir = tempdir().unwrap();
    let mut cfg = Config::for_tests(dir.path());
    cfg.file.downloads.extra_allowed_hosts.push("cdn.example.com".into());
    // Even an explicitly allow-listed IP literal must stay rejected.
    cfg.file.downloads.extra_allowed_hosts.push("127.0.0.1".into());
    let store = Store::shared(&cfg).unwrap();
    let prod = DownloadManager::new(&cfg, store.clone());
    let test_mgr = DownloadManager::new_for_tests(&cfg, store.clone());

    let post_with_url = |url: &str| make_post("e621", "12345", url.to_string());

    // Accepted by the production policy.
    for ok in [
        "https://static1.e621.net/data/aa/bb/abcdef.jpg",
        "https://e621.net/data/x.png",
        "https://STATIC1.E621.NET./data/x.jpg",
        "https://img.cdn.example.com/x.webp",
        "https://e621.net:443/x.jpg",
        "https://static1.e621.net/data/file_without_extension",
    ] {
        assert!(
            prod.validate_item(&post_with_url(ok)).is_ok(),
            "should accept {ok}: {:?}",
            prod.validate_item(&post_with_url(ok))
        );
    }

    // Unknown/unsupported URL extension is fine — the extension is derived later.
    let mut gif = make_post("e621", "42", "https://static1.e621.net/download.php?id=42".into());
    gif.media_type = MediaType::Gif;
    gif.file_ext = "gif".into();
    assert!(prod.validate_item(&gif).is_ok());

    // Rejected URLs in production.
    for bad in [
        "http://static1.e621.net/data/x.jpg",
        "http://127.0.0.1:8080/ok.jpg",
        "ftp://e621.net/x.jpg",
        "file:///etc/passwd",
        "https://127.0.0.1/x.jpg",
        "https://[::1]/x.jpg",
        "https://user:pass@e621.net/x.jpg",
        "https://user@e621.net/x.jpg",
        "https://evil.example/x.jpg",
        "https://not-e621.net/x.jpg",
        "https://e621.net.evil.example/x.jpg",
        "https://e621.net:8443/x.jpg",
        "https:///x.jpg",
        "not a url",
        "",
    ] {
        assert!(
            prod.validate_item(&post_with_url(bad)).is_err(),
            "should reject {bad:?}"
        );
    }

    // uid must be exactly "<source>:<id>".
    let mut p = post_with_url("https://static1.e621.net/data/x.jpg");
    p.uid = "e621:999".into();
    assert!(prod.validate_item(&p).is_err());
    p.uid = String::new();
    assert!(prod.validate_item(&p).is_err());
    p.uid = "e621:12345:extra".into();
    assert!(prod.validate_item(&p).is_err());

    // Empty source / id / non-sanitizable identifiers.
    let mut p = make_post("e621", "1", "https://e621.net/x.jpg".into());
    p.source.clear();
    p.uid = ":1".into();
    assert!(prod.validate_item(&p).is_err());

    let mut p = make_post("e621", "1", "https://e621.net/x.jpg".into());
    p.id.clear();
    p.uid = "e621:".into();
    assert!(prod.validate_item(&p).is_err());

    let mut p = make_post("e621", "1", "https://e621.net/x.jpg".into());
    p.id = "   ".into();
    p.uid = "e621:   ".into();
    assert!(prod.validate_item(&p).is_err());

    let mut p = make_post("e621", "1", "https://e621.net/x.jpg".into());
    p.id = "@@@/..".into();
    p.uid = "e621:@@@/..".into();
    assert!(prod.validate_item(&p).is_err());

    // IDs with some unsafe characters are accepted when uid matches; the
    // filename built from them is sanitized (verified in download test below).
    let mut weird = make_post("rule34", "abc def", "https://rule34.xxx/x.jpg".into());
    assert!(prod.validate_item(&weird).is_ok());
    weird.uid = "rule34:abc".into();
    assert!(prod.validate_item(&weird).is_err());

    // Production enqueue rejects invalid items without registering a job.
    assert!(prod.enqueue(post_with_url("http://static1.e621.net/x.jpg")).is_err());
    assert!(prod.jobs().is_empty());

    // Test-only manager additionally allows plain http on loopback hosts only.
    for ok in [
        "http://127.0.0.1:34567/ok.jpg",
        "http://localhost:34567/ok.jpg",
        "http://[::1]:34567/ok.jpg",
    ] {
        assert!(
            test_mgr.validate_item(&post_with_url(ok)).is_ok(),
            "test manager should accept {ok}"
        );
        assert!(
            prod.validate_item(&post_with_url(ok)).is_err(),
            "production manager must reject {ok}"
        );
    }
    for bad in [
        "http://example.com/x.jpg",
        "http://127.0.0.1.evil.example/x.jpg",
        "http://user@127.0.0.1:34567/ok.jpg",
        "https://127.0.0.1/x.jpg",
        "http://10.0.0.1/x.jpg",
        "ftp://127.0.0.1/x.jpg",
    ] {
        assert!(
            test_mgr.validate_item(&post_with_url(bad)).is_err(),
            "test manager should reject {bad}"
        );
    }
}

// ---------------------------------------------------------------------------
// Download tests
// ---------------------------------------------------------------------------

#[test]
fn enqueue_outside_tokio_runtime_fails_job_gracefully_instead_of_panicking() {
    let dir = tempdir().unwrap();
    let cfg = Config::for_tests(dir.path());
    let store = Store::shared(&cfg).unwrap();
    let mgr = DownloadManager::new(&cfg, store.clone());
    let post = make_post("e621", "1", "https://static1.e621.net/data/x.jpg".into());
    let job = mgr.enqueue(post).expect("valid item returns a job");
    let stored = mgr.job(&job.id).expect("job registered");
    assert_eq!(stored.status, JobStatus::Failed);
    assert!(stored
        .error
        .as_deref()
        .unwrap_or("")
        .contains("Tokio"));
    assert!(stored.finished_at.is_some());
    assert!(store.library().is_empty());
    assert!(dir_entries(&cfg.downloads_dir).is_empty());
}

#[tokio::test]
async fn download_success_persists_job_file_and_library() {
    let dir = tempdir().unwrap();
    let mut cfg = Config::for_tests(dir.path());
    cfg.file.downloads.max_file_mb = 5;
    let store = Store::shared(&cfg).unwrap();
    let mgr = DownloadManager::new_for_tests(&cfg, store.clone());
    let server = TestServer::start().await;

    let post = test_post("111", server.url("/ok.jpg"));
    let queued = mgr.enqueue(post.clone()).unwrap();
    assert_eq!(queued.uid, "e621:111");
    assert_eq!(queued.source, "e621");
    assert_eq!(queued.bytes, 0);
    assert!(matches!(queued.status, JobStatus::Queued | JobStatus::Running));
    assert!(queued.finished_at.is_none());
    assert!(queued.id.starts_with("job_"));

    let job = wait_terminal(&mgr, &queued.id).await;
    assert_eq!(job.status, JobStatus::Done, "job failed: {:?}", job.error);
    assert_eq!(job.error, None);
    assert_eq!(job.filename.as_deref(), Some("e621_111.jpg"));
    assert_eq!(job.bytes as usize, OK_LEN);
    assert_eq!(job.total_bytes, Some(OK_LEN as u64));
    let finished_at = job.finished_at.clone().expect("finished_at set");
    assert!(finished_at.ends_with('Z'), "finished_at: {finished_at}");
    assert!(finished_at.contains('T') && finished_at.contains('.'), "finished_at: {finished_at}");
    assert!(job.preview_url.is_some());
    assert_eq!(job.media_type, Some(MediaType::Image));

    // File on disk: full bytes, no `.part` leftovers.
    let file_path = cfg.downloads_dir.join("e621_111.jpg");
    assert_eq!(std::fs::read(&file_path).unwrap(), ok_bytes());
    let names = dir_entries(&cfg.downloads_dir);
    assert_eq!(names, vec!["e621_111.jpg".to_string()]);
    assert!(!cfg.downloads_dir.join("e621_111.jpg.part").exists());

    // Library entry.
    let lib = store.library();
    assert_eq!(lib.len(), 1);
    let item = &lib[0];
    assert_eq!(item.uid, "e621:111");
    assert_eq!(item.source, "e621");
    assert_eq!(item.source_label, post.source_label);
    assert_eq!(item.post_id, "111");
    assert_eq!(item.filename, "e621_111.jpg");
    assert_eq!(item.bytes as usize, OK_LEN);
    assert_eq!(item.media_type, MediaType::Image);
    assert_eq!(item.file_ext, "jpg");
    assert_eq!((item.width, item.height), (1200, 800));
    assert_eq!(item.duration_ms, None);
    assert_eq!(item.post_url, post.post_url);
    assert_eq!(item.file_url, post.file_url);
    assert_eq!(item.preview_url.as_deref(), Some(post.preview_url.as_str()));
    assert_eq!(item.rating, Rating::Safe);
    // B14: original tags plus the download-session meta tag (date of download).
    assert_eq!(item.tags.len(), post.tags.len() + 1);
    assert_eq!(&item.tags[..post.tags.len()], post.tags.as_slice());
    let session_tag = &item.tags[post.tags.len()];
    assert_eq!(session_tag.kind, TagKind::Meta);
    assert!(session_tag.name.starts_with("session_"), "session tag: {}", session_tag.name);
    assert_eq!(item.md5, post.md5);
    assert!(item.downloaded_at.ends_with('Z'));
    assert!(item.downloaded_at.contains('.'));
    assert_eq!(item.local_url(), "/api/files/e621_111.jpg");

    // Store persisted on disk: reload sees the entry.
    let reloaded = Store::load(&cfg).unwrap();
    assert_eq!(reloaded.library(), vec![item.clone()]);
    assert!(reloaded.favorites().is_empty());

    // Manager views agree.
    assert_eq!(mgr.job(&queued.id).unwrap().status, JobStatus::Done);
    let all = mgr.jobs();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].id, queued.id);
}

#[tokio::test]
async fn download_idempotent_second_enqueue_makes_no_request() {
    let dir = tempdir().unwrap();
    let cfg = Config::for_tests(dir.path());
    let store = Store::shared(&cfg).unwrap();
    let mgr = DownloadManager::new_for_tests(&cfg, store.clone());
    let server = TestServer::start().await;

    let post = test_post("222", server.url("/counted.jpg"));
    let first = mgr.enqueue(post.clone()).unwrap();
    let done = wait_terminal(&mgr, &first.id).await;
    assert_eq!(done.status, JobStatus::Done, "job failed: {:?}", done.error);
    assert_eq!(server.counted.load(Ordering::SeqCst), 1);

    // Second enqueue: immediate Done job, no network, library unchanged.
    let second = mgr.enqueue(post.clone()).unwrap();
    assert_eq!(second.status, JobStatus::Done);
    assert_ne!(second.id, first.id);
    assert_eq!(second.uid, "e621:222");
    assert_eq!(second.filename.as_deref(), Some("e621_222.jpg"));
    assert_eq!(second.bytes as usize, OK_LEN);
    assert_eq!(second.total_bytes, Some(OK_LEN as u64));
    assert!(second.error.is_none());
    assert!(second.finished_at.is_some());
    assert!(mgr.job(&second.id).is_some(), "synthetic job must be registered");

    tokio::time::sleep(Duration::from_millis(120)).await;
    assert_eq!(server.counted.load(Ordering::SeqCst), 1, "no extra HTTP request allowed");
    assert_eq!(store.library().len(), 1);
    assert_eq!(Store::load(&cfg).unwrap().library().len(), 1);
    assert_eq!(dir_entries(&cfg.downloads_dir), vec!["e621_222.jpg".to_string()]);
}

#[tokio::test]
async fn download_duplicate_active_enqueue_returns_same_job() {
    let dir = tempdir().unwrap();
    let cfg = Config::for_tests(dir.path());
    let store = Store::shared(&cfg).unwrap();
    let mgr = DownloadManager::new_for_tests(&cfg, store.clone());
    let server = TestServer::start().await;

    let post = test_post("dup1", server.url("/slow.bin"));
    let j1 = mgr.enqueue(post.clone()).unwrap();
    let j2 = mgr.enqueue(post.clone()).unwrap();
    assert_eq!(j1.id, j2.id, "active job must be shared for the same uid");
    assert!(matches!(j2.status, JobStatus::Queued | JobStatus::Running));

    let active_same_uid = mgr
        .jobs()
        .into_iter()
        .filter(|j| j.uid == "e621:dup1" && !j.status.is_terminal())
        .count();
    assert_eq!(active_same_uid, 1);

    // Cancel and wait for background cleanup.
    let canceled = mgr.cancel(&j1.id).unwrap();
    assert_eq!(canceled.status, JobStatus::Canceled);
    wait_until("usunięcie pliku .part po anulowaniu", || {
        dir_entries(&cfg.downloads_dir).is_empty()
    })
    .await;
    assert!(store.library().is_empty());

    // A fresh enqueue after cancellation starts a new job.
    let j3 = mgr.enqueue(test_post("dup1", server.url("/ok.jpg"))).unwrap();
    assert_ne!(j3.id, j1.id);
    let done = wait_terminal(&mgr, &j3.id).await;
    assert_eq!(done.status, JobStatus::Done, "job failed: {:?}", done.error);
    assert_eq!(done.filename.as_deref(), Some("e621_dup1.jpg"));
}

#[tokio::test]
async fn download_html_and_json_content_rejected() {
    let dir = tempdir().unwrap();
    let cfg = Config::for_tests(dir.path());
    let store = Store::shared(&cfg).unwrap();
    let mgr = DownloadManager::new_for_tests(&cfg, store.clone());
    let server = TestServer::start().await;

    let html = test_post("html1", server.url("/page.html"));
    let json = test_post("json1", server.url("/json"));
    let jh = mgr.enqueue(html).unwrap();
    let jj = mgr.enqueue(json).unwrap();

    let fh = wait_terminal(&mgr, &jh.id).await;
    let fj = wait_terminal(&mgr, &jj.id).await;

    assert_eq!(fh.status, JobStatus::Failed);
    let eh = fh.error.clone().expect("error message");
    assert!(eh.contains("text/html"), "unexpected error: {eh}");
    assert!(fh.finished_at.is_some());
    assert!(fh.filename.is_none());

    assert_eq!(fj.status, JobStatus::Failed);
    let ej = fj.error.clone().expect("error message");
    assert!(ej.contains("application/json"), "unexpected error: {ej}");
    assert!(fj.finished_at.is_some());

    assert!(dir_entries(&cfg.downloads_dir).is_empty(), "no files may be left behind");
    assert!(store.library().is_empty());
    assert!(Store::load(&cfg).unwrap().library().is_empty());
    // Both failures are visible as finished jobs.
    assert_eq!(mgr.jobs().len(), 2);
    assert!(mgr.jobs().iter().all(|j| j.status == JobStatus::Failed));
}

#[tokio::test]
async fn download_http_error_status_fails_with_status_code() {
    let dir = tempdir().unwrap();
    let cfg = Config::for_tests(dir.path());
    let store = Store::shared(&cfg).unwrap();
    let mgr = DownloadManager::new_for_tests(&cfg, store.clone());
    let server = TestServer::start().await;

    let post = test_post("missing1", server.url("/not-found"));
    let job = mgr.enqueue(post).unwrap();
    let failed = wait_terminal(&mgr, &job.id).await;
    assert_eq!(failed.status, JobStatus::Failed);
    let err = failed.error.clone().unwrap();
    assert!(err.contains("404"), "error should mention status: {err}");
    assert!(dir_entries(&cfg.downloads_dir).is_empty());
    assert!(store.library().is_empty());
}

#[tokio::test]
async fn retry_failed_job_reenqueues_original_post() {
    let dir = tempdir().unwrap();
    let cfg = Config::for_tests(dir.path());
    let store = Store::shared(&cfg).unwrap();
    let mgr = DownloadManager::new_for_tests(&cfg, store.clone());
    let server = TestServer::start().await;

    let mut post = test_post("retry1", server.url("/not-found"));
    post.file_size = Some(12345);
    let job = mgr.enqueue(post).unwrap();
    assert_eq!(job.estimated_bytes, Some(12345));
    let failed = wait_terminal(&mgr, &job.id).await;
    assert_eq!(failed.status, JobStatus::Failed);

    // Retry creates a brand-new job (which fails again on the same 404).
    let retried = mgr.retry_failed(&failed.id).unwrap();
    assert_ne!(retried.id, failed.id);
    assert_eq!(retried.uid, failed.uid);
    let failed2 = wait_terminal(&mgr, &retried.id).await;
    assert_eq!(failed2.status, JobStatus::Failed);

    // Retrying an active/unknown job is an error, never a panic.
    assert!(mgr.retry_failed("job_nope").is_err());
}

#[tokio::test]
async fn download_oversize_rejected_by_length_and_while_streaming() {
    let dir = tempdir().unwrap();
    let mut cfg = Config::for_tests(dir.path());
    cfg.file.downloads.max_file_mb = 1;
    let store = Store::shared(&cfg).unwrap();
    let mgr = DownloadManager::new_for_tests(&cfg, store.clone());
    let server = TestServer::start().await;

    // 1. Rejected up front via Content-Length.
    let big = test_post("big1", server.url("/big.bin"));
    let j1 = mgr.enqueue(big).unwrap();
    let f1 = wait_terminal(&mgr, &j1.id).await;
    assert_eq!(f1.status, JobStatus::Failed);
    let e1 = f1.error.clone().unwrap();
    assert!(e1.contains("za duży"), "unexpected error: {e1}");
    assert!(e1.contains("1 MB"), "error should mention limit: {e1}");
    assert!(!cfg.downloads_dir.join("e621_big1.jpg").exists());

    // 2. Rejected while streaming even without Content-Length (chunked).
    let big2 = test_post("big2", server.url("/big-chunked"));
    let j2 = mgr.enqueue(big2).unwrap();
    let f2 = wait_terminal(&mgr, &j2.id).await;
    assert_eq!(f2.status, JobStatus::Failed);
    let e2 = f2.error.clone().unwrap();
    assert!(e2.contains("za duży"), "unexpected error: {e2}");
    assert!(e2.contains("1 MB"), "error should mention limit: {e2}");

    // No partial or final files remain, library is empty.
    let names = dir_entries(&cfg.downloads_dir);
    assert!(names.is_empty(), "leftover files: {names:?}");
    assert!(store.library().is_empty());
}

#[tokio::test]
async fn download_cancel_slow_leaves_no_files_and_empty_library() {
    let dir = tempdir().unwrap();
    let cfg = Config::for_tests(dir.path());
    let store = Store::shared(&cfg).unwrap();
    let mgr = DownloadManager::new_for_tests(&cfg, store.clone());
    let server = TestServer::start().await;

    let post = test_post("slow1", server.url("/slow.bin"));
    let job = mgr.enqueue(post).unwrap();

    // Wait for first progress.
    wait_until("pierwsze postępy pobierania", || {
        mgr.job(&job.id)
            .map(|j| j.status == JobStatus::Running && j.bytes > 0)
            .unwrap_or(false)
    })
    .await;
    let running = mgr.job(&job.id).unwrap();
    assert_eq!(running.status, JobStatus::Running);
    assert!(running.bytes > 0 && running.bytes < SLOW_TOTAL, "bytes={}", running.bytes);
    assert_eq!(running.total_bytes, Some(SLOW_TOTAL));
    assert!(
        dir_entries(&cfg.downloads_dir).iter().any(|n| n.ends_with(".part")),
        "expected an in-progress .part file"
    );

    let canceled = mgr.cancel(&job.id).expect("cancel returns job");
    assert_eq!(canceled.status, JobStatus::Canceled);
    assert!(canceled.finished_at.is_some());
    assert!(canceled.filename.is_none());

    // Background task removes the .part file; nothing lands in library/store.
    wait_until("usunięcie pliku .part po anulowaniu", || {
        dir_entries(&cfg.downloads_dir).is_empty()
    })
    .await;
    let after = wait_terminal(&mgr, &job.id).await;
    assert_eq!(after.status, JobStatus::Canceled);
    assert_eq!(mgr.job(&job.id).unwrap().status, JobStatus::Canceled);
    assert!(store.library().is_empty());
    assert!(Store::load(&cfg).unwrap().library().is_empty());

    // Cancelling a terminal job returns it unchanged; unknown id → None.
    let again = mgr.cancel(&job.id).unwrap();
    assert_eq!(again.status, JobStatus::Canceled);
    assert_eq!(again.id, job.id);
    assert!(mgr.cancel("job_nie_istnieje").is_none());
}

#[tokio::test]
async fn concurrency_limit_keeps_second_job_queued_and_is_cancelable() {
    let dir = tempdir().unwrap();
    let mut cfg = Config::for_tests(dir.path());
    cfg.file.downloads.max_concurrent = 1;
    let store = Store::shared(&cfg).unwrap();
    let mgr = DownloadManager::new_for_tests(&cfg, store.clone());
    let server = TestServer::start().await;

    let a = mgr.enqueue(test_post("c1", server.url("/slow.bin"))).unwrap();
    wait_until("pierwsze zadanie działa", || {
        mgr.job(&a.id)
            .map(|j| j.status == JobStatus::Running && j.bytes > 0)
            .unwrap_or(false)
    })
    .await;

    let b = mgr.enqueue(test_post("c2", server.url("/slow.bin"))).unwrap();
    assert_eq!(mgr.job(&b.id).unwrap().status, JobStatus::Queued);
    assert_eq!(
        dir_entries(&cfg.downloads_dir).len(),
        1,
        "queued job must not create files while waiting for a slot"
    );

    // Active jobs come first in jobs(), newest created first.
    let all = mgr.jobs();
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].id, b.id);
    assert_eq!(all[0].status, JobStatus::Queued);
    assert_eq!(all[1].id, a.id);
    assert_eq!(all[1].status, JobStatus::Running);

    // Cancel the queued job first, then the running one.
    let cb = mgr.cancel(&b.id).unwrap();
    assert_eq!(cb.status, JobStatus::Canceled);
    let ca = mgr.cancel(&a.id).unwrap();
    assert_eq!(ca.status, JobStatus::Canceled);

    wait_until("brak plików po anulowaniu obu zadań", || {
        dir_entries(&cfg.downloads_dir).is_empty()
    })
    .await;
    assert_eq!(mgr.job(&b.id).unwrap().status, JobStatus::Canceled);
    assert_eq!(mgr.job(&a.id).unwrap().status, JobStatus::Canceled);
    assert!(store.library().is_empty());
}

#[tokio::test]
async fn batch_with_valid_and_invalid_items() {
    let dir = tempdir().unwrap();
    let cfg = Config::for_tests(dir.path());
    let store = Store::shared(&cfg).unwrap();
    let mgr = DownloadManager::new_for_tests(&cfg, store.clone());
    let server = TestServer::start().await;

    let valid = test_post("b1", server.url("/ok.jpg"));
    let invalid_scheme = test_post("b2", "http://example.com/evil.jpg".to_string());
    let mut invalid_uid = test_post("b3", server.url("/ok.jpg"));
    invalid_uid.uid = "e621:wrong".to_string();

    let jobs = mgr.enqueue_batch(vec![valid.clone(), invalid_scheme.clone(), invalid_uid.clone()]);
    assert_eq!(jobs.len(), 3);
    assert_eq!(jobs[0].uid, "e621:b1");
    assert_eq!(jobs[1].uid, "e621:b2");
    assert_eq!(jobs[2].uid, "e621:wrong");

    // Invalid items become Failed jobs immediately, in input order.
    assert_eq!(jobs[1].status, JobStatus::Failed);
    let e1 = jobs[1].error.clone().expect("error message");
    assert!(
        e1.contains("loopback") || e1.contains("https"),
        "unexpected validation error: {e1}"
    );
    assert!(jobs[1].finished_at.is_some());
    assert_eq!(jobs[2].status, JobStatus::Failed);
    assert!(jobs[2].error.as_deref().unwrap().contains("uid"));
    assert!(jobs[2].finished_at.is_some());
    assert_eq!(mgr.job(&jobs[1].id).unwrap().status, JobStatus::Failed);
    assert_eq!(mgr.job(&jobs[2].id).unwrap().status, JobStatus::Failed);

    // The valid one completes.
    let done = wait_terminal(&mgr, &jobs[0].id).await;
    assert_eq!(done.status, JobStatus::Done, "job failed: {:?}", done.error);
    assert_eq!(done.filename.as_deref(), Some("e621_b1.jpg"));
    assert!(!cfg.downloads_dir.join("e621_b2.jpg").exists());
    assert!(!cfg.downloads_dir.join("e621_b3.jpg").exists());

    // Library contains exactly the valid item.
    let lib = store.library();
    assert_eq!(lib.len(), 1);
    assert_eq!(lib[0].uid, "e621:b1");
    assert_eq!(Store::load(&cfg).unwrap().library().len(), 1);

    // All three jobs are listed: newest finished first → b1 (finished last),
    // then b3 (registered second), then b2.
    let all = mgr.jobs();
    assert_eq!(all.len(), 3);
    assert_eq!(all[0].id, jobs[0].id);
    assert_eq!(all[0].status, JobStatus::Done);
    assert_eq!(all[1].id, jobs[2].id);
    assert_eq!(all[1].status, JobStatus::Failed);
    assert_eq!(all[2].id, jobs[1].id);
    assert_eq!(all[2].status, JobStatus::Failed);
}

#[tokio::test]
async fn batch_duplicates_are_queued_once() {
    let dir = tempdir().unwrap();
    let cfg = Config::for_tests(dir.path());
    let store = Store::shared(&cfg).unwrap();
    let mgr = DownloadManager::new_for_tests(&cfg, store.clone());
    let server = TestServer::start().await;

    let slow = test_post("batchdup", server.url("/slow.bin"));
    let jobs = mgr.enqueue_batch(vec![slow.clone(), slow.clone(), slow.clone()]);
    assert_eq!(jobs.len(), 3);
    assert_eq!(jobs[0].id, jobs[1].id);
    assert_eq!(jobs[1].id, jobs[2].id);
    assert!(matches!(jobs[0].status, JobStatus::Queued | JobStatus::Running));

    let active: Vec<Job> = mgr
        .jobs()
        .into_iter()
        .filter(|j| j.uid == "e621:batchdup" && !j.status.is_terminal())
        .collect();
    assert_eq!(active.len(), 1, "duplicates in one batch must spawn once");
    assert_eq!(mgr.jobs().len(), 1);

    mgr.cancel(&jobs[0].id).unwrap();
    wait_until("usunięcie pliku .part", || {
        dir_entries(&cfg.downloads_dir).is_empty()
    })
    .await;
    assert!(store.library_item("e621:batchdup").is_none());
}

#[tokio::test]
async fn redirects_are_followed_only_to_policy_allowed_targets() {
    let dir = tempdir().unwrap();
    let cfg = Config::for_tests(dir.path());
    let store = Store::shared(&cfg).unwrap();
    let mgr = DownloadManager::new_for_tests(&cfg, store.clone());
    let server = TestServer::start().await;

    // Allowed redirect (same loopback mock host under the test policy).
    let ok = test_post("r1", server.url("/redirect"));
    let j1 = mgr.enqueue(ok).unwrap();
    let done = wait_terminal(&mgr, &j1.id).await;
    assert_eq!(done.status, JobStatus::Done, "job failed: {:?}", done.error);
    assert_eq!(done.filename.as_deref(), Some("e621_r1.jpg"));
    assert_eq!(std::fs::read(cfg.downloads_dir.join("e621_r1.jpg")).unwrap(), ok_bytes());

    // Redirect to a disallowed host must fail.
    let bad = test_post("r2", server.url("/redirect-bad"));
    let j2 = mgr.enqueue(bad).unwrap();
    let f2 = wait_terminal(&mgr, &j2.id).await;
    assert_eq!(f2.status, JobStatus::Failed);
    let e2 = f2.error.clone().unwrap();
    assert!(
        e2.contains("niedozwolony") || e2.contains("przekierow"),
        "unexpected redirect error: {e2}"
    );

    // Redirect to a non-https scheme must fail too.
    let ftp = test_post("r3", server.url("/redirect-ftp"));
    let j3 = mgr.enqueue(ftp).unwrap();
    let f3 = wait_terminal(&mgr, &j3.id).await;
    assert_eq!(f3.status, JobStatus::Failed);
    let e3 = f3.error.clone().unwrap();
    assert!(
        e3.contains("niedozwolony") || e3.contains("przekierow") || e3.contains("https"),
        "unexpected redirect error: {e3}"
    );

    // Only the allowed download is on disk / in the library.
    assert!(!cfg.downloads_dir.join("e621_r2.jpg").exists());
    assert!(!cfg.downloads_dir.join("e621_r3.jpg").exists());
    assert_eq!(dir_entries(&cfg.downloads_dir), vec!["e621_r1.jpg".to_string()]);
    let lib = store.library();
    assert_eq!(lib.len(), 1);
    assert_eq!(lib[0].uid, "e621:r1");
}

#[tokio::test]
async fn download_without_content_length_works_and_batch_video_and_sanitized_id() {
    let dir = tempdir().unwrap();
    let cfg = Config::for_tests(dir.path());
    let store = Store::shared(&cfg).unwrap();
    let mgr = DownloadManager::new_for_tests(&cfg, store.clone());
    let server = TestServer::start().await;

    // Chunked response without Content-Length.
    let p1 = test_post("chunk1", server.url("/no-length"));
    let j1 = mgr.enqueue(p1).unwrap();
    let d1 = wait_terminal(&mgr, &j1.id).await;
    assert_eq!(d1.status, JobStatus::Done, "job failed: {:?}", d1.error);
    assert_eq!(d1.filename.as_deref(), Some("e621_chunk1.jpg"));
    assert_eq!(d1.bytes as usize, NO_LENGTH_BODY.len());
    assert_eq!(d1.total_bytes, Some(NO_LENGTH_BODY.len() as u64));
    assert_eq!(
        std::fs::read(cfg.downloads_dir.join("e621_chunk1.jpg")).unwrap(),
        NO_LENGTH_BODY
    );

    // Video item: extension and media type come from the post, not the URL path.
    let mut video = test_post("vid1", server.url("/no-length"));
    video.media_type = MediaType::Video;
    video.file_ext = "webm".into();
    video.width = 1920;
    video.height = 1080;
    video.duration_ms = Some(12_345);
    let j2 = mgr.enqueue(video).unwrap();
    let d2 = wait_terminal(&mgr, &j2.id).await;
    assert_eq!(d2.status, JobStatus::Done, "job failed: {:?}", d2.error);
    assert_eq!(d2.filename.as_deref(), Some("e621_vid1.webm"));
    assert_eq!(d2.media_type, Some(MediaType::Video));
    let item2 = store.library_item("e621:vid1").unwrap();
    assert_eq!(item2.media_type, MediaType::Video);
    assert_eq!(item2.file_ext, "webm");
    assert_eq!(item2.duration_ms, Some(12_345));
    assert_eq!((item2.width, item2.height), (1920, 1080));

    // Unsafe characters in source/id are sanitized into a plain basename.
    let weird = make_post("rule34", "abc def/../ghi", server.url("/video.webm"));
    let j3 = mgr.enqueue(weird).unwrap();
    let d3 = wait_terminal(&mgr, &j3.id).await;
    assert_eq!(d3.status, JobStatus::Done, "job failed: {:?}", d3.error);
    assert_eq!(d3.filename.as_deref(), Some("rule34_abc_def_ghi.jpg"));
    let fname = d3.filename.unwrap();
    assert!(!fname.contains('/') && !fname.contains(".."));
    assert_eq!(std::fs::read(cfg.downloads_dir.join(&fname)).unwrap(), VIDEO_BODY);
    assert_eq!(store.library().len(), 3);
}

#[tokio::test]
async fn delete_library_item_removes_entry_file_and_jobs() {
    let dir = tempdir().unwrap();
    let cfg = Config::for_tests(dir.path());
    let store = Store::shared(&cfg).unwrap();
    let mgr = DownloadManager::new_for_tests(&cfg, store.clone());
    let server = TestServer::start().await;

    let post = test_post("del1", server.url("/ok.jpg"));
    let j = mgr.enqueue(post.clone()).unwrap();
    let done = wait_terminal(&mgr, &j.id).await;
    assert_eq!(done.status, JobStatus::Done, "job failed: {:?}", done.error);
    let file_path = cfg.downloads_dir.join("e621_del1.jpg");
    assert!(file_path.is_file());
    assert_eq!(store.library().len(), 1);

    // First delete: removes store entry, file and Done job.
    assert!(mgr.delete_library_item("e621:del1").unwrap());
    assert!(!file_path.exists());
    assert!(store.library().is_empty());
    assert!(store.library_item("e621:del1").is_none());
    assert!(Store::load(&cfg).unwrap().library().is_empty());
    assert!(dir_entries(&cfg.downloads_dir).is_empty());
    assert!(mgr.job(&j.id).is_none(), "Done job for deleted item should be removed");
    assert!(mgr.jobs().iter().all(|job| job.uid != "e621:del1" || job.status == JobStatus::Failed));

    // Second delete: nothing left → Ok(false).
    assert!(!mgr.delete_library_item("e621:del1").unwrap());
    assert!(!mgr.delete_library_item("e621:never_existed").unwrap());

    // Re-downloading after deletion works and creates a fresh job.
    let j2 = mgr.enqueue(post).unwrap();
    assert_ne!(j2.id, j.id);
    let done2 = wait_terminal(&mgr, &j2.id).await;
    assert_eq!(done2.status, JobStatus::Done, "job failed: {:?}", done2.error);
    assert!(file_path.is_file());
    assert_eq!(store.library().len(), 1);

    // Deleting while a download is active cancels it and leaves no files.
    let slow = test_post("delactive", server.url("/slow.bin"));
    let js = mgr.enqueue(slow).unwrap();
    wait_until("aktywne pobieranie", || {
        mgr.job(&js.id)
            .map(|j| j.status == JobStatus::Running && j.bytes > 0)
            .unwrap_or(false)
    })
    .await;
    let existed = mgr.delete_library_item("e621:delactive").unwrap();
    assert!(!existed, "no library entry existed for the active download");
    assert!(
        mgr.job(&js.id).map(|j| j.status.is_terminal()).unwrap_or(true),
        "active job must be canceled by delete_library_item"
    );
    wait_until("brak plików .part po anulowaniu", || {
        dir_entries(&cfg.downloads_dir) == vec!["e621_del1.jpg".to_string()]
    })
    .await;
    assert!(store.library_item("e621:delactive").is_none());
    assert_eq!(store.library().len(), 1);
}

#[tokio::test]
async fn delete_library_item_refuses_unsafe_filenames_and_symlinks() {
    let dir = tempdir().unwrap();
    let cfg = Config::for_tests(dir.path());
    let store = Store::shared(&cfg).unwrap();
    let mgr = DownloadManager::new_for_tests(&cfg, store.clone());

    // A file outside the downloads directory that must survive every attempt.
    let outside = dir.path().join("outside-secret.txt");
    std::fs::write(&outside, b"do not delete").unwrap();

    for (uid_id, filename) in [
        ("evil1", "../outside-secret.txt"),
        ("evil2", "sub/../../outside-secret.txt"),
        ("evil3", "..\\outside-secret.txt"),
        ("evil4", "/etc/passwd"),
        ("evil5", ".."),
        ("evil6", ""),
        ("evil7", ".hidden"),
    ] {
        store
            .add_library_item(lib_item("e621", uid_id, filename, 10))
            .unwrap();
        assert!(
            mgr.delete_library_item(&format!("e621:{uid_id}")).unwrap(),
            "entry {uid_id} existed"
        );
        assert!(store.library_item(&format!("e621:{uid_id}")).is_none());
        assert_eq!(
            std::fs::read(&outside).unwrap(),
            b"do not delete",
            "outside file touched via filename {filename:?}"
        );
    }
    assert!(store.library().is_empty());

    // Safe basename whose file does not exist: entry still removed, no error.
    store
        .add_library_item(lib_item("e621", "ghost", "ghost_file.jpg", 10))
        .unwrap();
    assert!(mgr.delete_library_item("e621:ghost").unwrap());
    assert!(store.library().is_empty());

    // Unix symlink inside downloads dir must not be followed/deleted through.
    #[cfg(unix)]
    {
        std::fs::create_dir_all(&cfg.downloads_dir).unwrap();
        let outside2 = dir.path().join("outside-target.txt");
        std::fs::write(&outside2, b"target intact").unwrap();
        let link = cfg.downloads_dir.join("e621_link.jpg");
        std::os::unix::fs::symlink(&outside2, &link).unwrap();

        store
            .add_library_item(lib_item("e621", "link", "e621_link.jpg", 10))
            .unwrap();
        assert!(mgr.delete_library_item("e621:link").unwrap());
        assert!(store.library().is_empty());
        assert_eq!(std::fs::read(&outside2).unwrap(), b"target intact");
        assert!(outside2.exists());
    }
}

#[tokio::test]
async fn jobs_ordering_and_pruning_of_finished_jobs() {
    let dir = tempdir().unwrap();
    let cfg = Config::for_tests(dir.path());
    let store = Store::shared(&cfg).unwrap();
    let mgr = DownloadManager::new_for_tests(&cfg, store.clone());
    let server = TestServer::start().await;

    // 105 invalid items → 105 Failed jobs, only the newest 100 are kept.
    let mut items = Vec::new();
    for i in 0..105 {
        items.push(test_post(&format!("p{i}"), "http://evil.example/x.jpg".to_string()));
    }
    let created = mgr.enqueue_batch(items);
    assert_eq!(created.len(), 105);
    assert!(created.iter().all(|j| j.status == JobStatus::Failed));

    let all = mgr.jobs();
    assert_eq!(all.len(), 100);
    assert_eq!(all[0].uid, "e621:p104");
    assert_eq!(all[0].id, created[104].id);
    assert_eq!(all[99].uid, "e621:p5");
    assert_eq!(all[99].id, created[5].id);
    // p0..p4 were pruned from the map.
    for j in &created[..5] {
        assert!(mgr.job(&j.id).is_none(), "oldest finished jobs must be pruned");
    }
    assert!(mgr.job(&created[5].id).is_some());

    // Active jobs are listed before finished ones (newest active first).
    let slow = mgr.enqueue(test_post("active1", server.url("/slow.bin"))).unwrap();
    let all = mgr.jobs();
    assert_eq!(all.len(), 101);
    assert_eq!(all[0].id, slow.id);
    assert!(!all[0].status.is_terminal());
    assert_eq!(all[1].id, created[104].id);
    assert_eq!(all[100].id, created[5].id);

    // Canceling turns it into the newest finished job → p5 gets pruned.
    mgr.cancel(&slow.id).unwrap();
    wait_until("usunięcie pliku .part", || {
        dir_entries(&cfg.downloads_dir).is_empty()
    })
    .await;
    wait_until("status zadania zaktualizowany", || {
        mgr.job(&slow.id).map(|j| j.status == JobStatus::Canceled).unwrap_or(false)
    })
    .await;
    let all = mgr.jobs();
    assert_eq!(all.len(), 100);
    assert_eq!(all[0].id, slow.id);
    assert_eq!(all[1].id, created[104].id);
    assert_eq!(all[99].id, created[6].id);
    assert!(mgr.job(&created[5].id).is_none());

    // A completed download becomes the newest finished job; p6 gets pruned.
    let ok = mgr.enqueue(test_post("ok1", server.url("/ok.jpg"))).unwrap();
    let done = wait_terminal(&mgr, &ok.id).await;
    assert_eq!(done.status, JobStatus::Done, "job failed: {:?}", done.error);
    let all = mgr.jobs();
    assert_eq!(all.len(), 100);
    assert_eq!(all[0].id, ok.id);
    assert_eq!(all[0].status, JobStatus::Done);
    assert_eq!(all[1].id, slow.id);
    assert_eq!(all[2].id, created[104].id);
    assert_eq!(all[99].id, created[7].id);
    assert!(mgr.job(&created[6].id).is_none());
}
