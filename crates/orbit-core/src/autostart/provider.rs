use super::backend::AutostartError;
use super::service::AutostartService;
use std::sync::{Arc, RwLock};

static GLOBAL_SERVICE: RwLock<Option<Arc<AutostartService>>> = RwLock::new(None);

/// Returns the active global `AutostartService`, lazily initializing from the environment.
pub fn service() -> Result<Arc<AutostartService>, AutostartError> {
    if let Ok(guard) = GLOBAL_SERVICE.read()
        && let Some(svc) = guard.as_ref()
    {
        return Ok(Arc::clone(svc));
    }

    let created = Arc::new(AutostartService::from_environment()?);
    if let Ok(mut guard) = GLOBAL_SERVICE.write() {
        *guard = Some(Arc::clone(&created));
    }
    Ok(created)
}

/// Overrides the global `AutostartService` (or clears it when `None`).
pub fn set_global_service(svc: Option<Arc<AutostartService>>) {
    if let Ok(mut guard) = GLOBAL_SERVICE.write() {
        *guard = svc;
    }
}

#[cfg(any(test, feature = "test-utils"))]
pub static AUTOSTART_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// RAII test guard that installs a custom `AutostartService` and restores `None` on drop.
#[cfg(any(test, feature = "test-utils"))]
pub struct AutostartTestGuard {
    _lock: std::sync::MutexGuard<'static, ()>,
}

#[cfg(any(test, feature = "test-utils"))]
impl AutostartTestGuard {
    pub fn install(svc: Arc<AutostartService>) -> Self {
        let lock = AUTOSTART_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        set_global_service(Some(svc));
        Self { _lock: lock }
    }
}

#[cfg(any(test, feature = "test-utils"))]
impl Drop for AutostartTestGuard {
    fn drop(&mut self) {
        set_global_service(None);
    }
}
