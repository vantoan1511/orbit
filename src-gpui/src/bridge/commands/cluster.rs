use std::sync::Arc;

use orbit_core::kubernetes::manager::KubeManager;
use orbit_core::kubernetes::port_forward::stop_all_active_port_forwards;
use tokio::sync::{RwLock, mpsc};

use super::super::*;
use super::app_update;
use crate::state::{ClusterBridgeCommand, ClusterBridgeEvent, SettingsSaveTarget};

fn close_pod_terminals(
    tracker: &mut BridgeTaskTracker,
    event_tx: &mpsc::UnboundedSender<ClusterBridgeEvent>,
) {
    for session_id in tracker.terminals.close_all_pod_sessions() {
        let _ = event_tx.send(ClusterBridgeEvent::TerminalClosed {
            session_id,
            exit_code: None,
        });
    }
}

pub(super) async fn handle(
    cmd: ClusterBridgeCommand,
    manager: &Arc<RwLock<KubeManager>>,
    event_tx: &mpsc::UnboundedSender<ClusterBridgeEvent>,
    tracker: &mut BridgeTaskTracker,
) -> Option<ClusterBridgeCommand> {
    match cmd {
        ClusterBridgeCommand::LoadContexts | ClusterBridgeCommand::RefreshClusters => {
            let guard = manager.read().await;
            let clusters = guard.get_clusters();
            let kubeconfig_error = guard.kubeconfig_load_error().map(ToString::to_string);
            let _ = event_tx.send(ClusterBridgeEvent::ContextsLoaded {
                clusters,
                kubeconfig_error,
            });
        }
        ClusterBridgeCommand::SwitchCluster {
            cluster_id,
            generation,
        } => {
            tracker.cancel_all();
            close_pod_terminals(tracker, event_tx);
            stop_all_active_port_forwards(manager).await;
            let mut guard = manager.write().await;
            let result = guard.switch_context_with_status(&cluster_id).await;
            let clusters = guard.get_clusters();
            match result {
                Ok(outcome) if outcome.healthy => {
                    let profile = guard.get_user_profile();
                    let _ = event_tx.send(ClusterBridgeEvent::ClusterConnected {
                        generation,
                        outcome,
                        clusters,
                        profile,
                    });
                }
                Ok(outcome) => {
                    let profile = guard.get_user_profile();
                    let _ = event_tx.send(ClusterBridgeEvent::ClusterUnreachable {
                        generation,
                        outcome,
                        clusters,
                        profile,
                    });
                }
                Err(message) => {
                    let _ = event_tx.send(ClusterBridgeEvent::ConnectionError {
                        generation,
                        cluster_id: Some(cluster_id),
                        message,
                        clusters,
                    });
                }
            }
        }
        ClusterBridgeCommand::ReconnectActiveCluster { generation } => {
            tracker.cancel_all();
            close_pod_terminals(tracker, event_tx);
            stop_all_active_port_forwards(manager).await;
            let mut guard = manager.write().await;
            let active_id = guard.active_context.clone();
            let result = guard.reconnect_active_cluster().await;
            let clusters = guard.get_clusters();
            match result {
                Ok(outcome) if outcome.healthy => {
                    let profile = guard.get_user_profile();
                    let _ = event_tx.send(ClusterBridgeEvent::ClusterConnected {
                        generation,
                        outcome,
                        clusters,
                        profile,
                    });
                }
                Ok(outcome) => {
                    let profile = guard.get_user_profile();
                    let _ = event_tx.send(ClusterBridgeEvent::ClusterUnreachable {
                        generation,
                        outcome,
                        clusters,
                        profile,
                    });
                }
                Err(message) => {
                    let _ = event_tx.send(ClusterBridgeEvent::ConnectionError {
                        generation,
                        cluster_id: active_id,
                        message,
                        clusters,
                    });
                }
            }
        }
        ClusterBridgeCommand::DisconnectCluster { generation } => {
            tracker.cancel_all();
            close_pod_terminals(tracker, event_tx);
            stop_all_active_port_forwards(manager).await;
            let mut guard = manager.write().await;
            let outcome = guard.disconnect_active_cluster();
            let clusters = guard.get_clusters();
            let _ = event_tx.send(ClusterBridgeEvent::ClusterDisconnected {
                generation,
                previous_cluster_id: outcome.previous_context,
                clusters,
            });
        }
        ClusterBridgeCommand::SaveNamespaceSelection {
            cluster_id,
            view_id,
            namespaces,
        } => {
            let mut guard = manager.write().await;
            if let Err(err) = guard.config.set_selected_namespaces_for_cluster_view(
                &cluster_id,
                &view_id,
                namespaces,
            ) {
                tracing::warn!(
                    cluster_id = %cluster_id,
                    view_id = %view_id,
                    error = %err,
                    "Failed to persist selected namespaces"
                );
            }
        }
        ClusterBridgeCommand::SaveWorkspaceTabs {
            cluster_id,
            open_tabs,
            active_tab,
        } => {
            let mut guard = manager.write().await;
            if let Err(err) =
                guard
                    .config
                    .set_workspace_tabs_for_cluster(&cluster_id, open_tabs, active_tab)
            {
                tracing::warn!(
                    cluster_id = %cluster_id,
                    error = %err,
                    "Failed to persist workspace tabs"
                );
            }
        }
        ClusterBridgeCommand::SaveTableConfig { table_id, config } => {
            let mut guard = manager.write().await;
            guard.config.update_table_config(&table_id, config);
            persist_settings_target(
                &guard.config,
                SettingsSaveTarget::TableConfig,
                &format!("table config ({table_id})"),
                event_tx,
            );
        }
        ClusterBridgeCommand::SaveClusterTableFilters {
            cluster_id,
            table_id,
            filters,
        } => {
            let mut guard = manager.write().await;
            guard
                .config
                .update_cluster_table_filters(&cluster_id, &table_id, filters);
            persist_settings_target(
                &guard.config,
                SettingsSaveTarget::ClusterTableFilters,
                &format!("cluster table filters ({cluster_id}/{table_id})"),
                event_tx,
            );
        }
        ClusterBridgeCommand::SaveThemePreset { preset } => {
            let mut guard = manager.write().await;
            guard.config.update_theme_preset(&preset);
            persist_settings_target(
                &guard.config,
                SettingsSaveTarget::ThemePreset,
                "theme preset",
                event_tx,
            );
        }
        ClusterBridgeCommand::SaveThemeMode { mode } => {
            let mut guard = manager.write().await;
            guard.config.update_theme_mode(&mode);
            persist_settings_target(
                &guard.config,
                SettingsSaveTarget::ThemeMode,
                "theme mode",
                event_tx,
            );
        }
        ClusterBridgeCommand::SaveMaxLogFiles { max_log_files } => {
            let mut guard = manager.write().await;
            guard.config.update_max_log_files(max_log_files);
            if persist_settings_target(
                &guard.config,
                SettingsSaveTarget::MaxLogFiles,
                "max log files",
                event_tx,
            ) {
                orbit_core::logger::cleanup_default_logs(max_log_files);
            }
        }
        ClusterBridgeCommand::SaveCustomKubeconfigPaths { paths } => {
            let mut guard = manager.write().await;
            guard.config.update_custom_kubeconfig_paths(paths);
            if persist_settings_target(
                &guard.config,
                SettingsSaveTarget::CustomKubeconfigPaths,
                "custom kubeconfig paths",
                event_tx,
            ) {
                guard.reload_kubeconfigs();
                let clusters = guard.get_clusters();
                let kubeconfig_error = guard.kubeconfig_load_error().map(ToString::to_string);
                let _ = event_tx.send(ClusterBridgeEvent::ContextsLoaded {
                    clusters,
                    kubeconfig_error,
                });
            }
        }
        ClusterBridgeCommand::SaveAutoCheckUpdates { enabled } => {
            let mut guard = manager.write().await;
            guard.config.update_auto_check_updates(enabled);
            persist_settings_target(
                &guard.config,
                SettingsSaveTarget::AutoCheckUpdates,
                "auto check updates",
                event_tx,
            );
        }
        ClusterBridgeCommand::SaveLaunchOnStartup { enabled } => {
            match orbit_core::autostart::service()
                .and_then(|svc| svc.set_enabled(enabled).map(|_| svc.status_snapshot()))
            {
                Ok(status) => {
                    let mut guard = manager.write().await;
                    guard.config.update_launch_on_startup(enabled);
                    if persist_settings_target(
                        &guard.config,
                        SettingsSaveTarget::LaunchOnStartup,
                        "launch on startup",
                        event_tx,
                    ) {
                        let _ = event_tx.send(ClusterBridgeEvent::AutostartStatusUpdated { status });
                    }
                }
                Err(err) => {
                    let _ = event_tx.send(ClusterBridgeEvent::SettingsSaveFailed {
                        target: SettingsSaveTarget::LaunchOnStartup,
                        message: format!("Failed to update launch on startup: {err}"),
                    });
                }
            }
        }
        ClusterBridgeCommand::SaveCloseToTray { enabled } => {
            let mut guard = manager.write().await;
            guard.config.update_close_to_tray(enabled);
            persist_settings_target(
                &guard.config,
                SettingsSaveTarget::CloseToTray,
                "close to tray",
                event_tx,
            );
        }
        ClusterBridgeCommand::SaveDefaultTerminalShell { shell } => {
            let mut guard = manager.write().await;
            guard.config.update_default_terminal_shell(&shell);
            persist_settings_target(
                &guard.config,
                SettingsSaveTarget::DefaultTerminalShell,
                "default terminal shell",
                event_tx,
            );
        }
        ClusterBridgeCommand::SaveMonoFontFamily { font_family } => {
            let mut guard = manager.write().await;
            guard.config.update_mono_font_family(&font_family);
            persist_settings_target(
                &guard.config,
                SettingsSaveTarget::MonoFontFamily,
                "monospace font family",
                event_tx,
            );
        }
        ClusterBridgeCommand::SaveNotificationPreferences { preferences } => {
            let mut guard = manager.write().await;
            guard.config.update_notification_preferences(preferences);
            persist_settings_target(
                &guard.config,
                SettingsSaveTarget::NotificationPreferences,
                "notification preferences",
                event_tx,
            );
        }
        ClusterBridgeCommand::SaveProxySettings { settings } => {
            let mut guard = manager.write().await;
            guard.config.update_proxy_settings(settings);
            persist_settings_target(
                &guard.config,
                SettingsSaveTarget::ProxySettings,
                "proxy settings",
                event_tx,
            );
        }
        ClusterBridgeCommand::SaveKeyboardShortcuts { shortcuts } => {
            let mut guard = manager.write().await;
            guard.config.update_keyboard_shortcuts(shortcuts);
            persist_settings_target(
                &guard.config,
                SettingsSaveTarget::KeyboardShortcuts,
                "keyboard shortcuts",
                event_tx,
            );
        }
        ClusterBridgeCommand::SaveClusterCustomization {
            cluster_id,
            customization,
        } => {
            let mut guard = manager.write().await;
            guard
                .config
                .set_cluster_customization(&cluster_id, customization);
            if persist_settings_target(
                &guard.config,
                SettingsSaveTarget::ClusterCustomization,
                "cluster customization",
                event_tx,
            ) {
                let clusters = guard.get_clusters();
                let kubeconfig_error = guard.kubeconfig_load_error().map(ToString::to_string);
                let _ = event_tx.send(ClusterBridgeEvent::ContextsLoaded {
                    clusters,
                    kubeconfig_error,
                });
            }
        }
        ClusterBridgeCommand::CheckAppUpdate {
            current_version,
            manual,
        } => {
            app_update::spawn_check_and_download(current_version, manual, event_tx.clone());
        }
        ClusterBridgeCommand::ApplyStagedUpdate { staged } => {
            app_update::spawn_apply(staged, event_tx.clone());
        }
        ClusterBridgeCommand::DismissBanner { banner_id } => {
            let mut guard = manager.write().await;
            if let Err(err) = guard.config.set_banner_dismissed(&banner_id) {
                tracing::warn!(
                    banner_id = %banner_id,
                    error = %err,
                    "Failed to persist dismissed banner"
                );
            }
        }
        ClusterBridgeCommand::SetLastSeenVersion { version } => {
            let mut guard = manager.write().await;
            if let Err(err) = guard.config.set_last_seen_version(&version) {
                tracing::warn!(
                    version = %version,
                    error = %err,
                    "Failed to persist lastSeenVersion"
                );
            }
        }
        ClusterBridgeCommand::FetchReleaseNotes {
            request_seq,
            current_version,
            previous_version,
        } => {
            app_update::spawn_fetch_release_notes(
                request_seq,
                current_version,
                previous_version,
                event_tx.clone(),
            );
        }
        ClusterBridgeCommand::AddCluster(request) => {
            let will_switch = request.switch_context;
            let result = {
                let mut guard = manager.write().await;
                guard.register_kubeconfig(request).await
            };
            match result {
                Ok(outcome) => {
                    if will_switch && outcome.switch_outcome.is_some() {
                        tracker.cancel_all();
                        close_pod_terminals(tracker, event_tx);
                        stop_all_active_port_forwards(manager).await;
                    }
                    let _ = event_tx.send(ClusterBridgeEvent::ClusterAdded {
                        added_contexts: outcome.added_contexts,
                        clusters: outcome.clusters,
                        switch_outcome: outcome.switch_outcome,
                        profile: outcome.profile,
                    });
                }
                Err(message) => {
                    let _ = event_tx.send(ClusterBridgeEvent::AddClusterFailed { message });
                }
            }
        }
        ClusterBridgeCommand::LoadClusterEditDetails { cluster_id } => {
            let result = {
                let guard = manager.read().await;
                guard.get_cluster_edit_details(&cluster_id)
            };
            match result {
                Ok(details) => {
                    let _ = event_tx.send(ClusterBridgeEvent::ClusterEditDetailsLoaded { details });
                }
                Err(message) => {
                    let _ = event_tx.send(ClusterBridgeEvent::ClusterEditDetailsFailed {
                        cluster_id,
                        message,
                    });
                }
            }
        }
        ClusterBridgeCommand::UpdateCluster(request) => {
            let cluster_id = request.cluster_id.clone();
            let result = {
                let mut guard = manager.write().await;
                guard.update_cluster(request).await
            };
            match result {
                Ok(outcome) => {
                    if outcome.reconnected {
                        tracker.cancel_all();
                        close_pod_terminals(tracker, event_tx);
                        stop_all_active_port_forwards(manager).await;
                    }
                    let _ = event_tx.send(ClusterBridgeEvent::ClusterUpdated(outcome));
                }
                Err(message) => {
                    let _ = event_tx.send(ClusterBridgeEvent::ClusterUpdateFailed {
                        cluster_id,
                        message,
                    });
                }
            }
        }
        other => return Some(other),
    }
    None
}

fn persist_settings_target(
    config: &orbit_core::config::OrbitConfig,
    target: SettingsSaveTarget,
    context: &str,
    event_tx: &mpsc::UnboundedSender<ClusterBridgeEvent>,
) -> bool {
    match config.save() {
        Ok(()) => {
            let _ = event_tx.send(ClusterBridgeEvent::SettingsSaved { target });
            true
        }
        Err(message) => {
            tracing::warn!(context = %context, error = %message, "Failed to persist settings");
            let _ = event_tx.send(ClusterBridgeEvent::SettingsSaveFailed { target, message });
            false
        }
    }
}
