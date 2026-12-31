use std::sync::Arc;

use orbit_core::kubernetes::manager::{DEFAULT_MAX_CONCURRENT_CLUSTERS, KubeManager};
use orbit_core::kubernetes::port_forward::stop_cluster_port_forwards;
use tokio::sync::{RwLock, mpsc};

use super::super::*;
use super::app_update;
use crate::state::{ClusterBridgeCommand, ClusterBridgeEvent, SettingsSaveTarget};

fn close_pod_terminals_for_cluster(
    tracker: &mut BridgeTaskTracker,
    cluster_id: &str,
    event_tx: &mpsc::UnboundedSender<ClusterBridgeEvent>,
) {
    for session_id in tracker.terminals.close_pod_sessions_for_cluster(cluster_id) {
        let _ = event_tx.send(ClusterBridgeEvent::TerminalClosed {
            session_id,
            exit_code: None,
        });
    }
}

pub(crate) async fn disconnect_cluster_resources(
    manager: &Arc<RwLock<KubeManager>>,
    tracker: &mut BridgeTaskTracker,
    cluster_id: &str,
    event_tx: &mpsc::UnboundedSender<ClusterBridgeEvent>,
) {
    tracker.cancel_cluster(cluster_id);
    close_pod_terminals_for_cluster(tracker, cluster_id, event_tx);
    stop_cluster_port_forwards(manager, cluster_id).await;
}

async fn maybe_evict_lru_cluster(
    manager: &Arc<RwLock<KubeManager>>,
    tracker: &mut BridgeTaskTracker,
    event_tx: &mpsc::UnboundedSender<ClusterBridgeEvent>,
) -> Option<String> {
    let candidate = {
        let guard = manager.read().await;
        guard.select_lru_eviction_candidate(DEFAULT_MAX_CONCURRENT_CLUSTERS, |id| {
            tracker.terminals.has_pod_sessions_for_cluster(id)
        })
    };
    let evicted_id = candidate?;
    disconnect_cluster_resources(manager, tracker, &evicted_id, event_tx).await;
    let mut guard = manager.write().await;
    guard.disconnect_cluster(&evicted_id);
    Some(evicted_id)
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
            // Fast path: reuse an already-connected healthy pooled connection.
            let reused = {
                let mut guard = manager.write().await;
                guard.activate_pooled_context(&cluster_id).map(|outcome| {
                    let clusters = guard.get_clusters();
                    let profile = guard.get_user_profile();
                    (outcome, clusters, profile)
                })
            };
            if let Some((outcome, clusters, profile)) = reused {
                let _ = event_tx.send(ClusterBridgeEvent::ClusterConnected {
                    generation,
                    outcome,
                    clusters,
                    profile,
                    reused_connection: true,
                    evicted_cluster_id: None,
                });
                return None;
            }

            // Cold path: clone kubeconfig/proxy without holding the lock across network awaits.
            let snapshot = {
                let guard = manager.read().await;
                guard
                    .kubeconfig
                    .clone()
                    .map(|cfg| (cfg, guard.config.proxy_settings()))
            };
            let probe_result = match snapshot {
                Some((cfg, proxy_settings)) => {
                    KubeManager::build_client_and_probe_for_context(
                        cfg,
                        &proxy_settings,
                        &cluster_id,
                    )
                    .await
                }
                None => Err("No kubeconfig loaded".to_string()),
            };

            match probe_result {
                Ok((client, outcome)) if outcome.healthy => {
                    {
                        let mut guard = manager.write().await;
                        guard.register_pooled_connection(cluster_id.clone(), client, &outcome, true);
                    }
                    let evicted_cluster_id =
                        maybe_evict_lru_cluster(manager, tracker, event_tx).await;
                    let (clusters, profile) = {
                        let guard = manager.read().await;
                        (guard.get_clusters(), guard.get_user_profile())
                    };
                    let _ = event_tx.send(ClusterBridgeEvent::ClusterConnected {
                        generation,
                        outcome,
                        clusters,
                        profile,
                        reused_connection: false,
                        evicted_cluster_id,
                    });
                }
                Ok((client, outcome)) => {
                    let (clusters, profile) = {
                        let mut guard = manager.write().await;
                        guard.register_pooled_connection(cluster_id.clone(), client, &outcome, true);
                        (guard.get_clusters(), guard.get_user_profile())
                    };
                    let _ = event_tx.send(ClusterBridgeEvent::ClusterUnreachable {
                        generation,
                        outcome,
                        clusters,
                        profile,
                    });
                }
                Err(message) => {
                    let clusters = manager.read().await.get_clusters();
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
            let active_id = manager.read().await.active_context.clone();
            if let Some(ref cid) = active_id {
                disconnect_cluster_resources(manager, tracker, cid, event_tx).await;
            }
            let snapshot = {
                let guard = manager.read().await;
                guard
                    .kubeconfig
                    .clone()
                    .map(|cfg| (cfg, guard.config.proxy_settings()))
            };
            let result = match (active_id.as_deref(), snapshot) {
                (Some(cid), Some((cfg, proxy_settings))) => {
                    KubeManager::build_client_and_probe_for_context(cfg, &proxy_settings, cid).await
                }
                (None, _) => Err("No active cluster selected".to_string()),
                (Some(_), None) => Err("No kubeconfig loaded".to_string()),
            };
            match (active_id, result) {
                (Some(cid), Ok((client, outcome))) if outcome.healthy => {
                    let (clusters, profile) = {
                        let mut guard = manager.write().await;
                        guard.register_pooled_connection(cid, client, &outcome, true);
                        (guard.get_clusters(), guard.get_user_profile())
                    };
                    let _ = event_tx.send(ClusterBridgeEvent::ClusterConnected {
                        generation,
                        outcome,
                        clusters,
                        profile,
                        reused_connection: false,
                        evicted_cluster_id: None,
                    });
                }
                (Some(cid), Ok((client, outcome))) => {
                    let (clusters, profile) = {
                        let mut guard = manager.write().await;
                        guard.register_pooled_connection(cid, client, &outcome, true);
                        (guard.get_clusters(), guard.get_user_profile())
                    };
                    let _ = event_tx.send(ClusterBridgeEvent::ClusterUnreachable {
                        generation,
                        outcome,
                        clusters,
                        profile,
                    });
                }
                (cid, Err(message)) => {
                    let clusters = manager.read().await.get_clusters();
                    let _ = event_tx.send(ClusterBridgeEvent::ConnectionError {
                        generation,
                        cluster_id: cid,
                        message,
                        clusters,
                    });
                }
                (None, Ok(_)) => {}
            }
        }
        ClusterBridgeCommand::DisconnectCluster {
            cluster_id,
            generation,
        } => {
            let target_id = match cluster_id {
                Some(id) => Some(id),
                None => manager.read().await.active_context.clone(),
            };
            if let Some(ref tid) = target_id {
                disconnect_cluster_resources(manager, tracker, tid, event_tx).await;
            }
            let (outcome, clusters, next_active_profile) = {
                let mut guard = manager.write().await;
                let outcome = match target_id.as_deref() {
                    Some(tid) => guard.disconnect_cluster(tid),
                    None => guard.disconnect_active_cluster(),
                };
                let clusters = guard.get_clusters();
                let next_profile = outcome
                    .next_active_context
                    .as_deref()
                    .map(|ctx| guard.user_profile_for_context(Some(ctx)));
                (outcome, clusters, next_profile)
            };
            let _ = event_tx.send(ClusterBridgeEvent::ClusterDisconnected {
                generation,
                previous_cluster_id: outcome.previous_context,
                next_active_cluster_id: outcome.next_active_context,
                next_active_profile,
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
        ClusterBridgeCommand::SaveGlassPreferences { preferences } => {
            let mut guard = manager.write().await;
            guard.config.update_glass_preferences(preferences);
            persist_settings_target(
                &guard.config,
                SettingsSaveTarget::GlassPreferences,
                "glass appearance",
                event_tx,
            );
        }
        ClusterBridgeCommand::SaveMotionPreferences { preferences } => {
            let mut guard = manager.write().await;
            guard.config.update_motion_preferences(preferences);
            persist_settings_target(
                &guard.config,
                SettingsSaveTarget::MotionPreferences,
                "motion preferences",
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
            let result = {
                let mut guard = manager.write().await;
                guard.register_kubeconfig(request).await
            };
            match result {
                Ok(outcome) => {
                    if outcome
                        .switch_outcome
                        .as_ref()
                        .is_some_and(|switch| switch.healthy)
                        && let Some(evicted_id) =
                            maybe_evict_lru_cluster(manager, tracker, event_tx).await
                    {
                        let (clusters_after, next_active, next_profile) = {
                            let guard = manager.read().await;
                            let next = guard.active_context.clone();
                            let prof = next
                                .as_deref()
                                .map(|ctx| guard.user_profile_for_context(Some(ctx)));
                            (guard.get_clusters(), next, prof)
                        };
                        let _ = event_tx.send(ClusterBridgeEvent::ClusterDisconnected {
                            generation: 0,
                            previous_cluster_id: Some(evicted_id),
                            next_active_cluster_id: next_active,
                            next_active_profile: next_profile,
                            clusters: clusters_after,
                        });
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
                        disconnect_cluster_resources(manager, tracker, &cluster_id, event_tx).await;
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
