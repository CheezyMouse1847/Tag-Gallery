# Tag Gallery – HTTP API contract (v1.0)

The Rust server embeds the frontend (`web/index.html`, `web/app.js`, `web/styles.css`,
`web/manifest.webmanifest`, `web/icon.svg`) and exposes it on the same origin as the API.
All requests are same-origin; there is **no CORS**.

Base URL locally: `http://127.0.0.1:3037`.

## Authentication

- By default the server listens on `127.0.0.1` and **no token is required**.
- When started with a token (`--token` / `config.toml` / `TAG_GALLERY_TOKEN`), every
  endpoint under `/api/` **except `GET /api/health`** requires the header
  `Authorization: Bearer <token>`. A missing/wrong token returns
  `401 Unauthorized` with `WWW-Authenticate: Bearer` and JSON `{"error":"unauthorized"}`.
- Static files (`/`, `/app.js`, `/styles.css`, `/manifest.webmanifest`, `/icon.svg`,
  `/favicon.ico`) are always public.
- `GET /api/files/:filename` is protected too. The UI must therefore load local library
  media via `fetch(url, {headers})` → `blob:` URL (revoke old blob URLs when done).
  External preview/file URLs (`https://...`) need no auth header.
- The frontend should react to `401` by asking the user for the token (store it in
  `localStorage` under `tg_token`, then retry). `GET /api/health` is public and reports
  `auth_required` so the UI can prompt early.

Error shape for non-2xx responses: `{"error":"human readable message","detail":"optional"}`
(detail optional). Validation errors use `400`, unknown ids `404`, auth `401`,
upstream-only failures are returned inside `200` responses (see `errors` in search).

## Data shapes (JSON, camel/snake exactly as written)

```jsonc
// Post
{
  "uid": "e621:6959376",            // "<source>:<id>"
  "source": "e621",                 // provider id
  "source_label": "e621",
  "id": "6959376",
  "post_url": "https://e621.net/posts/6959376",
  "file_url": "https://static1.e621.net/data/.../x.jpg",
  "preview_url": "https://static1.e621.net/data/preview/.../x.jpg",
  "sample_url": "https://...",     // optional, may be absent
  "media_type": "image",            // "image" | "gif" | "video"
  "file_ext": "jpg",
  "width": 4096, "height": 4096,
  "duration_ms": null,              // optional, number (ms), only for video/gif
  "file_size": 338816,              // optional bytes
  "rating": "safe",                 // "safe" | "questionable" | "explicit" | "unknown"
  "score": 1,                       // optional number
  "favorites_count": 1,             // optional number
  "tags": [{"name":"red_hair","kind":"general"}], // kind: general|artist|character|copyright|species|meta|lore
  "created_at": "2026-12-26T07:10:06.734-05:00",  // optional ISO string
  "source_url": "https://x.com/...", // optional original artist link
  "md5": "baae40dc..."               // optional
}
```

```jsonc
// SearchResponse (200)
{
  "query": {
    "raw": "czerwone włosy 1girl",
    "resolved": "red_hair 1girl",
    "tags": ["red_hair", "1girl"],
    "exclude_tags": ["3d"],
    "chunks": [
      { "input": "czerwone włosy",
        "tags": [{ "name": "red_hair", "post_count": 775073, "kind": "general", "sources": ["danbooru","e621"] }],
        "passthrough": false,
        "resolved": "red_hair" }
    ],
    "per_source": { "e621": ["red_hair", "1girl"] },
    "notes": ["...opcjonalne ostrzeżenia..."]
  },
  "items": [ /* Post[] — page results after all filters */ ],
  "errors": [ { "source": "rule34", "kind": "auth", "message": "..." } ],
  "page": 1, "limit": 40,
  "has_more": true,
  "took_ms": 412,
  "counts": { "e621": 40, "danbooru": 30 }
}
```

```jsonc
// SourceInfo
{ "id":"rule34", "label":"Rule34", "homepage":"https://rule34.xxx",
  "requires_auth":true, "configured":false, "enabled":true, "safe_only":false,
  "supports_video":true, "notes":"...", "auth_kind":"user_id",  // "user_id" | "login" | ""
  "user_id_hint":"123456", "has_api_key":false }

// TagSuggestion
{ "name":"red_hair", "post_count":775073, "kind":"general", "source":"danbooru" }

// Job
{ "id":"job_ab12...", "uid":"e621:1", "source":"e621", "status":"running", // queued|running|done|failed|canceled
  "bytes":123456, "total_bytes":338816, "filename":"e621_1.jpg", "error":null,
  "created_at":"2026-12-26T12:00:00Z", "finished_at":null,
  "preview_url":"https://...", "media_type":"image" }

// DownloadedItem (library)
{ "uid":"e621:1", "source":"e621", "source_label":"e621", "post_id":"1",
  "filename":"e621_1.jpg", "bytes":338816, "media_type":"image", "file_ext":"jpg",
  "width":4096, "height":4096, "duration_ms":null, "post_url":"https://e621.net/posts/1",
  "file_url":"https://static1.e621.net/...", "preview_url":"https://...",
  "downloaded_at":"2026-12-26T12:00:03Z", "rating":"safe",
  "tags":[{"name":"...","kind":"general"}], "md5":null }
```

## Endpoints

### Public

| Method | Path | Response |
|---|---|---|
| GET | `/` | `web/index.html` (`text/html`) |
| GET | `/app.js` | `web/app.js` (`text/javascript`) |
| GET | `/styles.css` | `web/styles.css` (`text/css`) |
| GET | `/manifest.webmanifest` | `web/manifest.webmanifest` (`application/manifest+json`) |
| GET | `/icon.svg`, `/favicon.ico` | `web/icon.svg` (`image/svg+xml`) |
| GET | `/api/health` | `HealthResponse` (below), never requires auth |

```jsonc
// HealthResponse
{ "status":"ok", "version":"1.0.0", "name":"Tag Gallery",
  "auth_required":false, "age_gate":true,
  "downloads_dir":"",                        // empty when auth_required (don't leak paths)
  "sources_configured":["e621","danbooru","safebooru","konachan","yandere"] }
```

### Sources (auth if token enabled)

#### `GET /api/sources`

Response `200`: `{ "sources": [SourceInfo, ...] }` in the stable source order
(`rule34`, `gelbooru`, `e621`, `danbooru`, `safebooru`, `konachan`, `yandere`, `reddit`, `pornhub`).
Same `SourceInfo` objects as `sources` in `/api/settings`. Never contains secrets.

### Search and tags (auth if token enabled)

#### `GET /api/search`

Query parameters (all optional):

| Param | Type | Default | Notes |
|---|---|---|---|
| `q` | string | – | free text / tags. Empty/missing → browse mode: newest posts from all selected sources (no tags). Use `-tag` to exclude, `"multi word"` is handled by the translator. |
| `sources` | csv | all | provider ids, e.g. `e621,danbooru` |
| `rating` | csv | all | any of `safe,questionable,explicit`. `unknown` results are always dropped. |
| `media` | enum | `all` | `all`,`image`,`gif`,`video`,`animated` (animated = gif+video) |
| `min_width`,`min_height`,`max_width`,`max_height` | u32 | – | pixel bounds (inclusive) |
| `min_duration`,`max_duration` | seconds (number, may be decimal / float) | – | applies only to items with a known duration (video/gif) |
| `min_score` | i64 | – | inclusive |
| `sort` | enum | `relevance` | `relevance`,`newest`,`score`,`random` |
| `page` | u32 ≥ 1 | 1 | page per source |
| `limit` | u32 1..100 | 40 | items requested **per source** |
| `smart` | `0`/`1` | 1 | translate free-form words to canonical tags |
| `ai` | enum | `all` | `all`, `noai` (hide AI-tagged posts), `onlyai` (only AI-tagged). Tag-based heuristic (`ai_generated`, `midjourney`, `stable_diffusion`, …), not image analysis. |

Returns `200 SearchResponse`. Invalid values → `400 {"error": "..."}`.
If a source fails (auth, timeout, rate limit), the response is still `200` with that
source listed in `errors`; other sources' items are returned. If **every** selected source
fails, still `200` (items empty, errors filled) so the UI can show per-source diagnostics.

`POST /api/search` accepts a JSON body matching the Rust `SearchRequest`:
`{q, sources:[], ratings:[], media:"all", min_width, min_height, max_width, max_height,
min_duration_ms, max_duration_ms, min_score, sort, page, limit, smart, ai:"all"}` (durations in
**milliseconds** here) and returns the same `SearchResponse`.

#### `GET /api/tags/suggest?q=<text>&limit=10`

- `q` shorter than 2 chars → `{ "suggestions": [] }`.
- `limit` clamped 1..25 (default 10).
- Response: `{ "suggestions": [TagSuggestion, ...] }` sorted by `post_count` desc.

#### `POST /api/tags/resolve`

Body: `{ "q": "czerwone włosy 1girl -3d", "smart": true }` (smart optional, default true).
Response `200`: `{ "query": ResolvedQueryView }` (same `query` object as in SearchResponse).
Empty `q` → 400.

### Downloads (auth if token enabled)

#### `POST /api/download`

Body: a single `Post` object (as returned by `/api/search`), i.e. the JSON is the Post itself
(`DownloadRequest` is `Post` flattened).
- `202 Accepted` → `{ "job": Job }` (status `queued` or `running`).
- Idempotent: if `uid` is already in the library (or already downloading), returns `200`
  with the existing/finished `Job` (status `done`, `filename` set) instead of downloading twice.
- Invalid item (missing url/uid, disallowed host, unsupported scheme) → `400 {"error":"..."}`.

#### `POST /api/download/batch`

Body: `{ "items": [Post, ...] }` (1..100 items; empty → 400).
Response `202`: `{ "jobs": [Job, ...] }` in the same order as items. Items that fail
validation produce a `failed` job (with `error`) rather than failing the whole batch.

#### `GET /api/jobs`

Response `200`: `{ "jobs": [Job, ...] }` — active jobs first (queued/running), then the most
recent ≤100 finished jobs (newest first). The UI polls this every ~700 ms while any job is
`queued`/`running`.

#### `POST /api/jobs/:id/cancel`

- `200 { "job": Job }` with status `canceled` (or unchanged if already finished)
- `404 {"error":"..."}` for unknown job id.

#### `GET /api/library`

Response `200`: `{ "items": [DownloadedItem, ...], "total_bytes": 123456 }` newest first.

#### `DELETE /api/library/:uid`

Removes the library entry **and** deletes the file from disk (only files inside the download
directory). `200 { "ok": true }`; unknown uid → `404 {"error":"..."}`.

#### `GET /api/files/:filename`

Serves a file from the downloads directory. Supports `Range` requests. Sets
`Content-Type` from extension, `Accept-Ranges: bytes`, `Content-Disposition: inline`.
`404` for missing/invalid names. Never allows path traversal.

### Favorites (auth if token enabled)

| Method | Path | Body | Response |
|---|---|---|---|
| GET | `/api/favorites` | – | `{ "items": [Post, ...] }` newest added first |
| PUT | `/api/favorites/:uid` | Post | `{ "ok": true, "favorite": true }` (upsert; `:uid` must equal `body.uid`, else 400) |
| DELETE | `/api/favorites/:uid` | – | `{ "ok": true, "favorite": false }` (idempotent) |

### Settings (auth if token enabled)

#### `GET /api/settings`

```jsonc
{ "version":"1.0.0", "auth_required":false, "age_gate":true,
  "downloads_dir":"/home/user/Pobrane/Tag-Gallery", "max_file_mb":500, "default_limit":40,
  "sources":[ SourceInfo, ... ] }
```

#### `GET /api/stats`

Response `200`: `{ "favorites": n, "library_items": n, "library_bytes": n,
"jobs_active": n, "jobs_done": n, "jobs_failed": n, "jobs_canceled": n,
"sources_configured": n, "blocklist_size": n }` — local counters for the
settings screen (no secrets, no paths).

#### `GET /api/proxy/media?url=<encoded>`

Built-in network content blocker for remote media. Only `https` URLs on
the booru CDN allow-list (same hosts as downloads) are proxied; known
tracker/advertising host suffixes are refused with `403`. Redirect hops
are re-validated. Missing/invalid `url` → `400`. Response streams the
upstream body with `Cache-Control: private, max-age=3600`. The web UI
uses it for previews/lightbox media when no token is configured
(`tg_proxy` toggle in settings); with a token it loads media directly.

#### `PUT /api/sources/:id/credentials`

Body: `{ "user_id": "12345", "api_key": "secret", "enabled": true }` — all fields optional;
`""` clears a field. Unknown source id → 404. Response `200`:
`{ "source": SourceInfo }` (with `configured`/`has_api_key` refreshed). Persists to
`config.toml` and hot-reloads the provider credentials. Never returns secrets.

## Frontend notes

- Frontend files are embedded into the Rust binary at compile time (`include_str!`), so they
  must be plain static files without a build step: `web/index.html`, `web/app.js`,
  `web/styles.css`, `web/manifest.webmanifest`, `web/icon.svg`.
- Use ES modules or a classic `<script defer src="/app.js">`; no inline scripts (CSP
  `script-src 'self'`).
- All `fetch()` calls go to relative `/api/...` URLs.
- UI language: Polish. 18+ age gate from `/api/health.age_gate` stored in `localStorage`
  (`tg_age_ok=1`).
- Persisted localStorage keys: `tg_age_ok`, `tg_token`, `tg_theme` (`auto|dark|light`),
  `tg_recent` (recent searches, JSON array of strings, max 8).
- Download polling: poll `/api/jobs` while any job active; when a job transitions to `done`,
  refresh `/api/library`.
- Local library media: fetch with auth header → `URL.createObjectURL(blob)`.
