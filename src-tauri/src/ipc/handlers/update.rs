use std::sync::Arc;
use serde_json::Value;
use tokio::sync::Mutex;
use crate::ipc::bridge::{Bridge, WsWriter};
use crate::ipc::events::{OrbitEvent, UpdateInstallFailureCode};
use crate::updater::{InstallerLaunchError, InstallerLauncher, ShellInstallerLauncher};
use super::utils::get_string;

#[derive(Debug)]
pub enum LaunchOutcome {
    Proceed,
    Abort(OrbitEvent),
}

pub const MSG_ELEVATION_DENIED: &str = "Update cancelled — administrator permission was not granted";
pub const UPDATE_READY_GRACE_PERIOD_MS: u64 = 500;

pub fn resolve_launch_outcome(res: Result<(), InstallerLaunchError>) -> LaunchOutcome {
    match res {
        Ok(()) => LaunchOutcome::Proceed,
        Err(InstallerLaunchError::ElevationDenied) => {
            LaunchOutcome::Abort(OrbitEvent::UpdateInstallFailed {
                code: UpdateInstallFailureCode::ElevationDenied,
                message: MSG_ELEVATION_DENIED.to_string(),
            })
        }
        Err(InstallerLaunchError::Failed { detail, .. }) => {
            LaunchOutcome::Abort(OrbitEvent::UpdateInstallFailed {
                code: UpdateInstallFailureCode::LaunchFailed,
                message: format!("Failed to launch installer: {}", detail),
            })
        }
    }
}

pub fn validate_update_target(
    current_version: &str,
    target_version: &str,
) -> Result<(), String> {
    orbit_core::updater::validate_update_target(current_version, target_version)
        .map_err(|err| err.to_string())
}

pub fn validate_update_request(
    current_version: &str,
    target_version: &str,
    download_url: &str,
) -> Result<(), String> {
    orbit_core::updater::validate_update_request(current_version, target_version, download_url)
        .map_err(|err| err.to_string())
}

pub fn check_for_updates(
    _data: Option<Value>,
    writer: Arc<Mutex<WsWriter>>,
    token: String,
) {
    tokio::spawn(async move {
        let current_engine = env!("CARGO_PKG_VERSION");

        tracing::info!(current_version = %current_engine, "Checking for updates via native updater engine");

        let check_res = crate::updater::UpdateManifest::fetch_from_github(current_engine).await;

        match check_res {
            Ok(Some((manifest, has_update))) => {
                tracing::info!(has_update = has_update, version = %manifest.version, "Update check finished");
                let _ = Bridge::send_event(
                    &writer,
                    &token,
                    &OrbitEvent::UpdateCheckFinished {
                        has_update,
                        manifest,
                    },
                ).await;
            }
            Ok(None) => {
                tracing::info!("No update available or check skipped");
                let _ = Bridge::send_event(
                    &writer,
                    &token,
                    &OrbitEvent::UpdateCheckFinished {
                        has_update: false,
                        manifest: crate::updater::UpdateManifest {
                            version: current_engine.to_string(),
                            url: String::new(),
                            release_notes: None,
                        },
                    },
                ).await;
            }
            Err(e) => {
                tracing::error!(error = ?e, "Failed to check for updates");
                let _ = Bridge::send_event(
                    &writer,
                    &token,
                    &OrbitEvent::ErrorOccurred {
                        message: format!("Failed to check for updates: {}", e),
                    },
                ).await;
            }
        }
    });
}

pub fn extract_target_version(data: &Option<Value>, fallback: &str) -> String {
    get_string(data, "version").unwrap_or_else(|| fallback.to_string())
}

pub fn apply_update(
    data: Option<Value>,
    writer: Arc<Mutex<WsWriter>>,
    token: String,
) {
    apply_update_with_launcher(data, writer, token, Arc::new(ShellInstallerLauncher));
}

pub fn apply_update_with_launcher(
    data: Option<Value>,
    writer: Arc<Mutex<WsWriter>>,
    token: String,
    launcher: Arc<dyn InstallerLauncher>,
) {
    tokio::spawn(async move {
        let url = get_string(&data, "url");
        let current_engine = env!("CARGO_PKG_VERSION");
        let target_version = extract_target_version(&data, current_engine);
            
        if let Some(url) = url {
            if !crate::updater::is_trusted_update_url(&url) {
                tracing::error!(download_url = %url, "Untrusted update download URL rejected");
                let _ = Bridge::send_event(
                    &writer,
                    &token,
                    &OrbitEvent::ErrorOccurred {
                        message: "Untrusted update URL rejected".to_string(),
                    },
                ).await;
                return;
            }

            if let Err(message) = validate_update_request(current_engine, &target_version, &url) {
                tracing::warn!(
                    current_version = %current_engine,
                    target_version = %target_version,
                    download_url = %url,
                    "Blocked direct update across mandatory bridge version"
                );
                let _ = Bridge::send_event(
                    &writer,
                    &token,
                    &OrbitEvent::UpdateInstallFailed {
                        code: UpdateInstallFailureCode::LaunchFailed,
                        message,
                    },
                ).await;
                return;
            }

            tracing::info!(download_url = %url, target_version = %target_version, "Applying update");
            let (tx, mut rx) = tokio::sync::mpsc::channel(100);
            let writer_clone = writer.clone();
            let token_clone = token.clone();
            
            tokio::spawn(async move {
                while let Some(progress) = rx.recv().await {
                    let _ = Bridge::send_event(
                        &writer_clone,
                        &token_clone,
                        &OrbitEvent::UpdateDownloadProgress {
                            component: "app".to_string(),
                            progress_percentage: progress,
                        },
                    ).await;
                }
            });

            // Download installer directly using atomic .part staging
            let download_res = crate::updater::UpdateManifest::download_installer(&url, &target_version, Some(tx)).await;

            match download_res {
                Ok(installer_path) => {
                    tracing::info!(installer_path = ?installer_path, "Installer downloaded, launching setup");

                    let launch_res = tokio::task::spawn_blocking(move || {
                        launcher.launch(&installer_path)
                    })
                    .await
                    .unwrap_or_else(|e| {
                        Err(InstallerLaunchError::Failed {
                            os_code: None,
                            detail: format!("Task join error: {}", e),
                        })
                    });

                    match resolve_launch_outcome(launch_res) {
                        LaunchOutcome::Proceed => {
                            tracing::info!("Installer spawned successfully; notifying and exiting Orbit for upgrade");
                            let _ = Bridge::send_event(
                                &writer,
                                &token,
                                &OrbitEvent::UpdateReady {
                                    component: "app".to_string(),
                                },
                            ).await;
                            // Give websocket bridge time to send UpdateReady event before exit
                            tokio::time::sleep(std::time::Duration::from_millis(UPDATE_READY_GRACE_PERIOD_MS)).await;
                            std::process::exit(0);
                        }
                        LaunchOutcome::Abort(event) => {
                            tracing::warn!(?event, "Installer launch failed or aborted");
                            let _ = Bridge::send_event(&writer, &token, &event).await;
                        }
                    }
                }
                Err(e) => {
                    tracing::error!(error = ?e, "Failed to download update installer");
                    let _ = Bridge::send_event(
                        &writer,
                        &token,
                        &OrbitEvent::ErrorOccurred {
                            message: format!("Failed to download update: {}", e),
                        },
                    ).await;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_extract_target_version_with_explicit_version() {
        let payload = Some(json!({
            "url": "https://example.com/Orbit_0.14.9_x64-setup.exe",
            "version": "0.14.9"
        }));
        let version = extract_target_version(&payload, "0.14.8");
        assert_eq!(version, "0.14.9");
    }

    #[test]
    fn test_extract_target_version_fallback_to_current() {
        let payload = Some(json!({
            "url": "https://example.com/Orbit_0.14.9_x64-setup.exe"
        }));
        let version = extract_target_version(&payload, "0.14.8");
        assert_eq!(version, "0.14.8");
    }

    struct FakeLauncher {
        result: std::sync::Mutex<Result<(), InstallerLaunchError>>,
    }

    impl InstallerLauncher for FakeLauncher {
        fn launch(&self, _path: &std::path::Path) -> Result<(), InstallerLaunchError> {
            self.result.lock().unwrap().clone()
        }
    }

    #[test]
    fn test_launch_outcome_ok_proceeds() {
        let outcome = resolve_launch_outcome(Ok(()));
        assert!(matches!(outcome, LaunchOutcome::Proceed));
    }

    #[test]
    fn test_launch_outcome_elevation_denied() {
        let outcome = resolve_launch_outcome(Err(InstallerLaunchError::ElevationDenied));
        match outcome {
            LaunchOutcome::Abort(OrbitEvent::UpdateInstallFailed { code, message }) => {
                assert_eq!(code, UpdateInstallFailureCode::ElevationDenied);
                assert!(message.to_lowercase().contains("administrator permission"));
            }
            other => panic!("Expected Abort(UpdateInstallFailed), got {:?}", other),
        }
    }

    #[test]
    fn test_launch_outcome_failed_includes_detail() {
        let outcome = resolve_launch_outcome(Err(InstallerLaunchError::Failed {
            os_code: Some(740),
            detail: "The requested operation requires elevation.".to_string(),
        }));
        match outcome {
            LaunchOutcome::Abort(OrbitEvent::UpdateInstallFailed { code, message }) => {
                assert_eq!(code, UpdateInstallFailureCode::LaunchFailed);
                assert!(message.contains("The requested operation requires elevation."));
            }
            other => panic!("Expected Abort(UpdateInstallFailed), got {:?}", other),
        }
    }

    #[test]
    fn test_fake_launcher_injection_seam() {
        let fake = FakeLauncher {
            result: std::sync::Mutex::new(Err(InstallerLaunchError::ElevationDenied)),
        };
        let res = fake.launch(std::path::Path::new("dummy.exe"));
        assert_eq!(res, Err(InstallerLaunchError::ElevationDenied));
    }

    #[test]
    fn test_validate_update_target_rejects_v1_from_below_bridge() {
        let err = validate_update_target("0.20.3", "1.0.0")
            .expect_err("direct upgrade from 0.20.3 to 1.0.0 must be rejected");
        assert!(
            err.contains("v0.20.9"),
            "error message should mention bridge tag v0.20.9, got: {err}"
        );
    }

    #[test]
    fn test_validate_update_target_allows_bridge_and_v1_from_bridge() {
        assert_eq!(validate_update_target("0.20.3", "0.20.9"), Ok(()));
        assert_eq!(validate_update_target("0.20.9", "1.0.0"), Ok(()));
    }

    #[test]
    fn test_validate_update_request_rejects_v1_url_even_when_version_omitted() {
        let v1_url = "https://github.com/vantoan1511/orbit/releases/download/v1.0.0/orbit-native-1.0.0-windows-x64.exe";
        let err = validate_update_request("0.20.3", "0.20.3", v1_url)
            .expect_err("v1.0.0 download URL must be blocked for below-bridge client");
        assert!(err.contains("v0.20.9"));

        let bridge_url = "https://github.com/vantoan1511/orbit/releases/download/v0.20.9/Orbit_0.20.9_x64-setup.exe";
        assert_eq!(
            validate_update_request("0.20.3", "0.20.9", bridge_url),
            Ok(())
        );
        assert_eq!(
            validate_update_request("0.20.9", "1.0.0", v1_url),
            Ok(())
        );
    }
}
