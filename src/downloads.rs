//! Download queue: validates URLs against the CDN allow-list, streams files to
//! the downloads directory with progress/cancel support, and records completed
//! items in the [`Store`].

use crate::config::Config;
use crate::model::{ext_from_url, DownloadedItem, Job, JobStatus, MediaType, Post, Tag};
use crate::store::Store;
use anyhow::Result;
use chrono::{SecondsFormat, Utc};
use futures::StreamExt;
use reqwest::header::CONTENT_TYPE;
use reqwest::redirect::Policy;
use reqwest::Url;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

/// User-Agent sent with every download request.
pub const DOWNLOAD_USER_AGENT: &str = "TagGallery/1.0 (local Linux gallery)";

/// Extensions that may end up in a downloaded filename.
const ALLOWED_EXTS: &[&str] = &[
    "jpg", "jpeg", "png", "gif", "webp", "avif", "bmp", "mp4", "webm", "mov", "mkv", "m4v",
];

/// Extensions that are only valid for `MediaType::Video`.
const VIDEO_EXTS: &[&str] = &["mp4", "webm", "mov", "mkv", "m4v"];

/// Maximum total filename length (including extension).
const MAX_FILENAME_LEN: usize = 120;

/// Maximum number of finished jobs kept in memory.
pub const MAX_FINISHED_JOBS: usize = 100;

/// Maximum number of redirects followed for one download.
const MAX_REDIRECTS: usize = 5;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const TOTAL_TIMEOUT: Duration = Duration::from_secs(15 * 60);

pub(crate) fn now_rfc3339() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn non_empty(s: &str) -> Option<String> {
    if s.trim().is_empty() {
        None
    } else {
        Some(s.to_string())
    }
}

// ---------------------------------------------------------------------------
// URL / filename / extension policy (pure helpers, unit tested below)
// ---------------------------------------------------------------------------

fn normalize_allowed_hosts(raw: &[String]) -> Vec<String> {
    raw.iter()
        .map(|h| {
            h.trim()
                .trim_start_matches('.')
                .trim_end_matches('.')
                .to_ascii_lowercase()
        })
        .filter(|h| !h.is_empty())
        .collect()
}

/// Short, safe URL rendering for error messages (no userinfo, query or fragment).
fn display_url(url: &Url) -> String {
    format!(
        "{}://{}{}",
        url.scheme(),
        url.host_str().unwrap_or("?"),
        url.path()
    )
}

/// Core URL policy. Production (`allow_loopback_http == false`): only `https`
/// URLs on port 443 (or default) whose host is a domain on the allow-list, with
/// no userinfo and no IP literals. In test mode (`allow_loopback_http == true`)
/// plain `http://` URLs on loopback hosts (127.0.0.0/8, ::1, localhost) are
/// additionally permitted so tests can hit a local mock server.
fn url_policy(url: &Url, allowed_hosts: &[String], allow_loopback_http: bool) -> Result<(), String> {
    if !url.username().is_empty() || url.password().is_some() {
        return Err("adres URL nie może zawierać danych logowania (użytkownik/hasło)".to_string());
    }
    let Some(host) = url.host() else {
        return Err("adres URL nie zawiera nazwy hosta".to_string());
    };

    if url.scheme() == "http" && allow_loopback_http {
        let loopback = match host {
            url::Host::Domain(d) => d.eq_ignore_ascii_case("localhost"),
            url::Host::Ipv4(ip) => ip.is_loopback() || ip == Ipv4Addr::LOCALHOST,
            url::Host::Ipv6(ip) => ip.is_loopback() || ip == Ipv6Addr::LOCALHOST,
        };
        if loopback {
            return Ok(());
        }
        return Err(format!(
            "http jest dozwolone tylko dla adresów loopback (host: {host})"
        ));
    }

    if url.scheme() != "https" {
        return Err(format!(
            "dozwolone jest tylko połączenie https (otrzymano schemat: {})",
            url.scheme()
        ));
    }

    // `Url::port` returns None for the default port of the scheme (443 for https).
    if let Some(port) = url.port() {
        if port != 443 {
            return Err(format!(
                "niedozwolony port {port} (dozwolony jest tylko port 443)"
            ));
        }
    }

    let domain = match host {
        url::Host::Domain(d) => d,
        url::Host::Ipv4(ip) => return Err(format!("adresy IP nie są dozwolone ({ip})")),
        url::Host::Ipv6(ip) => return Err(format!("adresy IP nie są dozwolone ([{ip}])")),
    };
    let norm = domain.trim_end_matches('.').to_ascii_lowercase();
    if norm.is_empty() {
        return Err("adres URL nie zawiera nazwy hosta".to_string());
    }
    if norm.parse::<IpAddr>().is_ok() {
        return Err(format!("adresy IP nie są dozwolone ({norm})"));
    }
    let allowed = allowed_hosts
        .iter()
        .any(|a| norm == *a || norm.ends_with(&format!(".{a}")));
    if !allowed {
        return Err(format!(
            "host {norm} nie znajduje się na liście dozwolonych serwerów pobierania"
        ));
    }
    Ok(())
}

/// Map a raw identifier to a safe filename component: ASCII alphanumerics,
/// `_` and `-` are kept; every run of other characters becomes a single `_`.
fn sanitize_component(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_replaced = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            out.push(ch);
            prev_replaced = false;
        } else if !prev_replaced {
            out.push('_');
            prev_replaced = true;
        }
    }
    out
}

/// Resolve the file extension for a download: extension from the URL path,
/// then `post.file_ext`; only an extension that loosely matches the media type
/// is accepted, otherwise fall back to the media type default.
fn resolve_ext(file_url: &Url, post_ext: &str, media_type: MediaType) -> String {
    let from_url = ext_from_url(file_url.path());
    let from_post = post_ext
        .trim()
        .trim_start_matches('.')
        .to_ascii_lowercase();
    for cand in [from_url, from_post] {
        if ALLOWED_EXTS.contains(&cand.as_str()) {
            let is_video_ext = VIDEO_EXTS.contains(&cand.as_str());
            if is_video_ext == matches!(media_type, MediaType::Video) {
                return cand;
            }
        }
    }
    match media_type {
        MediaType::Image => "jpg",
        MediaType::Gif => "gif",
        MediaType::Video => "mp4",
    }
    .to_string()
}

/// Build a plain-basename filename: `{sanitized_source}_{sanitized_id}.{ext}`.
/// Never contains path separators or a leading dot; capped at [`MAX_FILENAME_LEN`]
/// characters (a short SHA-256 suffix is appended when truncation is needed).
fn build_filename(source: &str, id: &str, ext: &str) -> String {
    let s = sanitize_component(source);
    let i = sanitize_component(id);
    let stem = format!("{s}_{i}");
    let full = format!("{stem}.{ext}");
    if full.len() <= MAX_FILENAME_LEN {
        return full;
    }
    let mut hasher = Sha256::new();
    hasher.update(stem.as_bytes());
    let digest = hasher.finalize();
    let suffix = format!("{:02x}{:02x}{:02x}{:02x}", digest[0], digest[1], digest[2], digest[3]);
    // "<truncated stem>_<8 hex>.<ext>"
    let reserved = 1 + suffix.len() + 1 + ext.len();
    let max_stem = MAX_FILENAME_LEN.saturating_sub(reserved).min(stem.len());
    let truncated = &stem[..max_stem];
    format!("{truncated}_{suffix}.{ext}")
}

/// Only plain basenames are allowed for library file operations.
fn is_safe_basename(name: &str) -> bool {
    if name.is_empty() || name == "." || name == ".." || name.starts_with('.') {
        return false;
    }
    if name.contains('/') || name.contains('\\') || name.contains("..") || name.contains('\0') {
        return false;
    }
    let mut comps = Path::new(name).components();
    matches!(
        (comps.next(), comps.next()),
        (Some(Component::Normal(c)), None) if c == std::ffi::OsStr::new(name)
    )
}

/// Accepted `Content-Type` values (essence, lowercase, without parameters).
fn content_type_allowed(essence: &str) -> bool {
    essence.starts_with("image/")
        || essence.starts_with("video/")
        || matches!(essence, "application/octet-stream" | "binary/octet-stream")
}

fn too_large_message(max_file_mb: u64) -> String {
    format!("plik jest za duży (limit {max_file_mb} MB)")
}

/// Render a reqwest error including its source chain.
fn error_text(e: &reqwest::Error) -> String {
    let mut msg = e.to_string();
    let mut src = std::error::Error::source(e);
    while let Some(s) = src {
        let s_str = s.to_string();
        if !msg.contains(&s_str) {
            msg.push_str(": ");
            msg.push_str(&s_str);
        }
        src = s.source();
    }
    msg
}

fn build_client(allowed_hosts: &[String], allow_loopback_http: bool) -> reqwest::Result<reqwest::Client> {
    let redirect_hosts = allowed_hosts.to_vec();
    let policy = Policy::custom(move |attempt| {
        if attempt.previous().len() >= MAX_REDIRECTS {
            return attempt.error(format!("zbyt wiele przekierowań (limit {MAX_REDIRECTS})"));
        }
        let check = url_policy(attempt.url(), &redirect_hosts, allow_loopback_http);
        match check {
            Ok(()) => attempt.follow(),
            Err(reason) => {
                let shown = display_url(attempt.url());
                attempt.error(format!(
                    "przekierowanie na niedozwolony adres {shown}: {reason}"
                ))
            }
        }
    });
    reqwest::Client::builder()
        .user_agent(DOWNLOAD_USER_AGENT)
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(TOTAL_TIMEOUT)
        .redirect(policy)
        // Binary downloads must be stored byte-for-byte as sent by the server.
        .no_gzip()
        .no_brotli()
        .no_deflate()
        .build()
}

fn make_job_id(uid: &str, counter: u64) -> String {
    let now_ms = Utc::now().timestamp_millis();
    let mut hasher = Sha256::new();
    hasher.update(uid.as_bytes());
    hasher.update(b"|");
    hasher.update(now_ms.to_le_bytes());
    hasher.update(counter.to_le_bytes());
    let digest = hasher.finalize();
    let hex = format!("{:02x}{:02x}", digest[0], digest[1]);
    format!("job_{now_ms}_{counter}_{hex}")
}

// ---------------------------------------------------------------------------
// Manager state
// ---------------------------------------------------------------------------

struct JobRecord {
    job: Job,
    /// Original post, kept in memory so failed/canceled jobs can be retried.
    item: Option<Post>,
    /// Creation order (monotonic).
    seq: u64,
    /// Completion order for terminal jobs (monotonic); `None` while active.
    finish_seq: Option<u64>,
    token: CancellationToken,
}

#[derive(Default)]
struct Inner {
    jobs: HashMap<String, JobRecord>,
    next_seq: u64,
    next_finish_seq: u64,
    next_job_num: u64,
}

/// Drop the oldest finished jobs beyond [`MAX_FINISHED_JOBS`].
fn prune_finished(inner: &mut Inner) {
    let mut finished: Vec<(u64, String)> = inner
        .jobs
        .iter()
        .filter(|(_, r)| r.job.status.is_terminal())
        .map(|(id, r)| (r.finish_seq.unwrap_or(r.seq), id.clone()))
        .collect();
    if finished.len() <= MAX_FINISHED_JOBS {
        return;
    }
    finished.sort_by_key(|a| std::cmp::Reverse(a.0));
    for (_, id) in finished.into_iter().skip(MAX_FINISHED_JOBS) {
        inner.jobs.remove(&id);
    }
}

/// Result of the streaming phase.
enum Outcome {
    /// File stored, library updated and job marked `Done`.
    Done,
    /// Failed with a human readable reason (runner marks the job `Failed`
    /// unless it was canceled in the meantime).
    Failed(String),
    /// Cancelled; `.part` file has been removed and the job is `Canceled`.
    Canceled,
}

/// Thread-safe download manager. Cloneable via `Arc`.
pub struct DownloadManager {
    store: Arc<Store>,
    downloads_dir: PathBuf,
    max_file_mb: u64,
    /// `None` when `max_file_mb == 0` (no limit).
    max_bytes: Option<u64>,
    allowed_hosts: Vec<String>,
    /// Test-only: allow `http://` on loopback hosts (see [`DownloadManager::new_for_tests`]).
    allow_loopback_http: bool,
    client: Option<reqwest::Client>,
    client_error: Option<String>,
    semaphore: Arc<Semaphore>,
    inner: Mutex<Inner>,
}

impl std::fmt::Debug for DownloadManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DownloadManager")
            .field("downloads_dir", &self.downloads_dir)
            .field("max_file_mb", &self.max_file_mb)
            .field("allowed_hosts", &self.allowed_hosts)
            .finish()
    }
}

impl DownloadManager {
    /// Create the manager from runtime config (downloads dir, concurrency,
    /// size cap, allowed hosts) and the persistent store.
    pub fn new(config: &Config, store: Arc<Store>) -> Arc<DownloadManager> {
        Self::build(config, store, false)
    }

    /// Test-only constructor: in addition to the production policy this allows
    /// plain `http://` URLs on loopback hosts (`127.0.0.0/8`, `::1`, `localhost`)
    /// so integration tests can stream from a local mock server. Redirect
    /// targets are validated with the exact same relaxed policy. Production code
    /// must always use [`DownloadManager::new`].
    #[doc(hidden)]
    pub fn new_for_tests(config: &Config, store: Arc<Store>) -> Arc<DownloadManager> {
        Self::build(config, store, true)
    }

    fn build(config: &Config, store: Arc<Store>, allow_loopback_http: bool) -> Arc<DownloadManager> {
        let downloads_dir = config.downloads_dir.clone();
        let max_file_mb = config.file.downloads.max_file_mb;
        let max_bytes = if max_file_mb == 0 {
            None
        } else {
            Some(max_file_mb.saturating_mul(1024 * 1024))
        };
        let max_concurrent = config.file.downloads.max_concurrent.clamp(1, 16);
        let allowed_hosts = normalize_allowed_hosts(&config.allowed_download_hosts());

        if let Err(e) = std::fs::create_dir_all(&downloads_dir) {
            tracing::warn!(
                "nie można utworzyć katalogu pobierania {}: {}",
                downloads_dir.display(),
                e
            );
        }

        let (client, client_error) = match build_client(&allowed_hosts, allow_loopback_http) {
            Ok(c) => (Some(c), None),
            Err(e) => {
                let msg = format!("nie można utworzyć klienta HTTP: {}", error_text(&e));
                tracing::error!("{msg}");
                (None, Some(msg))
            }
        };

        Arc::new(DownloadManager {
            store,
            downloads_dir,
            max_file_mb,
            max_bytes,
            allowed_hosts,
            allow_loopback_http,
            client,
            client_error,
            semaphore: Arc::new(Semaphore::new(max_concurrent)),
            inner: Mutex::new(Inner::default()),
        })
    }

    fn lock_jobs(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Synchronously validate that the item can be downloaded (https URL, allowed
    /// CDN host, sane extension/id). `Err` carries a human readable reason.
    pub fn validate_item(&self, item: &Post) -> Result<(), String> {
        if item.uid.trim().is_empty() {
            return Err("pusty identyfikator uid".to_string());
        }
        if item.source.trim().is_empty() {
            return Err("puste pole źródła (source)".to_string());
        }
        if item.id.trim().is_empty() {
            return Err("puste pole identyfikatora posta (id)".to_string());
        }
        let expected_uid = format!("{}:{}", item.source, item.id);
        if item.uid != expected_uid {
            return Err(format!(
                "niezgodny identyfikator uid: oczekiwano \"{expected_uid}\", otrzymano \"{}\"",
                item.uid
            ));
        }

        // Identifiers are mapped to a safe filename charset; they must still
        // contain at least one ASCII alphanumeric character and not be empty.
        let src = sanitize_component(&item.source);
        let id = sanitize_component(&item.id);
        if src.is_empty() || !src.chars().any(|c| c.is_ascii_alphanumeric()) {
            return Err(
                "identyfikator źródła nie zawiera żadnych dozwolonych znaków (A-Z, a-z, 0-9, _, -)"
                    .to_string(),
            );
        }
        if id.is_empty() || !id.chars().any(|c| c.is_ascii_alphanumeric()) {
            return Err(
                "identyfikator posta nie zawiera żadnych dozwolonych znaków (A-Z, a-z, 0-9, _, -)"
                    .to_string(),
            );
        }

        // Pornhub posts carry no direct file URL at search time (lazy
        // resolution); the downloader resolves it from the watch page.
        if item.file_url.trim().is_empty() {
            if item.source == "pornhub" && !item.post_url.trim().is_empty() {
                return Ok(());
            }
            return Err("pusty adres URL pliku".to_string());
        }
        let url = Url::parse(item.file_url.trim())
            .map_err(|e| format!("nieprawidłowy adres URL pliku: {e}"))?;
        url_policy(&url, &self.allowed_hosts, self.allow_loopback_http)?;
        Ok(())
    }

    /// Enqueue a single item. Returns the job immediately.
    ///
    /// * invalid item → `Err(reason)`
    /// * item already in library → `Ok(job)` with `status == Done` and `filename`
    /// * active job for the same uid exists → returns that job (no duplicate)
    /// * otherwise a new `Queued`/`Running` job
    pub fn enqueue(self: &Arc<Self>, item: Post) -> Result<Job, String> {
        self.validate_item(&item)?;

        enum Plan {
            Existing(Job),
            New { job: Job, token: CancellationToken },
        }

        let plan = {
            let mut inner = self.lock_jobs();

            // 1. Already active (queued/running) for this uid → share it.
            if let Some(rec) = inner
                .jobs
                .values()
                .find(|r| r.job.uid == item.uid && !r.job.status.is_terminal())
            {
                Plan::Existing(rec.job.clone())
            } else if let Some(lib) = self.store.library_item(&item.uid) {
                // 2. Already downloaded → synthetic Done job, no network access.
                let now = now_rfc3339();
                inner.next_seq += 1;
                let seq = inner.next_seq;
                inner.next_job_num += 1;
                let id = make_job_id(&item.uid, inner.next_job_num);
                inner.next_finish_seq += 1;
                let fseq = inner.next_finish_seq;
                let job = Job {
                    id: id.clone(),
                    uid: item.uid.clone(),
                    source: item.source.clone(),
                    status: JobStatus::Done,
                    bytes: lib.bytes,
                    total_bytes: Some(lib.bytes),
                    estimated_bytes: Some(lib.bytes),
                    filename: Some(lib.filename.clone()),
                    error: None,
                    created_at: now.clone(),
                    finished_at: Some(now),
                    preview_url: non_empty(&item.preview_url).or_else(|| lib.preview_url.clone()),
                    media_type: Some(item.media_type),
                };
                inner.jobs.insert(
                    id,
                    JobRecord {
                        job: job.clone(),
                        item: None,
                        seq,
                        finish_seq: Some(fseq),
                        token: CancellationToken::new(),
                    },
                );
                prune_finished(&mut inner);
                Plan::Existing(job)
            } else {
                // 3. Brand new job.
                let now = now_rfc3339();
                inner.next_seq += 1;
                let seq = inner.next_seq;
                inner.next_job_num += 1;
                let id = make_job_id(&item.uid, inner.next_job_num);
                let token = CancellationToken::new();
                let job = Job {
                    id: id.clone(),
                    uid: item.uid.clone(),
                    source: item.source.clone(),
                    status: JobStatus::Queued,
                    bytes: 0,
                    total_bytes: None,
                    estimated_bytes: item.file_size,
                    filename: None,
                    error: None,
                    created_at: now,
                    finished_at: None,
                    preview_url: non_empty(&item.preview_url),
                    media_type: Some(item.media_type),
                };
                inner.jobs.insert(
                    id,
                    JobRecord {
                        job: job.clone(),
                        item: Some(item.clone()),
                        seq,
                        finish_seq: None,
                        token: token.clone(),
                    },
                );
                Plan::New { job, token }
            }
        };

        match plan {
            Plan::Existing(job) => Ok(job),
            Plan::New { job, token } => {
                let job_id = job.id.clone();
                match tokio::runtime::Handle::try_current() {
                    Ok(handle) => {
                        let this = Arc::clone(self);
                        handle.spawn(async move {
                            this.run_job(item, job_id, token).await;
                        });
                    }
                    Err(_) => {
                        // No async runtime available (should not happen in the server):
                        // fail the job synchronously rather than panicking.
                        self.finish_failed(
                            &job.id,
                            "brak aktywnego środowiska uruchomieniowego Tokio",
                        );
                        return self
                            .job(&job.id)
                            .ok_or_else(|| "nie udało się zarejestrować zadania".to_string());
                    }
                }
                Ok(job)
            }
        }
    }

    /// Retry a failed/canceled job by re-enqueuing its original post.
    /// Returns the new job (which may be a fresh queued job, or a synthetic
    /// Done job when the file has since landed in the library).
    pub fn retry_failed(self: &Arc<Self>, job_id: &str) -> Result<Job, String> {
        let item = {
            let inner = self.lock_jobs();
            let rec = inner
                .jobs
                .get(job_id)
                .ok_or_else(|| "Nie znaleziono zadania".to_string())?;
            if !matches!(rec.job.status, JobStatus::Failed | JobStatus::Canceled) {
                return Err("Można ponawiać tylko zadania nieudane lub anulowane".to_string());
            }
            rec.item
                .clone()
                .ok_or_else(|| "Brak danych źródłowych tego zadania".to_string())?
        };
        self.enqueue(item)
    }

    /// Enqueue a batch. Never fails as a whole: invalid items become `Failed` jobs.
    pub fn enqueue_batch(self: &Arc<Self>, items: Vec<Post>) -> Vec<Job> {
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            match self.enqueue(item.clone()) {
                Ok(job) => out.push(job),
                Err(reason) => out.push(self.register_failed_job(&item, &reason)),
            }
        }
        out
    }

    /// Register a terminal `Failed` job for an item rejected by validation.
    fn register_failed_job(&self, item: &Post, reason: &str) -> Job {
        let now = now_rfc3339();
        let mut inner = self.lock_jobs();
        inner.next_seq += 1;
        let seq = inner.next_seq;
        inner.next_job_num += 1;
        let id = make_job_id(&item.uid, inner.next_job_num);
        inner.next_finish_seq += 1;
        let fseq = inner.next_finish_seq;
        let job = Job {
            id: id.clone(),
            uid: item.uid.clone(),
            source: item.source.clone(),
            status: JobStatus::Failed,
            bytes: 0,
            total_bytes: None,
            estimated_bytes: item.file_size,
            filename: None,
            error: Some(reason.to_string()),
            created_at: now.clone(),
            finished_at: Some(now),
            preview_url: non_empty(&item.preview_url),
            media_type: Some(item.media_type),
        };
        inner.jobs.insert(
            id,
            JobRecord {
                job: job.clone(),
                item: Some(item.clone()),
                seq,
                finish_seq: Some(fseq),
                token: CancellationToken::new(),
            },
        );
        prune_finished(&mut inner);
        job
    }

    /// All jobs: active (queued/running) first, then finished newest-first (≤100).
    pub fn jobs(&self) -> Vec<Job> {
        let inner = self.lock_jobs();
        let mut active: Vec<&JobRecord> = inner
            .jobs
            .values()
            .filter(|r| !r.job.status.is_terminal())
            .collect();
        active.sort_by_key(|a| std::cmp::Reverse(a.seq));
        let mut finished: Vec<&JobRecord> = inner
            .jobs
            .values()
            .filter(|r| r.job.status.is_terminal())
            .collect();
        finished.sort_by(|a, b| {
            b.finish_seq
                .unwrap_or(0)
                .cmp(&a.finish_seq.unwrap_or(0))
                .then_with(|| b.seq.cmp(&a.seq))
        });
        active
            .into_iter()
            .chain(finished)
            .map(|r| r.job.clone())
            .collect()
    }

    /// Look up a job by id.
    pub fn job(&self, id: &str) -> Option<Job> {
        self.lock_jobs().jobs.get(id).map(|r| r.job.clone())
    }

    /// Request cancellation. Returns the updated job, or `None` for unknown id.
    pub fn cancel(&self, id: &str) -> Option<Job> {
        let mut inner = self.lock_jobs();
        let status = inner.jobs.get(id)?.job.status;
        if status.is_terminal() {
            return inner.jobs.get(id).map(|r| r.job.clone());
        }
        let now = now_rfc3339();
        inner.next_finish_seq += 1;
        let fseq = inner.next_finish_seq;
        let (job, token) = {
            let rec = inner.jobs.get_mut(id)?;
            rec.job.status = JobStatus::Canceled;
            rec.job.finished_at = Some(now);
            if rec.finish_seq.is_none() {
                rec.finish_seq = Some(fseq);
            }
            (rec.job.clone(), rec.token.clone())
        };
        prune_finished(&mut inner);
        drop(inner);
        token.cancel();
        Some(job)
    }

    /// Remove a library entry and delete its file (cancel active job first).
    /// Returns `Ok(false)` when the uid is not in the library.
    pub fn delete_library_item(&self, uid: &str) -> Result<bool> {
        // 1. Cancel any active job for this uid.
        self.cancel_active_for_uid(uid);

        // 2. Remove the index entry (atomic persist).
        let removed = self.store.remove_library_item(uid)?;

        // 3. Delete the file only when the stored filename is a safe basename.
        if let Some(item) = &removed {
            self.remove_library_file(&item.filename);
        }

        // 4. Drop terminal Done/Canceled jobs for this uid (Failed kept as history).
        {
            let mut inner = self.lock_jobs();
            inner.jobs.retain(|_, r| {
                !(r.job.uid == uid
                    && matches!(r.job.status, JobStatus::Done | JobStatus::Canceled))
            });
        }

        Ok(removed.is_some())
    }

    fn cancel_active_for_uid(&self, uid: &str) {
        let tokens: Vec<CancellationToken> = {
            let mut inner = self.lock_jobs();
            let ids: Vec<String> = inner
                .jobs
                .iter()
                .filter(|(_, r)| r.job.uid == uid && !r.job.status.is_terminal())
                .map(|(id, _)| id.clone())
                .collect();
            if ids.is_empty() {
                return;
            }
            let now = now_rfc3339();
            let mut tokens = Vec::with_capacity(ids.len());
            for id in ids {
                inner.next_finish_seq += 1;
                let fseq = inner.next_finish_seq;
                if let Some(rec) = inner.jobs.get_mut(&id) {
                    rec.job.status = JobStatus::Canceled;
                    rec.job.finished_at = Some(now.clone());
                    if rec.finish_seq.is_none() {
                        rec.finish_seq = Some(fseq);
                    }
                    tokens.push(rec.token.clone());
                }
            }
            prune_finished(&mut inner);
            tokens
        };
        for token in tokens {
            token.cancel();
        }
    }

    fn remove_library_file(&self, filename: &str) {
        if !is_safe_basename(filename) {
            tracing::warn!(
                "odmowa usunięcia pliku biblioteki o niebezpiecznej nazwie: {:?}",
                filename
            );
            return;
        }
        let path = self.downloads_dir.join(filename);
        match std::fs::symlink_metadata(&path) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    tracing::warn!(
                        "odmowa usunięcia dowiązania symbolicznego {}",
                        path.display()
                    );
                    return;
                }
                if !meta.file_type().is_file() {
                    tracing::warn!(
                        "odmowa usunięcia elementu, który nie jest zwykłym plikiem: {}",
                        path.display()
                    );
                    return;
                }
                match std::fs::remove_file(&path) {
                    Ok(()) => {
                        tracing::info!("usunięto plik biblioteki {}", path.display());
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => {
                        tracing::warn!("nie udało się usunąć pliku {}: {}", path.display(), e);
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                tracing::warn!(
                    "nie można odczytać metadanych pliku {}: {}",
                    path.display(),
                    e
                );
            }
        }
    }

    // -----------------------------------------------------------------------
    // Background task
    // -----------------------------------------------------------------------

    async fn run_job(self: Arc<Self>, item: Post, job_id: String, token: CancellationToken) {
        // Wait for a concurrency slot (or cancellation while still queued).
        let permit = tokio::select! {
            biased;
            _ = token.cancelled() => return,
            permit = self.semaphore.clone().acquire_owned() => match permit {
                Ok(p) => p,
                Err(_) => {
                    self.finish_failed(&job_id, "kolejka pobierania została zamknięta");
                    return;
                }
            },
        };

        // Queued → Running (unless canceled while waiting).
        {
            let mut inner = self.lock_jobs();
            match inner.jobs.get_mut(&job_id) {
                Some(rec) if rec.job.status == JobStatus::Queued => {
                    rec.job.status = JobStatus::Running;
                }
                _ => {
                    drop(inner);
                    drop(permit);
                    return;
                }
            }
        }

        let outcome = self.download_to_file(&job_id, &item, &token).await;
        drop(permit);

        match outcome {
            Outcome::Done => {}
            Outcome::Failed(msg) => {
                tracing::warn!("pobieranie {} nie powiodło się: {}", item.uid, msg);
                self.finish_failed(&job_id, &msg);
            }
            Outcome::Canceled => {
                self.finish_canceled_if_active(&job_id);
            }
        }
    }

    /// Mark an active job as failed unless it already reached a terminal state
    /// (e.g. it was canceled concurrently).
    fn finish_failed(&self, job_id: &str, msg: &str) {
        let mut inner = self.lock_jobs();
        let active = inner
            .jobs
            .get(job_id)
            .map(|r| !r.job.status.is_terminal())
            .unwrap_or(false);
        if !active {
            return;
        }
        inner.next_finish_seq += 1;
        let fseq = inner.next_finish_seq;
        if let Some(rec) = inner.jobs.get_mut(job_id) {
            rec.job.status = JobStatus::Failed;
            rec.job.error = Some(msg.to_string());
            rec.job.finished_at = Some(now_rfc3339());
            rec.finish_seq = Some(fseq);
        }
        prune_finished(&mut inner);
    }

    fn finish_canceled_if_active(&self, job_id: &str) {
        let mut inner = self.lock_jobs();
        let active = inner
            .jobs
            .get(job_id)
            .map(|r| !r.job.status.is_terminal())
            .unwrap_or(false);
        if !active {
            return;
        }
        inner.next_finish_seq += 1;
        let fseq = inner.next_finish_seq;
        if let Some(rec) = inner.jobs.get_mut(job_id) {
            rec.job.status = JobStatus::Canceled;
            rec.job.finished_at = Some(now_rfc3339());
            rec.finish_seq = Some(fseq);
        }
        prune_finished(&mut inner);
    }

    /// Update streaming progress; returns `false` when the job is no longer running.
    fn update_progress(&self, job_id: &str, bytes: u64) -> bool {
        let mut inner = self.lock_jobs();
        match inner.jobs.get_mut(job_id) {
            Some(rec) if rec.job.status == JobStatus::Running => {
                rec.job.bytes = bytes;
                true
            }
            _ => false,
        }
    }

    /// Publish the expected total size (from `Content-Length`); returns `false`
    /// when the job is no longer running.
    fn set_total_bytes(&self, job_id: &str, total: u64) -> bool {
        let mut inner = self.lock_jobs();
        match inner.jobs.get_mut(job_id) {
            Some(rec) if rec.job.status == JobStatus::Running => {
                rec.job.total_bytes = Some(total);
                true
            }
            _ => false,
        }
    }

    async fn download_to_file(&self, job_id: &str, item: &Post, token: &CancellationToken) -> Outcome {
        let Some(client) = self.client.as_ref() else {
            return Outcome::Failed(
                self.client_error
                    .clone()
                    .unwrap_or_else(|| "klient HTTP jest niedostępny".to_string()),
            );
        };

        // Pornhub: resolve the direct file URL lazily from the watch page.
        let mut resolved_item;
        let item = if item.file_url.trim().is_empty() && item.source == "pornhub" {
            match crate::providers::pornhub::resolve_file_url(client, &item.post_url).await {
                Some(u) => {
                    resolved_item = item.clone();
                    resolved_item.file_url = u;
                    &resolved_item
                }
                None => {
                    return Outcome::Failed(
                        "Pornhub: nie udało się rozwiązać bezpośredniego pliku ze strony filmu"
                            .to_string(),
                    );
                }
            }
        } else {
            item
        };

        // Defensive re-validation of the URL with the same policy used at enqueue.
        let url = match Url::parse(item.file_url.trim()) {
            Ok(u) => u,
            Err(e) => return Outcome::Failed(format!("nieprawidłowy adres URL pliku: {e}")),
        };
        if let Err(reason) = url_policy(&url, &self.allowed_hosts, self.allow_loopback_http) {
            return Outcome::Failed(reason);
        }

        let ext = resolve_ext(&url, &item.file_ext, item.media_type);
        let filename = build_filename(&item.source, &item.id, &ext);

        // Send request (cancellable while connecting / waiting for headers).
        let request = client.get(url);
        let resp = tokio::select! {
            biased;
            _ = token.cancelled() => return Outcome::Canceled,
            r = request.send() => match r {
                Ok(r) => r,
                Err(e) => return Outcome::Failed(format!("błąd połączenia: {}", error_text(&e))),
            },
        };

        // HTTP status.
        let status = resp.status();
        if !status.is_success() {
            return Outcome::Failed(format!(
                "serwer zwrócił HTTP {} ({})",
                status.as_u16(),
                status.canonical_reason().unwrap_or("nieznany błąd")
            ));
        }

        // Content-Type: only image/*, video/*, octet-stream or no header at all.
        if let Some(ct) = resp.headers().get(CONTENT_TYPE) {
            let raw = String::from_utf8_lossy(ct.as_bytes());
            let essence = raw
                .split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            if !essence.is_empty() && !content_type_allowed(&essence) {
                return Outcome::Failed(format!("nieobsługiwany typ zawartości: {essence}"));
            }
        }

        // Content-Length pre-check.
        let content_length = resp.content_length();
        if let (Some(len), Some(max)) = (content_length, self.max_bytes) {
            if len > max {
                return Outcome::Failed(too_large_message(self.max_file_mb));
            }
        }
        if let Some(len) = content_length {
            if !self.set_total_bytes(job_id, len) {
                return Outcome::Canceled;
            }
        }
        if token.is_cancelled() {
            return Outcome::Canceled;
        }

        // Prepare files: downloads_dir/<filename>.part → downloads_dir/<filename>.
        if let Err(e) = tokio::fs::create_dir_all(&self.downloads_dir).await {
            return Outcome::Failed(format!("nie można utworzyć katalogu pobierania: {e}"));
        }
        let final_path = self.downloads_dir.join(&filename);
        let part_path = self.downloads_dir.join(format!("{filename}.part"));
        let file = match tokio::fs::File::create(&part_path).await {
            Ok(f) => f,
            Err(e) => {
                return Outcome::Failed(format!("nie można utworzyć pliku tymczasowego: {e}"));
            }
        };
        let mut writer = tokio::io::BufWriter::with_capacity(64 * 1024, file);

        // Stream body to disk, enforcing the size cap and cancellation.
        let mut stream = Box::pin(resp.bytes_stream());
        let mut written: u64 = 0;
        loop {
            let next = tokio::select! {
                biased;
                _ = token.cancelled() => {
                    drop(writer);
                    let _ = tokio::fs::remove_file(&part_path).await;
                    return Outcome::Canceled;
                }
                next = stream.next() => next,
            };
            let Some(chunk_res) = next else { break };
            let chunk = match chunk_res {
                Ok(c) => c,
                Err(e) => {
                    drop(writer);
                    let _ = tokio::fs::remove_file(&part_path).await;
                    return Outcome::Failed(format!("błąd transmisji: {}", error_text(&e)));
                }
            };
            if chunk.is_empty() {
                continue;
            }
            written = written.saturating_add(chunk.len() as u64);
            if let Some(max) = self.max_bytes {
                if written > max {
                    drop(writer);
                    let _ = tokio::fs::remove_file(&part_path).await;
                    return Outcome::Failed(too_large_message(self.max_file_mb));
                }
            }
            if let Err(e) = writer.write_all(&chunk).await {
                drop(writer);
                let _ = tokio::fs::remove_file(&part_path).await;
                return Outcome::Failed(format!("błąd zapisu pliku: {e}"));
            }
            if !self.update_progress(job_id, written) {
                // Job canceled (or removed) while streaming.
                drop(writer);
                let _ = tokio::fs::remove_file(&part_path).await;
                return Outcome::Canceled;
            }
        }

        // Flush + best-effort fsync before the atomic rename.
        if let Err(e) = writer.flush().await {
            drop(writer);
            let _ = tokio::fs::remove_file(&part_path).await;
            return Outcome::Failed(format!("błąd zapisu pliku: {e}"));
        }
        let file = writer.into_inner();
        let _ = file.sync_all().await;
        drop(file);

        let downloaded_at = now_rfc3339();
        let mut item_tags = item.tags.clone();
        let session_tag = format!("session_{}", &downloaded_at[..downloaded_at.len().min(10)]);
        if !item_tags.iter().any(|t| t.name == session_tag) {
            item_tags.push(Tag {
                name: session_tag,
                kind: crate::model::TagKind::Meta,
            });
        }
        let library_item = DownloadedItem {
            uid: item.uid.clone(),
            source: item.source.clone(),
            source_label: item.source_label.clone(),
            post_id: item.id.clone(),
            filename: filename.clone(),
            bytes: written,
            media_type: item.media_type,
            file_ext: ext.clone(),
            width: item.width,
            height: item.height,
            duration_ms: item.duration_ms,
            post_url: item.post_url.clone(),
            file_url: item.file_url.clone(),
            preview_url: non_empty(&item.preview_url),
            downloaded_at,
            rating: item.rating,
            tags: item_tags,
            md5: item.md5.clone(),
        };

        // Commit atomically with respect to cancel(): the jobs lock is held while
        // checking the status, renaming the file and persisting the library entry.
        // (Both blocks below are synchronous; the guard never lives across an await.)
        let proceed = {
            let mut inner = self.lock_jobs();
            let current = inner.jobs.get(job_id).map(|r| r.job.status);
            let running = current == Some(JobStatus::Running) && !token.is_cancelled();
            if !running && current == Some(JobStatus::Running) {
                // Token cancelled but status not yet updated (defensive).
                inner.next_finish_seq += 1;
                let fseq = inner.next_finish_seq;
                if let Some(rec) = inner.jobs.get_mut(job_id) {
                    rec.job.status = JobStatus::Canceled;
                    rec.job.finished_at = Some(now_rfc3339());
                    rec.finish_seq = Some(fseq);
                }
                prune_finished(&mut inner);
            }
            running
        };
        if !proceed {
            let _ = tokio::fs::remove_file(&part_path).await;
            return Outcome::Canceled;
        }

        // `Err("")` is the internal marker for "canceled before commit".
        let commit: std::result::Result<(), String> = {
            let mut inner = self.lock_jobs();
            let still_running = inner.jobs.get(job_id).map(|r| r.job.status)
                == Some(JobStatus::Running)
                && !token.is_cancelled();
            if !still_running {
                Err(String::new())
            } else if let Err(e) = std::fs::rename(&part_path, &final_path) {
                Err(format!(
                    "nie można zapisać pliku {}: {e}",
                    final_path.display()
                ))
            } else if let Err(e) = self.store.add_library_item(library_item) {
                let _ = std::fs::remove_file(&final_path);
                Err(format!("nie udało się zapisać biblioteki: {e:#}"))
            } else {
                inner.next_finish_seq += 1;
                let fseq = inner.next_finish_seq;
                if let Some(rec) = inner.jobs.get_mut(job_id) {
                    rec.job.status = JobStatus::Done;
                    rec.job.bytes = written;
                    rec.job.total_bytes = Some(written);
                    rec.job.filename = Some(filename.clone());
                    rec.job.error = None;
                    rec.job.finished_at = Some(now_rfc3339());
                    rec.finish_seq = Some(fseq);
                }
                prune_finished(&mut inner);
                Ok(())
            }
        };

        match commit {
            Ok(()) => {
                tracing::info!(
                    "pobrano {} → {} ({} bajtów)",
                    item.uid,
                    filename,
                    written
                );
                Outcome::Done
            }
            Err(msg) if msg.is_empty() => {
                self.finish_canceled_if_active(job_id);
                let _ = tokio::fs::remove_file(&part_path).await;
                Outcome::Canceled
            }
            Err(msg) => {
                let _ = tokio::fs::remove_file(&part_path).await;
                Outcome::Failed(msg)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hosts(list: &[&str]) -> Vec<String> {
        normalize_allowed_hosts(&list.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    fn parse(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn production_policy_accepts_allowed_https_hosts_and_subdomains() {
        let allowed = hosts(&["e621.net", "cdn.example.com"]);
        for ok in [
            "https://e621.net/data/a.jpg",
            "https://static1.e621.net/data/a.jpg",
            "https://STATIC1.E621.NET/data/a.jpg",
            "https://static1.e621.net./data/a.jpg",
            "https://img.cdn.example.com/x.webp",
            "https://e621.net:443/x.jpg",
        ] {
            assert!(
                url_policy(&parse(ok), &allowed, false).is_ok(),
                "expected allowed: {ok}"
            );
        }
    }

    #[test]
    fn production_policy_rejects_unsafe_urls() {
        let allowed = hosts(&["e621.net", "127.0.0.1"]);
        for (bad, needle) in [
            ("http://static1.e621.net/x.jpg", "https"),
            ("ftp://e621.net/x.jpg", "https"),
            ("https://127.0.0.1/x.jpg", "IP"),
            ("https://[::1]/x.jpg", "IP"),
            ("https://user:pass@e621.net/x.jpg", "logowania"),
            ("https://user@e621.net/x.jpg", "logowania"),
            ("https://evil.com/x.jpg", "dozwol"),
            ("https://not-e621.net/x.jpg", "dozwol"),
            ("https://e621.net.evil.com/x.jpg", "dozwol"),
            ("https://e621.net:8443/x.jpg", "port"),
            // WHATWG URL parsing treats "https:///x.jpg" as host "x.jpg".
            ("https:///x.jpg", "dozwol"),
        ] {
            let err = url_policy(&parse(bad), &allowed, false).unwrap_err();
            assert!(
                err.to_lowercase().contains(&needle.to_lowercase()),
                "unexpected error for {bad}: {err}"
            );
        }
    }

    #[test]
    fn test_policy_allows_only_loopback_http() {
        let allowed = hosts(&["e621.net"]);
        for ok in [
            "http://127.0.0.1:4567/ok.jpg",
            "http://localhost:8080/ok.jpg",
            "http://[::1]:9000/ok.jpg",
            "https://static1.e621.net/a.jpg",
        ] {
            assert!(
                url_policy(&parse(ok), &allowed, true).is_ok(),
                "expected test-allowed: {ok}"
            );
        }
        for bad in [
            "http://example.com/x.jpg",
            "http://127.0.0.1.evil.com/x.jpg",
            "http://localhost.evil.com/x.jpg",
            "http://user@127.0.0.1:4567/x.jpg",
            "https://127.0.0.1/x.jpg",
            "http://10.0.0.1/x.jpg",
            "http://[::ffff:127.0.0.1]:80/x.jpg",
        ] {
            assert!(
                url_policy(&parse(bad), &allowed, true).is_err(),
                "expected test-rejected: {bad}"
            );
        }
    }

    #[test]
    fn filename_sanitization_is_safe() {
        assert_eq!(sanitize_component("e621"), "e621");
        assert_eq!(sanitize_component("abc/def"), "abc_def");
        assert_eq!(sanitize_component("../../etc/passwd"), "_etc_passwd");
        assert_eq!(sanitize_component("a b\tc"), "a_b_c");
        assert_eq!(sanitize_component("123-456_x"), "123-456_x");
        assert_eq!(sanitize_component("@@@"), "_");
        assert_eq!(sanitize_component(""), "");

        let f = build_filename("e621", "6959376", "jpg");
        assert_eq!(f, "e621_6959376.jpg");

        // Traversal attempts never escape the downloads directory.
        let f = build_filename("../../", "../etc/passwd", "png");
        assert!(!f.contains('/') && !f.contains('\\') && !f.contains(".."));
        assert!(!f.starts_with('.'));
        assert!(is_safe_basename(&f));
        assert_eq!(f, "___etc_passwd.png");
        assert!(f
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.'));
    }

    #[test]
    fn filename_length_is_capped_with_hash_suffix() {
        let long_source = "a".repeat(200);
        let long_id = "b".repeat(200);
        let f = build_filename(&long_source, &long_id, "webp");
        assert!(f.len() <= MAX_FILENAME_LEN);
        assert!(f.ends_with(".webp"));
        assert!(is_safe_basename(&f));
        // Deterministic: same input → same hash suffix; different input → different suffix.
        assert_eq!(f, build_filename(&long_source, &long_id, "webp"));
        let mut other_id = "b".repeat(200);
        other_id.push('c');
        let other = build_filename(&long_source, &other_id, "webp");
        assert_ne!(f, other);
        assert!(other.len() <= MAX_FILENAME_LEN);
    }

    #[test]
    fn extension_resolution_follows_media_type() {
        // URL extension wins when it matches the media type.
        assert_eq!(
            resolve_ext(&parse("https://e621.net/data/abc.PNG?x=1"), "jpg", MediaType::Image),
            "png"
        );
        // Unsupported URL extension → fall back to post extension.
        assert_eq!(
            resolve_ext(&parse("https://e621.net/data/abc.bin"), "webp", MediaType::Image),
            "webp"
        );
        // Video extension on an Image post is ignored → fallback jpg.
        assert_eq!(
            resolve_ext(&parse("https://e621.net/data/abc.mp4"), "", MediaType::Image),
            "jpg"
        );
        // Image extension on a Video post is ignored → fallback mp4.
        assert_eq!(
            resolve_ext(&parse("https://e621.net/data/abc.jpg"), "jpeg", MediaType::Video),
            "mp4"
        );
        // Video post keeps video extension.
        assert_eq!(
            resolve_ext(&parse("https://e621.net/data/abc.WEBM"), "", MediaType::Video),
            "webm"
        );
        // GIF post.
        assert_eq!(
            resolve_ext(&parse("https://e621.net/data/abc.gif"), "", MediaType::Gif),
            "gif"
        );
        // No usable extension at all → defaults by media type.
        assert_eq!(
            resolve_ext(&parse("https://e621.net/data/abc"), "exe", MediaType::Image),
            "jpg"
        );
        assert_eq!(
            resolve_ext(&parse("https://e621.net/data/abc"), "exe", MediaType::Gif),
            "gif"
        );
        assert_eq!(
            resolve_ext(&parse("https://e621.net/data/abc"), "", MediaType::Video),
            "mp4"
        );
        // Traversal-looking extension is rejected.
        assert_eq!(
            resolve_ext(&parse("https://e621.net/data/abc"), "../sh", MediaType::Image),
            "jpg"
        );
    }

    #[test]
    fn basename_safety_and_content_types() {
        for ok in ["e621_1.jpg", "a.webp", "x-y_z.mp4"] {
            assert!(is_safe_basename(ok), "{ok}");
        }
        for bad in [
            "",
            ".",
            "..",
            "../x.jpg",
            "a/b.jpg",
            "a\\b.jpg",
            "a..b.jpg",
            "/etc/passwd",
            ".hidden",
            "x\0.jpg",
        ] {
            assert!(!is_safe_basename(bad), "{bad:?}");
        }

        for ok in [
            "image/jpeg",
            "image/png",
            "image/webp",
            "video/mp4",
            "application/octet-stream",
            "binary/octet-stream",
        ] {
            assert!(content_type_allowed(ok), "{ok}");
        }
        for bad in [
            "text/html",
            "text/plain",
            "application/json",
            "application/xml",
            "application/xhtml+xml",
            "application/pdf",
        ] {
            assert!(!content_type_allowed(bad), "{bad}");
        }
    }
}
