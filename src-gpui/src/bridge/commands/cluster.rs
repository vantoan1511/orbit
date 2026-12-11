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
        ClusterBridgeCommand::SwitchCluster { cluster_id } => {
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
                        outcome,
                        clusters,
                        profile,
                    });
                }
                Ok(outcome) => {
                    let profile = guard.get_user_profile();
                    let _ = event_tx.send(ClusterBridgeEvent::ClusterUnreachable {
                        outcome,
                        clusters,
                        profile,
                    });
                }
                Err(message) => {
                    let _ = event_tx.send(ClusterBridgeEvent::ConnectionError {
                        cluster_id: Some(cluster_id),
                        message,
                        clusters,
                    });
                }
            }
        }
        ClusterBridgeCommand::ReconnectActiveCluster => {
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
                        outcome,
                        clusters,
                        profile,
                    });
                }
                Ok(outcome) => {
                    let profile = guard.get_user_profile();
                    let _ = event_tx.send(ClusterBridgeEvent::ClusterUnreachable {
                        outcome,
                        clusters,
                        profile,
                    });
                }
                Err(message) => {
                    let _ = event_tx.send(ClusterBridgeEvent::ConnectionError {
                        cluster_id: active_id,
                        message,
                        clusters,
                    });
                }
            }
        }
        ClusterBridgeCommand::DisconnectCluster => {
            tracker.cancel_all();
            close_pod_terminals(tracker, event_tx);
            stop_all_active_port_forwards(manager).await;
            let mut guard = manager.write().await;
            let outcome = guard.disconnect_active_cluster();
            let clusters = guard.get_clusters();
            let _ = event_tx.send(ClusterBridgeEvent::ClusterDisconnected {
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
        ClusterBridgeCommand::SaveEnableExperienceFeatures { enabled } => {
            let mut guard = manager.write().await;
            guard.config.update_enable_experience_features(enabled);
            persist_settings_target(
                &guard.config,
                SettingsSaveTarget::ExperienceFeatures,
                "experience features toggle",
                event_tx,
            );
        }
        ClusterBridgeCommand::CheckAppUpdate { current_version } => {
            let tx = event_tx.clone();
            let download_version = current_version.clone();
            tokio::spawn(async move {
                if let Ok(Some(info)) =
                    orbit_core::releases::check_latest_release(&current_version).await
                {
                    let _ = tx.send(ClusterBridgeEvent::AppUpdateAvailable(info));
                }
            });
            app_update::spawn_background_download(download_version, event_tx.clone());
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
        ClusterBridgeCommand::AddCluster(request) => {
            let mut guard = manager.write().await;
            match guard.register_kubeconfig(request).await {
                Ok(outcome) => {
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
        other => return Some(other),
    }
    None
}

fn persist_settings_target(
    config: &orbit_core::config::OrbitConfig,
    target: SettingsSaveTarget,
    context: &str,
    event_tx: &mpsc::UnboundedSender<ClusterBridgeEvent>,
) {
    match config.save() {
        Ok(()) => {
            let _ = event_tx.send(ClusterBridgeEvent::SettingsSaved { target });
        }
        Err(message) => {
            tracing::warn!(context = %context, error = %message, "Failed to persist settings");
            let _ = event_tx.send(ClusterBridgeEvent::SettingsSaveFailed { target, message });
        }
    }
}
