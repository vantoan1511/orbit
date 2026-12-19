//! Hybrid in-memory + file-backed cache for user data.
//!
//! Invariants:
//! - Memory is the source of truth for reads; disk is a best-effort persistence layer.
//! - Disk files are written atomically (temp file + rename), so readers never see partial data.
//! - Any unreadable, stale or version-mismatched disk entry is discarded and treated as a miss.

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// Version of the on-disk envelope layout. Bump when `DiskEnvelope` changes.
pub const CACHE_FORMAT_VERSION: u32 = 1;

const DEFAULT_TTL: Duration = Duration::from_secs(300);
const ENTRY_EXTENSION: &str = "json";

/// Identifies one cached value, scoped by cluster and namespace.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CacheKey {
    pub cluster: String,
    pub namespace: String,
    pub key: String,
}

impl CacheKey {
    pub fn new(
        cluster: impl Into<String>,
        namespace: impl Into<String>,
        key: impl Into<String>,
    ) -> Self {
        Self {
            cluster: cluster.into(),
            namespace: namespace.into(),
            key: key.into(),
        }
    }
}

#[derive(Debug)]
pub enum CacheError {
    Io(std::io::Error),
    Serialize(serde_json::Error),
}

impl fmt::Display for CacheError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "cache I/O error: {err}"),
            Self::Serialize(err) => write!(f, "cache serialization error: {err}"),
        }
    }
}

impl std::error::Error for CacheError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::Serialize(err) => Some(err),
        }
    }
}

impl From<std::io::Error> for CacheError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<serde_json::Error> for CacheError {
    fn from(err: serde_json::Error) -> Self {
        Self::Serialize(err)
    }
}

#[derive(Debug, Clone)]
pub struct CacheConfig {
    /// Directory that holds all cache files.
    pub root: PathBuf,
    /// Caller-owned version of the cached value shapes; mismatching disk entries are discarded.
    pub schema_version: u32,
    pub default_ttl: Duration,
}

impl CacheConfig {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            schema_version: 1,
            default_ttl: DEFAULT_TTL,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DiskEnvelope {
    pub format_version: u32,
    pub schema_version: u32,
    pub expires_at_unix_ms: i64,
    pub value: serde_json::Value,
}

#[derive(Debug, Clone)]
struct MemEntry {
    value: serde_json::Value,
    expires_at_unix_ms: i64,
    /// Monotonic per-cache stamp; a background write persists only if it is still current.
    revision: u64,
}

/// Counts background writes so `flush` can wait for them without blocking on the runtime.
#[derive(Default)]
struct InFlight {
    count: Mutex<usize>,
    idle: Condvar,
}

impl InFlight {
    fn lock(&self) -> MutexGuard<'_, usize> {
        self.count.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn begin(self: &Arc<Self>) -> InFlightGuard {
        *self.lock() += 1;
        InFlightGuard(Arc::clone(self))
    }

    fn wait_idle(&self) {
        let mut count = self.lock();
        while *count > 0 {
            count = self.idle.wait(count).unwrap_or_else(|e| e.into_inner());
        }
    }
}

/// Decrements the in-flight counter on drop so panics cannot leak it.
struct InFlightGuard(Arc<InFlight>);

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        let mut count = self.0.lock();
        *count = count.saturating_sub(1);
        if *count == 0 {
            self.0.idle.notify_all();
        }
    }
}

#[derive(Clone)]
pub struct HybridCache {
    config: Arc<CacheConfig>,
    memory: Arc<Mutex<HashMap<CacheKey, MemEntry>>>,
    in_flight: Arc<InFlight>,
    /// Serializes disk mutations. Always acquired before `memory`, never after.
    disk_lock: Arc<Mutex<()>>,
    revisions: Arc<AtomicU64>,
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Encodes a key segment into a filesystem-safe directory/file name.
///
/// Only `[a-z0-9_-]` pass through; everything else (including uppercase and `.`) is
/// percent-encoded, so segments cannot traverse directories, cannot collide on
/// case-insensitive filesystems, and cannot end in `.`. The `_` prefix keeps names
/// clear of Windows reserved devices (`con`, `nul`, ...) and gives empty segments a name.
fn sanitize(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len() + 1);
    out.push('_');
    for byte in segment.bytes() {
        if byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-' {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), CacheError> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = parent.join(format!("{file_name}.tmp-{}", uuid::Uuid::new_v4()));
    let result = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result.map_err(CacheError::from)
}

fn remove_file_if_exists(path: &Path) {
    if let Err(err) = fs::remove_file(path)
        && err.kind() != std::io::ErrorKind::NotFound
    {
        tracing::debug!(path = ?path, error = %err, "failed to remove cache file");
    }
}

fn remove_dir_if_exists(path: &Path) -> Result<(), CacheError> {
    match fs::remove_dir_all(path) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err.into()),
        _ => Ok(()),
    }
}

impl HybridCache {
    pub fn new(config: CacheConfig) -> Self {
        Self {
            config: Arc::new(config),
            memory: Arc::default(),
            in_flight: Arc::default(),
            disk_lock: Arc::default(),
            revisions: Arc::default(),
        }
    }

    fn next_revision(&self) -> u64 {
        self.revisions.fetch_add(1, Ordering::Relaxed)
    }

    fn lock_disk(&self) -> MutexGuard<'_, ()> {
        self.disk_lock.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn lock_memory(&self) -> MutexGuard<'_, HashMap<CacheKey, MemEntry>> {
        self.memory.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn cluster_dir(&self, cluster: &str) -> PathBuf {
        self.config.root.join(sanitize(cluster))
    }

    fn path_for(&self, key: &CacheKey) -> PathBuf {
        self.cluster_dir(&key.cluster)
            .join(sanitize(&key.namespace))
            .join(format!("{}.{ENTRY_EXTENSION}", sanitize(&key.key)))
    }

    /// Returns the cached value, falling back to disk on a memory miss.
    pub fn get<T: DeserializeOwned>(&self, key: &CacheKey) -> Option<T> {
        let value = self.get_value(key)?;
        match serde_json::from_value(value) {
            Ok(typed) => Some(typed),
            Err(err) => {
                tracing::debug!(error = %err, "cached value has unexpected shape");
                None
            }
        }
    }

    fn get_value(&self, key: &CacheKey) -> Option<serde_json::Value> {
        let now = now_ms();
        {
            let mut memory = self.lock_memory();
            if let Some(entry) = memory.get(key) {
                if entry.expires_at_unix_ms > now {
                    return Some(entry.value.clone());
                }
                memory.remove(key);
                drop(memory);
                // Lock order is disk -> memory; re-check so a concurrent `set` keeps its file.
                let _disk = self.lock_disk();
                if !self.lock_memory().contains_key(key) {
                    remove_file_if_exists(&self.path_for(key));
                }
                return None;
            }
        }
        self.load_from_disk(key, now)
    }

    fn load_from_disk(&self, key: &CacheKey, now: i64) -> Option<serde_json::Value> {
        let _disk = self.lock_disk();
        {
            let mut memory = self.lock_memory();
            if let Some(entry) = memory.get(key) {
                if entry.expires_at_unix_ms > now {
                    return Some(entry.value.clone());
                }
                memory.remove(key);
            }
        }
        let path = self.path_for(key);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(err) => {
                if err.kind() != std::io::ErrorKind::NotFound {
                    tracing::debug!(path = ?path, error = %err, "failed to read cache file");
                }
                return None;
            }
        };
        let envelope = match serde_json::from_slice::<DiskEnvelope>(&bytes) {
            Ok(envelope)
                if envelope.format_version == CACHE_FORMAT_VERSION
                    && envelope.schema_version == self.config.schema_version
                    && envelope.expires_at_unix_ms > now =>
            {
                envelope
            }
            Ok(_) => {
                tracing::debug!(path = ?path, "discarding stale cache file");
                if !self.lock_memory().contains_key(key) {
                    remove_file_if_exists(&path);
                }
                return None;
            }
            Err(err) => {
                tracing::debug!(path = ?path, error = %err, "discarding corrupt cache file");
                if !self.lock_memory().contains_key(key) {
                    remove_file_if_exists(&path);
                }
                return None;
            }
        };
        let mut memory = self.lock_memory();
        if let Some(entry) = memory.get(key) {
            return (entry.expires_at_unix_ms > now).then(|| entry.value.clone());
        }
        memory.insert(
            key.clone(),
            MemEntry {
                value: envelope.value.clone(),
                expires_at_unix_ms: envelope.expires_at_unix_ms,
                revision: self.next_revision(),
            },
        );
        Some(envelope.value)
    }

    /// Stores a value with the default TTL.
    pub fn set<T: Serialize>(&self, key: &CacheKey, value: &T) -> Result<(), CacheError> {
        self.set_with_ttl(key, value, self.config.default_ttl)
    }

    /// Stores a value in memory immediately and persists it to disk.
    ///
    /// Inside a Tokio runtime the write runs in the background (failures are logged);
    /// otherwise it is written inline and its error is returned.
    pub fn set_with_ttl<T: Serialize>(
        &self,
        key: &CacheKey,
        value: &T,
        ttl: Duration,
    ) -> Result<(), CacheError> {
        let value = serde_json::to_value(value)?;
        let ttl_ms = i64::try_from(ttl.as_millis()).unwrap_or(i64::MAX);
        let expires_at_unix_ms = now_ms().saturating_add(ttl_ms);
        let bytes = serde_json::to_vec(&DiskEnvelope {
            format_version: CACHE_FORMAT_VERSION,
            schema_version: self.config.schema_version,
            expires_at_unix_ms,
            value: value.clone(),
        })?;
        let revision = self.next_revision();
        self.lock_memory().insert(
            key.clone(),
            MemEntry {
                value,
                expires_at_unix_ms,
                revision,
            },
        );

        let path = self.path_for(key);
        match tokio::runtime::Handle::try_current() {
            Ok(handle) => {
                let guard = self.in_flight.begin();
                let cache = self.clone();
                let key = key.clone();
                handle.spawn_blocking(move || {
                    let _guard = guard;
                    if let Err(err) = cache.persist(&key, revision, &path, &bytes) {
                        tracing::warn!(path = ?path, error = %err, "failed to persist cache entry");
                    }
                });
                Ok(())
            }
            Err(_) => self.persist(key, revision, &path, &bytes),
        }
    }

    /// Writes `bytes` only if `revision` is still the live memory revision for `key`.
    ///
    /// Holding `disk_lock` across the check and the rename guarantees a superseded
    /// (or invalidated) write can never land after a newer one.
    fn persist(
        &self,
        key: &CacheKey,
        revision: u64,
        path: &Path,
        bytes: &[u8],
    ) -> Result<(), CacheError> {
        let _disk = self.lock_disk();
        let is_current = self
            .lock_memory()
            .get(key)
            .is_some_and(|entry| entry.revision == revision);
        if !is_current {
            return Ok(());
        }
        write_atomic(path, bytes)
    }

    /// Blocks the calling thread until all background writes have finished.
    ///
    /// This is a synchronous wait: from async code, call it (and `invalidate`/`clear*`,
    /// which flush first) inside `spawn_blocking` to avoid stalling a runtime worker.
    pub fn flush(&self) {
        self.in_flight.wait_idle();
    }

    /// Removes `key` from memory and disk. Blocks like [`Self::flush`].
    pub fn invalidate(&self, key: &CacheKey) -> Result<(), CacheError> {
        self.flush();
        let _disk = self.lock_disk();
        self.lock_memory().remove(key);
        match fs::remove_file(self.path_for(key)) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err.into()),
            _ => Ok(()),
        }
    }

    /// Removes every entry for `cluster`. Blocks like [`Self::flush`].
    pub fn clear_cluster(&self, cluster: &str) -> Result<(), CacheError> {
        self.flush();
        let _disk = self.lock_disk();
        self.lock_memory().retain(|key, _| key.cluster != cluster);
        remove_dir_if_exists(&self.cluster_dir(cluster))
    }

    /// Removes every entry. Blocks like [`Self::flush`].
    pub fn clear(&self) -> Result<(), CacheError> {
        self.flush();
        let _disk = self.lock_disk();
        self.lock_memory().clear();
        remove_dir_if_exists(&self.config.root)
    }
}

#[cfg(test)]
#[path = "tests/cache.rs"]
mod tests;
