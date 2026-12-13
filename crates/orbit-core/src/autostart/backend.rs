use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::PathBuf;

/// An autostart registration entry to be persisted by a platform backend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutostartEntry {
    pub name: String,
    pub executable: PathBuf,
    pub args: Vec<String>,
}

/// An existing autostart entry read back from a backend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisteredEntry {
    pub name: String,
    pub raw_value: String,
}

/// Identifies which backend is active for autostart operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AutostartBackendKind {
    WindowsRegistry,
    MacOsLaunchAgent,
    LinuxDesktopEntry,
    DevSandboxFile,
    InMemory,
}

impl AutostartBackendKind {
    pub fn display_label(self) -> &'static str {
        match self {
            Self::WindowsRegistry => "Windows Registry (HKCU\\Run)",
            Self::MacOsLaunchAgent => "macOS LaunchAgent",
            Self::LinuxDesktopEntry => "Linux XDG Autostart",
            Self::DevSandboxFile => "Dev Sandbox (~/.orbit-dev/autostart-dev.json)",
            Self::InMemory => "In-Memory (Test)",
        }
    }
}

/// Snapshot of the current autostart runtime state for UI diagnostics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutostartStatusSnapshot {
    pub backend_kind: AutostartBackendKind,
    pub backend_target: String,
    pub app_name: String,
    pub registered: bool,
    pub command: Option<String>,
}

/// Errors returned by autostart backend or service operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutostartError {
    Io(String),
    Registry(String),
    Unavailable(String),
}

impl fmt::Display for AutostartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(msg) => write!(f, "autostart I/O error: {msg}"),
            Self::Registry(msg) => write!(f, "autostart registry error: {msg}"),
            Self::Unavailable(msg) => write!(f, "autostart unavailable: {msg}"),
        }
    }
}

impl std::error::Error for AutostartError {}

/// Platform-agnostic persistence interface for launch-on-startup entries.
pub trait AutostartBackend: Send + Sync {
    fn kind(&self) -> AutostartBackendKind;
    fn target_description(&self) -> String;
    fn register(&self, entry: &AutostartEntry) -> Result<(), AutostartError>;
    fn unregister(&self, name: &str) -> Result<(), AutostartError>;
    fn list(&self) -> Result<Vec<RegisteredEntry>, AutostartError>;
}
