use crate::config::OrbitConfig;
use chrono::{DateTime, Local};
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::MakeWriter;

const ACTIVE_LOG_FILE: &str = "orbit.log";
const ARCHIVE_LOG_PREFIX: &str = "orbit.log.";

/// Summary of the Orbit log directory state for UI diagnostics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogRetentionSummary {
    pub logs_dir: PathBuf,
    pub active_log_path: PathBuf,
    pub total_files: usize,
}

struct RotatingFileInner {
    dir: PathBuf,
    max_log_files: usize,
    current_date: String,
    file: Option<File>,
}

/// Daily rotating file appender that writes to `<dir>/orbit.log`, rotates to
/// `orbit.log.YYYY-MM-DD` on date change, and prunes excess archives.
#[derive(Clone)]
pub struct RotatingFileAppender {
    inner: Arc<Mutex<RotatingFileInner>>,
    tee_stdout: bool,
}

impl RotatingFileAppender {
    pub fn new(dir: PathBuf, max_log_files: usize, initial_date: String) -> io::Result<Self> {
        std::fs::create_dir_all(&dir)?;
        let active_path = dir.join(ACTIVE_LOG_FILE);

        // Rotate an existing orbit.log if its mtime belongs to an earlier date.
        if active_path.exists()
            && let Ok(meta) = std::fs::metadata(&active_path)
            && let Ok(modified) = meta.modified()
        {
            let modified_date = DateTime::<Local>::from(modified)
                .format("%Y-%m-%d")
                .to_string();
            if modified_date != initial_date {
                let archive_path = dir.join(format!("{ARCHIVE_LOG_PREFIX}{modified_date}"));
                let _ = std::fs::rename(&active_path, &archive_path);
            }
        }

        let _ = cleanup_old_logs(&dir, max_log_files);
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&active_path)?;

        Ok(Self {
            inner: Arc::new(Mutex::new(RotatingFileInner {
                dir,
                max_log_files: max_log_files.max(1),
                current_date: initial_date,
                file: Some(file),
            })),
            tee_stdout: false,
        })
    }

    pub fn with_tee_stdout(mut self, enabled: bool) -> Self {
        self.tee_stdout = enabled;
        self
    }

    pub fn write_with_date(&self, date: &str, buf: &[u8]) -> io::Result<usize> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| io::Error::other("logger mutex poisoned"))?;

        if guard.current_date != date {
            guard.file = None;
            let active_path = guard.dir.join(ACTIVE_LOG_FILE);
            let archive_path = guard
                .dir
                .join(format!("{ARCHIVE_LOG_PREFIX}{}", guard.current_date));
            if active_path.exists() {
                let _ = std::fs::rename(&active_path, &archive_path);
            }
            let _ = cleanup_old_logs(&guard.dir, guard.max_log_files);
            let new_file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&active_path)?;
            guard.file = Some(new_file);
            guard.current_date = date.to_string();
        }

        if let Some(file) = guard.file.as_mut() {
            file.write_all(buf)?;
        }
        if self.tee_stdout {
            let _ = io::stdout().write_all(buf);
        }
        Ok(buf.len())
    }
}

pub struct RotatingFileWriter {
    appender: RotatingFileAppender,
}

impl Write for RotatingFileWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let today = Local::now().format("%Y-%m-%d").to_string();
        self.appender.write_with_date(&today, buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        if let Ok(mut guard) = self.appender.inner.lock()
            && let Some(file) = guard.file.as_mut()
        {
            file.flush()?;
        }
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for RotatingFileAppender {
    type Writer = RotatingFileWriter;

    fn make_writer(&'a self) -> Self::Writer {
        RotatingFileWriter {
            appender: self.clone(),
        }
    }
}

/// Removes excess `orbit.log.*` archive files so at most `max_logs` total files
/// (`1` active `orbit.log` + `max_logs.saturating_sub(1)` newest archives) remain.
pub fn cleanup_old_logs(dir: &Path, max_logs: usize) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };

    let mut archives: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with(ARCHIVE_LOG_PREFIX) {
                Some((name, entry.path()))
            } else {
                None
            }
        })
        .collect();

    // Lexicographical sort on `orbit.log.YYYY-MM-DD` places oldest first.
    archives.sort_by(|a, b| a.0.cmp(&b.0));

    let max_archives = max_logs.saturating_sub(1);
    if archives.len() <= max_archives {
        return 0;
    }

    let remove_count = archives.len() - max_archives;
    let mut removed = 0;
    for (_, path) in archives.into_iter().take(remove_count) {
        if std::fs::remove_file(path).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Convenience wrapper that prunes old logs in `OrbitConfig::logs_dir()`.
pub fn cleanup_default_logs(max_logs: usize) -> usize {
    match OrbitConfig::logs_dir() {
        Some(dir) => cleanup_old_logs(&dir, max_logs),
        None => 0,
    }
}

/// Inspects `dir` and returns the active log path and total Orbit log file count.
pub fn inspect_log_retention(dir: &Path) -> LogRetentionSummary {
    let active_log_path = dir.join(ACTIVE_LOG_FILE);
    let total_files = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|entry| {
                    let name = entry.file_name().to_string_lossy().to_string();
                    name == ACTIVE_LOG_FILE || name.starts_with(ARCHIVE_LOG_PREFIX)
                })
                .count()
        })
        .unwrap_or(0);

    LogRetentionSummary {
        logs_dir: dir.to_path_buf(),
        active_log_path,
        total_files,
    }
}

/// Initializes the global `tracing_subscriber` with daily rotating file logging.
/// Safe to call multiple times (uses `try_init`).
pub fn init_logger(max_log_files: usize) -> Result<PathBuf, String> {
    let logs_dir = OrbitConfig::logs_dir()
        .ok_or_else(|| "unable to resolve Orbit logs directory".to_string())?;
    let today = Local::now().format("%Y-%m-%d").to_string();
    let appender = RotatingFileAppender::new(logs_dir.clone(), max_log_files, today)
        .map_err(|e| format!("failed to initialize rotating log appender: {e}"))?
        .with_tee_stdout(OrbitConfig::is_dev_mode());

    let default_filter = if OrbitConfig::is_dev_mode() {
        "info,orbit=debug,orbit_core=debug"
    } else {
        "info"
    };
    let env_filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(default_filter));

    let _ = tracing_subscriber::fmt()
        .with_env_filter(env_filter)
        .with_ansi(false)
        .with_writer(appender)
        .try_init();

    Ok(logs_dir.join(ACTIVE_LOG_FILE))
}

#[cfg(test)]
#[path = "tests/logger.rs"]
mod tests;
