use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kube::config::Kubeconfig;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use sha2::{Digest, Sha256};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::config::OrbitConfig;

pub const KUBECONFIG_WATCH_DEBOUNCE: Duration = Duration::from_millis(350);

fn normalize_key(path: &Path) -> String {
    let normalized = OrbitConfig::normalize_path(&path.to_string_lossy());
    if cfg!(windows) {
        normalized.to_ascii_lowercase()
    } else {
        normalized
    }
}

pub(crate) fn is_under_managed_dir(path: &Path, managed_dir: &Path) -> bool {
    let path_key = normalize_key(path);
    let dir_key = normalize_key(managed_dir);
    let trimmed = dir_key.trim_end_matches('/');
    path_key == trimmed || path_key.starts_with(&format!("{trimmed}/"))
}

fn push_unique_watched_path(
    out: &mut Vec<PathBuf>,
    seen: &mut HashSet<String>,
    candidate: PathBuf,
    managed_dir: Option<&Path>,
) {
    if candidate.as_os_str().is_empty() || candidate.to_string_lossy().trim().is_empty() {
        return;
    }
    let resolved = if candidate.is_relative() {
        std::env::current_dir()
            .map(|cwd| cwd.join(&candidate))
            .unwrap_or(candidate)
    } else {
        candidate
    };
    if managed_dir.is_some_and(|dir| is_under_managed_dir(&resolved, dir)) {
        return;
    }
    let key = normalize_key(&resolved);
    if seen.insert(key) {
        out.push(resolved);
    }
}

/// Resolves deduplicated external linked kubeconfig file paths to watch:
/// - Entries from `KUBECONFIG` (split via `std::env::split_paths`), preserving non-existent
///   target paths so subsequent creation is detected via parent-directory watch;
/// - OR `~/.kube/config` when `KUBECONFIG` is unset, empty, whitespace-only, or separator-only;
/// - PLUS external entries in `custom_paths` (strictly excluding paths under `managed_dir`,
///   i.e. `<config_dir>/kubeconfigs/`).
pub fn resolve_watched_kubeconfig_paths(
    kubeconfig_env: Option<&OsStr>,
    home_dir: Option<&OsStr>,
    custom_paths: &[String],
    managed_dir: Option<&Path>,
) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    let env_entries: Vec<PathBuf> = kubeconfig_env
        .map(|val| {
            std::env::split_paths(val)
                .filter(|p| !p.as_os_str().is_empty() && !p.to_string_lossy().trim().is_empty())
                .collect()
        })
        .unwrap_or_default();

    if !env_entries.is_empty() {
        for entry in env_entries {
            push_unique_watched_path(&mut out, &mut seen, entry, managed_dir);
        }
    } else if let Some(home) = home_dir {
        let default_path = PathBuf::from(home).join(".kube").join("config");
        push_unique_watched_path(&mut out, &mut seen, default_path, managed_dir);
    }

    for custom in custom_paths {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            push_unique_watched_path(&mut out, &mut seen, PathBuf::from(trimmed), managed_dir);
        }
    }

    out
}

/// Computes a deterministic SHA-256 hex digest of the effective connection & auth
/// definition for `context_name` (`Context` + resolved `Cluster` + resolved `AuthInfo`).
/// Returns `None` if `context_name` does not exist in `config`.
pub fn context_connection_fingerprint(config: &Kubeconfig, context_name: &str) -> Option<String> {
    let named_ctx = config.contexts.iter().find(|c| c.name == context_name)?;
    let (cluster, auth_info) = match named_ctx.context.as_ref() {
        Some(ctx) => (
            config.clusters.iter().find(|cl| cl.name == ctx.cluster),
            ctx.user
                .as_deref()
                .and_then(|u| config.auth_infos.iter().find(|a| a.name == u)),
        ),
        None => (None, None),
    };

    let payload = serde_json::to_vec(&(named_ctx, cluster, auth_info)).ok()?;
    let digest = Sha256::digest(payload);
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    Some(hex)
}

/// Pure filter deciding whether a `notify::Event` touches any watched kubeconfig file
/// (ignoring `EventKind::Access(_)`, matching case-insensitively on Windows).
pub fn event_matches_watched_paths(event: &Event, watched_paths: &[PathBuf]) -> bool {
    if matches!(event.kind, EventKind::Access(_)) || watched_paths.is_empty() {
        return false;
    }

    let watched_keys: Vec<String> = watched_paths.iter().map(|p| normalize_key(p)).collect();
    event.paths.iter().any(|event_path| {
        let key = normalize_key(event_path);
        watched_keys.iter().any(|w| w == &key)
    })
}

fn parent_dirs_for(paths: &[PathBuf]) -> HashSet<PathBuf> {
    let mut dirs = HashSet::new();
    for path in paths {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            dirs.insert(parent.to_path_buf());
        }
    }
    dirs
}

fn reconcile_watched_dirs(
    watcher: &mut RecommendedWatcher,
    current_dirs: &mut HashSet<PathBuf>,
    desired_dirs: HashSet<PathBuf>,
) {
    let to_remove: Vec<PathBuf> = current_dirs.difference(&desired_dirs).cloned().collect();
    for dir in to_remove {
        if let Err(err) = watcher.unwatch(&dir) {
            tracing::debug!(dir = %dir.display(), error = %err, "Failed to unwatch kubeconfig directory");
        }
        current_dirs.remove(&dir);
    }

    for dir in desired_dirs {
        if current_dirs.contains(&dir) {
            continue;
        }
        if !dir.is_dir() {
            tracing::debug!(dir = %dir.display(), "Skipping non-existent kubeconfig parent directory");
            continue;
        }
        match watcher.watch(&dir, RecursiveMode::NonRecursive) {
            Ok(()) => {
                current_dirs.insert(dir);
            }
            Err(err) => {
                tracing::warn!(dir = %dir.display(), error = %err, "Failed to watch kubeconfig directory");
            }
        }
    }
}

/// Handle to the running native filesystem watcher + trailing debounce task.
/// Dropping the handle stops the OS watcher and background debounce loop cleanly.
pub struct KubeconfigWatcherHandle {
    watcher: Mutex<RecommendedWatcher>,
    watched_dirs: Mutex<HashSet<PathBuf>>,
    watched_paths: Arc<Mutex<Vec<PathBuf>>>,
    debounce_task: JoinHandle<()>,
}

impl KubeconfigWatcherHandle {
    /// Starts watching parent directories of `initial_paths` with `debounce` trailing window.
    /// Returns `(handle, change_rx)` where each `()` on `change_rx` signals a debounced reload.
    pub fn start(
        initial_paths: Vec<PathBuf>,
        debounce: Duration,
    ) -> Result<(Self, mpsc::Receiver<()>), String> {
        let watched_paths = Arc::new(Mutex::new(initial_paths.clone()));
        let watched_paths_cb = Arc::clone(&watched_paths);

        let (raw_tx, mut raw_rx) = mpsc::channel::<()>(16);
        let (change_tx, change_rx) = mpsc::channel::<()>(1);

        let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
            let Ok(event) = res else {
                if let Err(err) = res {
                    tracing::debug!(error = %err, "Kubeconfig watcher event error");
                }
                return;
            };
            let matches = match watched_paths_cb.lock() {
                Ok(guard) => event_matches_watched_paths(&event, &guard),
                Err(poisoned) => event_matches_watched_paths(&event, &poisoned.into_inner()),
            };
            if matches {
                let _ = raw_tx.try_send(());
            }
        })
        .map_err(|e| format!("Failed to initialize kubeconfig watcher: {e}"))?;

        let mut watched_dirs = HashSet::new();
        reconcile_watched_dirs(&mut watcher, &mut watched_dirs, parent_dirs_for(&initial_paths));

        let debounce_task = tokio::spawn(async move {
            while raw_rx.recv().await.is_some() {
                loop {
                    match tokio::time::timeout(debounce, raw_rx.recv()).await {
                        Ok(Some(())) => continue,
                        Ok(None) => return,
                        Err(_elapsed) => break,
                    }
                }
                let _ = change_tx.try_send(());
            }
        });

        Ok((
            Self {
                watcher: Mutex::new(watcher),
                watched_dirs: Mutex::new(watched_dirs),
                watched_paths,
                debounce_task,
            },
            change_rx,
        ))
    }

    /// Dynamically updates the watched file set (adding/removing parent directory watches).
    pub fn update_paths(&self, paths: Vec<PathBuf>) {
        let desired_dirs = parent_dirs_for(&paths);
        match self.watched_paths.lock() {
            Ok(mut guard) => *guard = paths,
            Err(poisoned) => *poisoned.into_inner() = paths,
        }
        let mut watcher = match self.watcher.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        let mut dirs = match self.watched_dirs.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        reconcile_watched_dirs(&mut watcher, &mut dirs, desired_dirs);
    }
}

impl Drop for KubeconfigWatcherHandle {
    fn drop(&mut self) {
        self.debounce_task.abort();
    }
}

#[cfg(test)]
#[path = "tests/kubeconfig_watcher.rs"]
mod tests;
