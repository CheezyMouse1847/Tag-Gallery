//! Tag Gallery – command line entry point.
//!
//! Commands:
//! * `app` (default) – desktop window: local loopback server + dedicated app window
//! * `serve`         – HTTP server with the embedded gallery UI + JSON API (headless/remote)
//! * `search`           – multi-source search in the terminal (`--json`, `--save N`)
//! * `resolve`          – show how free-form keywords translate to booru tags
//! * `download`         – download Posts from a JSON file / stdin
//! * `sources`          – list configured sources and their status
//! * `mcp`              – Model Context Protocol server over stdio

use anyhow::{anyhow, bail, Context, Result};
use clap::{Args, Parser, Subcommand};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tag_gallery::config::{is_loopback_host, Config};
use tag_gallery::model::{Job, JobStatus, Post, SearchRequest, SearchResponse, TagKind};
use tag_gallery::server::{csv, parse_media, parse_rating, parse_sort, secs_to_ms, serve_http, AppState};

#[cfg(feature = "native-window")]
mod native_window;

// ---------------------------------------------------------------------------
// CLI definition
// ---------------------------------------------------------------------------

#[derive(Parser, Debug)]
#[command(
    name = "tag-gallery",
    version,
    about = "Tag Gallery — lokalna, wieloźródłowa galeria boorów z tłumaczem tagów (Rust + WWW + CLI + MCP)",
    long_about = "Tag Gallery to lokalna aplikacja dla Linuksa: tłumaczy słowa kluczowe (polskie lub angielskie) na tagi booru, \
wyszukuje równolegle w wielu źródłach (e621, Danbooru, Safebooru, Konachan, Yandere, a także Rule34 i Gelbooru po podaniu kluczy API), \
prezentuje wyniki w galerii w stylu iPhone Photos (wbudowany interfejs WWW) i pobiera zdjęcia oraz filmy.\n\n\
Bez podania komendy uruchamiana jest aplikacja desktopowa (lokalny serwer tylko na 127.0.0.1 + dedykowane okno aplikacji). Komenda `serve` uruchamia serwer bez okna (też zdalnie, z tokenem).",
    propagate_version = true
)]
struct Cli {
    /// Ścieżka do pliku konfiguracji (domyślnie ~/.config/tag-gallery/config.toml)
    #[arg(long, global = true, value_name = "PATH")]
    config: Option<PathBuf>,
    #[command(subcommand)]
    command: Option<Cmd>,
}

#[derive(Subcommand, Debug)]
enum Cmd {
    /// Aplikacja desktopowa: lokalny serwer + dedykowane okno (domyślna komenda)
    App(AppArgs),
    /// Uruchom lokalny serwer WWW z galerią (bez okna; też zdalnie z tokenem)
    Serve(ServeArgs),
    /// Wyszukaj w wielu źródłach z terminala
    Search(SearchArgs),
    /// Pokaż, jak zapytanie zostanie przetłumaczone na tagi booru
    Resolve(ResolveArgs),
    /// Pobierz pliki z pliku JSON lub stdin (Post, lista Postów albo wynik wyszukiwania)
    Download(DownloadArgs),
    /// Lista źródeł, ich statusu i wymagań dot. kluczy API
    Sources,
    /// Serwer MCP (Model Context Protocol) po stdio — do użycia z czatem / agentem
    Mcp,
}

#[derive(Args, Debug, Clone, Default)]
struct ServeArgs {
    /// Adres nasłuchiwania (domyślnie 127.0.0.1; adres zdalny wymaga tokenu)
    #[arg(long, value_name = "HOST")]
    host: Option<String>,
    /// Port nasłuchiwania (domyślnie 3037)
    #[arg(long, value_name = "PORT")]
    port: Option<u16>,
    /// Token dostępu (Bearer) dla /api/*; obowiązkowy przy nasłuchu zdalnym
    #[arg(long, env = "TAG_GALLERY_TOKEN", hide_env_values = true, value_name = "TOKEN")]
    token: Option<String>,
    /// Otwórz przeglądarkę po starcie serwera
    #[arg(long)]
    open: bool,
    /// Katalog pobierania (nadpisuje konfigurację i TAG_GALLERY_DOWNLOAD_DIR)
    #[arg(long, value_name = "DIR")]
    download_dir: Option<PathBuf>,
}

#[derive(Args, Debug, Clone, Default)]
struct AppArgs {
    /// Port lokalnego serwera aplikacji (domyślnie z konfiguracji, zwykle 3037)
    #[arg(long, value_name = "PORT")]
    port: Option<u16>,
}

#[derive(Args, Debug)]
struct SearchArgs {
    /// Słowa kluczowe lub tagi, np. "czerwone włosy 1girl -3d"
    #[arg(required = true, value_name = "QUERY")]
    query: Vec<String>,
    /// Źródła po przecinku (np. e621,danbooru); domyślnie wszystkie skonfigurowane
    #[arg(long, value_name = "LIST")]
    sources: Option<String>,
    /// Dozwolone oceny po przecinku: safe,questionable,explicit
    #[arg(long, value_name = "LIST")]
    rating: Option<String>,
    /// Typ mediów: all, image, gif, video, animated
    #[arg(long, value_name = "TYPE")]
    media: Option<String>,
    /// Minimalna szerokość (px)
    #[arg(long, value_name = "PX")]
    min_width: Option<u32>,
    /// Minimalna wysokość (px)
    #[arg(long, value_name = "PX")]
    min_height: Option<u32>,
    /// Maksymalna szerokość (px)
    #[arg(long, value_name = "PX")]
    max_width: Option<u32>,
    /// Maksymalna wysokość (px)
    #[arg(long, value_name = "PX")]
    max_height: Option<u32>,
    /// Minimalna długość wideo/GIF (sekundy, mogą być ułamkowe)
    #[arg(long, value_name = "SEC")]
    min_duration: Option<f64>,
    /// Maksymalna długość wideo/GIF (sekundy)
    #[arg(long, value_name = "SEC")]
    max_duration: Option<f64>,
    /// Minimalny wynik (score) posta
    #[arg(long, value_name = "N")]
    min_score: Option<i64>,
    /// Sortowanie: relevance, newest, score, random
    #[arg(long, value_name = "SORT")]
    sort: Option<String>,
    /// Strona wyników (od 1)
    #[arg(long, value_name = "N")]
    page: Option<u32>,
    /// Liczba wyników na źródło (1..=100, domyślnie 40)
    #[arg(long, value_name = "N")]
    limit: Option<u32>,
    /// Wyłącz tłumaczenie słów na tagi (surowa składnia booru)
    #[arg(long)]
    no_smart: bool,
    /// Filtr treści AI po tagach: all, noai (ukryj AI), onlyai (tylko AI)
    #[arg(long, value_name = "MODE")]
    ai: Option<String>,
    /// Wypisz pełny JSON (SearchResponse)
    #[arg(long)]
    json: bool,
    /// Automatycznie pobierz N pierwszych wyników
    #[arg(long, value_name = "N")]
    save: Option<usize>,
}

#[derive(Args, Debug)]
struct ResolveArgs {
    /// Zapytanie do przetłumaczenia
    #[arg(required = true, value_name = "QUERY")]
    query: Vec<String>,
    /// Wyłącz tłumaczenie słów (surowa składnia booru)
    #[arg(long)]
    no_smart: bool,
    /// Wypisz JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct DownloadArgs {
    /// Plik JSON (Post, lista Postów lub wynik wyszukiwania) albo "-" dla stdin
    #[arg(value_name = "FILE")]
    input: String,
    /// Pobierz tylko pierwsze N elementów (domyślnie 100, maks. 500)
    #[arg(long, value_name = "N")]
    top: Option<usize>,
    /// Wypisz JSON z wynikami pobierania
    #[arg(long)]
    json: bool,
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

fn main() {
    // With the native-window feature, `app` (and bare `tag-gallery`) runs a
    // real GTK window: the event loop must own the main thread, so the
    // server runs on a background thread instead of inside this runtime.
    #[cfg(feature = "native-window")]
    {
        let raw: Vec<String> = std::env::args().collect();
        if native_app_invocation(&raw) {
            if let Err(err) = run_native_app_blocking(raw) {
                eprintln!("Błąd: {err:#}");
                std::process::exit(1);
            }
            return;
        }
    }

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("nie udało się utworzyć środowiska wykonawczego Tokio");
    runtime.block_on(async {
        let cli = Cli::parse_from(preprocess_query_args(std::env::args().collect()));
        init_tracing();
        if let Err(err) = run(cli).await {
            eprintln!("Błąd: {err:#}");
            std::process::exit(1);
        }
    });
}

/// True when the invocation is bare `tag-gallery` or `tag-gallery app`
/// (allowing a global `--config` before the subcommand).
#[cfg(feature = "native-window")]
fn native_app_invocation(args: &[String]) -> bool {
    let mut i = 1;
    while i < args.len() {
        let tok = &args[i];
        if tok == "--config" {
            i += 2;
            continue;
        }
        if tok.starts_with("--config=") {
            i += 1;
            continue;
        }
        if tok.starts_with('-') {
            return false; // --help/--version/unknown globals: let clap handle it
        }
        return tok == "app";
    }
    true
}

/// Blocking native-app entry point: server thread + GTK window on main thread.
#[cfg(feature = "native-window")]
fn run_native_app_blocking(raw_args: Vec<String>) -> Result<()> {
    let cli = Cli::parse_from(preprocess_query_args(raw_args));
    let port_override = match &cli.command {
        Some(Cmd::App(a)) => a.port,
        None => None,
        _ => bail!("tryb natywny dotyczy wyłącznie komendy `app`"),
    };
    init_tracing();

    let mut cfg = Config::load(cli.config.as_deref())?;
    if let Some(p) = port_override {
        cfg.file.server.port = p;
    }
    let port = cfg.file.server.port;
    std::fs::create_dir_all(&cfg.downloads_dir)
        .with_context(|| format!("tworzenie katalogu pobierania {}", cfg.downloads_dir.display()))?;

    let state = AppState::new(cfg)?;
    let (tx, rx) = std::sync::mpsc::channel::<std::net::SocketAddr>();
    std::thread::spawn(move || {
        let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(rt) => rt,
            Err(_) => return,
        };
        rt.block_on(async move {
            let _ = serve_http(state, "127.0.0.1", port, move |addr| {
                let _ = tx.send(addr);
            })
            .await;
        });
    });

    let bound = rx
        .recv_timeout(Duration::from_secs(10))
        .map_err(|_| anyhow!("Serwer aplikacji nie uruchomił się (port {port} może być zajęty)."))?;
    let url = format!("http://127.0.0.1:{}", bound.port());

    // Wait until the server accepts connections before opening the window.
    for _ in 0..50 {
        if std::net::TcpStream::connect(("127.0.0.1", bound.port())).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    eprintln!("Tag Gallery działa lokalnie: {url}");
    native_window::run(&url);
    // Window closed: terminate the whole process (server thread included).
    std::process::exit(0);
}

/// Reorder `search`/`resolve` arguments so hyphen-leading query tokens
/// (e.g. `-3d`) work without swallowing real flags placed after the query.
/// Result: `subcmd <flags...> -- <query tokens...>`.
fn preprocess_query_args(args: Vec<String>) -> Vec<String> {
    const VALUE_FLAGS: &[&str] = &[
        "--config", "--sources", "--rating", "--media", "--min-width", "--min-height",
        "--max-width", "--max-height", "--min-duration", "--max-duration", "--min-score",
        "--sort", "--page", "--limit", "--save",
    ];
    let Some(pos) = args.iter().position(|a| a == "search" || a == "resolve") else {
        return args;
    };
    if args[pos + 1..].iter().any(|a| a == "--") {
        return args; // user already separated values explicitly
    }
    let (head, rest) = args.split_at(pos + 1);
    let mut flags: Vec<String> = Vec::new();
    let mut query: Vec<String> = Vec::new();
    let mut i = 0;
    while i < rest.len() {
        let tok = &rest[i];
        if tok.starts_with("--") {
            let name = tok.split('=').next().unwrap_or(tok.as_str());
            flags.push(tok.clone());
            if VALUE_FLAGS.contains(&name) && !tok.contains('=') {
                if let Some(v) = rest.get(i + 1) {
                    flags.push(v.clone());
                    i += 2;
                    continue;
                }
            }
            i += 1;
        } else {
            query.push(tok.clone());
            i += 1;
        }
    }
    if query.is_empty() || !query.iter().any(|q| q.starts_with('-')) {
        return args;
    }
    let mut out: Vec<String> = head.to_vec();
    out.extend(flags);
    out.push("--".to_string());
    out.extend(query);
    out
}

fn init_tracing() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn,tag_gallery=info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_target(false)
        .without_time()
        .try_init();
}

async fn run(cli: Cli) -> Result<()> {
    let cfg = Config::load(cli.config.as_deref())?;
    match cli.command.unwrap_or(Cmd::App(AppArgs::default())) {
        Cmd::App(args) => run_app(cfg, args).await,
        Cmd::Serve(args) => run_serve(cfg, args).await,
        Cmd::Search(args) => {
            let state = AppState::new(cfg)?;
            run_search(state, args).await
        }
        Cmd::Resolve(args) => {
            let state = AppState::new(cfg)?;
            run_resolve(state, args).await
        }
        Cmd::Download(args) => {
            let state = AppState::new(cfg)?;
            run_download(state, args).await
        }
        Cmd::Sources => {
            let state = AppState::new(cfg)?;
            print_sources(&state);
            Ok(())
        }
        Cmd::Mcp => {
            let state = AppState::new(cfg)?;
            tag_gallery::mcp::run(state).await
        }
    }
}

// ---------------------------------------------------------------------------
// serve
// ---------------------------------------------------------------------------

fn format_host_port(host: &str, port: u16) -> String {
    let h = host.trim().trim_start_matches('[').trim_end_matches(']');
    if h.contains(':') {
        format!("[{h}]:{port}")
    } else {
        format!("{h}:{port}")
    }
}

fn open_url_for(host: &str, port: u16) -> String {
    let h = host.trim();
    if matches!(h, "0.0.0.0" | "::" | "[::]" | "") {
        return format!("http://127.0.0.1:{port}");
    }
    if h.eq_ignore_ascii_case("localhost") {
        return format!("http://localhost:{port}");
    }
    format!("http://{}", format_host_port(h, port))
}

fn local_ip() -> Option<std::net::IpAddr> {
    let sock = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("8.8.8.8:80").ok()?;
    let ip = sock.local_addr().ok()?.ip();
    if ip.is_unspecified() || ip.is_loopback() {
        None
    } else {
        Some(ip)
    }
}

fn print_banner(
    host: &str,
    port: u16,
    has_token: bool,
    downloads_dir: &Path,
    sources_summary: &str,
    config_path: &Path,
) {
    let h = host.trim();
    println!();
    println!("  Tag Gallery {} — serwer uruchomiony", tag_gallery::APP_VERSION);
    println!("  ──────────────────────────────────────────────────────────");
    if matches!(h, "0.0.0.0" | "::" | "[::]" | "") {
        println!("  Adres:        http://127.0.0.1:{port}");
        if let Some(ip) = local_ip() {
            println!("  Sieć lokalna: http://{}", format_host_port(&ip.to_string(), port));
        }
    } else {
        println!("  Adres:        {}", open_url_for(h, port));
    }
    println!(
        "  Dostęp:       {}",
        if has_token {
            "token wymagany (Authorization: Bearer …)"
        } else {
            "bez tokenu — tylko lokalnie (127.0.0.1)"
        }
    );
    println!("  Pobierane:    {}", downloads_dir.display());
    println!("  Źródła:       {sources_summary}");
    println!("  Konfiguracja: {}", config_path.display());
    println!("  Zatrzymanie:  Ctrl+C");
    println!();
}

/// Desktop app mode: embedded loopback-only server + a dedicated app
/// window (Chromium `--app` with its own profile, Firefox with its own
/// profile, or the system browser as a fallback). Closing the window
/// stops the whole process; this never listens on external interfaces.
async fn run_app(mut cfg: Config, args: AppArgs) -> Result<()> {
    if let Some(p) = args.port {
        cfg.file.server.port = p;
    }
    let port = cfg.file.server.port;
    std::fs::create_dir_all(&cfg.downloads_dir)
        .with_context(|| format!("tworzenie katalogu pobierania {}", cfg.downloads_dir.display()))?;

    let state = AppState::new(cfg.clone())?;
    let (tx, rx) = tokio::sync::oneshot::channel::<std::net::SocketAddr>();
    let server_state = state.clone();
    let server_task = tokio::spawn(async move {
        serve_http(server_state, "127.0.0.1", port, move |addr| {
            let _ = tx.send(addr);
        })
        .await
    });

    let bound = match tokio::time::timeout(Duration::from_secs(10), rx).await {
        Ok(Ok(addr)) => addr,
        _ => {
            server_task.abort();
            bail!("Serwer aplikacji nie uruchomił się (port {port} może być zajęty).");
        }
    };
    let url = format!("http://127.0.0.1:{}", bound.port());

    // Wait until the HTTP server actually answers before opening the window.
    let client = reqwest::Client::new();
    for _ in 0..50 {
        if client.get(format!("{url}/api/health")).send().await.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    println!("Tag Gallery działa lokalnie: {url}");
    match open_app_window(&url, &cfg.data_dir) {
        Some(mut child) => {
            eprintln!("Otwarto okno aplikacji. Zamknij je, aby zakończyć działanie Tag Gallery.");
            let _ = child.wait().await;
            server_task.abort();
            let _ = server_task.await;
            println!("Tag Gallery zakończona.");
            Ok(())
        }
        None => {
            // No Chromium/Firefox found: fall back to the default browser
            // (detached) and keep serving until Ctrl+C.
            let _ = std::process::Command::new("xdg-open")
                .arg(&url)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            eprintln!("Nie znaleziono Chromium/Firefox — otworzono domyślną przeglądarkę. Adres: {url}");
            server_task.await??;
            Ok(())
        }
    }
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    std::env::split_paths(&path_var)
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

fn flatpak_has(app_id: &str) -> bool {
    let out = std::process::Command::new("flatpak")
        .args(["list", "--app", "--columns=application"])
        .output();
    match out {
        Ok(o) if o.status.success() => {
            String::from_utf8_lossy(&o.stdout).lines().any(|l| l.trim() == app_id)
        }
        _ => false,
    }
}

/// Try to open `url` in a dedicated app window. Returns the child process
/// when a Chromium-family browser (native or Flatpak) or Firefox is used.
fn open_app_window(url: &str, data_dir: &Path) -> Option<tokio::process::Child> {
    let chrome_profile = data_dir.join("chrome-profile");
    let fox_profile = data_dir.join("firefox-profile");
    let _ = std::fs::create_dir_all(&chrome_profile);
    let _ = std::fs::create_dir_all(&fox_profile);
    let chrome_profile_s = chrome_profile.to_string_lossy().into_owned();
    let fox_profile_s = fox_profile.to_string_lossy().into_owned();

    let mut candidates: Vec<(String, Vec<String>)> = Vec::new();
    for bin in ["chromium", "google-chrome", "google-chrome-stable", "brave", "brave-browser", "microsoft-edge"] {
        if find_on_path(bin).is_some() {
            candidates.push((
                bin.to_string(),
                vec![
                    format!("--app={url}"),
                    format!("--user-data-dir={chrome_profile_s}"),
                    "--no-first-run".to_string(),
                    "--no-default-browser-check".to_string(),
                ],
            ));
        }
    }
    if find_on_path("flatpak").is_some() && flatpak_has("com.google.Chrome") {
        candidates.push((
            "flatpak".to_string(),
            vec![
                "run".to_string(),
                "com.google.Chrome".to_string(),
                format!("--app={url}"),
                format!("--user-data-dir={chrome_profile_s}"),
                "--no-first-run".to_string(),
                "--no-default-browser-check".to_string(),
            ],
        ));
    }
    if find_on_path("firefox").is_some() {
        candidates.push(("firefox".to_string(), vec!["-profile".to_string(), fox_profile_s.clone(), url.to_string()]));
    }
    if find_on_path("flatpak").is_some() && flatpak_has("org.mozilla.firefox") {
        candidates.push((
            "flatpak".to_string(),
            vec!["run".to_string(), "org.mozilla.firefox".to_string(), "-profile".to_string(), fox_profile_s, url.to_string()],
        ));
    }

    for (prog, args) in candidates {
        let child = tokio::process::Command::new(&prog)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        if let Ok(child) = child {
            eprintln!("Okno aplikacji: {prog}");
            return Some(child);
        }
    }
    None
}

async fn run_serve(mut cfg: Config, args: ServeArgs) -> Result<()> {
    if let Some(h) = args.host.as_deref().map(str::trim).filter(|h| !h.is_empty()) {
        cfg.file.server.host = h.to_string();
    }
    if let Some(p) = args.port {
        cfg.file.server.port = p;
    }
    if let Some(t) = args.token.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        cfg.file.server.token = Some(t.to_string());
    }
    if let Some(d) = args.download_dir.clone() {
        cfg.downloads_dir = if d.is_absolute() {
            d
        } else {
            std::env::current_dir()?.join(d)
        };
    }

    let host = cfg.file.server.host.trim().to_string();
    let port = cfg.file.server.port;
    let has_token = cfg.token().is_some();
    if !is_loopback_host(&host) && !has_token {
        bail!(
            "Odmowa uruchomienia serwera na adresie '{host}': nasłuch zdalny wymaga tokenu dostępu.\n\
             Uruchom ponownie z tokenem, np.:\n  \
             tag-gallery serve --host {host} --port {port} --token <TWÓJ_TOKEN>\n\
             albo ustaw zmienną TAG_GALLERY_TOKEN lub pole token w sekcji [server] pliku config.toml."
        );
    }

    std::fs::create_dir_all(&cfg.downloads_dir)
        .with_context(|| format!("tworzenie katalogu pobierania {}", cfg.downloads_dir.display()))?;

    let state = AppState::new(cfg.clone())?;
    let infos = state.source_infos();
    let active: Vec<&str> = infos
        .iter()
        .filter(|s| s.enabled && s.configured)
        .map(|s| s.id.as_str())
        .collect();
    let need_key: Vec<&str> = infos
        .iter()
        .filter(|s| s.enabled && s.requires_auth && !s.configured)
        .map(|s| s.id.as_str())
        .collect();
    let disabled: Vec<&str> = infos.iter().filter(|s| !s.enabled).map(|s| s.id.as_str()).collect();
    let list = |v: &[&str]| {
        if v.is_empty() {
            "—".to_string()
        } else {
            v.join(", ")
        }
    };
    let summary = format!(
        "aktywne: {}; wymagają klucza API: {}; wyłączone: {}",
        list(&active),
        list(&need_key),
        list(&disabled)
    );

    let open = args.open || cfg.file.server.open_browser;
    let downloads_dir = cfg.downloads_dir.clone();
    let data_dir = cfg.data_dir.clone();
    let config_path = cfg.path.clone();
    let banner_host = host.clone();

    serve_http(state, &host, port, move |bound| {
        print_banner(
            &banner_host,
            bound.port(),
            has_token,
            &downloads_dir,
            &summary,
            &config_path,
        );
        if open {
            let url = open_url_for(&banner_host, bound.port());
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(600));
                // Prefer a dedicated app window; fall back to the default browser.
                let opened = tokio::runtime::Handle::try_current()
                    .map(|h| h.block_on(async { open_app_window(&url, &data_dir) }))
                    .ok()
                    .flatten();
                if opened.is_none() {
                    if let Err(e) = std::process::Command::new("xdg-open")
                        .arg(&url)
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .spawn()
                    {
                        eprintln!("  (Nie udało się otworzyć przeglądarki: {e}. Otwórz adres ręcznie.)");
                    }
                }
            });
        }
    })
    .await?;
    println!("Serwer zatrzymany.");
    Ok(())
}

// ---------------------------------------------------------------------------
// search / resolve
// ---------------------------------------------------------------------------

fn build_search_request(args: &SearchArgs) -> Result<SearchRequest> {
    let mut req = SearchRequest {
        q: args.query.join(" "),
        ..Default::default()
    };
    if let Some(s) = &args.sources {
        req.sources = csv(s);
    }
    if let Some(s) = &args.rating {
        for r in csv(s) {
            req.ratings.push(parse_rating(&r).map_err(|e| anyhow!(e))?);
        }
    }
    if let Some(m) = &args.media {
        req.media = parse_media(m).map_err(|e| anyhow!(e))?;
    }
    req.min_width = args.min_width;
    req.min_height = args.min_height;
    req.max_width = args.max_width;
    req.max_height = args.max_height;
    if let Some(d) = args.min_duration {
        req.min_duration_ms = Some(secs_to_ms(d).map_err(|e| anyhow!(e))?);
    }
    if let Some(d) = args.max_duration {
        req.max_duration_ms = Some(secs_to_ms(d).map_err(|e| anyhow!(e))?);
    }
    req.min_score = args.min_score;
    if let Some(s) = &args.sort {
        req.sort = parse_sort(s).map_err(|e| anyhow!(e))?;
    }
    if let Some(p) = args.page {
        if p == 0 {
            bail!("--page musi być ≥ 1");
        }
        req.page = p;
    }
    if let Some(l) = args.limit {
        if !(1..=100).contains(&l) {
            bail!("--limit musi być w zakresie 1..=100");
        }
        req.limit = l;
    }
    req.smart = !args.no_smart;
    if let Some(a) = &args.ai {
        req.ai_filter = tag_gallery::model::AiFilter::parse(a).map_err(|e| anyhow!(e))?;
    }

    if let (Some(a), Some(b)) = (req.min_width, req.max_width) {
        if a > b {
            bail!("--min-width nie może być większe niż --max-width");
        }
    }
    if let (Some(a), Some(b)) = (req.min_height, req.max_height) {
        if a > b {
            bail!("--min-height nie może być większe niż --max-height");
        }
    }
    if let (Some(a), Some(b)) = (req.min_duration_ms, req.max_duration_ms) {
        if a > b {
            bail!("--min-duration nie może być większe niż --max-duration");
        }
    }
    Ok(req)
}

fn format_bytes(b: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = b as f64;
    let mut i = 0usize;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{b} B")
    } else {
        format!("{v:.2} {}", UNITS[i])
    }
}

fn print_post_human(idx: usize, p: &Post) {
    let mut meta: Vec<String> = vec![
        p.source_label.clone(),
        p.rating.as_str().to_string(),
        p.media_type.as_str().to_string(),
    ];
    if p.width > 0 || p.height > 0 {
        meta.push(format!("{}×{}", p.width, p.height));
    }
    if let Some(d) = p.duration_ms {
        meta.push(format!("{:.1}s", d as f64 / 1000.0));
    }
    if let Some(s) = p.score {
        meta.push(format!("score {s}"));
    }
    if let Some(f) = p.favorites_count {
        meta.push(format!("★ {f}"));
    }
    if let Some(b) = p.file_size {
        meta.push(format_bytes(b));
    }
    println!("\n[{idx}] {}  ({})", p.uid, meta.join(" · "));
    println!("    {}", p.file_url);
    if !p.post_url.is_empty() && p.post_url != p.file_url {
        println!("    post: {}", p.post_url);
    }
    let mut shown: Vec<&str> = Vec::new();
    for t in &p.tags {
        if t.kind == TagKind::Artist && shown.len() < 3 {
            shown.push(t.name.as_str());
        }
    }
    for t in &p.tags {
        if shown.len() >= 12 {
            break;
        }
        if !shown.contains(&t.name.as_str()) {
            shown.push(t.name.as_str());
        }
    }
    if !shown.is_empty() {
        let more = p.tags.len().saturating_sub(shown.len());
        let suffix = if more > 0 {
            format!(" …(+{more})")
        } else {
            String::new()
        };
        println!("    tagi: {}{}", shown.join(" "), suffix);
    }
}

fn print_search_human(resp: &SearchResponse) {
    let q = &resp.query;
    println!(
        "Zapytanie: {}  →  {}",
        if q.raw.is_empty() { "(puste)" } else { q.raw.as_str() },
        if q.resolved.is_empty() { "(brak tagów)" } else { q.resolved.as_str() }
    );
    for note in &q.notes {
        println!("  ℹ {note}");
    }
    if !resp.errors.is_empty() {
        println!("Problemy źródeł:");
        for e in &resp.errors {
            println!("  ! [{}] ({}): {}", e.source, e.kind, e.message);
        }
    }
    let per_source: Vec<String> = resp.counts.iter().map(|(s, c)| format!("{s}: {c}")).collect();
    println!(
        "Wyniki: {}  ·  strona {}  ·  limit {}/źródło  ·  {} ms{}",
        resp.items.len(),
        resp.page,
        resp.limit,
        resp.took_ms,
        if per_source.is_empty() {
            String::new()
        } else {
            format!("  [{}]", per_source.join(", "))
        }
    );
    for (i, p) in resp.items.iter().enumerate() {
        print_post_human(i + 1, p);
    }
    if resp.has_more {
        println!("\n…są dalsze wyniki — dodaj --page {}", resp.page + 1);
    }
    if resp.items.is_empty() {
        println!("\nBrak wyników.");
    }
}

fn downloads_dir(state: &AppState) -> PathBuf {
    state
        .config
        .read()
        .map(|c| c.downloads_dir.clone())
        .unwrap_or_else(|e| e.into_inner().downloads_dir.clone())
}

async fn wait_for_jobs(state: &AppState, ids: &[String], timeout: Duration) -> Vec<Job> {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        let mut jobs = Vec::with_capacity(ids.len());
        let mut all_done = true;
        for id in ids {
            match state.downloads.job(id) {
                Some(j) => {
                    if !j.status.is_terminal() {
                        all_done = false;
                    }
                    jobs.push(j);
                }
                None => all_done = false,
            }
        }
        if all_done || tokio::time::Instant::now() >= deadline {
            return jobs;
        }
        tokio::time::sleep(Duration::from_millis(120)).await;
    }
}

fn report_jobs(jobs: &[Job], downloads_dir: &Path) {
    for j in jobs {
        match j.status {
            JobStatus::Done => {
                let fname = j.filename.clone().unwrap_or_else(|| j.uid.clone());
                println!(
                    "  ✓ {}  ({})  → {}",
                    j.uid,
                    format_bytes(j.bytes),
                    downloads_dir.join(&fname).display()
                );
            }
            JobStatus::Failed => println!(
                "  ✗ {}  — {}",
                j.uid,
                j.error.clone().unwrap_or_else(|| "nieznany błąd".to_string())
            ),
            JobStatus::Canceled => println!("  ⊘ {}  — anulowano", j.uid),
            JobStatus::Queued | JobStatus::Running => {
                println!("  … {}  — nadal w toku ({} pobranych)", j.uid, format_bytes(j.bytes))
            }
        }
    }
    let ok = jobs.iter().filter(|j| j.status == JobStatus::Done).count();
    let failed = jobs.iter().filter(|j| j.status == JobStatus::Failed).count();
    let rest = jobs.len().saturating_sub(ok + failed);
    let mut summary = format!("Pobrano {ok}/{}", jobs.len());
    if failed > 0 {
        summary.push_str(&format!(", błędy: {failed}"));
    }
    if rest > 0 {
        summary.push_str(&format!(", przerwane/oczekujące: {rest}"));
    }
    println!("{summary}");
}

async fn run_search(state: AppState, args: SearchArgs) -> Result<()> {
    let req = build_search_request(&args)?;
    let resp = state.engine.search(&req).await.map_err(|e| anyhow!(e))?;
    if !args.json {
        print_search_human(&resp);
    }

    let mut save_jobs: Option<Vec<Job>> = None;
    if let Some(n) = args.save {
        if n > 0 {
            let items: Vec<Post> = resp.items.iter().take(n).cloned().collect();
            if items.is_empty() {
                if !args.json {
                    eprintln!("\nBrak wyników do pobrania.");
                }
                save_jobs = Some(Vec::new());
            } else {
                let jobs = state.downloads.enqueue_batch(items);
                let ids: Vec<String> = jobs.iter().map(|j| j.id.clone()).collect();
                if !args.json {
                    println!("\nPobieranie {} plików…", ids.len());
                }
                let done = wait_for_jobs(&state, &ids, Duration::from_secs(1800)).await;
                if !args.json {
                    report_jobs(&done, &downloads_dir(&state));
                }
                save_jobs = Some(done);
            }
        }
    }

    if args.json {
        match save_jobs {
            Some(jobs) => {
                let payload = serde_json::json!({ "search": resp, "downloads": jobs });
                println!("{}", serde_json::to_string_pretty(&payload)?);
            }
            None => println!("{}", serde_json::to_string_pretty(&resp)?),
        }
    }
    Ok(())
}

async fn run_resolve(state: AppState, args: ResolveArgs) -> Result<()> {
    let q = args.query.join(" ");
    if q.trim().is_empty() {
        bail!("Podaj zapytanie do przetłumaczenia.");
    }
    let view = state.engine.resolve(&q, !args.no_smart).await;
    if args.json {
        println!("{}", serde_json::to_string_pretty(&view)?);
        return Ok(());
    }
    println!("Zapytanie:   {}", view.raw);
    println!(
        "Wynik:       {}",
        if view.resolved.is_empty() { "(brak tagów)" } else { view.resolved.as_str() }
    );
    if !view.tags.is_empty() {
        println!("Tagi:        {}", view.tags.join(" "));
    }
    if !view.exclude_tags.is_empty() {
        println!(
            "Wykluczone:  {}",
            view.exclude_tags
                .iter()
                .map(|t| format!("-{t}"))
                .collect::<Vec<_>>()
                .join(" ")
        );
    }
    if !view.chunks.is_empty() {
        println!("Tłumaczenia:");
        for ch in &view.chunks {
            if ch.passthrough || ch.tags.is_empty() {
                println!("  {:>28}  →  {} (bez zmian)", format!("\"{}\"", ch.input), ch.resolved);
            } else {
                let first = &ch.tags[0];
                let mut extra = String::new();
                if let Some(c) = first.post_count {
                    extra.push_str(&format!("  [{c} postów]"));
                }
                if ch.tags.len() > 1 {
                    let alts: Vec<&str> = ch.tags.iter().skip(1).take(3).map(|c| c.name.as_str()).collect();
                    extra.push_str(&format!("  (alternatywy: {})", alts.join(", ")));
                }
                println!("  {:>28}  →  {}{}", format!("\"{}\"", ch.input), ch.resolved, extra);
            }
        }
    }
    if !view.notes.is_empty() {
        println!("Uwagi:");
        for n in &view.notes {
            println!("  ℹ {n}");
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// download / sources
// ---------------------------------------------------------------------------

async fn run_download(state: AppState, args: DownloadArgs) -> Result<()> {
    let raw = if args.input == "-" {
        let mut s = String::new();
        std::io::stdin()
            .read_to_string(&mut s)
            .context("czytanie JSON ze standardowego wejścia")?;
        s
    } else {
        std::fs::read_to_string(&args.input)
            .with_context(|| format!("czytanie pliku {}", args.input))?
    };
    let value: serde_json::Value = serde_json::from_str(&raw).context("nieprawidłowy JSON")?;
    let post_values: Vec<serde_json::Value> = if let Some(arr) = value.as_array() {
        arr.clone()
    } else if let Some(items) = value.get("items").and_then(|v| v.as_array()) {
        items.clone()
    } else if value.get("uid").is_some() {
        vec![value]
    } else {
        bail!("Oczekiwano obiektu Post, tablicy Postów lub wyniku wyszukiwania (pole \"items\").");
    };

    let top = args.top.unwrap_or(100).clamp(1, 500);
    let mut posts: Vec<Post> = Vec::new();
    let mut invalid = 0usize;
    for v in post_values.into_iter().take(top) {
        match serde_json::from_value::<Post>(v) {
            Ok(p) => posts.push(p),
            Err(e) => {
                invalid += 1;
                eprintln!("Pominięto nieprawidłowy element: {e}");
            }
        }
    }
    if posts.is_empty() {
        bail!("Brak prawidłowych elementów do pobrania.");
    }

    let jobs = state.downloads.enqueue_batch(posts);
    let ids: Vec<String> = jobs.iter().map(|j| j.id.clone()).collect();
    let done = wait_for_jobs(&state, &ids, Duration::from_secs(1800)).await;

    if args.json {
        let payload = serde_json::json!({ "downloads": done, "invalid_skipped": invalid });
        println!("{}", serde_json::to_string_pretty(&payload)?);
    } else {
        report_jobs(&done, &downloads_dir(&state));
    }

    let failed = done.iter().filter(|j| j.status != JobStatus::Done).count();
    if failed > 0 {
        bail!("{failed} z {} pobrań nie powiodło się.", done.len());
    }
    if invalid > 0 {
        bail!("Pominięto {invalid} nieprawidłowych elementów wejścia.");
    }
    Ok(())
}

fn print_sources(state: &AppState) {
    let infos = state.source_infos();
    println!(
        "{:<10}  {:<15}  {:<22}  {:<11}  STRONA",
        "ID", "STATUS", "NAZWA", "KLUCZ"
    );
    for s in &infos {
        let status = if !s.enabled {
            "wyłączone"
        } else if s.requires_auth && !s.configured {
            "wymaga klucza"
        } else if s.configured {
            "aktywne"
        } else {
            "niedostępne"
        };
        let key = if s.requires_auth {
            "wymagany"
        } else if s.auth_kind.is_empty() {
            "-"
        } else {
            "opcjonalny"
        };
        println!(
            "{:<10}  {:<15}  {:<22}  {:<11}  {}",
            s.id, status, s.label, key, s.homepage
        );
        if !s.notes.is_empty() {
            println!("            ↳ {}", s.notes);
        }
    }
    println!();
    println!("Konfiguracja: {}", state.config.read().map(|c| c.path.display().to_string()).unwrap_or_default());
}
