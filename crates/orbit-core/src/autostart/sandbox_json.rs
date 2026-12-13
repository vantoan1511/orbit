use super::backend::{
    AutostartBackend, AutostartBackendKind, AutostartEntry, AutostartError, RegisteredEntry,
};
use super::format_windows_run_value;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

/// Safe dev-mode autostart backend that persists entries to a local JSON file
/// (e.g. `~/.orbit-dev/autostart-dev.json`) instead of mutating real OS startup state.
#[derive(Debug)]
pub struct JsonSandboxBackend {
    path: PathBuf,
    lock: Mutex<()>,
}

impl JsonSandboxBackend {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            lock: Mutex::new(()),
        }
    }

    pub fn path(&self) -> &PathBuf {
        &self.path
    }

    fn read_map(&self) -> Result<BTreeMap<String, String>, AutostartError> {
        if !self.path.exists() {
            return Ok(BTreeMap::new());
        }
        let content = std::fs::read_to_string(&self.path)
            .map_err(|e| AutostartError::Io(format!("failed to read {}: {e}", self.path.display())))?;
        if content.trim().is_empty() {
            return Ok(BTreeMap::new());
        }
        serde_json::from_str(&content)
            .map_err(|e| AutostartError::Io(format!("failed to parse {}: {e}", self.path.display())))
    }

    fn write_map(&self, map: &BTreeMap<String, String>) -> Result<(), AutostartError> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                AutostartError::Io(format!("failed to create {}: {e}", parent.display()))
            })?;
        }
        let serialized = serde_json::to_string_pretty(map)
            .map_err(|e| AutostartError::Io(format!("failed to serialize sandbox state: {e}")))?;
        let tmp_path = self.path.with_extension("json.tmp");
        std::fs::write(&tmp_path, &serialized).map_err(|e| {
            AutostartError::Io(format!("failed to write {}: {e}", tmp_path.display()))
        })?;
        if let Err(rename_err) = std::fs::rename(&tmp_path, &self.path) {
            // Fallback on Windows if target exists and rename fails
            let _ = std::fs::remove_file(&tmp_path);
            std::fs::write(&self.path, &serialized).map_err(|e| {
                AutostartError::Io(format!(
                    "failed to persist {} (rename: {rename_err}): {e}",
                    self.path.display()
                ))
            })?;
        }
        Ok(())
    }
}

impl AutostartBackend for JsonSandboxBackend {
    fn kind(&self) -> AutostartBackendKind {
        AutostartBackendKind::DevSandboxFile
    }

    fn target_description(&self) -> String {
        self.path.display().to_string()
    }

    fn register(&self, entry: &AutostartEntry) -> Result<(), AutostartError> {
        let _guard = self
            .lock
            .lock()
            .map_err(|e| AutostartError::Io(format!("lock poisoned: {e}")))?;
        let mut map = self.read_map()?;
        map.insert(
            entry.name.clone(),
            format_windows_run_value(&entry.executable, &entry.args),
        );
        self.write_map(&map)
    }

    fn unregister(&self, name: &str) -> Result<(), AutostartError> {
        let _guard = self
            .lock
            .lock()
            .map_err(|e| AutostartError::Io(format!("lock poisoned: {e}")))?;
        let mut map = self.read_map()?;
        map.remove(name);
        self.write_map(&map)
    }

    fn list(&self) -> Result<Vec<RegisteredEntry>, AutostartError> {
        let _guard = self
            .lock
            .lock()
            .map_err(|e| AutostartError::Io(format!("lock poisoned: {e}")))?;
        let map = self.read_map()?;
        Ok(map
            .into_iter()
            .map(|(name, raw_value)| RegisteredEntry { name, raw_value })
            .collect())
    }
}
