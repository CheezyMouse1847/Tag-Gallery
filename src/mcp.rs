//! Model Context Protocol (MCP) server over stdio.
//!
//! Transport: newline-delimited JSON-RPC 2.0 on stdin/stdout (never log to
//! stdout — tracing is configured to write to stderr). Implements the `tools`
//! capability so chat clients / agents can search the booru sources, translate
//! keywords, inspect downloads and fetch files without running the web UI.
//!
//! Use with e.g. an MCP client config:
//! ```json
//! { "mcpServers": { "tag-gallery": { "command": "tag-gallery", "args": ["mcp"] } } }
//! ```

use crate::model::{Job, Post, SearchRequest};
use crate::server::{parse_media, parse_rating, parse_sort, secs_to_ms, AppState};
use anyhow::Result as AnyResult;
use serde_json::{json, Value};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

const PROTOCOL_FALLBACK: &str = "2025-06-18";

// ---------------------------------------------------------------------------
// JSON helpers
// ---------------------------------------------------------------------------

fn arg_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn arg_bool(args: &Value, key: &str) -> Option<bool> {
    args.get(key).and_then(|v| match v {
        Value::Bool(b) => Some(*b),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "tak" => Some(true),
            "false" | "0" | "no" | "nie" => Some(false),
            _ => None,
        },
        Value::Number(n) => n.as_i64().map(|i| i != 0),
        _ => None,
    })
}

fn arg_u64(args: &Value, key: &str) -> Option<u64> {
    args.get(key).and_then(|v| {
        v.as_u64()
            .or_else(|| v.as_i64().and_then(|i| u64::try_from(i).ok()))
            .or_else(|| v.as_f64().filter(|f| *f >= 0.0).map(|f| f as u64))
            .or_else(|| {
                v.as_str()
                    .and_then(|s| s.trim().replace(',', ".").parse::<f64>().ok())
                    .filter(|f| *f >= 0.0)
                    .map(|f| f as u64)
            })
    })
}

fn arg_f64(args: &Value, key: &str) -> Option<f64> {
    args.get(key).and_then(|v| {
        v.as_f64()
            .or_else(|| v.as_str().and_then(|s| s.trim().replace(',', ".").parse::<f64>().ok()))
    })
}

fn arg_string_list(args: &Value, keys: &[&str]) -> Vec<String> {
    for k in keys {
        if let Some(v) = args.get(*k) {
            match v {
                Value::String(s) => {
                    return s
                        .split(',')
                        .map(|x| x.trim().to_string())
                        .filter(|x| !x.is_empty())
                        .collect();
                }
                Value::Array(items) => {
                    return items
                        .iter()
                        .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                        .filter(|s| !s.is_empty())
                        .collect();
                }
                _ => {}
            }
        }
    }
    Vec::new()
}

fn as_u32(name: &str, v: u64) -> Result<u32, String> {
    u32::try_from(v).map_err(|_| format!("Wartość '{name}' jest poza zakresem."))
}

// ---------------------------------------------------------------------------
// Tool definitions
// ---------------------------------------------------------------------------

fn tool_definitions() -> Value {
    json!([
        {
            "name": "search_gallery",
            "description": "Search multiple booru image/video sources at once (e621, Danbooru, Safebooru, Konachan, Yandere; Rule34 and Gelbooru when API keys are configured). Free-form keywords in Polish or English are automatically translated to canonical booru tags (e.g. \"czerwone włosy 1girl -3d\" -> \"red_hair 1girl -3d\"). Returns normalised posts with preview_url (thumbnail), file_url (original image/video), dimensions, duration_ms, rating, score and tags. Results from all selected sources are merged round-robin (sort=relevance) or sorted by newest/score/random. Each item can be passed as-is to download_post. Ratings: explicit content is only returned when allowed by the `rating` filter (omit `rating` to allow all; pass [\"safe\"] for SFW only).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "q": {"type": "string", "description": "Keywords (Polish/English) or booru tags. Use -tag to exclude (e.g. \"red_hair 1girl -3d\"). Quotes group phrases."},
                    "sources": {"type": "array", "items": {"type": "string"}, "description": "Source ids: e621, danbooru, safebooru, konachan, yandere, rule34, gelbooru. Omit to use all configured sources. A comma-separated string is also accepted."},
                    "rating": {"type": "array", "items": {"type": "string", "enum": ["safe", "questionable", "explicit"]}, "description": "Allowed ratings. Omit for all. A comma-separated string is also accepted."},
                    "media": {"type": "string", "enum": ["all", "image", "gif", "video", "animated"], "description": "Media type filter (animated = GIF + video)."},
                    "min_width": {"type": "integer", "description": "Minimum width in pixels."},
                    "min_height": {"type": "integer", "description": "Minimum height in pixels."},
                    "max_width": {"type": "integer", "description": "Maximum width in pixels."},
                    "max_height": {"type": "integer", "description": "Maximum height in pixels."},
                    "min_duration": {"type": "number", "description": "Minimum duration in seconds (only affects video/GIF with known duration)."},
                    "max_duration": {"type": "number", "description": "Maximum duration in seconds (only affects video/GIF with known duration)."},
                    "min_score": {"type": "integer", "description": "Minimum post score."},
                    "sort": {"type": "string", "enum": ["relevance", "newest", "score", "random"], "description": "Sort order (default relevance = round-robin between sources)."},
                    "page": {"type": "integer", "minimum": 1, "description": "1-based page per source (default 1)."},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 40, "description": "Number of items requested per source (default 6, max 40)."},
                    "smart": {"type": "boolean", "description": "Translate natural-language keywords to tags (default true). Set false to pass raw booru syntax."},
                    "ai": {"type": "string", "enum": ["all", "noai", "onlyai"], "description": "AI-content tag filter: all (default), noai = hide AI-tagged posts, onlyai = only AI-tagged posts. Empty query browses newest posts from all sources."},
                    "full": {"type": "boolean", "description": "If false (default), tag lists are truncated to 15 tags per post to keep the response compact (all other fields and URLs stay intact)."}
                },
                "required": ["q"]
            }
        },
        {
            "name": "resolve_tags",
            "description": "Translate a keyword query (Polish or English) into canonical booru tags without searching. Returns the resolved query, included/excluded tags, per-chunk translations (input -> tag) with popularity counts, per-source query lists and notes.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "Query to translate, e.g. \"czerwone włosy 1girl -3d\"."},
                    "smart": {"type": "boolean", "description": "Use natural-language translation (default true)."}
                },
                "required": ["query"]
            }
        },
        {
            "name": "suggest_tags",
            "description": "Autocomplete booru tags from online tag databases (Danbooru, e621, Konachan, Yandere, plus Rule34/Gelbooru when configured) sorted by post count. Useful to discover canonical tag names.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "Prefix or fragment of a tag (at least 2 characters), e.g. \"red_ha\"."},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 25, "description": "Maximum number of suggestions (default 10)."}
                },
                "required": ["query"]
            }
        },
        {
            "name": "download_post",
            "description": "Download the original file of a post to the local Tag Gallery library. Pass the full Post object exactly as returned in search_gallery `items`. The download is validated (HTTPS, provider CDN allow-list, size limit) and recorded in the library. By default waits up to 120 seconds for completion and returns the job plus the library item.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "post": {"type": "object", "description": "Full Post object from search_gallery items."},
                    "wait": {"type": "boolean", "description": "Wait for the download to finish (default true)."}
                },
                "required": ["post"]
            }
        },
        {
            "name": "list_jobs",
            "description": "List download jobs: active (queued/running) first, then recent finished jobs (newest first).",
            "inputSchema": {"type": "object", "properties": {}}
        },
        {
            "name": "cancel_job",
            "description": "Cancel an active download job by id.",
            "inputSchema": {
                "type": "object",
                "properties": {"job_id": {"type": "string", "description": "Job id, e.g. \"job_...\"."}},
                "required": ["job_id"]
            }
        },
        {
            "name": "list_library",
            "description": "List files downloaded to the local library (newest first) with their metadata and local URL (/api/files/<filename>).",
            "inputSchema": {"type": "object", "properties": {}}
        },
        {
            "name": "delete_library_item",
            "description": "Remove a downloaded item from the library and delete its file from disk.",
            "inputSchema": {
                "type": "object",
                "properties": {"uid": {"type": "string", "description": "Post uid, e.g. \"e621:123\"."}},
                "required": ["uid"]
            }
        },
        {
            "name": "list_favorites",
            "description": "List favorite posts saved in Tag Gallery (newest added first).",
            "inputSchema": {"type": "object", "properties": {}}
        },
        {
            "name": "add_favorite",
            "description": "Save a post (full Post object, e.g. an item from search_gallery) to favorites.",
            "inputSchema": {
                "type": "object",
                "properties": {"post": {"type": "object", "description": "Full Post object."}},
                "required": ["post"]
            }
        },
        {
            "name": "remove_favorite",
            "description": "Remove a post from favorites by uid.",
            "inputSchema": {
                "type": "object",
                "properties": {"uid": {"type": "string", "description": "Post uid, e.g. \"e621:123\"."}},
                "required": ["uid"]
            }
        },
        {
            "name": "list_sources",
            "description": "List all configured/available booru sources with their status (configured, enabled, requires API key, safe-only, notes).",
            "inputSchema": {"type": "object", "properties": {}}
        }
    ])
}

// ---------------------------------------------------------------------------
// Tool implementations
// ---------------------------------------------------------------------------

fn compact_posts(value: &mut Value) {
    if let Some(items) = value.get_mut("items").and_then(|v| v.as_array_mut()) {
        for item in items {
            let mut truncated_total: Option<usize> = None;
            if let Some(tags) = item.get_mut("tags").and_then(|t| t.as_array_mut()) {
                if tags.len() > 15 {
                    truncated_total = Some(tags.len());
                    tags.truncate(15);
                }
            }
            if let (Some(total), Some(obj)) = (truncated_total, item.as_object_mut()) {
                obj.insert("tags_total".to_string(), json!(total));
                obj.insert("tags_truncated".to_string(), json!(true));
            }
        }
    }
    if let Some(query) = value.get_mut("query").and_then(|q| q.as_object_mut()) {
        // Per-chunk candidate lists are verbose; keep the two best candidates.
        if let Some(chunks) = query.get_mut("chunks").and_then(|c| c.as_array_mut()) {
            for chunk in chunks {
                if let Some(tags) = chunk.get_mut("tags").and_then(|t| t.as_array_mut()) {
                    tags.truncate(2);
                }
            }
        }
    }
}

async fn tool_search(state: &AppState, args: &Value) -> Result<Value, String> {
    let q = arg_str(args, "q")
        .or_else(|| arg_str(args, "query"))
        .ok_or("Brak wymaganego argumentu 'q'.")?
        .to_string();
    let mut req = SearchRequest {
        q,
        ..Default::default()
    };
    req.sources = arg_string_list(args, &["sources", "source"]);
    for r in arg_string_list(args, &["rating", "ratings"]) {
        req.ratings.push(parse_rating(&r)?);
    }
    if let Some(m) = arg_str(args, "media") {
        req.media = parse_media(m)?;
    }
    if let Some(v) = arg_u64(args, "min_width") {
        req.min_width = Some(as_u32("min_width", v)?);
    }
    if let Some(v) = arg_u64(args, "min_height") {
        req.min_height = Some(as_u32("min_height", v)?);
    }
    if let Some(v) = arg_u64(args, "max_width") {
        req.max_width = Some(as_u32("max_width", v)?);
    }
    if let Some(v) = arg_u64(args, "max_height") {
        req.max_height = Some(as_u32("max_height", v)?);
    }
    if let Some(v) = arg_f64(args, "min_duration") {
        req.min_duration_ms = Some(secs_to_ms(v)?);
    }
    if let Some(v) = arg_f64(args, "max_duration") {
        req.max_duration_ms = Some(secs_to_ms(v)?);
    }
    if let Some(v) = args.get("min_score").and_then(|v| {
        v.as_i64()
            .or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
    }) {
        req.min_score = Some(v);
    }
    if let Some(s) = arg_str(args, "sort") {
        req.sort = parse_sort(s)?;
    }
    if let Some(v) = arg_u64(args, "page") {
        req.page = v.max(1) as u32;
    }
    req.limit = arg_u64(args, "limit").unwrap_or(6).clamp(1, 40) as u32;
    req.smart = arg_bool(args, "smart").unwrap_or(true);
    if let Some(a) = arg_str(args, "ai") {
        req.ai_filter = crate::model::AiFilter::parse(a)?;
    }
    if let (Some(a), Some(b)) = (req.min_width, req.max_width) {
        if a > b {
            return Err("min_width nie może być większe niż max_width.".to_string());
        }
    }
    if let (Some(a), Some(b)) = (req.min_height, req.max_height) {
        if a > b {
            return Err("min_height nie może być większe niż max_height.".to_string());
        }
    }
    if let (Some(a), Some(b)) = (req.min_duration_ms, req.max_duration_ms) {
        if a > b {
            return Err("min_duration nie może być większe niż max_duration.".to_string());
        }
    }

    let resp = state.engine.search(&req).await?;
    let mut value = serde_json::to_value(&resp).map_err(|e| e.to_string())?;
    if !arg_bool(args, "full").unwrap_or(false) {
        compact_posts(&mut value);
    }
    Ok(value)
}

async fn tool_resolve(state: &AppState, args: &Value) -> Result<Value, String> {
    let q = arg_str(args, "query")
        .or_else(|| arg_str(args, "q"))
        .ok_or("Brak wymaganego argumentu 'query'.")?;
    let smart = arg_bool(args, "smart").unwrap_or(true);
    let view = state.engine.resolve(q, smart).await;
    let mut value = serde_json::to_value(&view).map_err(|e| e.to_string())?;
    if let Some(chunks) = value.get_mut("chunks").and_then(|c| c.as_array_mut()) {
        for chunk in chunks {
            if let Some(tags) = chunk.get_mut("tags").and_then(|t| t.as_array_mut()) {
                tags.truncate(5);
            }
        }
    }
    Ok(value)
}

async fn tool_suggest(state: &AppState, args: &Value) -> Result<Value, String> {
    let q = arg_str(args, "query")
        .or_else(|| arg_str(args, "q"))
        .ok_or("Brak wymaganego argumentu 'query'.")?;
    let limit = arg_u64(args, "limit").unwrap_or(10).clamp(1, 25) as usize;
    let suggestions = state.engine.suggest(q, limit).await;
    Ok(json!({ "suggestions": suggestions }))
}

async fn wait_for_job(state: &AppState, id: &str, timeout: Duration) -> Option<Job> {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        match state.downloads.job(id) {
            Some(j) if j.status.is_terminal() => return Some(j),
            None => return None,
            _ => {}
        }
        if tokio::time::Instant::now() >= deadline {
            return state.downloads.job(id);
        }
        tokio::time::sleep(Duration::from_millis(120)).await;
    }
}

fn parse_post_arg(args: &Value, key: &str) -> Result<Post, String> {
    let v = args
        .get(key)
        .cloned()
        .ok_or_else(|| format!("Brak wymaganego argumentu '{key}' (pełny obiekt Post)."))?;
    if !v.is_object() {
        return Err(format!("Argument '{key}' musi być obiektem Post."));
    }
    serde_json::from_value::<Post>(v).map_err(|e| format!("Nieprawidłowy obiekt Post: {e}"))
}

async fn tool_download_post(state: &AppState, args: &Value) -> Result<Value, String> {
    let post = parse_post_arg(args, "post")?;
    let uid = post.uid.clone();
    let job = state.downloads.enqueue(post)?;
    let wait = arg_bool(args, "wait").unwrap_or(true);
    let job = if wait && !job.status.is_terminal() {
        wait_for_job(state, &job.id, Duration::from_secs(120))
            .await
            .unwrap_or(job)
    } else {
        job
    };
    let library_item = state.store.library_item(&uid);
    let mut out = serde_json::Map::new();
    out.insert(
        "job".to_string(),
        serde_json::to_value(&job).map_err(|e| e.to_string())?,
    );
    out.insert("in_library".to_string(), json!(library_item.is_some()));
    if let Some(item) = &library_item {
        let mut v = serde_json::to_value(item).map_err(|e| e.to_string())?;
        if let Some(o) = v.as_object_mut() {
            o.insert("local_url".to_string(), json!(item.local_url()));
        }
        out.insert("library_item".to_string(), v);
    }
    Ok(Value::Object(out))
}

fn tool_list_library(state: &AppState) -> Result<Value, String> {
    let items = state.store.library();
    let total_bytes: u64 = items.iter().map(|i| i.bytes).sum();
    let mut out = Vec::with_capacity(items.len());
    for item in &items {
        let mut v = serde_json::to_value(item).map_err(|e| e.to_string())?;
        if let Some(o) = v.as_object_mut() {
            o.insert("local_url".to_string(), json!(item.local_url()));
            if let Some(tags) = o.get_mut("tags").and_then(|t| t.as_array_mut()) {
                tags.truncate(15);
            }
        }
        out.push(v);
    }
    Ok(json!({ "items": out, "total_bytes": total_bytes }))
}

fn tool_list_jobs(state: &AppState) -> Value {
    json!({ "jobs": state.downloads.jobs() })
}

fn tool_list_favorites(state: &AppState) -> Result<Value, String> {
    let mut value = json!({ "items": state.store.favorites() });
    compact_posts(&mut value);
    Ok(value)
}

async fn call_tool(state: &AppState, name: &str, args: &Value) -> Result<Value, String> {
    match name {
        "search_gallery" => tool_search(state, args).await,
        "resolve_tags" => tool_resolve(state, args).await,
        "suggest_tags" => tool_suggest(state, args).await,
        "download_post" => tool_download_post(state, args).await,
        "list_jobs" => Ok(tool_list_jobs(state)),
        "cancel_job" => {
            let id = arg_str(args, "job_id")
                .or_else(|| arg_str(args, "id"))
                .ok_or("Brak wymaganego argumentu 'job_id'.")?;
            match state.downloads.cancel(id) {
                Some(job) => Ok(json!({ "job": job })),
                None => Err(format!("Nie znaleziono zadania: {id}")),
            }
        }
        "list_library" => tool_list_library(state),
        "delete_library_item" => {
            let uid = arg_str(args, "uid").ok_or("Brak wymaganego argumentu 'uid'.")?;
            match state.downloads.delete_library_item(uid) {
                Ok(true) => Ok(json!({ "ok": true })),
                Ok(false) => Err(format!("Nie znaleziono elementu w bibliotece: {uid}")),
                Err(e) => Err(format!("Nie udało się usunąć elementu: {e:#}")),
            }
        }
        "list_favorites" => tool_list_favorites(state),
        "add_favorite" => {
            let post = parse_post_arg(args, "post")?;
            let uid = post.uid.clone();
            state
                .store
                .add_favorite(post)
                .map_err(|e| format!("Nie udało się zapisać ulubionego: {e:#}"))?;
            Ok(json!({ "ok": true, "favorite": true, "uid": uid }))
        }
        "remove_favorite" => {
            let uid = arg_str(args, "uid").ok_or("Brak wymaganego argumentu 'uid'.")?;
            let removed = state
                .store
                .remove_favorite(uid)
                .map_err(|e| format!("Nie udało się usunąć ulubionego: {e:#}"))?;
            Ok(json!({ "ok": true, "favorite": false, "removed": removed }))
        }
        "list_sources" => Ok(json!({ "sources": state.source_infos() })),
        other => Err(format!(
            "Nieznane narzędzie: '{other}'. Dostępne: search_gallery, resolve_tags, suggest_tags, download_post, list_jobs, cancel_job, list_library, delete_library_item, list_favorites, add_favorite, remove_favorite, list_sources."
        )),
    }
}

// ---------------------------------------------------------------------------
// JSON-RPC loop
// ---------------------------------------------------------------------------

fn ok_response(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id.clone(), "result": result })
}

fn err_response(id: &Value, code: i64, message: String) -> Value {
    json!({ "jsonrpc": "2.0", "id": id.clone(), "error": { "code": code, "message": message } })
}

async fn handle_request(state: &AppState, method: &str, params: &Value, id: Value) -> Value {
    match method {
        "initialize" => {
            let proto = params
                .get("protocolVersion")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(PROTOCOL_FALLBACK);
            ok_response(
                &id,
                json!({
                    "protocolVersion": proto,
                    "capabilities": { "tools": { "listChanged": false } },
                    "serverInfo": { "name": "tag-gallery", "version": crate::APP_VERSION },
                    "instructions": "Tag Gallery to wyszukiwarka i galeria wielu boorów (e621, Danbooru, Safebooru, Konachan, Yandere; Rule34 i Gelbooru po skonfigurowaniu kluczy API). Użyj search_gallery, aby wyszukać — zapytania w języku polskim lub angielskim są tłumaczone na tagi booru. Wyniki zawierają rating (safe/questionable/explicit) i można je przekazać do download_post. resolve_tags pokazuje tłumaczenie zapytania, suggest_tags podpowiada tagi, list_library/list_favorites pokazują zapisane zasoby."
                }),
            )
        }
        "ping" => ok_response(&id, json!({})),
        "tools/list" => ok_response(&id, json!({ "tools": tool_definitions() })),
        "tools/call" => {
            let name = params
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            match call_tool(state, &name, &args).await {
                Ok(value) => {
                    let text =
                        serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".to_string());
                    ok_response(
                        &id,
                        json!({ "content": [{ "type": "text", "text": text }], "isError": false }),
                    )
                }
                Err(msg) => ok_response(
                    &id,
                    json!({ "content": [{ "type": "text", "text": format!("Błąd: {msg}") }], "isError": true }),
                ),
            }
        }
        "resources/list" => ok_response(&id, json!({ "resources": [] })),
        "resources/templates/list" => ok_response(&id, json!({ "resourceTemplates": [] })),
        "prompts/list" => ok_response(&id, json!({ "prompts": [] })),
        "shutdown" => ok_response(&id, json!({})),
        other => err_response(&id, -32601, format!("Nieznana metoda: {other}")),
    }
}

async fn send(stdout: &mut tokio::io::Stdout, value: &Value) -> AnyResult<()> {
    let mut line = serde_json::to_string(value)?;
    line.push('\n');
    stdout.write_all(line.as_bytes()).await?;
    stdout.flush().await?;
    Ok(())
}

/// Run the MCP stdio server until stdin is closed.
pub async fn run(state: AppState) -> AnyResult<()> {
    let stdin = tokio::io::stdin();
    let mut reader = BufReader::new(stdin).lines();
    let mut stdout = tokio::io::stdout();

    while let Some(line) = reader.next_line().await? {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(e) => {
                let resp = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("Parse error: {e}") }
                });
                send(&mut stdout, &resp).await?;
                continue;
            }
        };

        // Batch requests are not supported by this server; single requests only.
        if !req.is_object() {
            let resp = json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": { "code": -32600, "message": "Invalid Request: expected a JSON object" }
            });
            send(&mut stdout, &resp).await?;
            continue;
        }

        // Notifications have no id and never receive a response.
        let Some(id) = req.get("id").cloned() else {
            continue;
        };
        let method = req.get("method").and_then(|m| m.as_str()).unwrap_or_default();
        let params = req.get("params").cloned().unwrap_or(Value::Null);
        let response = handle_request(&state, method, &params, id).await;
        send(&mut stdout, &response).await?;
    }
    Ok(())
}

// Job/JobStatus imports are used in tests below.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn test_state() -> (tempfile::TempDir, AppState) {
        let dir = tempfile::tempdir().unwrap();
        let cfg = Config::for_tests(dir.path());
        let state = AppState::new(cfg).unwrap();
        (dir, state)
    }

    #[tokio::test]
    async fn initialize_lists_tools_and_pings() {
        let (_dir, state) = test_state();
        let init = handle_request(&state, "initialize", &json!({"protocolVersion": "2024-11-05"}), json!(1)).await;
        assert_eq!(init["result"]["serverInfo"]["name"], "tag-gallery");
        assert_eq!(init["result"]["protocolVersion"], "2024-11-05");

        let list = handle_request(&state, "tools/list", &json!({}), json!(2)).await;
        let names: Vec<&str> = list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert!(names.contains(&"search_gallery"));
        assert!(names.contains(&"download_post"));
        assert!(names.contains(&"list_sources"));

        let ping = handle_request(&state, "ping", &json!({}), json!(3)).await;
        assert_eq!(ping["result"], json!({}));

        let unknown = handle_request(&state, "nope", &json!({}), json!(4)).await;
        assert_eq!(unknown["error"]["code"], -32601);
    }

    #[tokio::test]
    async fn source_and_library_tools_work() {
        let (_dir, state) = test_state();
        let sources = call_tool(&state, "list_sources", &json!({})).await.unwrap();
        let arr = sources["sources"].as_array().unwrap();
        assert_eq!(arr.len(), 9);

        let lib = call_tool(&state, "list_library", &json!({})).await.unwrap();
        assert_eq!(lib["total_bytes"], 0);

        let jobs = call_tool(&state, "list_jobs", &json!({})).await.unwrap();
        assert_eq!(jobs["jobs"].as_array().unwrap().len(), 0);

        let bad = call_tool(&state, "download_post", &json!({"post": {"foo": 1}})).await;
        assert!(bad.is_err());
        let unknown_tool = call_tool(&state, "nope", &json!({})).await;
        assert!(unknown_tool.is_err());
    }

    #[test]
    fn arg_helpers() {
        let args = json!({"sources": "e621, danbooru", "rating": ["safe", "explicit"], "n": "12", "smart": "false"});
        assert_eq!(arg_string_list(&args, &["sources"]), vec!["e621", "danbooru"]);
        assert_eq!(arg_string_list(&args, &["rating"]), vec!["safe", "explicit"]);
        assert_eq!(arg_u64(&args, "n"), Some(12));
        assert_eq!(arg_bool(&args, "smart"), Some(false));
    }
}
