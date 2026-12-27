//! Offline tests for all seven provider adapters (Rule34, Gelbooru, e621,
//! Danbooru, Safebooru, Konachan, Yandere).
//!
//! Fixtures in `tests/fixtures/` were captured SFW from the public APIs on
//! 2026-12-26 (or are small synthetic payloads for key-protected sources — see
//! `tests/fixtures/README.md`). Live smoke tests are `#[ignore]`d; run them
//! with `cargo test --test providers -- --ignored --nocapture`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use tag_gallery::config::{Config, SourceCredentials};
use tag_gallery::model::{ext_from_url, MediaType, Post, Rating, TagKind};
use tag_gallery::providers::{
    build_providers, danbooru, e621, gelbooru, konachan, rule34, safebooru, yandere, ErrorKind,
    ProviderQuery, SAFETY_UPSTREAM_TAGS,
};
use url::Url;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn fixture(name: &str) -> String {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("nie można odczytać {}: {e}", path.display()))
}

fn test_config() -> Config {
    Config::for_tests(Path::new("/tmp/tag-gallery-providers-test"))
}

/// Config with `[sources.<id>]` entries: `(id, user_id, login, api_key)`.
type CredEntry<'a> = (&'a str, Option<&'a str>, Option<&'a str>, Option<&'a str>);

fn creds_cfg(entries: &[CredEntry<'_>]) -> Config {
    let mut cfg = test_config();
    for &(id, user_id, login, api_key) in entries {
        cfg.file.sources.sources.insert(
            id.to_string(),
            SourceCredentials {
                enabled: None,
                user_id: user_id.map(str::to_string),
                login: login.map(str::to_string),
                api_key: api_key.map(str::to_string),
            },
        );
    }
    cfg
}

fn make_query(
    tags: &[&str],
    exclude: &[&str],
    with_safety: bool,
    limit: u32,
    page: u32,
) -> ProviderQuery {
    ProviderQuery {
        tags: tags.iter().map(|s| s.to_string()).collect(),
        exclude_tags: exclude.iter().map(|s| s.to_string()).collect(),
        safety_excludes: if with_safety {
            SAFETY_UPSTREAM_TAGS.iter().map(|s| s.to_string()).collect()
        } else {
            Vec::new()
        },
        limit,
        page,
    }
}

fn parsed(url: &str) -> Url {
    Url::parse(url).unwrap_or_else(|e| panic!("nieprawidłowy URL {url}: {e}"))
}

fn param(url: &str, key: &str) -> Option<String> {
    parsed(url)
        .query_pairs()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.into_owned())
}

fn query_keys(url: &str) -> Vec<String> {
    parsed(url).query_pairs().map(|(k, _)| k.into_owned()).collect()
}

fn tag_list(url: &str) -> Vec<String> {
    param(url, "tags")
        .map(|s| s.split_whitespace().map(str::to_string).collect())
        .unwrap_or_default()
}

fn tag_names(post: &Post) -> Vec<&str> {
    post.tags.iter().map(|t| t.name.as_str()).collect()
}

fn tag_kind(post: &Post, name: &str) -> Option<TagKind> {
    post.tags.iter().find(|t| t.name == name).map(|t| t.kind)
}

/// Cross-source invariants every normalised post must satisfy.
fn check_posts(posts: &[Post], source: &str, label: &str) {
    for p in posts {
        assert_eq!(p.source, source, "source id");
        assert_eq!(p.source_label, label, "source label");
        assert_eq!(p.uid, format!("{source}:{}", p.id), "uid");
        assert!(!p.id.is_empty(), "id");
        assert!(!p.post_url.is_empty(), "post_url for {}", p.uid);
        assert!(!p.file_url.is_empty(), "file_url for {}", p.uid);
        assert!(!p.preview_url.is_empty(), "preview_url for {}", p.uid);

        // Preview must always be an image — never a video container.
        let pext = ext_from_url(&p.preview_url);
        assert!(
            !matches!(
                pext.as_str(),
                "mp4" | "webm" | "mov" | "mkv" | "m4v" | "avi" | "ogv"
            ),
            "{}: preview_url is a video: {}",
            p.uid,
            p.preview_url
        );

        // Tags are normalised, lowercase, unique.
        let mut seen: HashSet<&str> = HashSet::new();
        for t in &p.tags {
            assert!(!t.name.is_empty(), "empty tag in {}", p.uid);
            assert_eq!(
                t.name,
                t.name.to_ascii_lowercase(),
                "tag not lowercase in {}: {}",
                p.uid,
                t.name
            );
            assert!(
                !t.name.chars().any(char::is_whitespace),
                "tag contains whitespace in {}: {:?}",
                p.uid,
                t.name
            );
            assert!(
                seen.insert(t.name.as_str()),
                "duplicate tag {:?} in {}",
                t.name,
                p.uid
            );
        }

        // Extension and media type are consistent.
        assert!(!p.file_ext.is_empty(), "empty file_ext in {}", p.uid);
        assert_eq!(p.file_ext, p.file_ext.to_ascii_lowercase(), "{}", p.uid);
        assert!(!p.file_ext.starts_with('.'), "{}", p.uid);
        match p.file_ext.as_str() {
            "gif" => assert_eq!(p.media_type, MediaType::Gif, "{}", p.uid),
            "mp4" | "webm" | "mov" | "mkv" | "m4v" | "avi" | "ogv" => {
                assert_eq!(p.media_type, MediaType::Video, "{}", p.uid)
            }
            _ => assert_eq!(p.media_type, MediaType::Image, "{}", p.uid),
        }

        if let Some(sample) = &p.sample_url {
            assert!(!sample.is_empty(), "{}", p.uid);
            assert_ne!(sample, &p.file_url, "{}: sample_url == file_url", p.uid);
        }
        if let Some(created) = &p.created_at {
            assert!(!created.trim().is_empty(), "{}", p.uid);
        }
        assert_ne!(p.rating, Rating::Unknown, "{}: unknown rating", p.uid);
    }
}

// ---------------------------------------------------------------------------
// DAPI sources: Rule34, Gelbooru, Safebooru
// ---------------------------------------------------------------------------

#[test]
fn rule34_parses_synthetic_fixture() {
    let posts = rule34::parse_posts(&fixture("rule34_posts.json")).expect("rule34 fixture");
    assert_eq!(posts.len(), 3);
    check_posts(&posts, "rule34", "Rule34");

    let ids: Vec<&str> = posts.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["1001", "1002", "1003"]);

    // [0] plain image with numeric fields and string tags.
    let p = &posts[0];
    assert_eq!(p.post_url, "https://rule34.xxx/index.php?page=post&s=view&id=1001");
    assert_eq!(p.file_url, "https://api-cdn.rule34.xxx/images/1234/abc.jpg");
    assert_eq!(p.preview_url, "https://api-cdn.rule34.xxx/thumbnails/1234/thumbnail_abc.jpg");
    assert_eq!(
        p.sample_url.as_deref(),
        Some("https://api-cdn.rule34.xxx/samples/1234/sample_abc.jpg")
    );
    assert_eq!(p.file_ext, "jpg");
    assert_eq!(p.media_type, MediaType::Image);
    assert_eq!((p.width, p.height), (1280, 720));
    assert_eq!(p.duration_ms, None);
    assert_eq!(p.file_size, Some(123_456));
    assert_eq!(p.rating, Rating::Safe);
    assert_eq!(p.score, Some(42));
    assert_eq!(p.md5.as_deref(), Some("11111111111111111111111111111111"));
    assert_eq!(p.created_at.as_deref(), Some("Sat Dec 26 09:00:00 -0500 2026"));
    assert_eq!(p.source_url.as_deref(), Some("https://example.invalid/art/1001"));
    assert_eq!(tag_names(p), ["1girl", "solo", "red_hair", "landscape", "sky"]);
    assert!(p.tags.iter().all(|t| t.kind == TagKind::General));

    // [1] video with string numbers and duration in seconds.
    let p = &posts[1];
    assert_eq!(p.file_ext, "mp4");
    assert_eq!(p.media_type, MediaType::Video);
    assert_eq!((p.width, p.height), (640, 360));
    assert_eq!(p.duration_ms, Some(8_500));
    assert_eq!(p.score, Some(17));
    assert_eq!(p.file_size, Some(999_999));
    assert_eq!(p.rating, Rating::Safe);
    assert_eq!(p.source_url, None, "empty source must be dropped");
    assert_eq!(p.preview_url, "https://api-cdn.rule34.xxx/thumbnails/1234/thumbnail_def.jpg");
    assert_eq!(
        p.sample_url.as_deref(),
        Some("https://api-cdn.rule34.xxx/samples/1234/sample_def.jpg")
    );
    assert_eq!(tag_names(p), ["animated", "video", "1girl", "landscape"]);

    // [2] webp image with empty preview/sample (falls back to file_url) and array tags.
    let p = &posts[2];
    assert_eq!(p.file_url, "https://api-cdn.rule34.xxx/images/1234/ghi.webp?ver=2");
    assert_eq!(p.file_ext, "webp", "query string must not leak into extension");
    assert_eq!(p.media_type, MediaType::Image);
    assert_eq!(p.preview_url, p.file_url);
    assert_eq!(p.sample_url, None);
    assert_eq!(p.file_size, None);
    assert_eq!(p.score, Some(3));
    assert_eq!(tag_names(p), ["solo", "landscape", "sunset"]);
}

#[test]
fn gelbooru_parses_wrapped_fixture() {
    let posts = gelbooru::parse_posts(&fixture("gelbooru_posts.json")).expect("gelbooru fixture");
    assert_eq!(posts.len(), 3);
    check_posts(&posts, "gelbooru", "Gelbooru");
    let ids: Vec<&str> = posts.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["9001", "9002", "9003"]);

    let p = &posts[0];
    assert_eq!(p.post_url, "https://gelbooru.com/index.php?page=post&s=view&id=9001");
    assert_eq!(p.rating, Rating::Safe, "'general' → Safe");
    assert_eq!(p.file_ext, "jpg");
    assert_eq!((p.width, p.height), (1920, 1080));
    assert_eq!(p.score, Some(15));
    assert_eq!(p.file_size, Some(345_678));
    assert_eq!(p.duration_ms, None);
    assert_eq!(tag_names(p).len(), 6);
    assert_eq!(tag_kind(p, "1girl"), Some(TagKind::General));
    assert_eq!(p.source_url.as_deref(), Some("https://example.invalid/art/9001"));

    let p = &posts[1];
    assert_eq!(p.rating, Rating::Questionable, "'sensitive' → Questionable");
    assert_eq!(p.file_ext, "png");
    assert_eq!(p.source_url, None, "'-' placeholder must be dropped");

    let p = &posts[2];
    assert_eq!(p.file_ext, "mp4");
    assert_eq!(p.media_type, MediaType::Video);
    assert_eq!(p.duration_ms, Some(15_000));
    assert_eq!(p.file_size, Some(9_999_999));
    assert_eq!(p.rating, Rating::Safe);
    assert_eq!(p.score, Some(0));
}

#[test]
fn safebooru_parses_live_fixture() {
    let posts = safebooru::parse_posts(&fixture("safebooru_posts.json")).expect("safebooru fixture");
    assert_eq!(posts.len(), 3);
    check_posts(&posts, "safebooru", "Safebooru (SFW)");
    let ids: Vec<&str> = posts.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["7460928", "7460927", "7460926"]);

    for p in &posts {
        assert_eq!(p.rating, Rating::Safe, "'general' → Safe");
        assert_eq!(p.media_type, MediaType::Image);
        assert_eq!(p.file_ext, "jpg", "extension inferred from image/file_url");
        assert_eq!(p.duration_ms, None);
        assert_eq!(p.file_size, None);
        assert_eq!(p.score, Some(0));
        assert!(p.width > 0 && p.height > 0);
        assert!(p.file_url.starts_with("https://safebooru.org/images/612/"));
        assert!(p.preview_url.starts_with("https://safebooru.org/thumbnails/612/thumbnail_"));
        assert!(p
            .sample_url
            .as_deref()
            .unwrap_or("")
            .starts_with("https://safebooru.org/samples/612/sample_"));
        assert!(p.md5.is_some());
        assert!(p.source_url.as_deref().unwrap_or("").starts_with("https://"));
        // Fixture dates: ids ...928/...927 at :52, ...926 at :51.
        let expected_at = if p.id == "7460926" {
            "Sat Dec 26 13:00:51 +0100 2026"
        } else {
            "Sat Dec 26 13:00:52 +0100 2026"
        };
        assert_eq!(p.created_at.as_deref(), Some(expected_at));
    }

    let first = &posts[0];
    assert_eq!(first.width, 1470);
    assert_eq!(first.height, 2048);
    assert_eq!(first.md5.as_deref(), Some("6f848f042522d4ab28288882086548c9"));
    assert_eq!(first.post_url, "https://safebooru.org/index.php?page=post&s=view&id=7460928");
    assert_eq!(first.tags.len(), 50);
    assert!(first.has_tag("1girl"));
    assert!(first.has_tag("suzuhara_lulu_(4th_costume)"));
    assert!(first.tags.iter().all(|t| t.kind == TagKind::General));

    // HTML entities in the tag string are decoded.
    let third = &posts[2];
    assert_eq!(third.tags.len(), 55);
    assert_eq!(tag_kind(third, ">_<"), Some(TagKind::General));
    assert!(third.has_tag(":3"));
    assert!(third.has_tag("2girls"));
    assert!(!third.has_tag("&gt;_&lt;"));
}

// ---------------------------------------------------------------------------
// e621
// ---------------------------------------------------------------------------

#[test]
fn e621_parses_live_array_fixture() {
    let posts = e621::parse_posts(&fixture("e621_posts.json")).expect("e621 fixture");
    assert_eq!(posts.len(), 3);
    check_posts(&posts, "e621", "e621");
    let ids: Vec<&str> = posts.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["6959397", "6959396", "6959388"]);

    // [0] jpg without a distinct sample (sample.jpg == original).
    let p = &posts[0];
    assert_eq!(p.uid, "e621:6959397");
    assert_eq!(p.post_url, "https://e621.net/posts/6959397");
    assert_eq!(
        p.file_url,
        "https://static1.e621.net/data/7d/ad/7dad53b106301900abdf60d08c2aa1a7.jpg"
    );
    assert_eq!(
        p.preview_url,
        "https://static1.e621.net/data/preview/7d/ad/7dad53b106301900abdf60d08c2aa1a7.jpg"
    );
    assert_eq!(p.sample_url, None, "sample identical to original is dropped");
    assert_eq!(p.file_ext, "jpg");
    assert_eq!(p.media_type, MediaType::Image);
    assert_eq!((p.width, p.height), (536, 1000));
    assert_eq!(p.duration_ms, None);
    assert_eq!(p.file_size, Some(119_044));
    assert_eq!(p.rating, Rating::Safe);
    assert_eq!(p.score, Some(1));
    assert_eq!(p.favorites_count, Some(0));
    assert_eq!(p.md5.as_deref(), Some("7dad53b106301900abdf60d08c2aa1a7"));
    assert_eq!(p.created_at.as_deref(), Some("2026-12-26T07:24:55.430-05:00"));
    assert_eq!(p.source_url.as_deref(), Some("https://www.furaffinity.net/view/39981928/"));
    assert_eq!(p.tags.len(), 50);
    assert!(p.tags.iter().all(|t| t.kind == TagKind::General));
    assert!(p.has_tag("anthro"));

    // [1] png with a distinct jpg sample and two source URLs (first is kept).
    let p = &posts[1];
    assert_eq!(p.file_ext, "png");
    assert_eq!((p.width, p.height), (1280, 1876));
    assert_eq!(p.file_size, Some(2_133_609));
    assert_eq!(p.score, Some(0));
    assert_eq!(p.favorites_count, Some(0));
    assert_eq!(
        p.preview_url,
        "https://static1.e621.net/data/preview/04/60/0460dc07a18dd3f75db6a671467a8f91.jpg"
    );
    assert_eq!(
        p.sample_url.as_deref(),
        Some("https://static1.e621.net/data/sample/04/60/0460dc07a18dd3f75db6a671467a8f91.jpg")
    );
    assert_eq!(
        p.source_url.as_deref(),
        Some("https://gorjee-art.tumblr.com/post/788745338569818112/the-heartache-of-chaos-infection-au-harmony")
    );
    assert_eq!(p.tags.len(), 62);

    let p = &posts[2];
    assert_eq!(p.id, "6959388");
    assert_eq!(p.file_ext, "png");
    assert_eq!((p.width, p.height), (1447, 1280));
    assert_eq!(p.file_size, Some(2_801_587));
    assert_eq!(p.tags.len(), 53);
    assert!(p.source_url.as_deref().unwrap_or("").starts_with("https://www.furaffinity.net/"));
}

#[test]
fn e621_parses_live_video_fixture() {
    let posts = e621::parse_posts(&fixture("e621_video.json")).expect("e621 video fixture");
    assert_eq!(posts.len(), 2);
    check_posts(&posts, "e621", "e621");

    let p = &posts[0];
    assert_eq!(p.id, "6958612");
    assert_eq!(p.file_ext, "mp4");
    assert_eq!(p.media_type, MediaType::Video);
    assert_eq!(p.duration_ms, Some(17_508), "17.507846 s → ms");
    assert_eq!((p.width, p.height), (720, 720));
    assert_eq!(p.file_size, Some(1_239_151));
    assert_eq!(p.score, Some(7));
    assert_eq!(p.favorites_count, Some(1));
    assert_eq!(p.rating, Rating::Safe);
    assert!(p.file_url.ends_with(".mp4"));
    assert_eq!(
        p.preview_url,
        "https://static1.e621.net/data/preview/01/17/0117a3ee8644f96be2b9a1b35f7157d6.jpg",
        "video preview must be the jpg thumbnail, not the mp4"
    );
    assert_eq!(
        p.sample_url.as_deref(),
        Some("https://static1.e621.net/data/sample/01/17/0117a3ee8644f96be2b9a1b35f7157d6.jpg")
    );
    assert_eq!(p.created_at.as_deref(), Some("2026-12-25T22:08:52.096-05:00"));
    assert_eq!(p.tags.len(), 37);
    assert!(p.has_tag("video"));
    assert_eq!(p.tags.len(), 37);

    let p = &posts[1];
    assert_eq!(p.id, "6958607");
    assert_eq!(p.media_type, MediaType::Video);
    assert_eq!(p.duration_ms, Some(29_958), "29.958334 s → ms");
    assert_eq!((p.width, p.height), (1920, 1328));
    assert_eq!(p.file_size, Some(22_394_254));
    assert_eq!(p.score, Some(5));
    assert_eq!(p.favorites_count, Some(0));
    assert_eq!(p.tags.len(), 79);
    assert!(p.preview_url.ends_with(".jpg"));
    assert!(p.sample_url.as_deref().unwrap_or("").ends_with(".jpg"));
}

#[test]
fn e621_parses_legacy_wrapped_fixture_with_tag_categories() {
    let posts = e621::parse_posts(&fixture("e621_legacy_posts.json")).expect("legacy e621 fixture");
    assert_eq!(posts.len(), 3);
    check_posts(&posts, "e621", "e621");
    let ids: Vec<&str> = posts.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["5000001", "5000002", "5000003"]);

    // [0] jpg with all legacy tag categories and total score object.
    let p = &posts[0];
    assert_eq!(p.file_ext, "jpg");
    assert_eq!(p.media_type, MediaType::Image);
    assert_eq!((p.width, p.height), (1600, 1200));
    assert_eq!(p.file_size, Some(456_789));
    assert_eq!(p.score, Some(115));
    assert_eq!(p.duration_ms, None);
    assert_eq!(p.rating, Rating::Safe);
    assert_eq!(p.md5.as_deref(), Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"));
    assert_eq!(p.created_at.as_deref(), Some("2025-05-01T12:34:56.789-04:00"));
    assert_eq!(p.source_url.as_deref(), Some("https://example.invalid/art/5000001"));
    assert_eq!(
        p.preview_url,
        "https://static1.e621.net/data/preview/aa/aa/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.jpg"
    );
    assert_eq!(
        p.sample_url.as_deref(),
        Some("https://static1.e621.net/data/sample/aa/aa/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.jpg")
    );
    assert_eq!(p.tags.len(), 12);
    assert_eq!(
        p.tags_of_kind(TagKind::General),
        ["landscape", "sky", "clouds", "outdoors", "day"]
    );
    assert_eq!(p.tags_of_kind(TagKind::Species), ["canid", "fox"]);
    assert_eq!(p.tags_of_kind(TagKind::Character), ["legacy_example_(character)"]);
    assert_eq!(p.tags_of_kind(TagKind::Copyright), ["legacy_example_(series)"]);
    assert_eq!(p.tags_of_kind(TagKind::Artist), ["sample_artist"]);
    assert_eq!(p.tags_of_kind(TagKind::Meta), ["highres"]);
    assert_eq!(p.tags_of_kind(TagKind::Lore), ["some_lore"]);
    assert_eq!(tag_kind(p, "fox"), Some(TagKind::Species));
    assert_eq!(tag_kind(p, "sample_artist"), Some(TagKind::Artist));

    // [1] webm video; legacy sample URL is the webm itself (not an image).
    let p = &posts[1];
    assert_eq!(p.file_ext, "webm");
    assert_eq!(p.media_type, MediaType::Video);
    assert_eq!((p.width, p.height), (1280, 720));
    assert_eq!(p.duration_ms, Some(12_500));
    assert_eq!(p.file_size, Some(2_345_678));
    assert_eq!(p.score, Some(29));
    assert_eq!(p.preview_url, "https://static1.e621.net/data/preview/bb/bb/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb.jpg");
    assert_eq!(p.sample_url, None, "video sample candidate must be rejected");
    assert_eq!(p.tags_of_kind(TagKind::General), ["animated", "video", "landscape", "waterfall"]);
    assert_eq!(p.tags_of_kind(TagKind::Artist), ["sample_animator"]);
    assert_eq!(p.tags_of_kind(TagKind::Meta), ["animated_webm"]);
    assert_eq!(p.tags.len(), 6);

    // [2] gif with no sources.
    let p = &posts[2];
    assert_eq!(p.file_ext, "gif");
    assert_eq!(p.media_type, MediaType::Gif);
    assert_eq!((p.width, p.height), (480, 480));
    assert_eq!(p.duration_ms, None);
    assert_eq!(p.file_size, Some(512_000));
    assert_eq!(p.score, Some(7));
    assert_eq!(p.sample_url, None);
    assert_eq!(p.source_url, None);
    assert_eq!(p.tags.len(), 7); // 4 general + 1 species + 1 artist + 1 meta in fixture
    assert_eq!(p.tags_of_kind(TagKind::Species), ["feline"]);
    assert_eq!(p.tags_of_kind(TagKind::Artist), ["sample_gif_artist"]);
    assert_eq!(p.tags_of_kind(TagKind::Meta), ["animated_gif"]);
}

// ---------------------------------------------------------------------------
// Danbooru
// ---------------------------------------------------------------------------

#[test]
fn danbooru_parses_live_fixture_with_categorised_tags() {
    let posts = danbooru::parse_posts(&fixture("danbooru_posts.json")).expect("danbooru fixture");
    assert_eq!(posts.len(), 3);
    check_posts(&posts, "danbooru", "Danbooru");
    let ids: Vec<&str> = posts.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["12859307", "12859306", "12859302"]);

    // [0] jpg with a `sample` media_asset variant.
    let p = &posts[0];
    assert_eq!(p.uid, "danbooru:12859307");
    assert_eq!(p.post_url, "https://danbooru.donmai.us/posts/12859307");
    assert_eq!(
        p.file_url,
        "https://cdn.donmai.us/original/5e/fa/5efac7550f9f387e164022daa2225829.jpg"
    );
    assert_eq!(
        p.preview_url,
        "https://cdn.donmai.us/180x180/5e/fa/5efac7550f9f387e164022daa2225829.jpg"
    );
    assert_eq!(
        p.sample_url.as_deref(),
        Some("https://cdn.donmai.us/sample/5e/fa/sample-5efac7550f9f387e164022daa2225829.jpg")
    );
    assert_eq!(p.file_ext, "jpg");
    assert_eq!(p.media_type, MediaType::Image);
    assert_eq!((p.width, p.height), (1859, 1849));
    assert_eq!(p.duration_ms, None);
    assert_eq!(p.file_size, Some(1_534_954));
    assert_eq!(p.rating, Rating::Safe, "'g' → Safe");
    assert_eq!(p.score, Some(0));
    assert_eq!(p.favorites_count, Some(0));
    assert!(p.md5.is_some());
    assert_eq!(p.created_at.as_deref(), Some("2026-12-26T07:27:03.545-05:00"));
    assert_eq!(
        p.source_url.as_deref(),
        Some("https://gongxuan50242.lofter.com/post/7e5aed63_2beec7590")
    );
    assert_eq!(p.tags.len(), 25);
    assert_eq!(p.tags_of_kind(TagKind::General).len(), 18);
    assert_eq!(p.tags_of_kind(TagKind::Artist), ["gongxuan50242"]);
    assert_eq!(p.tags_of_kind(TagKind::Character).len(), 4);
    assert!(p.tags_of_kind(TagKind::Character).contains(&"emma_woods"));
    assert_eq!(p.tags_of_kind(TagKind::Copyright), ["identity_v"]);
    assert_eq!(p.tags_of_kind(TagKind::Meta), ["highres"]);
    assert_eq!(p.tags_of_kind(TagKind::Species), Vec::<&str>::new());
    assert_eq!(tag_kind(p, "red_hair"), Some(TagKind::General));
    assert_eq!(tag_kind(p, "emma_woods"), Some(TagKind::Character));
    assert_eq!(tag_kind(p, "identity_v"), Some(TagKind::Copyright));
    assert_eq!(tag_kind(p, "gongxuan50242"), Some(TagKind::Artist));
    assert_eq!(tag_kind(p, "highres"), Some(TagKind::Meta));

    // [1] jpg without `sample` variant and with large_file_url == file_url.
    let p = &posts[1];
    assert_eq!(p.id, "12859306");
    assert_eq!(p.file_ext, "jpg");
    assert_eq!((p.width, p.height), (832, 1119));
    assert_eq!(p.file_size, Some(131_695));
    assert_eq!(
        p.preview_url,
        "https://cdn.donmai.us/180x180/88/66/8866e948c5beebc4eb4df26c70ea4172.jpg"
    );
    assert_eq!(p.sample_url, None);
    assert_eq!(p.tags.len(), 47);
    assert_eq!(p.tags_of_kind(TagKind::General).len(), 40);
    assert_eq!(p.tags_of_kind(TagKind::Character).len(), 3);
    assert_eq!(p.tags_of_kind(TagKind::Copyright).len(), 2);
    assert!(p.source_url.as_deref().unwrap_or("").starts_with("https://x.com/DeibittoG93733/status/"));

    // [2] png with meta tags.
    let p = &posts[2];
    assert_eq!(p.id, "12859302");
    assert_eq!(p.file_ext, "png");
    assert_eq!((p.width, p.height), (800, 1250));
    assert_eq!(p.file_size, Some(884_657));
    assert_eq!(p.sample_url, None);
    assert_eq!(p.tags.len(), 26);
    assert_eq!(p.tags_of_kind(TagKind::Artist), ["iroiroattena"]);
    assert_eq!(p.tags_of_kind(TagKind::Character), ["junko_(touhou)"]);
    assert_eq!(p.tags_of_kind(TagKind::Copyright), ["touhou"]);
    assert_eq!(p.tags_of_kind(TagKind::Meta), ["commentary_request", "highres"]);
    assert!(p.tags_of_kind(TagKind::General).contains(&"1girl"));
    assert!(p.source_url.as_deref().unwrap_or("").starts_with("https://i.pximg.net/"));
}

#[test]
fn danbooru_parses_live_video_fixture() {
    let posts = danbooru::parse_posts(&fixture("danbooru_video.json")).expect("danbooru video fixture");
    assert_eq!(posts.len(), 3);
    check_posts(&posts, "danbooru", "Danbooru");
    let ids: Vec<&str> = posts.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["12859113", "12859058", "12858909"]);

    let expected = [
        ("12859113", 13_025u64, (656u32, 1168u32), 822_214u64, Some(1i64), Some(1u64), 21usize),
        ("12859058", 9_000, (1280, 720), 620_725, Some(0), Some(0), 30),
        ("12858909", 8_033, (720, 1280), 625_121, Some(0), Some(0), 29),
    ];
    for (post, (id, duration_ms, dims, size, score, favs, ntags)) in posts.iter().zip(expected) {
        assert_eq!(post.id, id);
        assert_eq!(post.file_ext, "mp4");
        assert_eq!(post.media_type, MediaType::Video);
        assert_eq!(post.duration_ms, Some(duration_ms), "post {id}");
        assert_eq!((post.width, post.height), dims, "post {id}");
        assert_eq!(post.file_size, Some(size), "post {id}");
        assert_eq!(post.rating, Rating::Safe);
        assert_eq!(post.score, score);
        assert_eq!(post.favorites_count, favs);
        assert_eq!(post.tags.len(), ntags, "post {id}");
        assert!(post.file_url.ends_with(".mp4"));
        assert!(post.preview_url.ends_with(".jpg"), "video preview must be jpg");
        assert_eq!(post.sample_url, None);
        assert!(post.tags_of_kind(TagKind::Meta).contains(&"animated"));
        assert!(post.tags_of_kind(TagKind::Meta).contains(&"video"));
        assert!(post.created_at.as_deref().unwrap_or("").starts_with("2026-12-26T"));
    }

    assert_eq!(
        posts[0].tags_of_kind(TagKind::Meta),
        ["animated", "commentary_request", "sound", "video"]
    );
    assert_eq!(
        posts[1].tags_of_kind(TagKind::Meta),
        ["animated", "commentary", "english_commentary", "video"]
    );
    assert!(posts[1].tags_of_kind(TagKind::Character).is_empty());
}

// ---------------------------------------------------------------------------
// Moebooru: Konachan and Yandere
// ---------------------------------------------------------------------------

#[test]
fn konachan_parses_live_fixture() {
    let posts = konachan::parse_posts(&fixture("konachan_posts.json")).expect("konachan fixture");
    assert_eq!(posts.len(), 3);
    check_posts(&posts, "konachan", "Konachan");
    let ids: Vec<&str> = posts.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["412310", "412307", "412298"]);

    let p = &posts[0];
    assert_eq!(p.uid, "konachan:412310");
    assert_eq!(p.post_url, "https://konachan.com/post/show/412310");
    assert_eq!(p.file_ext, "png");
    assert_eq!(p.media_type, MediaType::Image);
    assert_eq!((p.width, p.height), (3840, 2160));
    assert_eq!(p.rating, Rating::Safe, "'s' → Safe");
    assert_eq!(p.score, Some(15));
    assert_eq!(p.file_size, Some(8_458_002));
    assert_eq!(p.duration_ms, None);
    assert_eq!(p.favorites_count, None);
    assert_eq!(p.md5.as_deref(), Some("06111059f1d12434b0056c8123056ed6"));
    assert_eq!(p.created_at.as_deref(), Some("2026-12-26T00:34:53Z"), "unix seconds → ISO-8601 UTC");
    assert_eq!(p.source_url.as_deref(), Some("https://www.pixiv.net/en/artworks/153109683"));
    assert_eq!(
        p.preview_url,
        "https://konachan.com/data/preview/06/11/06111059f1d12434b0056c8123056ed6.jpg"
    );
    assert!(p.sample_url.as_deref().unwrap_or("").starts_with("https://konachan.com/sample/"));
    assert_eq!(p.tags.len(), 15);
    assert_eq!(tag_kind(p, "azki_(hololive)"), Some(TagKind::General));
    assert!(p.has_tag("blush"));
    assert!(p.tags.iter().all(|t| t.kind == TagKind::General));

    let p = &posts[1];
    assert_eq!(p.id, "412307");
    assert_eq!(p.source_url, None, "empty source is omitted");
    assert_eq!(p.created_at.as_deref(), Some("2026-12-25T23:33:15Z"));
    assert_eq!((p.width, p.height), (9178, 5133));
    assert_eq!(p.score, Some(6));
    assert_eq!(p.tags.len(), 12);

    let p = &posts[2];
    assert_eq!(p.id, "412298");
    assert_eq!(p.created_at.as_deref(), Some("2026-12-25T16:24:25Z"));
    assert_eq!(p.score, Some(3));
    assert_eq!(p.tags.len(), 24);
    assert!(p.has_tag("furina_(genshin_impact)"));
    assert!(p.has_tag("genshin_impact"));
}

#[test]
fn yandere_parses_live_fixture() {
    let posts = yandere::parse_posts(&fixture("yandere_posts.json")).expect("yandere fixture");
    assert_eq!(posts.len(), 3);
    check_posts(&posts, "yandere", "Yandere");
    let ids: Vec<&str> = posts.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["1275114", "1275109", "1275108"]);

    let p = &posts[0];
    assert_eq!(p.uid, "yandere:1275114");
    assert_eq!(p.post_url, "https://yande.re/post/show/1275114");
    assert_eq!(p.file_ext, "jpg");
    assert_eq!(p.media_type, MediaType::Image);
    assert_eq!((p.width, p.height), (1464, 2500));
    assert_eq!(p.rating, Rating::Safe);
    assert_eq!(p.score, Some(1));
    assert_eq!(p.file_size, Some(432_678));
    assert_eq!(p.duration_ms, None);
    assert_eq!(p.md5.as_deref(), Some("c773c3e01e583760c59683a4215aaa79"));
    assert_eq!(p.created_at.as_deref(), Some("2026-12-26T12:09:37Z"));
    assert_eq!(
        p.source_url.as_deref(),
        Some("https://x.com/popemw2/status/2135689597871129087")
    );
    assert_eq!(
        p.preview_url,
        "https://assets.yande.re/data/preview/c7/73/c773c3e01e583760c59683a4215aaa79.jpg"
    );
    assert_eq!(
        p.sample_url.as_deref(),
        Some("https://files.yande.re/sample/c773c3e01e583760c59683a4215aaa79/yande.re%201275114%20sample%20dress%20pop%20summer_dress.jpg")
    );
    assert_eq!(tag_names(p), ["dress", "pop", "summer_dress"]);
    assert!(p.tags.iter().all(|t| t.kind == TagKind::General));

    let p = &posts[1];
    assert_eq!(p.id, "1275109");
    assert_eq!(p.created_at.as_deref(), Some("2026-12-26T11:06:04Z"));
    assert_eq!((p.width, p.height), (2500, 3537));
    assert_eq!(p.tags.len(), 5);
    assert_eq!(
        p.source_url.as_deref(),
        Some("https://cafe.naver.com/raumartacademy/264")
    );

    let p = &posts[2];
    assert_eq!(p.id, "1275108");
    assert_eq!(p.created_at.as_deref(), Some("2026-12-26T11:05:17Z"));
    assert_eq!(p.tags.len(), 7);
    assert!(p.has_tag("tendou_aris"));
    assert!(p.preview_url.ends_with(".jpg"));
}

// ---------------------------------------------------------------------------
// Query / URL building
// ---------------------------------------------------------------------------

#[test]
fn dapi_search_urls_include_credentials_only_when_given() {
    let query = make_query(&["red_hair", "1girl"], &["3d"], true, 40, 2);

    let url = rule34::build_search_url(&query, Some(("12345", "sekret")));
    let u = parsed(&url);
    assert_eq!(u.scheme(), "https");
    assert_eq!(u.host_str(), Some("api.rule34.xxx"));
    assert_eq!(u.path(), "/index.php");
    assert_eq!(param(&url, "page").as_deref(), Some("dapi"));
    assert_eq!(param(&url, "s").as_deref(), Some("post"));
    assert_eq!(param(&url, "q").as_deref(), Some("index"));
    assert_eq!(param(&url, "json").as_deref(), Some("1"));
    assert_eq!(param(&url, "limit").as_deref(), Some("40"));
    assert_eq!(param(&url, "pid").as_deref(), Some("1"), "page 2 → pid 1");
    assert_eq!(param(&url, "user_id").as_deref(), Some("12345"));
    assert_eq!(param(&url, "api_key").as_deref(), Some("sekret"));
    let tags = tag_list(&url);
    assert_eq!(&tags[..3], ["red_hair", "1girl", "-3d"]);
    assert_eq!(tags.len(), 13, "2 positives + 1 user exclusion + 10 safety tags");
    assert!(tags.contains(&"-loli".to_string()));
    assert!(tags.contains(&"-cub".to_string()));

    let no_creds = rule34::build_search_url(&query, None);
    assert_eq!(param(&no_creds, "user_id"), None);
    assert_eq!(param(&no_creds, "api_key"), None);
    assert_eq!(param(&no_creds, "limit").as_deref(), Some("40"));
    assert_eq!(tag_list(&no_creds), tags, "tags independent of credentials");

    // Gelbooru has its own endpoint but the same DAPI query shape.
    let url = gelbooru::build_search_url(&query, Some(("u1", "k1")));
    let u = parsed(&url);
    assert_eq!(u.host_str(), Some("gelbooru.com"));
    assert_eq!(u.path(), "/index.php");
    assert_eq!(param(&url, "user_id").as_deref(), Some("u1"));
    assert_eq!(param(&url, "api_key").as_deref(), Some("k1"));
    assert_eq!(param(&url, "pid").as_deref(), Some("1"));
    assert_eq!(tag_list(&url), tags);
    let no_creds = gelbooru::build_search_url(&query, None);
    assert_eq!(param(&no_creds, "user_id"), None);
    assert_eq!(param(&no_creds, "api_key"), None);

    // Safebooru never carries credentials (and the wrapper takes no creds arg).
    let url = safebooru::build_search_url(&query);
    let u = parsed(&url);
    assert_eq!(u.host_str(), Some("safebooru.org"));
    assert_eq!(u.path(), "/index.php");
    assert_eq!(param(&url, "s").as_deref(), Some("post"));
    assert_eq!(param(&url, "pid").as_deref(), Some("1"));
    assert_eq!(tag_list(&url), tags);
    let keys = query_keys(&url);
    assert!(!keys.iter().any(|k| k == "user_id" || k == "api_key"));
}

#[test]
fn dapi_limit_and_page_are_clamped() {
    let low = make_query(&["safe"], &[], false, 0, 0);
    let url = safebooru::build_search_url(&low);
    assert_eq!(param(&url, "limit").as_deref(), Some("1"));
    assert_eq!(param(&url, "pid").as_deref(), Some("0"), "page 0 clamped to 1 → pid 0");

    let high = make_query(&["safe"], &[], false, 500, 7);
    let url = safebooru::build_search_url(&high);
    assert_eq!(param(&url, "limit").as_deref(), Some("100"));
    assert_eq!(param(&url, "pid").as_deref(), Some("6"), "page 7 → pid 6");

    // Tag budget 20: 15 positives + 1 user exclusion + 10 safety = 26 parts →
    // 15 positives + exclusion + first 4 safety tags are kept.
    let pos: Vec<String> = (0..15).map(|i| format!("tag{i}")).collect();
    let refs: Vec<&str> = pos.iter().map(String::as_str).collect();
    let q = make_query(&refs, &["bad"], true, 10, 1);
    let tags = tag_list(&rule34::build_search_url(&q, None));
    assert_eq!(tags.len(), 20);
    assert_eq!(tags.iter().filter(|t| !t.starts_with('-')).count(), 15);
    assert!(tags.contains(&"-bad".to_string()));
    assert!(tags.contains(&"-loli".to_string()));
    assert!(tags.contains(&"-shotacon".to_string()));
    assert!(!tags.contains(&"-child".to_string()), "5th safety tag trimmed by budget");
    assert!(!tags.contains(&"-cub".to_string()));
}

#[test]
fn dapi_tag_url_building() {
    let url = rule34::build_tag_url("red h", 5, Some(("123", "k")));
    let u = parsed(&url);
    assert_eq!(u.host_str(), Some("api.rule34.xxx"));
    assert_eq!(u.path(), "/index.php");
    assert_eq!(param(&url, "page").as_deref(), Some("dapi"));
    assert_eq!(param(&url, "s").as_deref(), Some("tag"));
    assert_eq!(param(&url, "q").as_deref(), Some("index"));
    assert_eq!(param(&url, "json").as_deref(), Some("1"));
    assert_eq!(param(&url, "limit").as_deref(), Some("5"));
    assert_eq!(param(&url, "name_pattern").as_deref(), Some("%red h%"));
    assert_eq!(param(&url, "user_id").as_deref(), Some("123"));
    assert_eq!(param(&url, "api_key").as_deref(), Some("k"));

    let url = gelbooru::build_tag_url("red", 500, None);
    assert_eq!(parsed(&url).host_str(), Some("gelbooru.com"));
    assert_eq!(param(&url, "name_pattern").as_deref(), Some("%red%"));
    assert_eq!(param(&url, "limit").as_deref(), Some("100"));
    assert_eq!(param(&url, "user_id"), None);
    assert_eq!(param(&url, "api_key"), None);

    let url = rule34::build_tag_url("x", 0, None);
    assert_eq!(param(&url, "limit").as_deref(), Some("1"));
}

#[test]
fn e621_search_url_and_budget() {
    let q = make_query(&["red_hair", "1girl"], &["3d"], true, 40, 2);
    let url = e621::build_search_url(&q);
    let u = parsed(&url);
    assert_eq!(u.scheme(), "https");
    assert_eq!(u.host_str(), Some("e621.net"));
    assert_eq!(u.path(), "/posts.json");
    assert_eq!(param(&url, "limit").as_deref(), Some("40"));
    assert_eq!(param(&url, "page").as_deref(), Some("2"));
    let tags = tag_list(&url);
    assert_eq!(&tags[..3], ["red_hair", "1girl", "-3d"]);
    assert_eq!(tags.len(), 10, "e621 tag budget is 10");
    assert!(tags.contains(&"-loli".to_string()));
    assert!(!tags.contains(&"-cub".to_string()), "safety tags trimmed by budget");
    for key in ["api_key", "login", "user_id", "password"] {
        assert_eq!(param(&url, key), None, "no credentials in e621 URL");
    }
    assert!(!url.contains("secret"));

    // No tags at all → omit `tags` parameter.
    let url = e621::build_search_url(&make_query(&[], &[], false, 1, 1));
    assert_eq!(param(&url, "tags"), None);
    assert_eq!(param(&url, "limit").as_deref(), Some("1"));

    // Clamping.
    let url = e621::build_search_url(&make_query(&["x"], &[], false, 999, 0));
    assert_eq!(param(&url, "limit").as_deref(), Some("100"));
    assert_eq!(param(&url, "page").as_deref(), Some("1"));
    let url = e621::build_search_url(&make_query(&["x"], &[], false, 0, 3));
    assert_eq!(param(&url, "limit").as_deref(), Some("1"));
    assert_eq!(param(&url, "page").as_deref(), Some("3"));
}

#[test]
fn danbooru_search_url_omits_safety_excludes() {
    let q = make_query(&["1girl", "red_hair"], &["3d"], true, 40, 3);
    let url = danbooru::build_search_url(&q);
    let u = parsed(&url);
    assert_eq!(u.scheme(), "https");
    assert_eq!(u.host_str(), Some("danbooru.donmai.us"));
    assert_eq!(u.path(), "/posts.json");
    assert_eq!(param(&url, "limit").as_deref(), Some("40"));
    assert_eq!(param(&url, "page").as_deref(), Some("3"));
    assert_eq!(
        tag_list(&url),
        ["1girl", "red_hair", "-3d"],
        "safety exclusions are not appended for Danbooru"
    );
    for safety in SAFETY_UPSTREAM_TAGS {
        assert!(!tag_list(&url).contains(&format!("-{safety}")));
    }
    for key in ["api_key", "login", "user_id", "password"] {
        assert_eq!(param(&url, key), None, "no credentials in Danbooru URL");
    }

    // No tags at all → omit `tags` parameter.
    let url = danbooru::build_search_url(&make_query(&[], &[], false, 20, 1));
    assert_eq!(param(&url, "tags"), None);

    // Clamping.
    let url = danbooru::build_search_url(&make_query(&["x"], &[], false, 999, 0));
    assert_eq!(param(&url, "limit").as_deref(), Some("100"));
    assert_eq!(param(&url, "page").as_deref(), Some("1"));
    let url = danbooru::build_search_url(&make_query(&["x"], &[], false, 0, 2));
    assert_eq!(param(&url, "limit").as_deref(), Some("1"));
    assert_eq!(param(&url, "page").as_deref(), Some("2"));

    // Even without safety tags the full positive tag list is preserved (budget 0).
    let many: Vec<String> = (0..8).map(|i| format!("tag{i}")).collect();
    let refs: Vec<&str> = many.iter().map(String::as_str).collect();
    let q = make_query(&refs, &["bad"], true, 40, 1);
    assert_eq!(tag_list(&danbooru::build_search_url(&q)).len(), 9);
}

#[test]
fn e621_and_danbooru_use_basic_auth_not_url_params() {
    let q = make_query(&["rating:s"], &[], false, 5, 1);
    let client = reqwest::Client::new();
    let expected = "Basic YWxpY2U6czNjcmV0"; // base64("alice:s3cret")

    let req = e621::build_search_request(&client, &q, Some(("alice", "s3cret")))
        .build()
        .expect("build e621 request");
    let url = req.url().as_str();
    assert!(!url.contains("s3cret") && !url.contains("alice"), "creds leaked into URL: {url}");
    assert_eq!(param(url, "api_key"), None);
    assert_eq!(
        req.headers().get(reqwest::header::AUTHORIZATION).and_then(|v| v.to_str().ok()),
        Some(expected)
    );
    let req = e621::build_search_request(&client, &q, None)
        .build()
        .expect("build anonymous e621 request");
    assert!(req.headers().get(reqwest::header::AUTHORIZATION).is_none());

    let req = danbooru::build_search_request(&client, &q, Some(("alice", "s3cret")))
        .build()
        .expect("build danbooru request");
    let url = req.url().as_str();
    assert!(!url.contains("s3cret") && !url.contains("alice"), "creds leaked into URL: {url}");
    assert_eq!(param(url, "api_key"), None);
    assert_eq!(
        req.headers().get(reqwest::header::AUTHORIZATION).and_then(|v| v.to_str().ok()),
        Some(expected)
    );
    let req = danbooru::build_search_request(&client, &q, None)
        .build()
        .expect("build anonymous danbooru request");
    assert!(req.headers().get(reqwest::header::AUTHORIZATION).is_none());
}

#[test]
fn e621_tag_and_alias_urls() {
    let url = e621::build_tag_suggest_url("red h", 5);
    let u = parsed(&url);
    assert_eq!(u.host_str(), Some("e621.net"));
    assert_eq!(u.path(), "/tags.json");
    assert_eq!(param(&url, "search[name_matches]").as_deref(), Some("red h*"));
    assert_eq!(param(&url, "search[order]").as_deref(), Some("count"));
    assert_eq!(param(&url, "limit").as_deref(), Some("5"));
    assert_eq!(param(&e621::build_tag_suggest_url("x", 0), "limit").as_deref(), Some("1"));
    assert_eq!(param(&e621::build_tag_suggest_url("x", 500), "limit").as_deref(), Some("100"));

    let url = e621::build_alias_url(" Redhead ");
    let u = parsed(&url);
    assert_eq!(u.host_str(), Some("e621.net"));
    assert_eq!(u.path(), "/tag_aliases.json");
    assert_eq!(param(&url, "search[antecedent_name]").as_deref(), Some("redhead"));
    assert_eq!(param(&url, "search[status]").as_deref(), Some("active"));
    assert_eq!(param(&url, "limit").as_deref(), Some("25"));
    assert_eq!(
        param(&e621::build_alias_url("-redhead"), "search[antecedent_name]").as_deref(),
        Some("redhead")
    );
}

#[test]
fn danbooru_tag_and_alias_urls() {
    let url = danbooru::build_tag_suggest_url("red h", 5);
    let u = parsed(&url);
    assert_eq!(u.host_str(), Some("danbooru.donmai.us"));
    assert_eq!(u.path(), "/tags.json");
    assert_eq!(param(&url, "search[name_matches]").as_deref(), Some("*red h*"));
    assert_eq!(param(&url, "search[order]").as_deref(), Some("count"));
    assert_eq!(param(&url, "limit").as_deref(), Some("5"));
    assert_eq!(param(&danbooru::build_tag_suggest_url("x", 0), "limit").as_deref(), Some("1"));
    assert_eq!(param(&danbooru::build_tag_suggest_url("x", 500), "limit").as_deref(), Some("100"));

    let url = danbooru::build_alias_url(" Redhead ");
    let u = parsed(&url);
    assert_eq!(u.host_str(), Some("danbooru.donmai.us"));
    assert_eq!(u.path(), "/tag_aliases.json");
    assert_eq!(param(&url, "search[antecedent_name_matches]").as_deref(), Some("redhead"));
    assert_eq!(param(&url, "limit").as_deref(), Some("25"));
    assert_eq!(
        param(&danbooru::build_alias_url("-redhead"), "search[antecedent_name_matches]").as_deref(),
        Some("redhead")
    );
}

#[test]
fn moebooru_search_urls_and_tag_budget() {
    let q = make_query(&["1girl", "solo"], &["3d"], true, 40, 2);
    for (url, host) in [
        (konachan::build_search_url(&q), "konachan.com"),
        (yandere::build_search_url(&q), "yande.re"),
    ] {
        let u = parsed(&url);
        assert_eq!(u.scheme(), "https");
        assert_eq!(u.host_str(), Some(host));
        assert_eq!(u.path(), "/post.json");
        assert_eq!(param(&url, "limit").as_deref(), Some("40"));
        assert_eq!(param(&url, "page").as_deref(), Some("2"));
        let tags = tag_list(&url);
        assert_eq!(tags.len(), 6, "moebooru tag budget is 6");
        assert_eq!(&tags[..3], ["1girl", "solo", "-3d"]);
        assert_eq!(&tags[3..], ["-loli", "-lolicon", "-shota"]);
        for key in ["api_key", "user_id", "login"] {
            assert_eq!(param(&url, key), None);
        }
    }

    // Empty tags → no `tags` param; clamping.
    let empty = make_query(&[], &[], false, 0, 0);
    let url = konachan::build_search_url(&empty);
    assert_eq!(param(&url, "tags"), None);
    assert_eq!(param(&url, "limit").as_deref(), Some("1"));
    assert_eq!(param(&url, "page").as_deref(), Some("1"));
    let big = make_query(&["x"], &[], false, 1000, 4);
    let url = yandere::build_search_url(&big);
    assert_eq!(param(&url, "limit").as_deref(), Some("100"));
    assert_eq!(param(&url, "page").as_deref(), Some("4"));

    // All positives are always kept even when they exceed the budget.
    let five = make_query(&["a", "b", "c", "d", "e"], &["3d"], true, 10, 1);
    assert_eq!(
        tag_list(&konachan::build_search_url(&five)),
        ["a", "b", "c", "d", "e", "-3d"]
    );
    let eight: Vec<String> = (0..8).map(|i| format!("t{i}")).collect();
    let refs: Vec<&str> = eight.iter().map(String::as_str).collect();
    let over = make_query(&refs, &["3d"], true, 10, 1);
    let tags = tag_list(&yandere::build_search_url(&over));
    assert_eq!(tags.len(), 8, "8 positives keep budget max(6,8)=8, exclusions dropped");
    assert!(tags.iter().all(|t| !t.starts_with('-')));
}

#[test]
fn meta_tags_and_spaces_are_percent_encoded() {
    let url = safebooru::build_search_url(&make_query(&["rating:general", "1girl"], &[], false, 5, 1));
    assert!(url.contains("rating%3Ageneral+1girl"), "raw query: {url}");
    let url = e621::build_search_url(&make_query(&["rating:s", "1girl"], &[], false, 5, 1));
    assert!(url.contains("rating%3As+1girl"), "raw query: {url}");
    let url = danbooru::build_search_url(&make_query(&["rating:g", "1girl"], &[], false, 5, 1));
    assert!(url.contains("rating%3Ag+1girl"), "raw query: {url}");
    let url = konachan::build_search_url(&make_query(&["rating:safe", "1girl"], &[], false, 5, 1));
    assert!(url.contains("rating%3Asafe+1girl"), "raw query: {url}");
    let url = yandere::build_search_url(&make_query(&["rating:safe", "1girl"], &[], false, 5, 1));
    assert!(url.contains("rating%3Asafe+1girl"), "raw query: {url}");
    assert_eq!(
        tag_list(&url),
        ["rating:safe", "1girl"],
        "decoded tag value must preserve meta syntax"
    );
}

#[test]
fn moebooru_tag_urls() {
    let url = konachan::build_tag_suggest_url("red_h", 5);
    let u = parsed(&url);
    assert_eq!(u.host_str(), Some("konachan.com"));
    assert_eq!(u.path(), "/tag.json");
    assert_eq!(param(&url, "name").as_deref(), Some("red_h"));
    assert_eq!(param(&url, "limit").as_deref(), Some("5"));

    let url = yandere::build_tag_suggest_url("red h", 500);
    let u = parsed(&url);
    assert_eq!(u.host_str(), Some("yande.re"));
    assert_eq!(u.path(), "/tag.json");
    assert_eq!(param(&url, "name").as_deref(), Some("red h"));
    assert_eq!(param(&url, "limit").as_deref(), Some("100"));

    assert_eq!(param(&konachan::build_tag_suggest_url("x", 0), "limit").as_deref(), Some("1"));
    assert_eq!(param(&yandere::build_tag_suggest_url("x", 0), "limit").as_deref(), Some("1"));
}

// ---------------------------------------------------------------------------
// Parse and HTTP error handling
// ---------------------------------------------------------------------------

#[test]
fn dapi_auth_and_error_mapping() {
    // Rule34 answers unauthenticated requests with HTTP 200 and a JSON string.
    let err = rule34::parse_posts(&fixture("rule34_auth_error.json")).expect_err("auth string");
    assert_eq!(err.kind, ErrorKind::Auth);
    assert!(err.message.contains("Rule34"), "{}", err.message);
    assert!(err.message.contains("klucz API"), "{}", err.message);

    // Same for the other DAPI sites.
    let err = gelbooru::parse_posts("\"Missing authentication. Go to api.rule34.xxx\"").unwrap_err();
    assert_eq!(err.kind, ErrorKind::Auth);
    assert!(err.message.contains("Gelbooru"), "{}", err.message);
    assert!(err.message.contains("klucza API"), "{}", err.message);
    let err = safebooru::parse_posts("\"authentication required\"").unwrap_err();
    assert_eq!(err.kind, ErrorKind::Auth);
    let err = safebooru::parse_posts("Missing authentication").unwrap_err();
    assert_eq!(err.kind, ErrorKind::Auth, "raw non-JSON auth text is also Auth");

    // HTML/Cloudflare block page → Parse with the standard unreadable message.
    let html = fixture("html_block.html");
    for res in [
        rule34::parse_posts(&html),
        gelbooru::parse_posts(&html),
        safebooru::parse_posts(&html),
    ] {
        let err = res.expect_err("html must be rejected");
        assert_eq!(err.kind, ErrorKind::Parse);
        assert!(err.message.contains("nieczytelną odpowiedź"), "{}", err.message);
    }
    let err = safebooru::parse_posts(&html).unwrap_err();
    assert!(err.message.contains("Safebooru"), "{}", err.message);

    // Empty/whitespace/BOM bodies are a valid empty DAPI result (HTTP 200).
    for body in ["", "   \n\t", "\u{feff}", "\u{feff}  "] {
        assert!(rule34::parse_posts(body).unwrap().is_empty(), "rule34 {body:?}");
        assert!(gelbooru::parse_posts(body).unwrap().is_empty(), "gelbooru {body:?}");
        assert!(safebooru::parse_posts(body).unwrap().is_empty(), "safebooru {body:?}");
    }

    // Empty DAPI object shapes.
    assert!(rule34::parse_posts(r#"{"@attributes":{"limit":0,"offset":0,"count":0}}"#).unwrap().is_empty());
    assert!(gelbooru::parse_posts(r#"{"post":[]}"#).unwrap().is_empty());
    assert!(rule34::parse_posts(r#"{"post":null}"#).unwrap().is_empty());
    assert!(rule34::parse_posts("[]").unwrap().is_empty());

    // Single-object `post` wrapper.
    let one = serde_json::json!({"post":{"id":7,"file_url":"https://img.example/7.jpg","preview_url":"https://img.example/t7.jpg","rating":"safe","tags":"a b"}});
    let posts = gelbooru::parse_posts(&one.to_string()).unwrap();
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].uid, "gelbooru:7");
    assert_eq!(posts[0].file_ext, "jpg");
    assert_eq!(tag_names(&posts[0]), ["a", "b"]);

    // `{"posts":[...]}` wrapper is tolerated as a fallback.
    let wrapped = serde_json::json!({"posts":[{"id":9,"file_url":"https://img.example/9.png","preview_url":"https://img.example/t9.jpg","tags":"x"}]});
    assert_eq!(rule34::parse_posts(&wrapped.to_string()).unwrap().len(), 1);

    // Junk entries and posts without id/file URL are skipped, never panic.
    // id 12 has both id and file_url (preview falls back to file_url), so it survives.
    let junk = serde_json::json!([
        null, 5, "x", {},
        {"id": 10},
        {"id": 11, "file_url": "", "preview_url": "https://img.example/t11.jpg"},
        {"id": 12, "file_url": "https://img.example/12.jpg"},
        {"file_url": "https://img.example/13.jpg"}
    ]);
    let survived = rule34::parse_posts(&junk.to_string()).unwrap();
    assert_eq!(survived.len(), 1);
    assert_eq!(survived[0].uid, "rule34:12");

    // Non-auth JSON strings → Upstream; unknown objects → Parse.
    let err = rule34::parse_posts("\"upside down\"").unwrap_err();
    assert_eq!(err.kind, ErrorKind::Upstream);
    assert!(err.message.contains("nieoczekiwana odpowiedź API"));
    let err = gelbooru::parse_posts(r#"{"foo":"bar","success":false}"#).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Parse);
    let err = gelbooru::parse_posts(r#"{"success":false,"message":"Invalid tag syntax"}"#).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Query);
    assert!(err.message.contains("Invalid tag syntax"));
    let err = gelbooru::parse_posts(r#"{"success":false,"message":"Invalid API key"}"#).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Auth);

    // directory + image fallback when file_url is missing; star-rating strings.
    let fallback = serde_json::json!([{"id":77,"directory":12,"image":"abc.png","preview_url":"https://img.example/t.jpg","rating":"questionable","tags":"a"}]);
    let posts = rule34::parse_posts(&fallback.to_string()).unwrap();
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].file_url, "https://api-cdn.rule34.xxx/images/12/abc.png");
    assert_eq!(posts[0].file_ext, "png");
    assert_eq!(posts[0].rating, Rating::Questionable);
    assert_eq!(posts[0].preview_url, "https://img.example/t.jpg");
}

#[test]
fn dapi_http_error_classification() {
    let err = gelbooru::error_for_status(401, "");
    assert_eq!(err.kind, ErrorKind::Auth);
    assert!(err.message.contains("Gelbooru"));
    assert!(err.message.contains("HTTP 401"));
    assert!(err.message.contains("klucza API"), "hint appended: {}", err.message);

    let err = rule34::error_for_status(403, "");
    assert_eq!(err.kind, ErrorKind::Auth);
    assert!(err.message.contains("Rule34"));
    assert!(err.message.contains("HTTP 403"));
    assert!(err.message.contains("darmowego konta"), "hint appended: {}", err.message);

    let err = rule34::error_for_status(429, "");
    assert_eq!(err.kind, ErrorKind::RateLimit);
    assert!(err.message.contains("limit zapytań"), "{}", err.message);
    assert!(err.message.contains("HTTP 429"));

    let err = safebooru::error_for_status(500, "");
    assert_eq!(err.kind, ErrorKind::Upstream);
    assert!(err.message.contains("błąd serwera źródła"));
    assert!(err.message.contains("HTTP 500"));

    let err = safebooru::error_for_status(503, "Service Unavailable");
    assert_eq!(err.kind, ErrorKind::Upstream);

    let err = safebooru::error_for_status(404, "");
    assert_eq!(err.kind, ErrorKind::Upstream);
    assert!(err.message.contains("HTTP 404"));

    let err = safebooru::error_for_status(400, r#"{"message":"bad tag"}"#);
    assert_eq!(err.kind, ErrorKind::Query);
    assert!(err.message.contains("bad tag"));
    assert!(!err.message.contains("klucza API"), "safebooru has no auth hint");

    let err = safebooru::error_for_status(422, "");
    assert_eq!(err.kind, ErrorKind::Query);
    assert!(err.message.contains("HTTP 422"));

    // Auth-looking 400 message is upgraded to Auth (+ site hint).
    let err = gelbooru::error_for_status(400, r#"{"message":"Invalid API key"}"#);
    assert_eq!(err.kind, ErrorKind::Auth);
    assert!(err.message.contains("Invalid API key"));
    assert!(err.message.contains("Gelbooru"));
}

#[test]
fn e621_http_error_classification() {
    let err = e621::error_for_status(403, "");
    assert_eq!(err.kind, ErrorKind::Auth);
    assert!(err.message.contains("e621"));
    assert!(err.message.contains("HTTP 403"));
    assert!(err.message.contains("User-Agent"), "{}", err.message);

    let err = e621::error_for_status(429, "");
    assert_eq!(err.kind, ErrorKind::RateLimit);
    assert!(err.message.contains("limit zapytań"));

    let err = e621::error_for_status(500, "");
    assert_eq!(err.kind, ErrorKind::Upstream);
    assert!(err.message.contains("HTTP 500"));

    let err = e621::error_for_status(422, r#"{"message":"tags: invalid"}"#);
    assert_eq!(err.kind, ErrorKind::Query);
    assert!(err.message.contains("tags: invalid"));

    let err = e621::error_for_status(400, r#"{"error":"Invalid API key"}"#);
    assert_eq!(err.kind, ErrorKind::Auth);
    assert!(err.message.contains("User-Agent"), "auth errors append the e621 hint");
}

#[test]
fn danbooru_http_error_classification_and_hints() {
    let body = fixture("danbooru_422.json");
    let err = danbooru::error_for_status(422, &body, false);
    assert_eq!(err.kind, ErrorKind::Query);
    assert!(err.message.contains("Danbooru"), "{}", err.message);
    assert!(
        err.message.contains("You cannot search for more than 2 tags at a time."),
        "{}",
        err.message
    );
    assert!(err.message.contains(danbooru::ANON_TAG_LIMIT_HINT), "{}", err.message);
    assert_eq!(
        danbooru::ANON_TAG_LIMIT_HINT,
        "Danbooru bez logowania pozwala na maks. 2 tagi w zapytaniu — dodaj klucz API w Ustawieniach lub uprość zapytanie."
    );

    let authed = danbooru::error_for_status(422, &body, true);
    assert_eq!(authed.kind, ErrorKind::Query);
    assert!(authed.message.contains(danbooru::AUTH_TAG_LIMIT_HINT), "{}", authed.message);
    assert!(!authed.message.contains(danbooru::ANON_TAG_LIMIT_HINT));

    let wrapped = danbooru::error_for_status_anon(422, &body);
    assert_eq!(wrapped.kind, ErrorKind::Query);
    assert_eq!(
        wrapped.message,
        authed.message.replace(danbooru::AUTH_TAG_LIMIT_HINT, danbooru::ANON_TAG_LIMIT_HINT)
    );

    let err = danbooru::error_for_status(429, "", false);
    assert_eq!(err.kind, ErrorKind::RateLimit);
    assert!(err.message.contains("limit zapytań"));
    assert!(err.message.contains("Danbooru"));

    let err = danbooru::error_for_status(401, "", false);
    assert_eq!(err.kind, ErrorKind::Auth);
    assert!(err.message.contains("HTTP 401"));

    let err = danbooru::error_for_status(500, "", false);
    assert_eq!(err.kind, ErrorKind::Upstream);
    assert!(err.message.contains("HTTP 500"));

    let err = danbooru::error_for_status(400, "", false);
    assert_eq!(err.kind, ErrorKind::Query);
    assert!(err.message.contains("nieprawidłowe zapytanie (HTTP 400)"));
    assert!(!err.message.contains(danbooru::ANON_TAG_LIMIT_HINT), "hint only for 422");

    let err = danbooru::error_for_status(422, r#"{"message":"Invalid API key"}"#, false);
    assert_eq!(err.kind, ErrorKind::Auth);
}

#[test]
fn moebooru_http_error_classification() {
    let err = konachan::error_for_status(429, "");
    assert_eq!(err.kind, ErrorKind::RateLimit);
    assert!(err.message.contains("Konachan"));
    assert!(err.message.contains("limit zapytań"));

    let err = yandere::error_for_status(500, "");
    assert_eq!(err.kind, ErrorKind::Upstream);
    assert!(err.message.contains("Yandere"));
    assert!(err.message.contains("HTTP 500"));

    let err = konachan::error_for_status(403, "");
    assert_eq!(err.kind, ErrorKind::Auth);
    assert!(err.message.contains("HTTP 403"));

    let err = yandere::error_for_status(404, "");
    assert_eq!(err.kind, ErrorKind::Upstream);
    assert!(err.message.contains("HTTP 404"));

    let err = konachan::error_for_status(400, r#"{"message":"bad query"}"#);
    assert_eq!(err.kind, ErrorKind::Query);
    assert!(err.message.contains("bad query"));
}

#[test]
fn e621_danbooru_moebooru_parse_errors_are_typed() {
    let html = fixture("html_block.html");

    // --- e621 ---
    for body in ["", "   ", "null", "not json", html.as_str()] {
        let err = e621::parse_posts(body).expect_err("e621 must reject");
        assert_eq!(err.kind, ErrorKind::Parse, "body: {body:?}");
        assert!(err.message.contains("e621"), "{}", err.message);
    }
    let err = e621::parse_posts(&html).unwrap_err();
    assert!(err.message.contains("nieczytelną odpowiedź"), "{}", err.message);
    assert!(e621::parse_posts("[]").unwrap().is_empty());
    assert!(e621::parse_posts(r#"{"posts":[]}"#).unwrap().is_empty());
    assert!(e621::parse_posts(r#"[{"id":1},{"files":{}},"x",null]"#).unwrap().is_empty());
    let err = e621::parse_posts(r#"{"message":"Invalid API key"}"#).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Auth);
    let err = e621::parse_posts("\"Unauthorized\"").unwrap_err();
    assert_eq!(err.kind, ErrorKind::Auth);
    let err = e621::parse_posts(r#""just a string""#).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Upstream);
    let err = e621::parse_posts(r#"{"message":"bad tag"}"#).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Query);
    assert!(err.message.contains("bad tag"));
    let err = e621::parse_posts(r#"{"weird":true}"#).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Parse);

    // --- Danbooru ---
    for body in ["", "   ", "null", "not json", html.as_str()] {
        let err = danbooru::parse_posts(body).expect_err("danbooru must reject");
        assert_eq!(err.kind, ErrorKind::Parse, "body: {body:?}");
    }
    let err = danbooru::parse_posts("").unwrap_err();
    assert!(err.message.contains("Danbooru"), "{}", err.message);
    let err = danbooru::parse_posts(&html).unwrap_err();
    assert!(err.message.contains("nieczytelną odpowiedź"), "{}", err.message);
    assert!(danbooru::parse_posts("[]").unwrap().is_empty());
    assert!(danbooru::parse_posts(r#"{"posts":[]}"#).unwrap().is_empty());
    let err = danbooru::parse_posts(&fixture("danbooru_422.json")).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Query);
    assert!(err.message.contains("You cannot search for more than 2 tags at a time."));
    let err = danbooru::parse_posts(r#"{"message":"Invalid API key"}"#).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Auth);
    let err = danbooru::parse_posts("\"Unauthorized\"").unwrap_err();
    assert_eq!(err.kind, ErrorKind::Auth);
    let err = danbooru::parse_posts(r#""some server note""#).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Upstream);
    let err = danbooru::parse_posts(r#"{"weird":true}"#).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Parse);

    // Junk array entries are skipped; tag_string fallback subtracts categories.
    let junk = serde_json::json!([
        null, 3, "x", {},
        {"id": 1},
        {"id": 2, "file_url": ""},
        {
            "id": 3,
            "file_url": "https://cdn.donmai.us/original/a.jpg",
            "preview_file_url": "https://cdn.donmai.us/preview/a.jpg",
            "file_ext": "jpg",
            "rating": "g",
            "tag_string": "solo someone",
            "tag_string_artist": "someone"
        }
    ]);
    let posts = danbooru::parse_posts(&junk.to_string()).unwrap();
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].id, "3");
    assert_eq!(posts[0].media_type, MediaType::Image);
    assert_eq!(posts[0].file_ext, "jpg");
    assert_eq!(tag_names(&posts[0]), ["solo", "someone"]);
    assert_eq!(posts[0].tags_of_kind(TagKind::General), ["solo"]);
    assert_eq!(posts[0].tags_of_kind(TagKind::Artist), ["someone"]);

    // --- Moebooru (Konachan / Yandere) ---
    for body in ["", "   ", "null", "not json", html.as_str(), "{}"] {
        let err = konachan::parse_posts(body).expect_err("konachan must reject");
        assert_eq!(err.kind, ErrorKind::Parse, "body: {body:?}");
        assert!(err.message.contains("Konachan"), "{}", err.message);
    }
    let err = yandere::parse_posts(&html).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Parse);
    assert!(err.message.contains("Yandere"));
    assert!(yandere::parse_posts("[]").unwrap().is_empty());
    assert!(yandere::parse_posts(r#"[{"id":42}]"#).unwrap().is_empty());
    assert!(yandere::parse_posts(r#"[null,1,"x"]"#).unwrap().is_empty());
    let err = yandere::parse_posts(r#"{"message":"bad search"}"#).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Query);
    assert!(err.message.contains("bad search"));
    let err = konachan::parse_posts("\"authentication required\"").unwrap_err();
    assert_eq!(err.kind, ErrorKind::Auth);
    let err = konachan::parse_posts("\"plain text\"").unwrap_err();
    assert_eq!(err.kind, ErrorKind::Upstream);

    // Synthetic video post exercising duration, rating, unix epoch and "-" source.
    let video = serde_json::json!([{
        "id": 5,
        "file_url": "https://konachan.com/image/x.mp4",
        "preview_url": "https://konachan.com/data/preview/x.jpg",
        "sample_url": "https://konachan.com/sample/x.jpg",
        "file_ext": "mp4",
        "width": 640,
        "height": 360,
        "duration": 4.25,
        "rating": "q",
        "score": 9,
        "file_size": 123456,
        "md5": "abc",
        "tags": "video animated 1girl",
        "created_at": 0,
        "source": "-"
    }]);
    let posts = konachan::parse_posts(&video.to_string()).unwrap();
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].uid, "konachan:5");
    assert_eq!(posts[0].media_type, MediaType::Video);
    assert_eq!(posts[0].duration_ms, Some(4_250));
    assert_eq!(posts[0].rating, Rating::Questionable);
    assert_eq!(posts[0].source_url, None);
    assert_eq!(posts[0].created_at.as_deref(), Some("1970-01-01T00:00:00Z"));
    assert_eq!(posts[0].sample_url.as_deref(), Some("https://konachan.com/sample/x.jpg"));
    assert_eq!(posts[0].preview_url, "https://konachan.com/data/preview/x.jpg");
    assert_eq!(tag_names(&posts[0]), ["video", "animated", "1girl"]);
}

// ---------------------------------------------------------------------------
// Tag suggestions and alias resolution (pure parsers)
// ---------------------------------------------------------------------------

#[test]
fn dapi_tag_suggestions_parse_and_filter() {
    let items = rule34::parse_tag_suggestions(&fixture("rule34_tags.json"), "red", 10);
    assert_eq!(items.len(), 4);
    assert_eq!(items[0].name, "red_hair");
    assert_eq!(items[0].post_count, Some(12_000));
    assert_eq!(items[0].kind, Some(TagKind::General));
    assert_eq!(items[0].source.as_deref(), Some("rule34"));
    assert_eq!(items[1].name, "red_dress");
    assert_eq!(items[2].kind, Some(TagKind::Artist));
    assert_eq!(items[2].post_count, Some(50));
    assert_eq!(items[3].kind, Some(TagKind::Character));
    assert_eq!(items[3].post_count, Some(10));

    // Limit is honoured.
    let limited = rule34::parse_tag_suggestions(&fixture("rule34_tags.json"), "red", 2);
    assert_eq!(
        limited.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
        ["red_hair", "red_dress"]
    );

    // Case-insensitive substring filter.
    let needle = rule34::parse_tag_suggestions(&fixture("rule34_tags.json"), "HAIR", 10);
    assert_eq!(needle.len(), 1);
    assert_eq!(needle[0].name, "red_hair");
    assert!(rule34::parse_tag_suggestions(&fixture("rule34_tags.json"), "zzz", 10).is_empty());

    // Gelbooru fixture carries more tag types.
    let gel = gelbooru::parse_tag_suggestions(&fixture("gelbooru_tags.json"), "red", 100);
    assert_eq!(gel.len(), 6);
    assert!(gel.iter().all(|t| t.source.as_deref() == Some("gelbooru")));
    let kind_of = |name: &str| gel.iter().find(|t| t.name == name).and_then(|t| t.kind);
    assert_eq!(kind_of("red_hair"), Some(TagKind::General));
    assert_eq!(kind_of("red_artist"), Some(TagKind::Artist));
    assert_eq!(kind_of("red_meta"), Some(TagKind::Meta));
    assert_eq!(kind_of("red_copyright"), Some(TagKind::Copyright));
    assert_eq!(gel.iter().find(|t| t.name == "red_eyes").unwrap().post_count, Some(31_000));
    assert_eq!(gelbooru::parse_tag_suggestions(&fixture("gelbooru_tags.json"), "red", 3).len(), 3);

    // Safebooru answers XML even with json=1 → empty suggestions, no panic.
    assert!(safebooru::parse_tag_suggestions(&fixture("safebooru_tags.xml"), "red_h", 5).is_empty());

    // Other junk bodies degrade to an empty list.
    for body in [
        "",
        "  ",
        "not json",
        "{}",
        "[]",
        "<html></html>",
        "\"Missing authentication\"",
        "null",
        "{\"message\":\"error\"}",
    ] {
        assert!(rule34::parse_tag_suggestions(body, "red", 5).is_empty(), "body {body:?}");
        assert!(gelbooru::parse_tag_suggestions(body, "red", 5).is_empty(), "body {body:?}");
        assert!(safebooru::parse_tag_suggestions(body, "red", 5).is_empty(), "body {body:?}");
    }

    // Wrapper object `{"tag":[...]}` and numeric-string fields.
    let wrapped = serde_json::json!({"tag":[{"name":"Red_Hat","count":"12","type":"1"}]});
    let items = rule34::parse_tag_suggestions(&wrapped.to_string(), "red", 5);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].name, "red_hat");
    assert_eq!(items[0].post_count, Some(12));
    assert_eq!(items[0].kind, Some(TagKind::Artist));

    // Duplicate names are collapsed.
    let dup = serde_json::json!([
        {"name":"red_hair","count":5,"type":0},
        {"name":"RED_HAIR","count":9,"type":0}
    ]);
    assert_eq!(rule34::parse_tag_suggestions(&dup.to_string(), "red", 5).len(), 1);

    // Negative/odd counts and missing names are tolerated.
    let odd = serde_json::json!([{"name":"red_x","count":-3,"type":99},{"count":1},null]);
    let items = rule34::parse_tag_suggestions(&odd.to_string(), "red", 10);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].post_count, None);
    assert_eq!(items[0].kind, Some(TagKind::General));
}

#[test]
fn e621_tag_suggestions_parse() {
    let items = e621::parse_tag_suggestions(&fixture("e621_tags.json"), 5);
    assert_eq!(items.len(), 5);
    assert_eq!(items[0].name, "red_hair");
    assert_eq!(items[0].post_count, Some(179_854));
    assert_eq!(items[0].kind, Some(TagKind::General));
    assert_eq!(items[0].source.as_deref(), Some("e621"));
    let names: Vec<&str> = items.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(
        names,
        ["red_hair", "red_horn", "red_headwear", "red_hat", "red_highlights"]
    );
    assert_eq!(items[1].post_count, Some(7_902));

    assert_eq!(e621::parse_tag_suggestions(&fixture("e621_tags.json"), 2).len(), 2);
    assert_eq!(e621::parse_tag_suggestions(&fixture("e621_tags.json"), 500).len(), 5);

    // Category mapping, wrapper support, case folding and dedupe.
    let wrapped = serde_json::json!({"tags":[
        {"name":"A_Artist","post_count":10,"category":1},
        {"name":"a_copyright","post_count":9,"category":3},
        {"name":"a_character","post_count":8,"category":4},
        {"name":"a_species","post_count":7,"category":5},
        {"name":"a_meta","post_count":6,"category":6},
        {"name":"a_meta2","post_count":5,"category":7},
        {"name":"a_lore","post_count":4,"category":8},
        {"name":"a_general","post_count":3,"category":0},
        {"name":"A_ARTIST","post_count":99,"category":1},
        {"name":"","post_count":1,"category":0}
    ]});
    let items = e621::parse_tag_suggestions(&wrapped.to_string(), 50);
    let kinds: Vec<(&str, TagKind)> = items
        .iter()
        .map(|t| (t.name.as_str(), t.kind.unwrap()))
        .collect();
    assert_eq!(
        kinds,
        [
            ("a_artist", TagKind::Artist),
            ("a_copyright", TagKind::Copyright),
            ("a_character", TagKind::Character),
            ("a_species", TagKind::Species),
            ("a_meta", TagKind::Meta),
            ("a_meta2", TagKind::Meta),
            ("a_lore", TagKind::Lore),
            ("a_general", TagKind::General),
        ]
    );

    // Negative/missing counts map to None; non-string names are skipped.
    let odd = serde_json::json!([{"name":"weird","post_count":-5,"category":99},{"post_count":1},null]);
    let items = e621::parse_tag_suggestions(&odd.to_string(), 10);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].kind, Some(TagKind::General));
    assert_eq!(items[0].post_count, None);

    for body in [
        "",
        "  ",
        "not json",
        "null",
        "{}",
        "{\"tags\":\"nope\"}",
        "<html></html>",
        "\"Missing authentication\"",
    ] {
        assert!(e621::parse_tag_suggestions(body, 5).is_empty(), "body {body:?}");
    }
}

#[test]
fn danbooru_tag_suggestions_parse() {
    let items = danbooru::parse_tag_suggestions(&fixture("danbooru_tags.json"), 5);
    assert_eq!(items.len(), 5);
    assert_eq!(items[0].name, "multicolored_hair");
    assert_eq!(items[0].post_count, Some(1_282_318));
    assert_eq!(items[0].kind, Some(TagKind::General));
    assert_eq!(items[0].source.as_deref(), Some("danbooru"));
    let names: Vec<&str> = items.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(
        names,
        ["multicolored_hair", "red_hair", "red_hat", "red_hairband", "red_halo"]
    );
    assert_eq!(items[1].post_count, Some(775_076));
    assert_eq!(danbooru::parse_tag_suggestions(&fixture("danbooru_tags.json"), 2).len(), 2);
    assert_eq!(danbooru::parse_tag_suggestions(&fixture("danbooru_tags.json"), 500).len(), 5);

    let wrapped = serde_json::json!({"tags":[
        {"name":"A_Artist","post_count":10,"category":1},
        {"name":"a_copyright","post_count":9,"category":3},
        {"name":"a_character","post_count":8,"category":4},
        {"name":"a_meta","post_count":7,"category":5},
        {"name":"a_species","post_count":6,"category":6},
        {"name":"a_general","post_count":5,"category":0},
        {"name":"A_ARTIST","post_count":1,"category":1}
    ]});
    let items = danbooru::parse_tag_suggestions(&wrapped.to_string(), 50);
    let kinds: Vec<(&str, TagKind)> = items
        .iter()
        .map(|t| (t.name.as_str(), t.kind.unwrap()))
        .collect();
    assert_eq!(
        kinds,
        [
            ("a_artist", TagKind::Artist),
            ("a_copyright", TagKind::Copyright),
            ("a_character", TagKind::Character),
            ("a_meta", TagKind::Meta),
            ("a_species", TagKind::General),
            ("a_general", TagKind::General),
        ]
    );

    for body in [
        "",
        "  ",
        "not json",
        "null",
        "{}",
        "{\"tags\":\"nope\"}",
        "<html></html>",
        "\"Missing authentication\"",
    ] {
        assert!(danbooru::parse_tag_suggestions(body, 5).is_empty(), "body {body:?}");
    }
}

#[test]
fn e621_alias_parsing() {
    let body = fixture("e621_aliases.json");
    assert_eq!(e621::parse_alias(&body, "redhead").as_deref(), Some("red_hair"));
    assert_eq!(e621::parse_alias(&body, " RedHead ").as_deref(), Some("red_hair"));
    assert_eq!(e621::parse_alias(&body, "-redhead").as_deref(), Some("red_hair"));
    assert_eq!(e621::parse_alias(&body, "red_hair"), None);
    assert_eq!(e621::parse_alias(&body, "someone_else"), None);
    assert_eq!(e621::parse_alias(&body, ""), None);
    assert_eq!(e621::parse_alias("not json", "redhead"), None);
    assert_eq!(e621::parse_alias("[]", "redhead"), None);
    assert_eq!(e621::parse_alias("{\"message\":\"bad\"}", "redhead"), None);

    // Only active aliases count; the antecedent must match exactly.
    let mixed = serde_json::json!([
        {"antecedent_name":"redhead","consequent_name":"wrong_pending","status":"pending"},
        {"antecedent_name":"redhead_alt","consequent_name":"wrong_other","status":"active"},
        {"antecedent_name":"RedHead","consequent_name":"red_hair","status":"active"}
    ]);
    assert_eq!(e621::parse_alias(&mixed.to_string(), "redhead").as_deref(), Some("red_hair"));
    assert_eq!(e621::parse_alias(&mixed.to_string(), "missing"), None);

    // Identity alias is ignored.
    let ident = r#"[{"antecedent_name":"same","consequent_name":"same","status":"active"}]"#;
    assert_eq!(e621::parse_alias(ident, "same"), None);

    // Wrapper object.
    let wrapped = serde_json::json!({"tag_aliases":[{"antecedent_name":"redhead","consequent_name":"red_hair","status":"active"}]});
    assert_eq!(e621::parse_alias(&wrapped.to_string(), "redhead").as_deref(), Some("red_hair"));
}

#[test]
fn danbooru_alias_parsing() {
    let body = fixture("danbooru_aliases.json");
    assert_eq!(danbooru::parse_alias(&body, "redhead").as_deref(), Some("red_hair"));
    assert_eq!(danbooru::parse_alias(&body, " RedHead ").as_deref(), Some("red_hair"));
    assert_eq!(danbooru::parse_alias(&body, "-redhead").as_deref(), Some("red_hair"));
    assert_eq!(danbooru::parse_alias(&body, "red_hair"), None);
    assert_eq!(danbooru::parse_alias(&body, "someone_else"), None);
    assert_eq!(danbooru::parse_alias(&body, ""), None);
    assert_eq!(danbooru::parse_alias("not json", "redhead"), None);
    assert_eq!(danbooru::parse_alias("[]", "redhead"), None);

    let mixed = serde_json::json!([
        {"antecedent_name":"redhead","consequent_name":"wrong_pending","status":"pending"},
        {"antecedent_name":"redhead_alt","consequent_name":"wrong_other","status":"active"},
        {"antecedent_name":"RedHead","consequent_name":"red_hair","status":"active"}
    ]);
    assert_eq!(danbooru::parse_alias(&mixed.to_string(), "redhead").as_deref(), Some("red_hair"));
    assert_eq!(danbooru::parse_alias(&mixed.to_string(), "missing"), None);

    let wrapped = serde_json::json!({"tag_aliases":[{"antecedent_name":"redhead","consequent_name":"red_hair","status":"active"}]});
    assert_eq!(danbooru::parse_alias(&wrapped.to_string(), "redhead").as_deref(), Some("red_hair"));
}

#[test]
fn konachan_tag_suggestions_filter_fuzzy_junk() {
    let body = fixture("konachan_tags.json");
    // Live `tag.json` returns loose matches incl. `#red_hair`, `black+hred_h`, etc.
    let items = konachan::parse_tag_suggestions(&body, "red_h", 10);
    let names: Vec<&str> = items.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "multicolored_hair",
            "eiyuden_chronicle:_hundred_heroes",
            "multi_colored_hair"
        ],
        "filtered junk, sorted by post_count"
    );
    assert_eq!(items[0].post_count, Some(4));
    assert_eq!(items[0].kind, Some(TagKind::General));
    assert_eq!(items[0].source.as_deref(), Some("konachan"));
    assert_eq!(items[1].post_count, Some(1));
    assert_eq!(items[1].kind, Some(TagKind::Copyright));
    assert_eq!(items[2].post_count, Some(0));
    for junk in ["#red_hair", "black+hred_h"] {
        assert!(!names.contains(&junk), "junk {junk} must be filtered");
    }

    let items = konachan::parse_tag_suggestions(&body, "multi", 10);
    let names: Vec<&str> = items.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["multicolored_hair", "multi_colored_hair"], "higher post_count first");

    assert_eq!(konachan::parse_tag_suggestions(&body, "red_h", 1).len(), 1);
    assert!(konachan::parse_tag_suggestions(&body, "zzz", 10).is_empty());
    for bad in [
        "",
        "  ",
        "not json",
        "{}",
        "null",
        "<html></html>",
        "{\"tags\":[]}",
        "\"Missing authentication\"",
    ] {
        assert!(
            konachan::parse_tag_suggestions(bad, "red", 5).is_empty(),
            "body {bad:?}"
        );
        assert!(yandere::parse_tag_suggestions(bad, "red", 5).is_empty(), "body {bad:?}");
    }

    // Ranking: exact → starts_with → contains, then count desc; dedupe; junk filtered.
    let synthetic = serde_json::json!([
        {"name":"x_red_h","count":999,"type":0},
        {"name":"red_hair","count":50,"type":0},
        {"name":"Red_H","count":5,"type":0},
        {"name":"#red_h","count":1000,"type":0},
        {"name":"red_hair","count":1,"type":0},
        {"name":"red_h_extra","count":500,"type":1},
        {"name":"red_h","count":1,"type":99}
    ]);
    let items = konachan::parse_tag_suggestions(&synthetic.to_string(), "red_h", 10);
    let names: Vec<&str> = items.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["red_h", "red_h_extra", "red_hair", "x_red_h"]);
    assert_eq!(items[0].kind, Some(TagKind::General));
    assert_eq!(items[1].kind, Some(TagKind::Artist));
    assert_eq!(items[1].post_count, Some(500));
    assert_eq!(items[2].post_count, Some(50), "first occurrence wins after dedupe");
}

#[test]
fn yandere_tag_suggestions_rank_and_filter() {
    let body = fixture("yandere_tags.json");
    let items = yandere::parse_tag_suggestions(&body, "red_h", 10);
    let names: Vec<&str> = items.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "red_hayao",
            "red_hare_(fate/grand_order)",
            "red_headband",
            "grimm_(red_hood)",
            "rapi_(red_hood)_(nikke)",
        ],
        "prefix matches before substring matches, each sorted by count"
    );
    assert_eq!(items[0].kind, Some(TagKind::Artist));
    assert_eq!(items[0].post_count, Some(4));
    assert_eq!(items[0].source.as_deref(), Some("yandere"));
    assert_eq!(items[1].kind, Some(TagKind::Character));
    assert_eq!(items[3].kind, Some(TagKind::Character));
    assert_eq!(items[3].post_count, Some(4));
    assert_eq!(items[4].kind, Some(TagKind::General));

    let top2_owned = yandere::parse_tag_suggestions(&body, "red_h", 2);
    let top2: Vec<&str> = top2_owned.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(top2, ["red_hayao", "red_hare_(fate/grand_order)"]);
    assert!(yandere::parse_tag_suggestions(&body, "no_such_prefix", 5).is_empty());
}

#[test]
fn e621_sample_disabled_by_has_sample_flag() {
    // A sample object explicitly flagged has_sample=false must not leak a
    // placeholder URL into preview_url/sample_url.
    let mut value: serde_json::Value =
        serde_json::from_str(&fixture("e621_posts.json")).expect("e621 fixture json");
    let posts = value.as_array_mut().expect("array fixture");
    let sample = posts[0]
        .get_mut("files")
        .and_then(|f| f.get_mut("sample"))
        .expect("sample object");
    sample["has_sample"] = serde_json::json!(false);
    sample["jpg"] = serde_json::json!("https://static1.e621.net/data/sample/placeholder.jpg");
    sample["webp"] = serde_json::json!("https://static1.e621.net/data/sample/placeholder.webp");
    sample["url"] = serde_json::json!("https://static1.e621.net/data/sample/placeholder.jpg");
    let parsed = e621::parse_posts(&value.to_string()).expect("parse mutated fixture");
    assert_eq!(parsed[0].sample_url, None, "disabled sample must be dropped");
    assert!(
        !parsed[0].preview_url.contains("placeholder"),
        "preview must not fall back to a disabled sample: {}",
        parsed[0].preview_url
    );
}

#[test]
fn provider_registry_order_auth_and_configuration() {
    // No credentials: key-gated sources are unconfigured, the rest are ready.
    let providers = build_providers(&test_config());
    let ids: Vec<&str> = providers.iter().map(|p| p.id()).collect();
    assert_eq!(
        ids,
        ["rule34", "gelbooru", "e621", "danbooru", "safebooru", "konachan", "yandere", "reddit", "pornhub"],
        "stable registry order (matches /api/sources)"
    );
    let by_id = |id: &str| providers.iter().find(|p| p.id() == id).unwrap();
    assert!(by_id("rule34").requires_auth() && !by_id("rule34").configured());
    assert_eq!(by_id("rule34").auth_kind(), "user_id");
    assert!(by_id("gelbooru").requires_auth() && !by_id("gelbooru").configured());
    assert_eq!(by_id("gelbooru").auth_kind(), "user_id");
    assert!(!by_id("e621").requires_auth() && by_id("e621").configured());
    assert_eq!(by_id("e621").auth_kind(), "login");
    assert_eq!(by_id("danbooru").auth_kind(), "login");
    assert!(by_id("safebooru").safe_only() && by_id("safebooru").configured());
    assert_eq!(by_id("safebooru").auth_kind(), "");
    assert_eq!(by_id("konachan").auth_kind(), "");
    assert_eq!(by_id("yandere").auth_kind(), "");
    assert!(!by_id("reddit").requires_auth() && by_id("reddit").configured());
    assert_eq!(by_id("reddit").auth_kind(), "client_id");
    assert!(by_id("pornhub").configured() && by_id("pornhub").supports_video());
    assert_eq!(by_id("pornhub").auth_kind(), "");

    // With credentials in config, Rule34/Gelbooru become configured.
    let cfg = creds_cfg(&[
        ("rule34", Some("123"), None, Some("key-r34")),
        ("gelbooru", Some("456"), None, Some("key-gel")),
        ("safebooru", Some("999"), None, Some("ignored-key")),
    ]);
    let providers = build_providers(&cfg);
    let by_id = |id: &str| providers.iter().find(|p| p.id() == id).unwrap();
    assert!(by_id("rule34").configured(), "rule34 with user_id+key is configured");
    assert!(by_id("gelbooru").configured(), "gelbooru with user_id+key is configured");
    assert!(
        by_id("safebooru").configured(),
        "safebooru stays configured regardless of stray credentials"
    );
}




// ---------------------------------------------------------------------------
// Reddit & Pornhub
// ---------------------------------------------------------------------------

#[test]
fn reddit_parses_search_fixture() {
    use tag_gallery::providers::reddit;
    let body = fixture("reddit_search.json");

    // Subreddit classification from the whole sample: `afterdark` has a
    // strict majority of over_18 posts (2/3) -> NSFW. `pics` ties (1/2) and
    // `videos`/`self` have none -> not NSFW.
    let value: serde_json::Value = serde_json::from_str(&body).unwrap();
    let children = value["data"]["children"].as_array().unwrap();
    let nsfw_subs = reddit::classify_nsfw_subreddits(children);
    assert_eq!(nsfw_subs.len(), 1, "nsfw subs: {nsfw_subs:?}");
    assert!(nsfw_subs.contains("afterdark"));
    assert!(!nsfw_subs.contains("pics"), "1-of-2 tie must not classify as NSFW");

    let posts = reddit::parse_posts(&body).expect("reddit fixture");
    // Reddit source policy: only NSFW. SFW posts from non-NSFW subreddits
    // (r/pics abc123, r/videos vid789) and the text post are dropped. The
    // over_18 gallery post from r/pics survives on its own flag, and all
    // three r/afterdark posts survive (majority-NSFW subreddit).
    assert_eq!(
        posts.iter().map(|p| p.uid.as_str()).collect::<Vec<_>>(),
        ["reddit:gal111", "reddit:nsf001", "reddit:nsf002", "reddit:nsf003"],
        "uids: {:?}",
        posts.iter().map(|p| &p.uid).collect::<Vec<_>>()
    );

    let gal = &posts[0];
    assert_eq!(gal.source_label, "Reddit");
    assert_eq!(gal.file_url, "https://i.redd.it/gal111a.jpg", "first gallery item wins");
    assert_eq!(gal.rating, Rating::Explicit, "over_18 -> Explicit");
    assert!(gal.tags_of_kind(TagKind::Meta).contains(&"nsfw"));
    assert!(!gal.tags_of_kind(TagKind::Meta).contains(&"nsfw_subreddit"));

    let img = &posts[1];
    assert_eq!(img.media_type, MediaType::Image);
    assert_eq!(img.file_ext, "jpg");
    assert_eq!(img.rating, Rating::Explicit);
    assert_eq!(img.tags_of_kind(TagKind::General), ["afterdark"]);
    assert!(img.tags_of_kind(TagKind::Meta).contains(&"nsfw"));
    assert!(img.tags_of_kind(TagKind::Meta).contains(&"nsfw_subreddit"));
    assert!(img.post_url.starts_with("https://www.reddit.com/r/afterdark/comments/nsf001/"));

    let vid = &posts[2];
    assert_eq!(vid.media_type, MediaType::Video);
    assert_eq!(vid.file_url, "https://v.redd.it/nsf002/DASH_720.mp4?source=fallback");
    assert_eq!((vid.width, vid.height), (1280, 720));
    assert_eq!(vid.duration_ms, Some(30_000));
    assert_eq!(vid.file_ext, "mp4");

    // SFW post inside a majority-NSFW subreddit: kept, rated Safe (its own
    // flag), but tagged `nsfw_subreddit` without the post-level `nsfw` tag.
    let sfw_in_nsfw = &posts[3];
    assert_eq!(sfw_in_nsfw.rating, Rating::Safe);
    assert!(sfw_in_nsfw.tags_of_kind(TagKind::Meta).contains(&"nsfw_subreddit"));
    assert!(!sfw_in_nsfw.tags_of_kind(TagKind::Meta).contains(&"nsfw"));

    // Junk bodies are errors, never panics.
    assert!(reddit::parse_posts("not json").is_err());
    assert!(reddit::parse_posts("{}").is_err());
    assert!(reddit::parse_posts(r#"{"data":{"children":[]}}"#).unwrap().is_empty());
}

#[test]
fn reddit_subreddit_suggestions_parse() {
    use tag_gallery::providers::reddit;
    let body = r#"{"data":{"children":[
        {"data":{"display_name":"Pics","subscribers":30000000}},
        {"data":{"display_name":"photography","subscribers":1200000}},
        {"data":{"subscribers":5}}
    ]}}"#;
    let items = reddit::parse_subreddit_suggestions(body, 10);
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].name, "pics");
    assert_eq!(items[0].post_count, Some(30_000_000));
    assert_eq!(items[0].source.as_deref(), Some("reddit"));
    assert!(reddit::parse_subreddit_suggestions("junk", 5).is_empty());
}

#[test]
fn pornhub_parses_search_and_watch_fixtures() {
    use tag_gallery::providers::pornhub;
    let tiles = pornhub::parse_search_page(&fixture("pornhub_search.html"));
    assert_eq!(tiles.len(), 2, "duplicate viewkey must be de-duplicated");
    assert_eq!(tiles[0].viewkey, "65abc123");
    assert_eq!(tiles[0].title, "Synthetic example clip one");
    assert_eq!(tiles[0].duration_secs, Some(12 * 60 + 34));
    assert!(tiles[0].watch_url.contains("viewkey=ph65abc123"));
    assert_eq!(tiles[0].preview_url, "https://ei.phncdn.com/videos/111/thumb.jpg");
    assert_eq!(tiles[1].duration_secs, Some(3723));
    assert_eq!(tiles[1].title, "Second synthetic & clip");

    let mp4 = pornhub::extract_best_mp4(&fixture("pornhub_watch.html")).expect("720p mp4");
    assert_eq!(mp4, "https://ev-h.phncdn.com/videos/111/720p.mp4");
    assert!(pornhub::extract_best_mp4("<html>no video here</html>").is_none());
    assert!(pornhub::parse_search_page("").is_empty());
    assert!(pornhub::parse_search_page("<html></html>").is_empty());
}

#[test]
fn pornhub_search_url_strips_parenthetical_disambiguation() {
    use tag_gallery::providers::pornhub;
    let q = make_query(&["jinx_(league_of_legends)", "cum"], &[], false, 10, 1);
    let url = pornhub::build_search_url(&q, 1);
    assert!(url.contains("search=jinx%20cum"), "url: {url}");
    assert!(!url.contains("league"), "url: {url}");
    // error_for_status still classifies a genuine 404 body as Query upstream;
    // the provider maps 404 to an empty page in search() itself.
    assert_eq!(pornhub::error_for_status(404).kind, ErrorKind::Query);
}
