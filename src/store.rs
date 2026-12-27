//! Persistent local state: favorites and the download library index.
//!
//! Stored as a single JSON file in `config.data_dir/state.json` with atomic
//! writes (temp file + rename). All operations are thread-safe.

use crate::config::Config;
use crate::model::{DownloadedItem, Post};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

/// Version of the on-disk state format written by this build.
pub const STATE_VERSION: u32 = 1;

fn default_version() -> u32 {
    STATE_VERSION
}

/// On-disk JSON shape: `{"version":1,"favorites":[...],"library":[...]}`.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct StateFile {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    favorites: Vec<Post>,
    #[serde(default)]
    library: Vec<DownloadedItem>,
    /// Uids of library items hidden from the default library view (B19).
    #[serde(default)]
    hidden: Vec<String>,
}

impl StateFile {
    fn empty() -> Self {
        StateFile {
            version: STATE_VERSION,
            favorites: Vec::new(),
            library: Vec::new(),
            hidden: Vec::new(),
        }
    }
}

/// Thread-safe handle to the persistent state.
pub struct Store {
    /// Path of `state.json` inside `config.data_dir`.
    path: PathBuf,
    /// Directory containing `state.json` (kept separately so `path.parent()`
    /// edge cases never surprise us).
    dir: PathBuf,
    /// In-memory state; also serialises all writes (lock is held while writing
    /// to disk, so concurrent mutations can never interleave on disk).
    inner: Mutex<StateFile>,
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Store").field("path", &self.path).finish()
    }
}

impl Store {
    /// Load state from `config.data_dir/state.json` (a missing file means empty state).
    ///
    /// A corrupt / unparseable file is never silently discarded: it is renamed to
    /// `state.json.corrupt-<unix_ts>` (best effort), a warning is logged and an
    /// empty state is returned. Other I/O errors are propagated.
    pub fn load(config: &Config) -> Result<Store> {
        let dir = config.data_dir.clone();
        let path = dir.join("state.json");

        let state = match fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<StateFile>(&bytes) {
                Ok(mut parsed) => {
                    if parsed.version > STATE_VERSION {
                        bail!(
                            "stan {} ma nieobsługiwaną wersję {} (ta wersja programu obsługuje wersję {})",
                            path.display(),
                            parsed.version,
                            STATE_VERSION
                        );
                    }
                    parsed.version = STATE_VERSION;
                    parsed
                }
                Err(err) => {
                    // Corrupt state: preserve the original bytes as a backup instead of
                    // overwriting them, then continue with an empty state.
                    match backup_corrupt_file(&path, &dir) {
                        Some(backup) => {
                            tracing::warn!(
                                "plik stanu {} jest uszkodzony ({}); zachowano kopię {} i rozpoczęto z pustym stanem",
                                path.display(),
                                err,
                                backup.display()
                            );
                        }
                        None => {
                            tracing::warn!(
                                "plik stanu {} jest uszkodzony ({}); nie udało się utworzyć kopii zapasowej, rozpoczynanie z pustym stanem",
                                path.display(),
                                err
                            );
                        }
                    }
                    StateFile::empty()
                }
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => StateFile::empty(),
            Err(err) => {
                return Err(err).with_context(|| format!("czytanie stanu {}", path.display()));
            }
        };

        Ok(Store {
            path,
            dir,
            inner: Mutex::new(state),
        })
    }

    /// Convenience wrapper returning `Arc<Store>`.
    pub fn shared(config: &Config) -> Result<Arc<Store>> {
        Ok(Arc::new(Self::load(config)?))
    }

    /// Path of the state file (`<data_dir>/state.json`).
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Lock the in-memory state, recovering from a poisoned mutex (a panic in
    /// another thread must not take the whole gallery down).
    fn lock(&self) -> MutexGuard<'_, StateFile> {
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Persist `state` atomically: serialise to `state.json.tmp` in the same
    /// directory, fsync (best effort), chmod 0600 on Unix, then rename over
    /// `state.json`.
    ///
    /// The caller must hold the state lock so writes are serialised.
    fn persist(&self, state: &StateFile) -> Result<()> {
        fs::create_dir_all(&self.dir)
            .with_context(|| format!("tworzenie katalogu danych {}", self.dir.display()))?;

        let mut json = serde_json::to_vec_pretty(state).context("serializacja stanu")?;
        json.push(b'\n');

        let tmp = self.dir.join("state.json.tmp");
        let mut opts = OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            // Create with owner-only permissions from the very beginning.
            opts.mode(0o600);
        }
        let mut file = opts
            .open(&tmp)
            .with_context(|| format!("zapis {}", tmp.display()))?;
        file.write_all(&json)
            .with_context(|| format!("zapis {}", tmp.display()))?;
        // Best effort durability: data before rename.
        let _ = file.sync_all();
        drop(file);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // Also tighten permissions when the temp file already existed.
            let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
        }
        fs::rename(&tmp, &self.path).with_context(|| {
            format!(
                "przeniesienie {} do {}",
                tmp.display(),
                self.path.display()
            )
        })?;
        // Best effort: fsync the directory entry as well.
        if let Ok(dir) = File::open(&self.dir) {
            let _ = dir.sync_all();
        }
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Favorites
    // -----------------------------------------------------------------------

    /// Favorites, newest added first.
    pub fn favorites(&self) -> Vec<Post> {
        self.lock().favorites.clone()
    }

    /// Look up one favorite by uid.
    pub fn favorite(&self, uid: &str) -> Option<Post> {
        self.lock().favorites.iter().find(|p| p.uid == uid).cloned()
    }

    /// Add or replace a favorite (moves it to the front). Persists atomically.
    pub fn add_favorite(&self, post: Post) -> Result<()> {
        let mut guard = self.lock();
        let mut next = guard.clone();
        next.favorites.retain(|p| p.uid != post.uid);
        next.favorites.insert(0, post);
        self.persist(&next)?;
        *guard = next;
        Ok(())
    }

    /// Remove a favorite. Returns `true` if something was removed.
    pub fn remove_favorite(&self, uid: &str) -> Result<bool> {
        let mut guard = self.lock();
        let before = guard.favorites.len();
        let mut next = guard.clone();
        next.favorites.retain(|p| p.uid != uid);
        if next.favorites.len() == before {
            return Ok(false);
        }
        self.persist(&next)?;
        *guard = next;
        Ok(true)
    }

    // -----------------------------------------------------------------------
    // Library
    // -----------------------------------------------------------------------

    /// Uids hidden in the library view.
    pub fn hidden_uids(&self) -> Vec<String> {
        self.lock().hidden.clone()
    }

    pub fn is_hidden(&self, uid: &str) -> bool {
        self.lock().hidden.iter().any(|u| u == uid)
    }

    /// Hide/unhide a library item. Returns `false` when the uid is unknown.
    pub fn set_hidden(&self, uid: &str, hidden: bool) -> Result<bool> {
        let mut guard = self.lock();
        if !guard.library.iter().any(|i| i.uid == uid) {
            return Ok(false);
        }
        let mut next = guard.clone();
        next.hidden.retain(|u| u != uid);
        if hidden {
            next.hidden.push(uid.to_string());
        }
        self.persist(&next)?;
        *guard = next;
        Ok(true)
    }

    /// Downloaded files, newest first.
    pub fn library(&self) -> Vec<DownloadedItem> {
        self.lock().library.clone()
    }

    /// Look up one library entry by uid.
    pub fn library_item(&self, uid: &str) -> Option<DownloadedItem> {
        self.lock().library.iter().find(|i| i.uid == uid).cloned()
    }

    /// Add or replace a library entry (moves it to the front). Persists atomically.
    pub fn add_library_item(&self, item: DownloadedItem) -> Result<()> {
        let mut guard = self.lock();
        let mut next = guard.clone();
        next.library.retain(|i| i.uid != item.uid);
        next.library.insert(0, item);
        self.persist(&next)?;
        *guard = next;
        Ok(())
    }

    /// Remove a library entry. Returns the removed entry when present.
    pub fn remove_library_item(&self, uid: &str) -> Result<Option<DownloadedItem>> {
        let mut guard = self.lock();
        let Some(pos) = guard.library.iter().position(|i| i.uid == uid) else {
            return Ok(None);
        };
        let mut next = guard.clone();
        let removed = next.library.remove(pos);
        self.persist(&next)?;
        *guard = next;
        Ok(Some(removed))
    }
}

/// Rename a corrupt state file to `state.json.corrupt-<unix_ts>` inside `dir`.
/// Returns the backup path on success. Never overwrites an existing backup.
fn backup_corrupt_file(path: &Path, dir: &Path) -> Option<PathBuf> {
    let ts = chrono::Utc::now().timestamp();
    for n in 0..100u32 {
        let name = if n == 0 {
            format!("state.json.corrupt-{ts}")
        } else {
            format!("state.json.corrupt-{ts}-{n}")
        };
        let candidate = dir.join(name);
        if candidate.exists() {
            continue;
        }
        match fs::rename(path, &candidate) {
            Ok(()) => return Some(candidate),
            Err(_) => return None,
        }
    }
    None
}
