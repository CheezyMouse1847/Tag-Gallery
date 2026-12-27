# Provider test fixtures

All content captured here is **SFW** (`rating:safe` / `rating:general` / `rating:s` / `rating:g`).
Fixtures are only used to exercise the pure parsing/normalisation code offline.

## Captured live from the public APIs (2026-12-26)

| File | Endpoint | Query | Items |
|------|----------|-------|-------|
| `e621_posts.json` | `https://e621.net/posts.json` | `tags=rating:s&limit=3` | 3 |
| `e621_video.json` | `https://e621.net/posts.json` | `tags=video rating:s&limit=2` | 2 |
| `e621_tags.json` | `https://e621.net/tags.json` | `search[name_matches]=red_h*&search[order]=count&limit=5` | 5 |
| `e621_aliases.json` | `https://e621.net/tag_aliases.json` | `search[antecedent_name]=redhead&search[status]=active&limit=5` | 1 |
| `danbooru_posts.json` | `https://danbooru.donmai.us/posts.json` | `tags=rating:g&limit=3` | 3 |
| `danbooru_video.json` | `https://danbooru.donmai.us/posts.json` | `tags=animated rating:g&limit=3` | 3 |
| `danbooru_422.json` | `https://danbooru.donmai.us/posts.json` | `tags=1girl solo blue_eyes rating:g&limit=2&page=1` (HTTP 422) | error body |
| `danbooru_tags.json` | `https://danbooru.donmai.us/tags.json` | `search[name_matches]=*red_h*&search[order]=count&limit=5` | 5 |
| `danbooru_aliases.json` | `https://danbooru.donmai.us/tag_aliases.json` | `search[antecedent_name_matches]=redhead&limit=5` | 1 |
| `safebooru_posts.json` | `https://safebooru.org/index.php` | `page=dapi&s=post&q=index&json=1&limit=3&tags=rating:general` | 3 |
| `safebooru_tags.xml` | `https://safebooru.org/index.php` | `page=dapi&s=tag&q=index&json=1&limit=5&name_pattern=%red_h%` (returns XML) | XML |
| `konachan_posts.json` | `https://konachan.com/post.json` | `tags=rating:safe&limit=3` | 3 |
| `konachan_tags.json` | `https://konachan.com/tag.json` | `name=red_h&limit=5` | 5 |
| `yandere_posts.json` | `https://yande.re/post.json` | `tags=rating:safe&limit=3` | 3 |
| `yandere_tags.json` | `https://yande.re/tag.json` | `name=red_h&limit=5` | 5 |

## Synthetic (no API key available while writing tests)

| File | Notes |
|------|-------|
| `e621_legacy_posts.json` | Hand-crafted legacy e621 shape (`{"posts":[...]}`, `file`/`preview`/`sample`, `score.total`, categorised `tags`, `duration` in seconds). Includes jpg, webm and gif entries. |
| `rule34_posts.json` | Synthetic Rule34 DAPI JSON array modelled on the documented Gelbooru 0.2-compatible shape (includes string numbers, video duration, missing preview fallback). |
| `gelbooru_posts.json` | Synthetic Gelbooru DAPI shape (`{"@attributes":...,"post":[...]}`) modelled on the documented API (includes `general`/`sensitive` ratings and an mp4 entry). |
| `rule34_tags.json` | Synthetic Rule34 `s=tag&json=1` array. |
| `gelbooru_tags.json` | Synthetic Gelbooru `s=tag&json=1` array. |
| `rule34_auth_error.json` | Exact JSON string returned by `api.rule34.xxx` when credentials are missing/invalid (verified live 2026-12-26). |
| `html_block.html` | Synthetic Cloudflare-style challenge page for non-JSON error mapping tests. |
