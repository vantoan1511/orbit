pub mod backend;
pub mod file_backend;
pub mod memory;
pub mod provider;
pub mod sandbox_json;
pub mod service;
pub mod stale;
pub mod windows;

pub use backend::{
    AutostartBackend, AutostartBackendKind, AutostartEntry, AutostartError,
    AutostartStatusSnapshot, RegisteredEntry,
};
pub use file_backend::FileAutostartBackend;
pub use memory::InMemoryBackend;
pub use provider::{service, set_global_service};
#[cfg(any(test, feature = "test-utils"))]
pub use provider::{AUTOSTART_TEST_LOCK, AutostartTestGuard};
pub use sandbox_json::JsonSandboxBackend;
pub use service::{ApplyOutcome, AutostartService, RunMode};
pub use stale::{LEGACY_DEV_ENTRY_NAME, is_cargo_deps_path, is_stale_entry};
#[cfg(windows)]
pub use windows::WindowsRunKeyBackend;

use crate::config::OrbitConfig;
use std::path::Path;

/// Canonical autostart entry name for the current mode.
pub fn default_app_name() -> &'static str {
    if OrbitConfig::is_dev_mode() {
        "Orbit Dev"
    } else {
        "Orbit"
    }
}

/// Formats a Windows `Run` registry value: `"<exe>" --arg1 --arg2`.
pub fn format_windows_run_value(executable: &Path, args: &[String]) -> String {
    let mut cmd = format!("\"{}\"", executable.display());
    for arg in args {
        cmd.push(' ');
        cmd.push_str(arg);
    }
    cmd
}

/// Formats a Linux `.desktop` `Exec=` line.
pub fn format_linux_desktop_exec(executable: &Path, args: &[String]) -> String {
    format_windows_run_value(executable, args)
}

/// Runs startup stale cleanup and reconciles the autostart entry with `desired_enabled`.
pub fn run_startup_sequence(desired_enabled: bool) -> Result<AutostartStatusSnapshot, AutostartError> {
    let svc = service()?;
    svc.reconcile(desired_enabled)?;
    Ok(svc.status_snapshot())
}

/// Convenience entrypoint called during application startup with the loaded `OrbitConfig`.
pub fn reconcile_on_startup(config: &OrbitConfig) -> Option<AutostartStatusSnapshot> {
    match run_startup_sequence(config.launch_on_startup()) {
        Ok(snapshot) => {
            tracing::info!(
                backend = %snapshot.backend_kind.display_label(),
                registered = snapshot.registered,
                "Autostart reconciled on startup"
            );
            Some(snapshot)
        }
        Err(err) => {
            tracing::warn!("Autostart startup reconciliation failed: {err}");
            None
        }
    }
}

#[cfg(test)]
#[path = "../tests/autostart.rs"]
mod tests;
