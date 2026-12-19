use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::releases::{UpdateBridgeDecision, evaluate_bridge_policy};

pub const TRUSTED_DOWNLOAD_PREFIX: &str =
    "https://github.com/vantoan1511/orbit/releases/download/";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    WindowsX64,
    MacosArm64,
    MacosX64,
    LinuxX64,
}

impl Platform {
    pub fn current() -> Option<Self> {
        #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
        {
            Some(Self::WindowsX64)
        }
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        {
            Some(Self::MacosArm64)
        }
        #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
        {
            Some(Self::MacosX64)
        }
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        {
            Some(Self::LinuxX64)
        }
        #[cfg(not(any(
            all(target_os = "windows", target_arch = "x86_64"),
            all(target_os = "macos", target_arch = "aarch64"),
            all(target_os = "macos", target_arch = "x86_64"),
            all(target_os = "linux", target_arch = "x86_64"),
        )))]
        {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UpdateArtifactKind {
    Binary,
    Installer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VerificationMode {
    Sha256,
    TrustedHttpsContentLength,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateCandidate {
    pub version: String,
    pub tag_name: String,
    pub asset_name: String,
    pub download_url: String,
    pub checksum_url: Option<String>,
    pub expected_size: Option<u64>,
    pub artifact_kind: UpdateArtifactKind,
    pub release_notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedUpdate {
    pub version: String,
    pub asset_name: String,
    pub artifact_kind: UpdateArtifactKind,
    pub staged_path: PathBuf,
    pub sha256: String,
    pub verification_mode: VerificationMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DownloadProgress {
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub percentage: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplyOutcome {
    BinaryReplaced {
        target_exe: PathBuf,
        backup_path: PathBuf,
    },
    InstallerLaunched {
        installer_path: PathBuf,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallerLaunchError {
    ElevationDenied,
    Failed {
        os_code: Option<u32>,
        detail: String,
    },
}

impl fmt::Display for InstallerLaunchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ElevationDenied => {
                write!(f, "Update cancelled — administrator permission was not granted")
            }
            Self::Failed { detail, .. } => write!(f, "Failed to launch installer: {detail}"),
        }
    }
}

impl std::error::Error for InstallerLaunchError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdaterError {
    UntrustedUrl(String),
    InvalidVersion(String),
    BridgeRequired {
        current_version: String,
        target_version: String,
        bridge_tag: &'static str,
    },
    Http(String),
    Io(String),
    SizeMismatch {
        expected: u64,
        actual: u64,
    },
    ChecksumMismatch {
        expected: String,
        actual: String,
    },
    InvalidChecksum(String),
    InvalidStagedArtifact(String),
    ApplyFailed {
        detail: String,
        rolled_back: bool,
    },
    Launcher(InstallerLaunchError),
}

impl fmt::Display for UpdaterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UntrustedUrl(url) => write!(f, "Untrusted update download URL rejected: {url}"),
            Self::InvalidVersion(detail) => write!(f, "Invalid update version: {detail}"),
            Self::BridgeRequired {
                current_version,
                target_version,
                bridge_tag,
            } => write!(
                f,
                "Direct upgrade from {current_version} to {target_version} is blocked. Please install the required bridge release {bridge_tag} first."
            ),
            Self::Http(detail) => write!(f, "Update HTTP error: {detail}"),
            Self::Io(detail) => write!(f, "Update I/O error: {detail}"),
            Self::SizeMismatch { expected, actual } => {
                write!(
                    f,
                    "Downloaded update size mismatch: expected {expected} bytes, got {actual} bytes"
                )
            }
            Self::ChecksumMismatch { expected, actual } => {
                write!(
                    f,
                    "Downloaded update SHA-256 mismatch: expected {expected}, got {actual}"
                )
            }
            Self::InvalidChecksum(detail) => write!(f, "Invalid update checksum: {detail}"),
            Self::InvalidStagedArtifact(detail) => {
                write!(f, "Invalid staged update artifact: {detail}")
            }
            Self::ApplyFailed {
                detail,
                rolled_back,
            } => write!(
                f,
                "Failed to apply binary update (rolled_back={rolled_back}): {detail}"
            ),
            Self::Launcher(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for UpdaterError {}

impl From<InstallerLaunchError> for UpdaterError {
    fn from(value: InstallerLaunchError) -> Self {
        Self::Launcher(value)
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, Default, PartialEq, Eq)]
pub struct GithubReleaseAsset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: Option<u64>,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default, PartialEq, Eq)]
pub struct GithubReleaseItem {
    pub tag_name: Option<String>,
    pub body: Option<String>,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub assets: Vec<GithubReleaseAsset>,
}

fn parse_trusted_release_url(raw: &str) -> Option<(String, String)> {
    if raw.contains('\\') {
        return None;
    }
    let lower = raw.to_ascii_lowercase();
    if lower.contains("%2e") || lower.contains("%2f") || lower.contains("%5c") {
        return None;
    }
    let raw_path = raw.strip_prefix("https://github.com/")?;
    if raw_path
        .split('/')
        .any(|segment| segment == "." || segment == "..")
    {
        return None;
    }

    let url = reqwest::Url::parse(raw).ok()?;
    if url.scheme() != "https"
        || url.host_str() != Some("github.com")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }

    let segments: Vec<&str> = url.path_segments()?.collect();
    let [owner, repo, releases, download, tag, asset] = segments.as_slice() else {
        return None;
    };
    if *owner != "vantoan1511"
        || *repo != "orbit"
        || *releases != "releases"
        || *download != "download"
        || tag.is_empty()
        || asset.is_empty()
        || *tag == "."
        || *tag == ".."
        || *asset == "."
        || *asset == ".."
    {
        return None;
    }

    Some(((*tag).to_string(), (*asset).to_string()))
}

/// Enforces trusted download origin for updater artifacts.
/// Only permits official GitHub release asset URLs for Orbit.
pub fn is_trusted_update_url(url: &str) -> bool {
    parse_trusted_release_url(url).is_some()
}

/// Extracts the release tag segment from a trusted Orbit GitHub release download URL.
pub fn extract_release_tag_from_url(url: &str) -> Option<&str> {
    if !is_trusted_update_url(url) {
        return None;
    }
    url.strip_prefix(TRUSTED_DOWNLOAD_PREFIX)?
        .split('/')
        .next()
        .filter(|tag| !tag.is_empty())
}

/// Enforces the mandatory `v0.20.9` bridge policy for a target version.
pub fn validate_update_target(
    current_version: &str,
    target_version: &str,
) -> Result<(), UpdaterError> {
    match evaluate_bridge_policy(current_version, target_version) {
        Some(UpdateBridgeDecision::RequireBridge { bridge_tag }) => {
            Err(UpdaterError::BridgeRequired {
                current_version: current_version.to_string(),
                target_version: target_version.to_string(),
                bridge_tag,
            })
        }
        Some(UpdateBridgeDecision::AllowDirect) => Ok(()),
        None => Err(UpdaterError::InvalidVersion(format!(
            "cannot compare current '{current_version}' with target '{target_version}'"
        ))),
    }
}

/// Validates trusted download origin and mandatory bridge policy for both target version and URL tag.
pub fn validate_update_request(
    current_version: &str,
    target_version: &str,
    download_url: &str,
) -> Result<(), UpdaterError> {
    if !is_trusted_update_url(download_url) {
        return Err(UpdaterError::UntrustedUrl(download_url.to_string()));
    }
    validate_update_target(current_version, target_version)?;
    if let Some(url_tag) = extract_release_tag_from_url(download_url) {
        validate_update_target(current_version, url_tag)?;
    }
    Ok(())
}
