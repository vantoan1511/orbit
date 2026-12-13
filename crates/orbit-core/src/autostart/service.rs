use super::backend::{
    AutostartBackend, AutostartEntry, AutostartError, AutostartStatusSnapshot,
};
use super::sandbox_json::JsonSandboxBackend;
use super::stale::is_stale_entry;
use crate::config::OrbitConfig;
use std::path::PathBuf;
use std::sync::Arc;

/// Runtime mode for autostart resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunMode {
    Production,
    DevSandbox,
    DevReal,
}

/// Outcome of an autostart mutation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyOutcome {
    Applied,
    Skipped,
}

/// Coordinates autostart registration, stale cleanup, and status reporting.
pub struct AutostartService {
    backend: Arc<dyn AutostartBackend>,
    mode: RunMode,
    app_name: String,
    executable: PathBuf,
    args: Vec<String>,
}

impl AutostartService {
    pub fn new(
        backend: Arc<dyn AutostartBackend>,
        mode: RunMode,
        app_name: String,
        executable: PathBuf,
        args: Vec<String>,
    ) -> Self {
        Self {
            backend,
            mode,
            app_name,
            executable,
            args,
        }
    }

    /// Constructs the service from the current runtime environment.
    ///
    /// - Production mode: uses the real OS backend with `app_name = "Orbit"`.
    /// - Dev mode (`OrbitConfig::is_dev_mode()`):
    ///   - If `ORBIT_ALLOW_DEV_AUTOSTART` is `"1"` or `"true"`: uses the real OS backend with `app_name = "Orbit Dev"`.
    ///   - Otherwise: uses `JsonSandboxBackend` at `<config_dir>/autostart-dev.json` with `app_name = "Orbit Dev"`.
    pub fn from_environment() -> Result<Self, AutostartError> {
        let is_dev = OrbitConfig::is_dev_mode();
        let app_name = super::default_app_name().to_string();
        let executable = std::env::current_exe()
            .map_err(|e| AutostartError::Unavailable(format!("cannot resolve current_exe: {e}")))?;
        let args = vec!["--hidden".to_string()];

        if is_dev {
            let allow_real = std::env::var("ORBIT_ALLOW_DEV_AUTOSTART")
                .map(|v| {
                    let norm = v.trim().to_lowercase();
                    norm == "1" || norm == "true"
                })
                .unwrap_or(false);

            if allow_real {
                let backend = Self::platform_backend(&app_name)?;
                return Ok(Self::new(
                    backend,
                    RunMode::DevReal,
                    app_name,
                    executable,
                    args,
                ));
            }

            let config_dir = OrbitConfig::config_dir().ok_or_else(|| {
                AutostartError::Unavailable("unable to resolve Orbit config directory".into())
            })?;
            let sandbox_path = config_dir.join("autostart-dev.json");
            let backend = Arc::new(JsonSandboxBackend::new(sandbox_path));
            return Ok(Self::new(
                backend,
                RunMode::DevSandbox,
                app_name,
                executable,
                args,
            ));
        }

        let backend = Self::platform_backend(&app_name)?;
        Ok(Self::new(
            backend,
            RunMode::Production,
            app_name,
            executable,
            args,
        ))
    }

    fn platform_backend(app_name: &str) -> Result<Arc<dyn AutostartBackend>, AutostartError> {
        #[cfg(windows)]
        {
            let _ = app_name;
            Ok(Arc::new(super::windows::WindowsRunKeyBackend::current_user_run()))
        }
        #[cfg(not(windows))]
        {
            Ok(Arc::new(
                super::file_backend::FileAutostartBackend::for_current_platform(app_name)?,
            ))
        }
    }

    pub fn mode(&self) -> RunMode {
        self.mode
    }

    pub fn app_name(&self) -> &str {
        &self.app_name
    }

    pub fn set_enabled(&self, enabled: bool) -> Result<ApplyOutcome, AutostartError> {
        if enabled {
            let entry = AutostartEntry {
                name: self.app_name.clone(),
                executable: self.executable.clone(),
                args: self.args.clone(),
            };
            self.backend.register(&entry)?;
        } else {
            self.backend.unregister(&self.app_name)?;
        }
        Ok(ApplyOutcome::Applied)
    }

    pub fn is_enabled(&self) -> Result<bool, AutostartError> {
        let entries = self.backend.list()?;
        Ok(entries.iter().any(|e| e.name == self.app_name))
    }

    pub fn status_snapshot(&self) -> AutostartStatusSnapshot {
        let found = self
            .backend
            .list()
            .ok()
            .and_then(|entries| entries.into_iter().find(|e| e.name == self.app_name));

        AutostartStatusSnapshot {
            backend_kind: self.backend.kind(),
            backend_target: self.backend.target_description(),
            app_name: self.app_name.clone(),
            registered: found.is_some(),
            command: found.map(|e| e.raw_value),
        }
    }

    pub fn cleanup_stale(&self) -> Result<usize, AutostartError> {
        let entries = self.backend.list()?;
        let mut removed = 0;
        for entry in entries {
            if is_stale_entry(&entry, &self.app_name) {
                self.backend.unregister(&entry.name)?;
                removed += 1;
            }
        }
        Ok(removed)
    }

    pub fn reconcile(&self, desired_enabled: bool) -> Result<ApplyOutcome, AutostartError> {
        let _ = self.cleanup_stale();
        self.set_enabled(desired_enabled)
    }
}
