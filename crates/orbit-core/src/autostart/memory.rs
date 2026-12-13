use super::backend::{
    AutostartBackend, AutostartBackendKind, AutostartEntry, AutostartError, RegisteredEntry,
};
use super::format_windows_run_value;
use std::collections::BTreeMap;
use std::sync::RwLock;

/// Thread-safe in-memory autostart backend for unit and integration tests.
#[derive(Debug, Default)]
pub struct InMemoryBackend {
    entries: RwLock<BTreeMap<String, String>>,
    fail_on_write: RwLock<Option<String>>,
}

impl InMemoryBackend {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_fail_on_write(&self, error: Option<String>) {
        if let Ok(mut guard) = self.fail_on_write.write() {
            *guard = error;
        }
    }
}

impl AutostartBackend for InMemoryBackend {
    fn kind(&self) -> AutostartBackendKind {
        AutostartBackendKind::InMemory
    }

    fn target_description(&self) -> String {
        "in-memory".to_string()
    }

    fn register(&self, entry: &AutostartEntry) -> Result<(), AutostartError> {
        if let Ok(fail) = self.fail_on_write.read()
            && let Some(msg) = fail.as_ref()
        {
            return Err(AutostartError::Io(msg.clone()));
        }
        let mut guard = self
            .entries
            .write()
            .map_err(|e| AutostartError::Io(format!("lock poisoned: {e}")))?;
        guard.insert(
            entry.name.clone(),
            format_windows_run_value(&entry.executable, &entry.args),
        );
        Ok(())
    }

    fn unregister(&self, name: &str) -> Result<(), AutostartError> {
        if let Ok(fail) = self.fail_on_write.read()
            && let Some(msg) = fail.as_ref()
        {
            return Err(AutostartError::Io(msg.clone()));
        }
        let mut guard = self
            .entries
            .write()
            .map_err(|e| AutostartError::Io(format!("lock poisoned: {e}")))?;
        guard.remove(name);
        Ok(())
    }

    fn list(&self) -> Result<Vec<RegisteredEntry>, AutostartError> {
        let guard = self
            .entries
            .read()
            .map_err(|e| AutostartError::Io(format!("lock poisoned: {e}")))?;
        Ok(guard
            .iter()
            .map(|(name, raw_value)| RegisteredEntry {
                name: name.clone(),
                raw_value: raw_value.clone(),
            })
            .collect())
    }
}
