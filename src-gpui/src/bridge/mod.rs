use std::sync::Arc;
use std::time::Duration;

use orbit_core::kubernetes::kubeconfig_watcher::{
    KUBECONFIG_WATCH_DEBOUNCE, KubeconfigWatcherHandle,
};
use orbit_core::kubernetes::manager::{
    ActiveContextSyncChange, KubeManager, KubeconfigSyncOutcome, PooledContextSyncChange,
};
use tokio::sync::{RwLock, mpsc};

use crate::state::{ClusterBridgeCommand, ClusterBridgeEvent};

mod commands;
mod log_stream;
mod port_forward;
mod tasks;
mod watchers;

pub use commands::*;
pub use log_stream::*;
use port_forward::*;
pub use tasks::*;
pub use watchers::*;

pub const WATCH_CHANNEL_CAPACITY: usize = 64;
pub const WATCH_BRIDGE_COALESCE_INTERVAL: Duration = Duration::from_millis(150);
const WATCHER_GIVE_UP_CHECK_INTERVAL: Duration = Duration::from_secs(5);
pub const LOG_BRIDGE_FLUSH_INTERVAL: Duration = Duration::from_millis(16);
pub const LOG_BRIDGE_MAX_BATCH_LINES: usize = 1_000;
const BRIDGE_PORT_FORWARD_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);
const BRIDGE_RUNTIME_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);

pub(crate) async fn handle_kubeconfig_file_change(
    manager: &Arc<RwLock<KubeManager>>,
    event_tx: &mpsc::UnboundedSender<ClusterBridgeEvent>,
    tracker: &mut BridgeTaskTracker,
) {
    let outcome = {
        let mut guard = manager.write().await;
        guard.reload_kubeconfigs_live()
    };

    match outcome {
        KubeconfigSyncOutcome::NoChange => {}
        KubeconfigSyncOutcome::TransientError { errors } => {
            tracing::warn!(
                ?errors,
                "Ignoring transient kubeconfig read/parse error during live sync"
            );
        }
        KubeconfigSyncOutcome::Updated {
            active_change,
            pooled_changes,
            ..
        } => {
            let mut refreshed_background_clusters = Vec::new();
            let mut removed_background_clusters = Vec::new();

            for change in pooled_changes {
                match change {
                    PooledContextSyncChange::CredentialsOrEndpointChanged { context_name } => {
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
                                    &context_name,
                                )
                                .await
                            }
                            None => Err("No kubeconfig loaded".to_string()),
                        };
                        let (replaced, marked_unhealthy) = {
                            let mut guard = manager.write().await;
                            match probe_result {
                                Ok((client, outcome)) => {
                                    let did_replace = guard.replace_pooled_client_preserving_seq(
                                        &context_name,
                                        client,
                                        &outcome,
                                    );
                                    (did_replace, false)
                                }
                                Err(err) => {
                                    tracing::warn!(
                                        context = %context_name,
                                        error = %err,
                                        "Failed to refresh background pooled client after kubeconfig update"
                                    );
                                    guard.mark_cluster_unhealthy(&context_name);
                                    (false, true)
                                }
                            }
                        };
                        if replaced || marked_unhealthy {
                            tracker.resource_watchers.stop_cluster(&context_name);
                            refreshed_background_clusters.push(context_name);
                        }
                    }
                    PooledContextSyncChange::Removed { context_name } => {
                        commands::cluster::disconnect_cluster_resources(
                            manager,
                            tracker,
                            &context_name,
                            event_tx,
                        )
                        .await;
                        manager.write().await.disconnect_cluster(&context_name);
                        removed_background_clusters.push(context_name);
                    }
                }
            }

            match active_change {
                ActiveContextSyncChange::CredentialsOrEndpointChanged { context_name } => {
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
                                &context_name,
                            )
                            .await
                        }
                        None => Err("No kubeconfig loaded".to_string()),
                    };

                    let (active_refresh, refresh_error, clusters, profile, client_replaced) = {
                        let mut guard = manager.write().await;
                        let (refresh, err, replaced) = match probe_result {
                            Ok((client, outcome)) => {
                                if guard.active_context.as_deref() == Some(context_name.as_str()) {
                                    guard.register_pooled_connection(
                                        context_name.clone(),
                                        client,
                                        &outcome,
                                        true,
                                    );
                                    (Some(outcome), None, true)
                                } else {
                                    // User switched or disconnected while probing.
                                    (None, None, false)
                                }
                            }
                            Err(err) => {
                                tracing::warn!(
                                    context = %context_name,
                                    error = %err,
                                    "Failed to refresh active client after kubeconfig update"
                                );
                                (None, Some(err), false)
                            }
                        };
                        (
                            refresh,
                            err,
                            guard.get_clusters(),
                            Some(guard.get_user_profile()),
                            replaced,
                        )
                    };
                    // Only stop resource watchers for the refreshed cluster when its client was
                    // actually replaced so a failed rebuild never stops watchers permanently.
                    if client_replaced {
                        tracker.resource_watchers.stop_cluster(&context_name);
                    }
                    let _ = event_tx.send(ClusterBridgeEvent::KubeconfigLiveSynced {
                        clusters,
                        active_context_name: Some(context_name),
                        active_refresh,
                        refresh_error,
                        profile,
                        active_context_removed: false,
                        clear_kubeconfig_error: true,
                        refreshed_background_clusters,
                        removed_background_clusters,
                    });
                }
                ActiveContextSyncChange::Removed { context_name } => {
                    let (clusters, profile) = {
                        let guard = manager.read().await;
                        (guard.get_clusters(), Some(guard.get_user_profile()))
                    };
                    let _ = event_tx.send(ClusterBridgeEvent::KubeconfigLiveSynced {
                        clusters,
                        active_context_name: Some(context_name),
                        active_refresh: None,
                        refresh_error: None,
                        profile,
                        active_context_removed: true,
                        clear_kubeconfig_error: true,
                        refreshed_background_clusters,
                        removed_background_clusters,
                    });
                }
                ActiveContextSyncChange::Unchanged | ActiveContextSyncChange::None => {
                    let (clusters, active_context_name, profile) = {
                        let guard = manager.read().await;
                        let active = guard.active_context.clone();
                        let prof = active.as_ref().map(|_| guard.get_user_profile());
                        (guard.get_clusters(), active, prof)
                    };
                    let _ = event_tx.send(ClusterBridgeEvent::KubeconfigLiveSynced {
                        clusters,
                        active_context_name,
                        active_refresh: None,
                        refresh_error: None,
                        profile,
                        active_context_removed: false,
                        clear_kubeconfig_error: true,
                        refreshed_background_clusters,
                        removed_background_clusters,
                    });
                }
            }
        }
    }
}

pub(crate) async fn shutdown_bridge_resources(
    manager: &Arc<RwLock<KubeManager>>,
    tracker: &mut BridgeTaskTracker,
) {
    tracker.cancel_all();
    tracker.terminals.close_all();
    if tokio::time::timeout(
        BRIDGE_PORT_FORWARD_SHUTDOWN_TIMEOUT,
        orbit_core::kubernetes::port_forward::stop_all_active_port_forwards(manager),
    )
    .await
    .is_err()
    {
        tracing::warn!(
            timeout_secs = BRIDGE_PORT_FORWARD_SHUTDOWN_TIMEOUT.as_secs(),
            "Timed out stopping active port forwards during bridge shutdown"
        );
    }
}
pub struct ClusterBridge {
    pub command_tx: mpsc::UnboundedSender<ClusterBridgeCommand>,
    pub event_rx: mpsc::UnboundedReceiver<ClusterBridgeEvent>,
}

pub struct ClusterBridgeWorkerEndpoints {
    pub command_rx: mpsc::UnboundedReceiver<ClusterBridgeCommand>,
    pub event_tx: mpsc::UnboundedSender<ClusterBridgeEvent>,
}

pub fn create_cluster_bridge_channels() -> (ClusterBridge, ClusterBridgeWorkerEndpoints) {
    let (command_tx, command_rx) = mpsc::unbounded_channel::<ClusterBridgeCommand>();
    let (event_tx, event_rx) = mpsc::unbounded_channel::<ClusterBridgeEvent>();
    (
        ClusterBridge {
            command_tx,
            event_rx,
        },
        ClusterBridgeWorkerEndpoints {
            command_rx,
            event_tx,
        },
    )
}

pub fn spawn_cluster_bridge_thread(
    endpoints: ClusterBridgeWorkerEndpoints,
) -> Option<std::thread::JoinHandle<()>> {
    let ClusterBridgeWorkerEndpoints {
        mut command_rx,
        event_tx,
    } = endpoints;
    let thread_event_tx = event_tx.clone();

    let spawn_res = std::thread::Builder::new()
        .name("orbit-gpui-kube-bridge".to_string())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(err) => {
                    tracing::error!(error = %err, "Failed to create Tokio runtime for GPUI bridge");
                    let _ = thread_event_tx.send(ClusterBridgeEvent::ConnectionError {
                        generation: 0,
                        cluster_id: None,
                        message: format!("Failed to start background Tokio runtime: {err}"),
                        clusters: Vec::new(),
                    });
                    return;
                }
            };

            rt.block_on(async move {
                let manager = Arc::new(RwLock::new(KubeManager::new().await));
                let mut tracker = BridgeTaskTracker::default();
                handle_bridge_command_with_tracker(
                    ClusterBridgeCommand::LoadContexts,
                    &manager,
                    &thread_event_tx,
                    &mut tracker,
                )
                .await;

                let initial_paths = manager.read().await.watched_kubeconfig_paths();
                let (watcher, mut watcher_rx) = match KubeconfigWatcherHandle::start(
                    initial_paths,
                    KUBECONFIG_WATCH_DEBOUNCE,
                ) {
                    Ok((handle, rx)) => (Some(handle), Some(rx)),
                    Err(err) => {
                        tracing::warn!(
                            error = %err,
                            "Failed to start kubeconfig file watcher; live sync disabled"
                        );
                        (None, None)
                    }
                };

                loop {
                    tokio::select! {
                        maybe_cmd = command_rx.recv() => {
                            let Some(cmd) = maybe_cmd else {
                                break;
                            };
                            if matches!(cmd, ClusterBridgeCommand::Shutdown) {
                                break;
                            }
                            let refresh_watched_paths = matches!(
                                &cmd,
                                ClusterBridgeCommand::SaveCustomKubeconfigPaths { .. }
                                    | ClusterBridgeCommand::AddCluster(_)
                            );
                            handle_bridge_command_with_tracker(
                                cmd,
                                &manager,
                                &thread_event_tx,
                                &mut tracker,
                            )
                            .await;
                            if refresh_watched_paths
                                && let Some(ref handle) = watcher
                            {
                                let next_paths = manager.read().await.watched_kubeconfig_paths();
                                handle.update_paths(next_paths);
                            }
                        }
                        Some(()) = async {
                            match watcher_rx.as_mut() {
                                Some(rx) => rx.recv().await,
                                None => std::future::pending().await,
                            }
                        } => {
                            handle_kubeconfig_file_change(
                                &manager,
                                &thread_event_tx,
                                &mut tracker,
                            )
                            .await;
                        }
                    }
                }
                drop(watcher);
                shutdown_bridge_resources(&manager, &mut tracker).await;
            });
            rt.shutdown_timeout(BRIDGE_RUNTIME_SHUTDOWN_TIMEOUT);
        });

    match spawn_res {
        Ok(handle) => Some(handle),
        Err(err) => {
            tracing::error!(error = %err, "Failed to spawn GPUI kube bridge thread");
            let _ = event_tx.send(ClusterBridgeEvent::ConnectionError {
                generation: 0,
                cluster_id: None,
                message: format!("Failed to spawn background bridge thread: {err}"),
                clusters: Vec::new(),
            });
            None
        }
    }
}

#[allow(dead_code)]
pub fn start_cluster_bridge() -> ClusterBridge {
    let (bridge, endpoints) = create_cluster_bridge_channels();
    spawn_cluster_bridge_thread(endpoints);
    bridge
}

#[cfg(test)]
#[path = "../tests/bridge.rs"]
mod tests;
