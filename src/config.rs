//! Configuration, XDG paths and credential handling.
//!
//! Precedence: CLI flags (handled in `main.rs`) > environment variables >
//! config file (`~/.config/tag-gallery/config.toml`) > built-in defaults.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::net::IpAddr;
use std::path::{Path, PathBuf};

pub const APP_NAME: &str = "tag-gallery";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DEFAULT_PORT: u16 = 3037;
pub const DEFAULT_HOST: &str = "127.0.0.1";

/// Domains that downloaded files may be fetched from (suffix match, includes subdomains).
pub const DEFAULT_ALLOWED_HOSTS: &[&str] = &[
    "e621.net",
    "e926.net",
    "donmai.us",
    "gelbooru.com",
    "rule34.xxx",
    "safebooru.org",
    "konachan.com",
    "yande.re",
    "paheal.net",
    "redd.it",
    "redditmedia.com",
    "phncdn.com",
];

fn default_limit() -> u32 {
    40
}
fn default_max_limit() -> u32 {
    100
}
fn default_timeout_ms() -> u64 {
    15_000
}
fn default_cache_ttl_secs() -> u64 {
    30
}
fn default_max_concurrent() -> usize {
    3
}
fn default_max_file_mb() -> u64 {
    500
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    /// Bearer token protecting `/api/*`. Mandatory when binding to a non-loopback address.
    pub token: Option<String>,
    /// Open the default browser on `serve` (also available via `--open`).
    pub open_browser: bool,
}

impl Default for ServerConfig {
    fn default() -> Self {
        ServerConfig {
            host: DEFAULT_HOST.to_string(),
            port: DEFAULT_PORT,
            token: None,
            open_browser: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchConfig {
    /// Default number of items requested *per source*.
    pub default_limit: u32,
    /// Hard cap for `limit` (1..=100).
    pub max_limit: u32,
    /// Per-source HTTP timeout for searches.
    pub timeout_ms: u64,
    /// How long search responses and tag lookups are cached in memory (0 = disabled).
    pub cache_ttl_secs: u64,
    /// Default sources (empty = all enabled/configured).
    pub sources: Vec<String>,
}

impl Default for SearchConfig {
    fn default() -> Self {
        SearchConfig {
            default_limit: default_limit(),
            max_limit: default_max_limit(),
            timeout_ms: default_timeout_ms(),
            cache_ttl_secs: default_cache_ttl_secs(),
            sources: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DownloadsConfig {
    /// Download directory. `None` → `~/Pobrane/Tag-Gallery` (XDG download dir + `/Tag-Gallery`).
    pub dir: Option<PathBuf>,
    pub max_concurrent: usize,
    pub max_file_mb: u64,
    /// Extra allowed host suffixes for downloads (besides provider CDNs).
    pub extra_allowed_hosts: Vec<String>,
    /// AUTO2: import new files dropped into `<downloads-parent>/inbox`.
    #[serde(default)]
    pub inbox_watch: bool,
    /// AUTO6: rotate the desktop wallpaper from the library hourly.
    #[serde(default)]
    pub wallpaper: bool,
    /// MUZ5: base URL of a WLED device (e.g. http://192.168.1.50).
    #[serde(default)]
    pub led_url: Option<String>,
}

impl Default for DownloadsConfig {
    fn default() -> Self {
        DownloadsConfig {
            dir: None,
            max_concurrent: default_max_concurrent(),
            max_file_mb: default_max_file_mb(),
            extra_allowed_hosts: Vec::new(),
            inbox_watch: false,
            wallpaper: false,
            led_url: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SafetyConfig {
    /// Show the 18+ gate in the web UI.
    pub age_gate: bool,
    /// Additional tags/segments that are always filtered out (on top of the built-in child-safety list).
    pub extra_blocked_tags: Vec<String>,
}

impl Default for SafetyConfig {
    fn default() -> Self {
        SafetyConfig {
            age_gate: true,
            extra_blocked_tags: Vec::new(),
        }
    }
}

/// Credentials / enable flag for a single source, stored under `[sources.<id>]`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct SourceCredentials {
    pub enabled: Option<bool>,
    /// Rule34 / Gelbooru: numeric user id.
    pub user_id: Option<String>,
    /// Danbooru / e621: login (username). Falls back to `user_id` if set.
    pub login: Option<String>,
    pub api_key: Option<String>,
}

impl SourceCredentials {
    pub fn is_enabled(&self) -> bool {
        self.enabled.unwrap_or(true)
    }

    pub fn effective_login(&self) -> Option<&str> {
        self.login
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| self.user_id.as_deref().filter(|s| !s.trim().is_empty()))
    }

    pub fn effective_api_key(&self) -> Option<&str> {
        self.api_key.as_deref().filter(|s| !s.trim().is_empty())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SourcesConfig {
    #[serde(flatten)]
    pub sources: BTreeMap<String, SourceCredentials>,
}

impl Default for SourcesConfig {
    fn default() -> Self {
        let mut sources = BTreeMap::new();
        for id in ["rule34", "gelbooru", "e621", "danbooru", "safebooru", "konachan", "yandere"] {
            sources.insert(id.to_string(), SourceCredentials::default());
        }
        SourcesConfig { sources }
    }
}

impl SourcesConfig {
    pub fn get(&self, id: &str) -> SourceCredentials {
        self.sources.get(id).cloned().unwrap_or_default()
    }
}

/// Serialisable part of the configuration (what lives in `config.toml`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FileConfig {
    pub server: ServerConfig,
    pub search: SearchConfig,
    pub downloads: DownloadsConfig,
    pub safety: SafetyConfig,
    pub sources: SourcesConfig,
}

/// Runtime configuration with resolved paths.
#[derive(Debug, Clone)]
pub struct Config {
    pub file: FileConfig,
    /// Path to the config file that is read/written.
    pub path: PathBuf,
    /// Directory for persistent state (`state.json`: favorites + library index).
    pub data_dir: PathBuf,
    /// Resolved download directory.
    pub downloads_dir: PathBuf,
}

fn env_nonempty(key: &str) -> Option<String> {
    std::env::var(key).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

fn expand_tilde(raw: &str) -> PathBuf {
    if raw == "~" {
        return dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    }
    if let Some(rest) = raw.strip_prefix("~/") {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest);
        }
    }
    PathBuf::from(raw)
}

fn default_config_dir() -> PathBuf {
    env_nonempty("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(dirs::config_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join(APP_NAME)
}

fn default_data_dir() -> PathBuf {
    env_nonempty("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(dirs::data_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join(APP_NAME)
}

fn default_download_dir() -> PathBuf {
    dirs::download_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Tag-Gallery")
}

impl Config {
    /// Load configuration from `explicit_path` (or `TAG_GALLERY_CONFIG`, or the XDG default),
    /// creating defaults when no file exists. Missing files are not an error.
    pub fn load(explicit_path: Option<&Path>) -> Result<Config> {
        let config_dir = default_config_dir();
        let path = explicit_path
            .map(PathBuf::from)
            .or_else(|| env_nonempty("TAG_GALLERY_CONFIG").map(PathBuf::from))
            .unwrap_or_else(|| config_dir.join("config.toml"));

        let mut file_cfg = if path.exists() {
            let text = std::fs::read_to_string(&path)
                .with_context(|| format!("czytanie konfiguracji {}", path.display()))?;
            toml::from_str::<FileConfig>(&text)
                .with_context(|| format!("parsowanie konfiguracji {}", path.display()))?
        } else {
            FileConfig::default()
        };

        apply_env_overrides(&mut file_cfg);

        let data_dir = env_nonempty("TAG_GALLERY_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(default_data_dir);

        let raw_downloads = env_nonempty("TAG_GALLERY_DOWNLOAD_DIR")
            .map(PathBuf::from)
            .or_else(|| file_cfg.downloads.dir.as_ref().map(|p| expand_tilde(&p.to_string_lossy())))
            .unwrap_or_else(default_download_dir);

        let cfg = Config {
            file: file_cfg,
            path,
            data_dir,
            downloads_dir: raw_downloads,
        };
        Ok(cfg)
    }

    /// Build an isolated configuration for tests (all files inside `root`).
    pub fn for_tests(root: &Path) -> Config {
        Config {
            file: FileConfig::default(),
            path: root.join("config.toml"),
            data_dir: root.join("data"),
            downloads_dir: root.join("downloads"),
        }
    }

    pub fn token(&self) -> Option<&str> {
        self.file.server.token.as_deref().map(str::trim).filter(|t| !t.is_empty())
    }

    pub fn auth_required(&self) -> bool {
        self.token().is_some()
    }

    pub fn source_creds(&self, id: &str) -> SourceCredentials {
        self.file.sources.get(id)
    }

    pub fn source_enabled(&self, id: &str) -> bool {
        self.file.sources.get(id).is_enabled()
    }

    /// Allowed host suffixes for the downloader (provider CDNs + user extras).
    pub fn allowed_download_hosts(&self) -> Vec<String> {
        let mut hosts: Vec<String> = DEFAULT_ALLOWED_HOSTS.iter().map(|s| s.to_string()).collect();
        for h in &self.file.downloads.extra_allowed_hosts {
            let h = h.trim().trim_start_matches('.').to_ascii_lowercase();
            if !h.is_empty() {
                hosts.push(h);
            }
        }
        hosts
    }

    /// Effective per-source limit clamped to the configured maximum.
    pub fn effective_limit(&self, requested: Option<u32>) -> u32 {
        let max = self.file.search.max_limit.clamp(1, 100);
        let def = self.file.search.default_limit.clamp(1, max);
        requested.unwrap_or(def).clamp(1, max)
    }

    /// Persist the current `FileConfig` to `self.path` (atomic write, chmod 0600 on Unix).
    pub fn save(&self) -> Result<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("tworzenie katalogu {}", parent.display()))?;
        }
        let toml_text = toml::to_string_pretty(&self.file).context("serializacja konfiguracji")?;
        let header = "# Tag Gallery – konfiguracja (wygenerowana automatycznie)\n# Ten plik może zawierać klucze API. Nie udostępniaj go publicznie.\n\n";
        let tmp = self.path.with_extension("toml.tmp");
        std::fs::write(&tmp, format!("{header}{toml_text}"))
            .with_context(|| format!("zapis {}", tmp.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
        }
        std::fs::rename(&tmp, &self.path)
            .with_context(|| format!("zapis {}", self.path.display()))?;
        Ok(())
    }

    /// Update feature toggles (inbox watcher / wallpaper rotation), persist.
    pub fn update_feature_toggles(
        &mut self,
        inbox_watch: Option<bool>,
        wallpaper: Option<bool>,
        led_url: Option<String>,
    ) -> Result<()> {
        if let Some(v) = inbox_watch {
            self.file.downloads.inbox_watch = v;
        }
        if let Some(v) = wallpaper {
            self.file.downloads.wallpaper = v;
        }
        if let Some(u) = led_url {
            let u = u.trim().trim_end_matches('/').to_string();
            self.file.downloads.led_url = if u.is_empty() { None } else { Some(u) };
        }
        self.save()
    }

    /// Update credentials/enabled flag for one source, persist and update memory.
    pub fn update_source_credentials(
        &mut self,
        source: &str,
        user_id: Option<&str>,
        api_key: Option<&str>,
        enabled: Option<bool>,
    ) -> Result<()> {
        let entry = self
            .file
            .sources
            .sources
            .entry(source.to_string())
            .or_default();

        let auth_kind = source_auth_kind(source);
        if let Some(uid) = user_id {
            let uid = uid.trim();
            if auth_kind == "login" {
                entry.login = Some(uid.to_string()).filter(|s| !s.is_empty());
            } else {
                entry.user_id = Some(uid.to_string()).filter(|s| !s.is_empty());
            }
        }
        if let Some(key) = api_key {
            let key = key.trim();
            entry.api_key = Some(key.to_string()).filter(|s| !s.is_empty());
        }
        if let Some(en) = enabled {
            entry.enabled = Some(en);
        }
        self.save()
    }
}

/// What kind of credentials a source needs: `"user_id"`, `"login"` or `""` (none).
pub fn source_auth_kind(source: &str) -> &'static str {
    match source {
        "rule34" | "gelbooru" => "user_id",
        "danbooru" | "e621" => "login",
        "reddit" => "client_id",
        _ => "",
    }
}

fn apply_env_overrides(cfg: &mut FileConfig) {
    if let Some(host) = env_nonempty("TAG_GALLERY_HOST") {
        cfg.server.host = host;
    }
    if let Some(port) = env_nonempty("TAG_GALLERY_PORT").and_then(|p| p.parse::<u16>().ok()) {
        cfg.server.port = port;
    }
    if let Some(token) = env_nonempty("TAG_GALLERY_TOKEN") {
        cfg.server.token = Some(token);
    }

    let apply = |cfg: &mut FileConfig, source: &str, uid_key: &str, key_key: &str| {
        let uid = env_nonempty(uid_key);
        let key = env_nonempty(key_key);
        if uid.is_none() && key.is_none() {
            return;
        }
        let entry = cfg.sources.sources.entry(source.to_string()).or_default();
        if let Some(uid) = uid {
            if source_auth_kind(source) == "login" {
                entry.login = Some(uid);
            } else {
                entry.user_id = Some(uid);
            }
        }
        if let Some(key) = key {
            entry.api_key = Some(key);
        }
    };
    apply(cfg, "rule34", "TAG_GALLERY_RULE34_USER_ID", "TAG_GALLERY_RULE34_API_KEY");
    apply(cfg, "gelbooru", "TAG_GALLERY_GELBOORU_USER_ID", "TAG_GALLERY_GELBOORU_API_KEY");
    apply(cfg, "danbooru", "TAG_GALLERY_DANBOORU_LOGIN", "TAG_GALLERY_DANBOORU_API_KEY");
    apply(cfg, "e621", "TAG_GALLERY_E621_LOGIN", "TAG_GALLERY_E621_API_KEY");
    apply(cfg, "reddit", "TAG_GALLERY_REDDIT_CLIENT_ID", "TAG_GALLERY_REDDIT_CLIENT_SECRET");
}

/// Returns true for `localhost`, `::1`, `127.0.0.0/8` and `[::1]`.
pub fn is_loopback_host(host: &str) -> bool {
    let h = host.trim().trim_start_matches('[').trim_end_matches(']');
    if h.eq_ignore_ascii_case("localhost") {
        return true;
    }
    h.parse::<IpAddr>().map(|ip| ip.is_loopback()).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_detection() {
        assert!(is_loopback_host("127.0.0.1"));
        assert!(is_loopback_host("127.0.0.2"));
        assert!(is_loopback_host("localhost"));
        assert!(is_loopback_host("::1"));
        assert!(is_loopback_host("[::1]"));
        assert!(!is_loopback_host("0.0.0.0"));
        assert!(!is_loopback_host("192.168.1.5"));
        assert!(!is_loopback_host("example.com"));
    }

    #[test]
    fn test_config_roundtrip_and_permissions() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = Config::for_tests(dir.path());
        cfg.save().unwrap();
        let text = std::fs::read_to_string(&cfg.path).unwrap();
        assert!(text.contains("[server]"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&cfg.path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let loaded = Config::load(Some(&cfg.path)).unwrap();
        assert_eq!(loaded.file.server.port, DEFAULT_PORT);
    }

    #[test]
    fn credentials_update_persists() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = Config::for_tests(dir.path());
        cfg.update_source_credentials("rule34", Some("123"), Some("secret"), None)
            .unwrap();
        let entry = cfg.source_creds("rule34");
        assert_eq!(entry.user_id.as_deref(), Some("123"));
        assert_eq!(entry.api_key.as_deref(), Some("secret"));
        let loaded = Config::load(Some(&cfg.path)).unwrap();
        assert_eq!(loaded.source_creds("rule34").api_key.as_deref(), Some("secret"));

        cfg.update_source_credentials("danbooru", Some("alice"), Some("k"), Some(false))
            .unwrap();
        let entry = cfg.source_creds("danbooru");
        assert_eq!(entry.login.as_deref(), Some("alice"));
        assert!(!entry.is_enabled());
    }

    #[test]
    fn allowed_hosts_include_extras() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = Config::for_tests(dir.path());
        cfg.file.downloads.extra_allowed_hosts.push("cdn.example.com".into());
        let hosts = cfg.allowed_download_hosts();
        assert!(hosts.contains(&"e621.net".to_string()));
        assert!(hosts.contains(&"cdn.example.com".to_string()));
    }
}
