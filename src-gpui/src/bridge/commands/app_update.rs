use orbit_core::releases::{ORBIT_GITHUB_REPO, ReleaseUpdateInfo};
use orbit_core::updater::{
    ApplyOutcome, ShellInstallerLauncher, StagedUpdate, UpdateCandidate, UpdaterError,
    apply_update, check_for_update, default_staging_dir, download_and_verify, relaunch,
};
use tokio::sync::mpsc;

use crate::state::ClusterBridgeEvent;

fn release_info_from_candidate(candidate: &UpdateCandidate) -> ReleaseUpdateInfo {
    ReleaseUpdateInfo {
        version: candidate.version.clone(),
        tag_name: candidate.tag_name.clone(),
        html_url: format!(
            "https://github.com/{ORBIT_GITHUB_REPO}/releases/tag/{}",
            candidate.tag_name
        ),
        title: None,
    }
}

async fn download_candidate(candidate: &UpdateCandidate) -> Result<StagedUpdate, UpdaterError> {
    let staging_dir = default_staging_dir()?;
    download_and_verify(candidate, &staging_dir, None).await
}

/// Applies `staged` and relaunches after a binary swap.
/// On error, returns `(error, binary_replaced)` so the caller knows whether the staged file
/// was already moved onto the running executable.
fn apply_and_relaunch(staged: &StagedUpdate) -> Result<(), (UpdaterError, bool)> {
    let current_exe = std::env::current_exe().map_err(|err| {
        (
            UpdaterError::Io(format!("Failed to resolve current executable: {err}")),
            false,
        )
    })?;
    match apply_update(staged, &current_exe, &ShellInstallerLauncher).map_err(|err| (err, false))? {
        ApplyOutcome::BinaryReplaced { target_exe, .. } => {
            relaunch(&target_exe).map_err(|err| (err, true))
        }
        ApplyOutcome::InstallerLaunched { .. } => Ok(()),
    }
}

/// Checks for a newer release once, notifies the UI, and silently stages the artifact in the
/// background. Download failures are logged and the "Update available" banner stays.
pub(super) fn spawn_check_and_download(
    current_version: String,
    event_tx: mpsc::UnboundedSender<ClusterBridgeEvent>,
) {
    tokio::spawn(async move {
        let candidate = match check_for_update(&current_version).await {
            Ok(Some((candidate, true))) => candidate,
            Ok(_) => return,
            Err(err) => {
                tracing::warn!(error = %err, "Background update check failed");
                return;
            }
        };

        let _ = event_tx.send(ClusterBridgeEvent::AppUpdateAvailable(
            release_info_from_candidate(&candidate),
        ));

        match download_candidate(&candidate).await {
            Ok(staged) => {
                let _ = event_tx.send(ClusterBridgeEvent::AppUpdateReady(staged));
            }
            Err(err) => tracing::warn!(error = %err, "Background update download failed"),
        }
    });
}

pub(super) fn spawn_apply(
    staged: StagedUpdate,
    event_tx: mpsc::UnboundedSender<ClusterBridgeEvent>,
) {
    tokio::spawn(async move {
        let result = tokio::task::spawn_blocking(move || apply_and_relaunch(&staged)).await;
        let event = match result {
            Ok(Ok(())) => ClusterBridgeEvent::AppUpdateApplied,
            Ok(Err((err, binary_replaced))) => {
                tracing::warn!(
                    error = %err,
                    binary_replaced,
                    "Applying staged update failed"
                );
                ClusterBridgeEvent::AppUpdateApplyFailed {
                    message: err.to_string(),
                    binary_replaced,
                }
            }
            Err(err) => {
                tracing::warn!(error = %err, "Update apply task panicked");
                ClusterBridgeEvent::AppUpdateApplyFailed {
                    message: err.to_string(),
                    binary_replaced: false,
                }
            }
        };
        let _ = event_tx.send(event);
    });
}
