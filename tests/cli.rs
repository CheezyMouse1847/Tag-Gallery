//! End-to-end tests of the `tag-gallery` binary (CLI + MCP over stdio).
//!
//! Everything here is offline: commands either fail validation before any
//! network access or use dictionary words with a single canonical mapping.

use serde_json::{json, Value};
use std::io::Write;
use std::process::{Command, Stdio};

struct Sandbox {
    _dir: tempfile::TempDir,
    config: std::path::PathBuf,
    data: std::path::PathBuf,
    downloads: std::path::PathBuf,
}

impl Sandbox {
    fn new() -> Sandbox {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config").join("config.toml");
        let data = dir.path().join("data");
        let downloads = dir.path().join("downloads");
        Sandbox {
            _dir: dir,
            config,
            data,
            downloads,
        }
    }

    fn cmd(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_tag-gallery"));
        cmd.env("TAG_GALLERY_CONFIG", &self.config)
            .env("TAG_GALLERY_DATA_DIR", &self.data)
            .env("TAG_GALLERY_DOWNLOAD_DIR", &self.downloads)
            .env_remove("TAG_GALLERY_HOST")
            .env_remove("TAG_GALLERY_PORT")
            .env_remove("TAG_GALLERY_TOKEN")
            .env_remove("TAG_GALLERY_RULE34_USER_ID")
            .env_remove("TAG_GALLERY_RULE34_API_KEY")
            .env_remove("TAG_GALLERY_GELBOORU_USER_ID")
            .env_remove("TAG_GALLERY_GELBOORU_API_KEY")
            .env_remove("TAG_GALLERY_E621_LOGIN")
            .env_remove("TAG_GALLERY_E621_API_KEY")
            .env_remove("TAG_GALLERY_DANBOORU_LOGIN")
            .env_remove("TAG_GALLERY_DANBOORU_API_KEY")
            .env("RUST_LOG", "error");
        cmd
    }

    fn run(&self, args: &[&str]) -> std::process::Output {
        self.cmd().args(args).output().expect("spawn tag-gallery")
    }
}

fn stdout(out: &std::process::Output) -> String {
    String::from_utf8_lossy(&out.stdout).to_string()
}

fn stderr(out: &std::process::Output) -> String {
    String::from_utf8_lossy(&out.stderr).to_string()
}

#[test]
fn help_and_version_work() {
    let sb = Sandbox::new();
    let out = sb.run(&["--help"]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    let text = stdout(&out);
    for cmd in ["serve", "search", "resolve", "download", "sources", "mcp"] {
        assert!(text.contains(cmd), "--help missing subcommand {cmd}: {text}");
    }

    let out = sb.run(&["--version"]);
    assert!(out.status.success());
    assert!(stdout(&out).contains(env!("CARGO_PKG_VERSION")));

    let out = sb.run(&["search", "--help"]);
    assert!(out.status.success());
    let text = stdout(&out);
    for flag in ["--sources", "--rating", "--media", "--min-width", "--sort", "--json", "--save"] {
        assert!(text.contains(flag), "search --help missing {flag}");
    }
}

#[test]
fn sources_lists_all_sources_without_leaking_secrets() {
    let sb = Sandbox::new();
    let out = sb.run(&["sources"]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    let text = stdout(&out);
    for id in ["rule34", "gelbooru", "e621", "danbooru", "safebooru", "konachan", "yandere"] {
        assert!(text.contains(id), "sources output missing {id}: {text}");
    }
    assert!(text.contains("wymaga klucza"), "rule34/gelbooru should require a key: {text}");
}

#[test]
fn resolve_json_translates_polish_offline() {
    let sb = Sandbox::new();
    let out = sb.run(&["resolve", "czerwone", "włosy", "1girl", "-3d", "--json"]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    let value: Value = serde_json::from_str(&stdout(&out)).expect("resolve --json must print only JSON");
    assert_eq!(value["raw"], "czerwone włosy 1girl -3d");
    assert_eq!(value["resolved"], "red_hair 1girl -3d");
    assert_eq!(value["tags"], json!(["red_hair", "1girl"]));
    assert_eq!(value["exclude_tags"], json!(["3d"]));
    let chunks = value["chunks"].as_array().unwrap();
    assert_eq!(chunks.len(), 3);
    assert_eq!(chunks[0]["input"], "czerwone włosy");
    assert_eq!(chunks[0]["resolved"], "red_hair");

    // Human mode prints the mapping too.
    let out = sb.run(&["resolve", "czerwone włosy"]);
    assert!(out.status.success());
    let text = stdout(&out);
    assert!(text.contains("red_hair"), "human resolve output: {text}");
}

#[test]
fn resolve_empty_query_is_an_error() {
    let sb = Sandbox::new();
    let out = sb.run(&["resolve", "   "]);
    assert!(!out.status.success());
    assert!(stderr(&out).contains("Błąd"));
}

#[test]
fn search_validates_arguments_before_any_network_call() {
    let sb = Sandbox::new();
    let cases: &[&[&str]] = &[
        &["search", "1girl", "--sources", "nope"],
        &["search", "1girl", "--rating", "weird"],
        &["search", "1girl", "--media", "weird"],
        &["search", "1girl", "--sort", "weird"],
        &["search", "1girl", "--limit", "0"],
        &["search", "1girl", "--limit", "101"],
        &["search", "1girl", "--page", "0"],
        &["search", "1girl", "--min-width", "200", "--max-width", "100"],
        &["search", "1girl", "--min-duration", "10", "--max-duration", "5"],
    ];
    for args in cases {
        let out = sb.run(args);
        assert!(!out.status.success(), "expected failure for {args:?}");
        assert!(stderr(&out).contains("Błąd"), "expected error message for {args:?}: {}", stderr(&out));
        assert!(stdout(&out).is_empty(), "no stdout expected for {args:?}: {}", stdout(&out));
    }
}

#[test]
fn search_blocked_only_query_returns_empty_json_without_network() {
    let sb = Sandbox::new();
    let out = sb.run(&[
        "search",
        "loli",
        "--no-smart",
        "--sources",
        "e621",
        "--json",
    ]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    let value: Value = serde_json::from_str(&stdout(&out)).expect("search --json must print only JSON");
    assert_eq!(value["items"], json!([]));
    assert_eq!(value["has_more"], false);
    assert!(value["query"]["notes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n.as_str().unwrap_or("").contains("zablokowany")));
}

#[test]
fn serve_refuses_non_loopback_without_token() {
    let sb = Sandbox::new();
    let out = sb.run(&["serve", "--host", "0.0.0.0", "--port", "39999"]);
    assert!(!out.status.success(), "must refuse non-loopback without token");
    let err = stderr(&out);
    assert!(err.contains("token"), "error should mention token: {err}");
    assert!(!sb.config.exists(), "server must not start or create state on refusal");
}

#[test]
fn download_rejects_invalid_input_json() {
    let sb = Sandbox::new();
    let out = sb.run(&["download", "-"]);
    // stdin is closed/empty → invalid JSON → error exit.
    assert!(!out.status.success());
    assert!(stderr(&out).contains("Błąd"));

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bad.json");
    std::fs::write(&path, r#"{"foo": 1}"#).unwrap();
    let out = sb.run(&["download", path.to_str().unwrap()]);
    assert!(!out.status.success());
    assert!(stderr(&out).contains("Błąd"));
}

/// Spawn `tag-gallery mcp`, send the given JSON-RPC lines, return parsed stdout lines.
fn mcp_roundtrip(sb: &Sandbox, requests: &[Value]) -> Vec<Value> {
    let mut child = sb
        .cmd()
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn mcp");
    {
        let stdin = child.stdin.as_mut().expect("stdin");
        for req in requests {
            let line = serde_json::to_string(req).unwrap();
            writeln!(stdin, "{line}").unwrap();
        }
    }
    // Dropping stdin closes it → server exits.
    let out = child.wait_with_output().expect("wait mcp");
    assert!(out.status.success(), "mcp stderr: {}", String::from_utf8_lossy(&out.stderr));
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str::<Value>(l).unwrap_or_else(|e| panic!("non-JSON stdout line: {l} ({e})")))
        .collect()
}

#[test]
fn mcp_stdio_handshake_and_tools() {
    let sb = Sandbox::new();
    let responses = mcp_roundtrip(
        &sb,
        &[
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
                   "params": {"protocolVersion": "2024-11-05", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}}),
            // Notification (no id): must not produce a response.
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
            json!({"jsonrpc": "2.0", "id": 2, "method": "ping"}),
            json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list"}),
            json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call",
                   "params": {"name": "list_sources", "arguments": {}}}),
            json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call",
                   "params": {"name": "resolve_tags", "arguments": {"query": "czerwone włosy 1girl -3d"}}}),
            json!({"jsonrpc": "2.0", "id": 6, "method": "tools/call",
                   "params": {"name": "search_gallery", "arguments": {}}}),
            json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call",
                   "params": {"name": "no_such_tool", "arguments": {}}}),
            json!({"jsonrpc": "2.0", "id": 8, "method": "no/such/method"}),
        ],
    );
    assert_eq!(responses.len(), 8, "notification must not get a reply: {responses:#?}");

    let by_id = |id: i64| -> &Value {
        responses
            .iter()
            .find(|r| r["id"] == json!(id))
            .unwrap_or_else(|| panic!("missing response id {id}: {responses:#?}"))
    };

    let init = by_id(1);
    assert_eq!(init["jsonrpc"], "2.0");
    assert_eq!(init["result"]["protocolVersion"], "2024-11-05");
    assert_eq!(init["result"]["serverInfo"]["name"], "tag-gallery");
    assert!(init["result"]["capabilities"]["tools"].is_object());

    assert_eq!(by_id(2)["result"], json!({}));

    let tools = by_id(3)["result"]["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    for expected in [
        "search_gallery",
        "resolve_tags",
        "suggest_tags",
        "download_post",
        "list_sources",
        "list_library",
        "list_favorites",
        "add_favorite",
        "remove_favorite",
        "list_jobs",
        "cancel_job",
    ] {
        assert!(names.contains(&expected), "tools/list missing {expected}");
    }
    for tool in tools {
        assert!(tool["description"].as_str().map(|d| !d.is_empty()).unwrap_or(false));
        assert_eq!(tool["inputSchema"]["type"], "object", "tool {}", tool["name"]);
    }

    let sources_call = by_id(4);
    assert_eq!(sources_call["result"]["isError"], false);
    let text = sources_call["result"]["content"][0]["text"].as_str().unwrap();
    let parsed: Value = serde_json::from_str(text).unwrap();
    assert_eq!(parsed["sources"].as_array().unwrap().len(), 7);

    let resolve_call = by_id(5);
    assert_eq!(resolve_call["result"]["isError"], false, "resolve result: {}", resolve_call);
    let text = resolve_call["result"]["content"][0]["text"].as_str().unwrap();
    let parsed: Value = serde_json::from_str(text).unwrap();
    assert_eq!(parsed["resolved"], "red_hair 1girl -3d");

    let bad_search = by_id(6);
    assert_eq!(bad_search["result"]["isError"], true);
    assert!(bad_search["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("q"));

    assert_eq!(by_id(7)["result"]["isError"], true);
    assert_eq!(by_id(8)["error"]["code"], -32601);
}

#[test]
fn mcp_favorites_library_and_jobs_tools_work() {
    let sb = Sandbox::new();
    let post = json!({
        "uid": "e621:42",
        "source": "e621",
        "source_label": "e621",
        "id": "42",
        "post_url": "https://e621.net/posts/42",
        "file_url": "https://static1.e621.net/data/aa/bb/x.jpg",
        "preview_url": "https://static1.e621.net/data/preview/aa/bb/x.jpg",
        "media_type": "image",
        "file_ext": "jpg",
        "width": 800,
        "height": 600,
        "rating": "safe",
        "tags": [
            {"name": "1girl", "kind": "general"},
            {"name": "solo", "kind": "general"}
        ],
        "created_at": "2026-12-26T10:00:00Z"
    });
    let responses = mcp_roundtrip(
        &sb,
        &[
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                   "params": {"name": "add_favorite", "arguments": {"post": post}}}),
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
                   "params": {"name": "list_favorites", "arguments": {}}}),
            json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call",
                   "params": {"name": "remove_favorite", "arguments": {"uid": "e621:42"}}}),
            json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call",
                   "params": {"name": "list_favorites", "arguments": {}}}),
            json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call",
                   "params": {"name": "list_library", "arguments": {}}}),
            json!({"jsonrpc": "2.0", "id": 6, "method": "tools/call",
                   "params": {"name": "list_jobs", "arguments": {}}}),
            json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call",
                   "params": {"name": "cancel_job", "arguments": {"job_id": "job_nope"}}}),
            json!({"jsonrpc": "2.0", "id": 8, "method": "tools/call",
                   "params": {"name": "download_post", "arguments": {"post": {"uid": "e621:1", "file_url": "http://static1.e621.net/x.jpg"}}}}),
        ],
    );
    let tool_json = |id: i64| -> Value {
        let r = responses.iter().find(|r| r["id"] == json!(id)).unwrap();
        assert_eq!(r["result"]["isError"], false, "id {id}: {r}");
        serde_json::from_str(r["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
    };

    assert_eq!(tool_json(1)["favorite"], true);
    assert_eq!(tool_json(2)["items"].as_array().unwrap().len(), 1);
    assert_eq!(tool_json(2)["items"][0]["uid"], "e621:42");
    assert_eq!(tool_json(3)["removed"], true);
    assert_eq!(tool_json(4)["items"].as_array().unwrap().len(), 0);
    assert_eq!(tool_json(5)["total_bytes"], 0);
    assert_eq!(tool_json(6)["jobs"].as_array().unwrap().len(), 0);

    let cancel = responses.iter().find(|r| r["id"] == json!(7)).unwrap();
    assert_eq!(cancel["result"]["isError"], true);
    let download = responses.iter().find(|r| r["id"] == json!(8)).unwrap();
    assert_eq!(download["result"]["isError"], true, "invalid http URL must be rejected");

    // State persisted between MCP runs: the favorite was removed (idempotent), jobs empty.
    let responses = mcp_roundtrip(
        &sb,
        &[json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                 "params": {"name": "list_favorites", "arguments": {}}})],
    );
    let text = responses[0]["result"]["content"][0]["text"].as_str().unwrap();
    let parsed: Value = serde_json::from_str(text).unwrap();
    assert_eq!(parsed["items"].as_array().unwrap().len(), 0);
}

#[test]
fn mcp_handles_parse_errors_and_invalid_requests() {
    let sb = Sandbox::new();
    let mut child = sb
        .cmd()
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(stdin, "{{not json").unwrap();
        writeln!(stdin, "[1,2,3]").unwrap();
        writeln!(stdin, r#"{{"jsonrpc":"2.0","id":9,"method":"ping"}}"#).unwrap();
    }
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let lines: Vec<Value> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 3, "lines: {lines:#?}");
    assert_eq!(lines[0]["error"]["code"], -32700);
    assert!(lines[0]["id"].is_null());
    assert_eq!(lines[1]["error"]["code"], -32600);
    assert_eq!(lines[2]["id"], 9);
    assert_eq!(lines[2]["result"], json!({}));
}
