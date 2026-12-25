use orbit_core::updater::{
    ApplyOutcome, ShellInstallerLauncher, StagedUpdate, UpdateCandidate, UpdaterError,
    apply_update, check_for_update, default_staging_dir, download_and_verify,
    fetch_release_notes_for_version, relaunch,
};
use tokio::sync::mpsc;

use crate::state::ClusterBridgeEvent;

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
            // Intentionally release before relaunch (even if relaunch fails) so the replaced
            // binary can become primary immediately or be started manually by the user.
            crate::single_instance::release_active_guard();
            relaunch(&target_exe).map_err(|err| (err, true))
        }
        ApplyOutcome::InstallerLaunched { .. } => Ok(()),
    }
}

/// Checks for a newer release and stages the artifact in the background, emitting lifecycle
/// events back to the UI with `manual` preserved so startup checks remain silent on up-to-date
/// or error outcomes.
pub(super) fn spawn_check_and_download(
    current_version: String,
    manual: bool,
    event_tx: mpsc::UnboundedSender<ClusterBridgeEvent>,
) {
    if orbit_core::updater::detect_install_channel().is_store_managed() {
        return;
    }
    tokio::spawn(async move {
        let candidate = match check_for_update(&current_version).await {
            Ok(Some((candidate, true))) => candidate,
            Ok(_) => {
                let _ = event_tx.send(ClusterBridgeEvent::AppUpdateUpToDate {
                    current_version,
                    manual,
                });
                return;
            }
            Err(err) => {
                tracing::warn!(error = %err, manual, "App update check failed");
                let _ = event_tx.send(ClusterBridgeEvent::AppUpdateCheckFailed {
                    message: err.to_string(),
                    manual,
                });
                return;
            }
        };

        let _ = event_tx.send(ClusterBridgeEvent::AppUpdateDownloading {
            version: candidate.version.clone(),
        });

        match download_candidate(&candidate).await {
            Ok(staged) => {
                let _ = event_tx.send(ClusterBridgeEvent::AppUpdateReady { staged, manual });
            }
            Err(err) => {
                tracing::warn!(error = %err, manual, "App update download failed");
                let _ = event_tx.send(ClusterBridgeEvent::AppUpdateCheckFailed {
                    message: err.to_string(),
                    manual,
                });
            }
        }
    });
}

pub(super) fn spawn_fetch_release_notes(
    request_seq: u64,
    current_version: String,
    previous_version: Option<String>,
    event_tx: mpsc::UnboundedSender<ClusterBridgeEvent>,
) {
    tokio::spawn(async move {
        let notes = match fetch_release_notes_for_version(
            &current_version,
            previous_version.as_deref(),
        )
        .await
        {
            Ok(notes) => notes,
            Err(err) => {
                tracing::warn!(
                    version = %current_version,
                    error = %err,
                    "Failed to fetch GitHub release notes"
                );
                None
            }
        };
        let _ = event_tx.send(ClusterBridgeEvent::ReleaseNotesLoaded { request_seq, notes });
    });
}

pub(super) fn spawn_apply(
    staged: StagedUpdate,
    event_tx: mpsc::UnboundedSender<ClusterBridgeEvent>,
) {
    if orbit_core::updater::detect_install_channel().is_store_managed() {
        return;
    }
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
