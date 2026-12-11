use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub use orbit_core::updater::{
    DownloadProgress, GithubReleaseAsset, GithubReleaseItem, InstallerLaunchError,
    InstallerLauncher, Platform, ShellInstallerLauncher, UpdateArtifactKind, UpdateCandidate,
    UpdaterError, extract_release_tag_from_url, is_trusted_update_url,
};

/// Wire-compatible update manifest representation for `OrbitEvent::UpdateCheckFinished`.
#[derive(Debug, Serialize, Deserialize, Clone, Default, PartialEq, Eq)]
pub struct UpdateManifest {
    pub version: String,
    pub url: String,
    #[serde(default)]
    pub release_notes: Option<String>,
}

impl From<UpdateCandidate> for UpdateManifest {
    fn from(candidate: UpdateCandidate) -> Self {
        Self {
            version: candidate.version,
            url: candidate.download_url,
            release_notes: candidate.release_notes,
        }
    }
}

impl UpdateManifest {
    /// Checks GitHub Releases API via `orbit_core::updater::check_for_update`.
    pub async fn fetch_from_github(
        current_version: &str,
    ) -> Result<Option<(Self, bool)>, UpdaterError> {
        let Some((candidate, has_update)) =
            orbit_core::updater::check_for_update(current_version).await?
        else {
            return Ok(None);
        };
        Ok(Some((Self::from(candidate), has_update)))
    }

    /// Atomically downloads and verifies an installer artifact via `orbit_core::updater::download_and_verify`.
    pub async fn download_installer(
        url: &str,
        version: &str,
        progress_tx: Option<tokio::sync::mpsc::Sender<u8>>,
    ) -> Result<PathBuf, UpdaterError> {
        let staging_dir = std::env::temp_dir().join("orbit_updates");
        let asset_name = format!("Orbit_{version}_setup.exe");
        let candidate = UpdateCandidate {
            version: version.to_string(),
            tag_name: format!("v{}", version.trim_start_matches('v')),
            asset_name,
            download_url: url.to_string(),
            checksum_url: None,
            expected_size: None,
            artifact_kind: UpdateArtifactKind::Installer,
            release_notes: None,
        };

        let core_progress_tx = progress_tx.map(|ui_tx| {
            let (tx, mut rx) = tokio::sync::mpsc::channel::<DownloadProgress>(100);
            tokio::spawn(async move {
                while let Some(progress) = rx.recv().await {
                    if let Some(pct) = progress.percentage {
                        let _ = ui_tx.send(pct).await;
                    }
                }
            });
            tx
        });

        let staged =
            orbit_core::updater::download_and_verify(&candidate, &staging_dir, core_progress_tx)
                .await?;
        Ok(staged.staged_path)
    }
}
