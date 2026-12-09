use std::sync::Arc;

use orbit_core::kubernetes::manager::KubeManager;
use orbit_core::kubernetes::port_forward::stop_all_active_port_forwards;
use tokio::sync::{RwLock, mpsc};

use super::super::*;
use crate::state::{ClusterBridgeCommand, ClusterBridgeEvent};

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
            if let Err(message) = guard.config.save() {
                tracing::warn!(table_id = %table_id, error = %message, "Failed to persist table config");
                let _ = event_tx.send(ClusterBridgeEvent::SettingsSaveFailed { message });
            }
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
            if let Err(message) = guard.config.save() {
                tracing::warn!(
                    cluster_id = %cluster_id,
                    table_id = %table_id,
                    error = %message,
                    "Failed to persist cluster table filters"
                );
                let _ = event_tx.send(ClusterBridgeEvent::SettingsSaveFailed { message });
            }
        }
        ClusterBridgeCommand::SaveThemeMode { mode } => {
            let mut guard = manager.write().await;
            guard.config.update_theme_mode(&mode);
            if let Err(message) = guard.config.save() {
                tracing::warn!(error = %message, "Failed to persist theme mode");
                let _ = event_tx.send(ClusterBridgeEvent::SettingsSaveFailed { message });
            }
        }
        ClusterBridgeCommand::SaveEnableExperienceFeatures { enabled } => {
            let mut guard = manager.write().await;
            guard.config.update_enable_experience_features(enabled);
            if let Err(message) = guard.config.save() {
                tracing::warn!(error = %message, "Failed to persist experience features toggle");
                let _ = event_tx.send(ClusterBridgeEvent::SettingsSaveFailed { message });
            }
        }
        ClusterBridgeCommand::CheckAppUpdate { current_version } => {
            let tx = event_tx.clone();
            tokio::spawn(async move {
                if let Ok(Some(info)) =
                    orbit_core::releases::check_latest_release(&current_version).await
                {
                    let _ = tx.send(ClusterBridgeEvent::AppUpdateAvailable(info));
                }
            });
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
