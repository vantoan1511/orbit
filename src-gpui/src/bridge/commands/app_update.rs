use orbit_core::updater::{
    ApplyOutcome, ShellInstallerLauncher, StagedUpdate, UpdaterError, apply_update, check_for_update,
    default_staging_dir, download_and_verify, relaunch,
};
use tokio::sync::mpsc;

use crate::state::ClusterBridgeEvent;

/// Downloads and verifies the platform artifact for a newer release, if any.
async fn download_staged_update(current_version: &str) -> Result<Option<StagedUpdate>, UpdaterError> {
    let Some((candidate, _)) = check_for_update(current_version).await? else {
        return Ok(None);
    };
    let staging_dir = default_staging_dir()?;
    download_and_verify(&candidate, &staging_dir, None)
        .await
        .map(Some)
}

fn apply_and_relaunch(staged: &StagedUpdate) -> Result<(), UpdaterError> {
    let current_exe = std::env::current_exe()
        .map_err(|err| UpdaterError::Io(format!("Failed to resolve current executable: {err}")))?;
    match apply_update(staged, &current_exe, &ShellInstallerLauncher)? {
        ApplyOutcome::BinaryReplaced { target_exe, .. } => relaunch(&target_exe),
        ApplyOutcome::InstallerLaunched { .. } => Ok(()),
    }
}

/// Silently stages the update in the background; failures are logged and the
/// "Update available" banner stays.
pub(super) fn spawn_background_download(
    current_version: String,
    event_tx: mpsc::UnboundedSender<ClusterBridgeEvent>,
) {
    tokio::spawn(async move {
        match download_staged_update(&current_version).await {
            Ok(Some(staged)) => {
                let _ = event_tx.send(ClusterBridgeEvent::AppUpdateReady(staged));
            }
            Ok(None) => {}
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
            Ok(Err(err)) => {
                tracing::warn!(error = %err, "Applying staged update failed");
                ClusterBridgeEvent::AppUpdateApplyFailed {
                    message: err.to_string(),
                }
            }
            Err(err) => {
                tracing::warn!(error = %err, "Update apply task panicked");
                ClusterBridgeEvent::AppUpdateApplyFailed {
                    message: err.to_string(),
                }
            }
        };
        let _ = event_tx.send(event);
    });
}
