use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use k8s_openapi::api::admissionregistration::v1::{
    MutatingWebhookConfiguration, ValidatingWebhookConfiguration,
};
use k8s_openapi::api::apps::v1::{DaemonSet, Deployment, ReplicaSet, StatefulSet};
use k8s_openapi::api::autoscaling::v2::HorizontalPodAutoscaler;
use k8s_openapi::api::batch::v1::{CronJob, Job};
use k8s_openapi::api::core::v1::{
    ConfigMap, Endpoints, Event, LimitRange, Namespace, Node, PersistentVolume,
    PersistentVolumeClaim, Pod, ResourceQuota, Secret, Service,
};
use k8s_openapi::api::networking::v1::{Ingress, NetworkPolicy};
use k8s_openapi::api::storage::v1::StorageClass;
use orbit_core::kubernetes::batch::{
    execute_trigger_cronjob, fetch_cronjobs, fetch_jobs, map_cronjob, map_job,
};
use orbit_core::kubernetes::configmaps::{fetch_configmaps, format_configmap};
use orbit_core::kubernetes::delete::{execute_delete_resource, format_target_label};
use orbit_core::kubernetes::events::{fetch_events, format_event};
use orbit_core::kubernetes::hpa::{fetch_hpas, map_hpa};
use orbit_core::kubernetes::ingresses::{fetch_ingresses, map_ingress};
use orbit_core::kubernetes::logs::{
    LogStreamMessage, resolve_workload_pods, select_streamable_pods, stream_pod_logs,
};
use orbit_core::kubernetes::manager::KubeManager;
use orbit_core::kubernetes::metrics::poll_pod_metrics_typed;
use orbit_core::kubernetes::models::{ContainerImageInfo, PolicyInfo};
use orbit_core::kubernetes::namespaces::{fetch_namespaces, map_namespace};
use orbit_core::kubernetes::nodes::{fetch_nodes, map_node};
use orbit_core::kubernetes::overview::fetch_cluster_overview;
use orbit_core::kubernetes::policies::{
    fetch_admission_webhooks, fetch_network_policies, fetch_pod_security_policies, fetch_policies,
    fetch_resource_quotas_and_limits, format_limit_range, format_mut_webhook,
    format_network_policy, format_pod_security_namespace, format_resource_quota,
    format_val_webhook,
};
use orbit_core::kubernetes::port_forward::{
    PortForwardLifecycleEvent, PortForwardRequest, get_persisted_for_cluster,
    restore_cluster_port_forwards, start_port_forward_tunnel, stop_all_active_port_forwards,
    stop_cluster_port_forwards, stop_port_forward_tunnel,
};
use orbit_core::kubernetes::secrets::{fetch_secrets, format_secret};
use orbit_core::kubernetes::services::{extract_endpoints_summary, fetch_services, map_service};
use orbit_core::kubernetes::storage::{
    fetch_pvcs, fetch_pvs, fetch_storage_classes, format_pv, format_pvc, format_storage_class,
};
use orbit_core::kubernetes::storage_overview::fetch_storage_overview;
use orbit_core::kubernetes::watch_health::{WATCHER_GIVE_UP_AFTER, WatcherHealthTracker};
use orbit_core::kubernetes::watchers::{
    TypedWatcherContext, watch_resource_typed, watch_resource_typed_filtered,
};
use orbit_core::kubernetes::workloads::{
    execute_restart_pod, execute_restart_resource, execute_scale_resource,
    execute_update_images_resource, fetch_daemonsets, fetch_deployments, fetch_pods,
    fetch_replicasets, fetch_statefulsets, map_daemonset, map_deployment, map_pod, map_replicaset,
    map_statefulset,
};
use orbit_core::kubernetes::workloads_overview::fetch_workloads_overview;
use tokio::sync::{RwLock, mpsc, watch};

use crate::state::{
    ClusterBridgeCommand, ClusterBridgeEvent, LogLineChunk, ResourceWatchPayload,
    WatchResourceKind, WorkloadActionKind,
};

pub const WATCH_CHANNEL_CAPACITY: usize = 64;
const WATCHER_GIVE_UP_CHECK_INTERVAL: Duration = Duration::from_secs(5);
pub const LOG_BRIDGE_FLUSH_INTERVAL: Duration = Duration::from_millis(16);
pub const LOG_BRIDGE_MAX_BATCH_LINES: usize = 1_000;

fn push_log_chunk(
    pending: &mut Vec<LogLineChunk>,
    pending_lines: &mut usize,
    pod: String,
    container: String,
    lines: Vec<String>,
) {
    if lines.is_empty() {
        return;
    }
    *pending_lines += lines.len();
    if let Some(last) = pending.last_mut()
        && last.pod == pod
        && last.container == container
    {
        last.lines.extend(lines);
        return;
    }
    pending.push(LogLineChunk {
        pod,
        container,
        lines,
    });
}

fn flush_pending_log_chunks(
    pending: &mut Vec<LogLineChunk>,
    pending_lines: &mut usize,
    event_tx: &mpsc::UnboundedSender<ClusterBridgeEvent>,
    cluster_id: &str,
    stream_id: u64,
) {
    if pending.is_empty() {
        return;
    }
    let chunks = std::mem::take(pending);
    *pending_lines = 0;
    let _ = event_tx.send(ClusterBridgeEvent::LogLinesBatch {
        cluster_id: cluster_id.to_string(),
        stream_id,
        chunks,
    });
}

pub async fn forward_log_stream_messages(
    cluster_id: String,
    stream_id: u64,
    mut msg_rx: mpsc::UnboundedReceiver<LogStreamMessage>,
    event_tx: mpsc::UnboundedSender<ClusterBridgeEvent>,
) {
    let mut pending: Vec<LogLineChunk> = Vec::new();
    let mut pending_lines: usize = 0;
    let mut flush_tick = tokio::time::interval(LOG_BRIDGE_FLUSH_INTERVAL);
    flush_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            biased;
            maybe_msg = msg_rx.recv() => {
                let Some(msg) = maybe_msg else {
                    break;
                };
                match msg {
                    LogStreamMessage::Lines { pod, container, lines } => {
                        push_log_chunk(&mut pending, &mut pending_lines, pod, container, lines);
                        if pending_lines >= LOG_BRIDGE_MAX_BATCH_LINES {
                            flush_pending_log_chunks(
                                &mut pending,
                                &mut pending_lines,
                                &event_tx,
                                &cluster_id,
                                stream_id,
                            );
                        }
                    }
                    LogStreamMessage::SystemNotice { pod, container, message } => {
                        push_log_chunk(&mut pending, &mut pending_lines, pod, container, vec![message]);
                        if pending_lines >= LOG_BRIDGE_MAX_BATCH_LINES {
                            flush_pending_log_chunks(
                                &mut pending,
                                &mut pending_lines,
                                &event_tx,
                                &cluster_id,
                                stream_id,
                            );
                        }
                    }
                    LogStreamMessage::Error { message, .. } => {
                        flush_pending_log_chunks(
                            &mut pending,
                            &mut pending_lines,
                            &event_tx,
                            &cluster_id,
                            stream_id,
                        );
                        let _ = event_tx.send(ClusterBridgeEvent::LogStreamStatus {
                            cluster_id: cluster_id.clone(),
                            stream_id,
                            message,
                            is_error: true,
                        });
                    }
                    LogStreamMessage::Ended { .. } => {}
                }
            }
            _ = flush_tick.tick(), if !pending.is_empty() => {
                flush_pending_log_chunks(
                    &mut pending,
                    &mut pending_lines,
                    &event_tx,
                    &cluster_id,
                    stream_id,
                );
            }
        }
    }

    flush_pending_log_chunks(
        &mut pending,
        &mut pending_lines,
        &event_tx,
        &cluster_id,
        stream_id,
    );
    let _ = event_tx.send(ClusterBridgeEvent::LogStreamEnded {
        cluster_id,
        stream_id,
    });
}

pub struct ClusterBridge {
    pub command_tx: mpsc::UnboundedSender<ClusterBridgeCommand>,
    pub event_rx: mpsc::UnboundedReceiver<ClusterBridgeEvent>,
}

#[derive(Default)]
pub struct ActiveLogStream {
    cancel_txs: Vec<tokio::sync::oneshot::Sender<()>>,
    abort_handles: Vec<tokio::task::AbortHandle>,
}

#[derive(Default)]
pub struct LogStreamRegistry {
    streams: HashMap<u64, ActiveLogStream>,
}

impl LogStreamRegistry {
    pub fn register(
        &mut self,
        stream_id: u64,
        cancel_txs: Vec<tokio::sync::oneshot::Sender<()>>,
        abort_handles: Vec<tokio::task::AbortHandle>,
    ) {
        self.stop(stream_id);
        self.streams.insert(
            stream_id,
            ActiveLogStream {
                cancel_txs,
                abort_handles,
            },
        );
    }

    pub fn stop(&mut self, stream_id: u64) {
        if let Some(active) = self.streams.remove(&stream_id) {
            for tx in active.cancel_txs {
                let _ = tx.send(());
            }
            for handle in active.abort_handles {
                handle.abort();
            }
        }
    }

    pub fn stop_all(&mut self) {
        let keys: Vec<u64> = self.streams.keys().copied().collect();
        for stream_id in keys {
            self.stop(stream_id);
        }
    }

    #[cfg(test)]
    pub fn active_count(&self) -> usize {
        self.streams.len()
    }
}

pub struct ActiveResourceWatcher {
    cancel_tx: watch::Sender<bool>,
    abort_handles: Vec<tokio::task::AbortHandle>,
}

impl ActiveResourceWatcher {
    pub fn new(cancel_tx: watch::Sender<bool>, abort_handles: Vec<tokio::task::AbortHandle>) -> Self {
        Self {
            cancel_tx,
            abort_handles,
        }
    }

    fn stop(self) {
        let _ = self.cancel_tx.send(true);
        for handle in self.abort_handles {
            handle.abort();
        }
    }
}

#[derive(Default)]
pub struct ResourceWatcherRegistry {
    cluster_id: Option<String>,
    generation: u64,
    watchers: HashMap<WatchResourceKind, ActiveResourceWatcher>,
    health_tracker: Option<Arc<WatcherHealthTracker>>,
    cluster_cancel_tx: Option<watch::Sender<bool>>,
    watch_tx: Option<mpsc::Sender<ResourceWatchPayload>>,
    forwarder_handle: Option<tokio::task::AbortHandle>,
    give_up_handle: Option<tokio::task::AbortHandle>,
}

impl ResourceWatcherRegistry {
    pub fn sync<F>(
        &mut self,
        cluster_id: &str,
        generation: u64,
        desired: &[WatchResourceKind],
        mut spawn_kind: F,
    ) where
        F: FnMut(WatchResourceKind) -> ActiveResourceWatcher,
    {
        if self.cluster_id.as_deref() != Some(cluster_id) || self.generation != generation {
            self.stop_all();
            self.cluster_id = Some(cluster_id.to_string());
            self.generation = generation;
        }

        let desired_set: HashSet<WatchResourceKind> = desired.iter().copied().collect();
        let to_remove: Vec<WatchResourceKind> = self
            .watchers
            .keys()
            .copied()
            .filter(|kind| !desired_set.contains(kind))
            .collect();
        for kind in to_remove {
            if let Some(active) = self.watchers.remove(&kind) {
                active.stop();
            }
        }

        for &kind in desired {
            self.watchers
                .entry(kind)
                .or_insert_with(|| spawn_kind(kind));
        }
    }

    fn ensure_cluster_session(
        &mut self,
        cluster_id: &str,
        generation: u64,
        event_tx: &mpsc::UnboundedSender<ClusterBridgeEvent>,
    ) -> (
        Arc<WatcherHealthTracker>,
        mpsc::Sender<ResourceWatchPayload>,
        watch::Receiver<bool>,
    ) {
        if self.cluster_id.as_deref() != Some(cluster_id) || self.generation != generation {
            self.stop_all();
            self.cluster_id = Some(cluster_id.to_string());
            self.generation = generation;
        }

        if let (Some(tracker), Some(tx), Some(cancel_tx)) = (
            &self.health_tracker,
            &self.watch_tx,
            &self.cluster_cancel_tx,
        ) {
            return (tracker.clone(), tx.clone(), cancel_tx.subscribe());
        }

        let (watch_tx, mut watch_rx) =
            mpsc::channel::<ResourceWatchPayload>(WATCH_CHANNEL_CAPACITY);
        let (cluster_cancel_tx, mut cluster_cancel_rx) = watch::channel(false);
        let health_tracker =
            WatcherHealthTracker::new(WATCHER_GIVE_UP_AFTER, cluster_cancel_tx.clone());

        let fwd_event_tx = event_tx.clone();
        let fwd_cluster = cluster_id.to_string();
        let forwarder_handle = tokio::spawn(async move {
            loop {
                tokio::select! {
                    res = cluster_cancel_rx.changed() => {
                        if res.is_err() || *cluster_cancel_rx.borrow() {
                            break;
                        }
                    }
                    maybe_payload = watch_rx.recv() => {
                        let Some(payload) = maybe_payload else {
                            break;
                        };
                        if fwd_event_tx.send(ClusterBridgeEvent::ResourceWatchUpdated {
                            cluster_id: fwd_cluster.clone(),
                            generation,
                            payload,
                        }).is_err() {
                            break;
                        }
                    }
                }
            }
        })
        .abort_handle();

        let give_up_tracker = health_tracker.clone();
        let mut give_up_cancel = cluster_cancel_tx.subscribe();
        let give_up_handle = tokio::spawn(async move {
            let mut ticker = tokio::time::interval(WATCHER_GIVE_UP_CHECK_INTERVAL);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    res = give_up_cancel.changed() => {
                        if res.is_err() || *give_up_cancel.borrow() {
                            break;
                        }
                    }
                    _ = ticker.tick() => {
                        if give_up_tracker.check_give_up(Instant::now()).is_some() {
                            break;
                        }
                    }
                }
            }
        })
        .abort_handle();

        let watcher_cancel_rx = cluster_cancel_tx.subscribe();
        self.health_tracker = Some(health_tracker.clone());
        self.cluster_cancel_tx = Some(cluster_cancel_tx);
        self.watch_tx = Some(watch_tx.clone());
        self.forwarder_handle = Some(forwarder_handle);
        self.give_up_handle = Some(give_up_handle);
        (health_tracker, watch_tx, watcher_cancel_rx)
    }

    pub fn stop_all(&mut self) {
        for (_, active) in self.watchers.drain() {
            active.stop();
        }
        if let Some(tx) = self.cluster_cancel_tx.take() {
            let _ = tx.send(true);
        }
        if let Some(handle) = self.forwarder_handle.take() {
            handle.abort();
        }
        if let Some(handle) = self.give_up_handle.take() {
            handle.abort();
        }
        self.health_tracker = None;
        self.watch_tx = None;
        self.cluster_id = None;
        self.generation = 0;
    }

    #[cfg(test)]
    pub fn active_count(&self) -> usize {
        self.watchers.len()
    }

    #[cfg(test)]
    pub fn is_active(&self, kind: WatchResourceKind) -> bool {
        self.watchers.contains_key(&kind)
    }
}

#[derive(Default)]
pub struct BridgeTaskTracker {
    handles: Vec<tokio::task::AbortHandle>,
    pub log_streams: LogStreamRegistry,
    pub resource_watchers: ResourceWatcherRegistry,
}

impl BridgeTaskTracker {
    pub fn spawn<F>(&mut self, future: F)
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        self.handles.retain(|h| !h.is_finished());
        let handle = tokio::spawn(future).abort_handle();
        self.handles.push(handle);
    }

    pub fn cancel_all(&mut self) {
        for handle in self.handles.drain(..) {
            handle.abort();
        }
        self.log_streams.stop_all();
        self.resource_watchers.stop_all();
    }
}

#[cfg(test)]
pub async fn handle_bridge_command(
    cmd: ClusterBridgeCommand,
    manager: &Arc<RwLock<KubeManager>>,
    event_tx: &mpsc::UnboundedSender<ClusterBridgeEvent>,
) {
    let mut tracker = BridgeTaskTracker::default();
    handle_bridge_command_with_tracker(cmd, manager, event_tx, &mut tracker).await;
}

pub async fn handle_bridge_command_with_tracker(
    cmd: ClusterBridgeCommand,
    manager: &Arc<RwLock<KubeManager>>,
    event_tx: &mpsc::UnboundedSender<ClusterBridgeEvent>,
    tracker: &mut BridgeTaskTracker,
) {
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
            stop_all_active_port_forwards(manager).await;
            let mut guard = manager.write().await;
            let outcome = guard.disconnect_active_cluster();
            let clusters = guard.get_clusters();
            let _ = event_tx.send(ClusterBridgeEvent::ClusterDisconnected {
                previous_cluster_id: outcome.previous_context,
                clusters,
            });
        }
        ClusterBridgeCommand::LoadOverview {
            cluster_id,
            generation,
        } => {
            let (client, k8s_version) = {
                let guard = manager.read().await;
                let client = guard.active_client_for_context(&cluster_id);
                let k8s_version = guard.get_user_profile().k8s_version;
                (client, k8s_version)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    let summary = fetch_cluster_overview(&client, k8s_version).await;
                    let _ = tx.send(ClusterBridgeEvent::OverviewLoaded {
                        cluster_id,
                        generation,
                        summary,
                    });
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::OverviewLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadWorkloadsOverview {
            cluster_id,
            generation,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    let snapshot = fetch_workloads_overview(&client).await;
                    let _ = tx.send(ClusterBridgeEvent::WorkloadsOverviewLoaded {
                        cluster_id,
                        generation,
                        snapshot,
                    });
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::WorkloadsOverviewLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadNamespaces {
            cluster_id,
            generation,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match fetch_namespaces(&client).await {
                        Ok(namespaces) => {
                            let _ = tx.send(ClusterBridgeEvent::NamespacesLoaded {
                                cluster_id,
                                generation,
                                namespaces,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::NamespacesLoadFailed {
                                cluster_id,
                                generation,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::NamespacesLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadDeployments {
            cluster_id,
            generation,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match fetch_deployments(&client, None).await {
                        Ok(deployments) => {
                            let _ = tx.send(ClusterBridgeEvent::DeploymentsLoaded {
                                cluster_id,
                                generation,
                                deployments,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::DeploymentsLoadFailed {
                                cluster_id,
                                generation,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::DeploymentsLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadStatefulSets {
            cluster_id,
            generation,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match fetch_statefulsets(&client, None).await {
                        Ok(statefulsets) => {
                            let _ = tx.send(ClusterBridgeEvent::StatefulSetsLoaded {
                                cluster_id,
                                generation,
                                statefulsets,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::StatefulSetsLoadFailed {
                                cluster_id,
                                generation,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::StatefulSetsLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadReplicaSets {
            cluster_id,
            generation,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match fetch_replicasets(&client, None).await {
                        Ok(replicasets) => {
                            let _ = tx.send(ClusterBridgeEvent::ReplicaSetsLoaded {
                                cluster_id,
                                generation,
                                replicasets,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::ReplicaSetsLoadFailed {
                                cluster_id,
                                generation,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::ReplicaSetsLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadDaemonSets {
            cluster_id,
            generation,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match fetch_daemonsets(&client, None).await {
                        Ok(daemonsets) => {
                            let _ = tx.send(ClusterBridgeEvent::DaemonSetsLoaded {
                                cluster_id,
                                generation,
                                daemonsets,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::DaemonSetsLoadFailed {
                                cluster_id,
                                generation,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::DaemonSetsLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadJobs {
            cluster_id,
            generation,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match fetch_jobs(&client, None).await {
                        Ok(jobs) => {
                            let _ = tx.send(ClusterBridgeEvent::JobsLoaded {
                                cluster_id,
                                generation,
                                jobs,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::JobsLoadFailed {
                                cluster_id,
                                generation,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::JobsLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadCronJobs {
            cluster_id,
            generation,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match fetch_cronjobs(&client, None).await {
                        Ok(cronjobs) => {
                            let _ = tx.send(ClusterBridgeEvent::CronJobsLoaded {
                                cluster_id,
                                generation,
                                cronjobs,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::CronJobsLoadFailed {
                                cluster_id,
                                generation,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::CronJobsLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadPods {
            cluster_id,
            generation,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match fetch_pods(&client, None).await {
                        Ok(pods) => {
                            let _ = tx.send(ClusterBridgeEvent::PodsLoaded {
                                cluster_id,
                                generation,
                                pods,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::PodsLoadFailed {
                                cluster_id,
                                generation,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::PodsLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadServices {
            cluster_id,
            generation,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match fetch_services(&client, None).await {
                        Ok(services) => {
                            let _ = tx.send(ClusterBridgeEvent::ServicesLoaded {
                                cluster_id,
                                generation,
                                services,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::ServicesLoadFailed {
                                cluster_id,
                                generation,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::ServicesLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadIngresses {
            cluster_id,
            generation,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match fetch_ingresses(&client, None).await {
                        Ok(ingresses) => {
                            let _ = tx.send(ClusterBridgeEvent::IngressesLoaded {
                                cluster_id,
                                generation,
                                ingresses,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::IngressesLoadFailed {
                                cluster_id,
                                generation,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::IngressesLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadConfigMaps {
            cluster_id,
            generation,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match fetch_configmaps(&client, None).await {
                        Ok(configmaps) => {
                            let _ = tx.send(ClusterBridgeEvent::ConfigMapsLoaded {
                                cluster_id,
                                generation,
                                configmaps,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::ConfigMapsLoadFailed {
                                cluster_id,
                                generation,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::ConfigMapsLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadSecrets {
            cluster_id,
            generation,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match fetch_secrets(&client, None).await {
                        Ok(secrets) => {
                            let _ = tx.send(ClusterBridgeEvent::SecretsLoaded {
                                cluster_id,
                                generation,
                                secrets,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::SecretsLoadFailed {
                                cluster_id,
                                generation,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::SecretsLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadPersistentVolumes {
            cluster_id,
            generation,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match fetch_pvs(&client).await {
                        Ok(persistent_volumes) => {
                            let _ = tx.send(ClusterBridgeEvent::PersistentVolumesLoaded {
                                cluster_id,
                                generation,
                                persistent_volumes,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::PersistentVolumesLoadFailed {
                                cluster_id,
                                generation,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::PersistentVolumesLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadPersistentVolumeClaims {
            cluster_id,
            generation,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match fetch_pvcs(&client, None).await {
                        Ok(persistent_volume_claims) => {
                            let _ = tx.send(ClusterBridgeEvent::PersistentVolumeClaimsLoaded {
                                cluster_id,
                                generation,
                                persistent_volume_claims,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::PersistentVolumeClaimsLoadFailed {
                                cluster_id,
                                generation,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::PersistentVolumeClaimsLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadStorageOverview {
            cluster_id,
            generation,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    let snapshot = fetch_storage_overview(&client).await;
                    let _ = tx.send(ClusterBridgeEvent::StorageOverviewLoaded {
                        cluster_id,
                        generation,
                        snapshot,
                    });
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::StorageOverviewLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadNetworkPolicies {
            cluster_id,
            generation,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match fetch_network_policies(&client, None).await {
                        Ok(network_policies) => {
                            let _ = tx.send(ClusterBridgeEvent::NetworkPoliciesLoaded {
                                cluster_id,
                                generation,
                                network_policies,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::NetworkPoliciesLoadFailed {
                                cluster_id,
                                generation,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::NetworkPoliciesLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadPodSecurity {
            cluster_id,
            generation,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match fetch_pod_security_policies(&client, None).await {
                        Ok(policies) => {
                            let _ = tx.send(ClusterBridgeEvent::PodSecurityLoaded {
                                cluster_id,
                                generation,
                                policies,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::PodSecurityLoadFailed {
                                cluster_id,
                                generation,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::PodSecurityLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadHpas {
            cluster_id,
            generation,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match fetch_hpas(&client, None).await {
                        Ok(hpas) => {
                            let _ = tx.send(ClusterBridgeEvent::HpasLoaded {
                                cluster_id,
                                generation,
                                hpas,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::HpasLoadFailed {
                                cluster_id,
                                generation,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::HpasLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadStorageClasses {
            cluster_id,
            generation,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match fetch_storage_classes(&client).await {
                        Ok(classes) => {
                            let _ = tx.send(ClusterBridgeEvent::StorageClassesLoaded {
                                cluster_id,
                                generation,
                                classes,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::StorageClassesLoadFailed {
                                cluster_id,
                                generation,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::StorageClassesLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadSecurityOverview {
            cluster_id,
            generation,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match fetch_policies(&client, None).await {
                        Ok(policies) => {
                            let _ = tx.send(ClusterBridgeEvent::SecurityOverviewLoaded {
                                cluster_id,
                                generation,
                                policies,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::SecurityOverviewLoadFailed {
                                cluster_id,
                                generation,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::SecurityOverviewLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadAdmissionWebhooks {
            cluster_id,
            generation,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match fetch_admission_webhooks(&client).await {
                        Ok(policies) => {
                            let _ = tx.send(ClusterBridgeEvent::AdmissionWebhooksLoaded {
                                cluster_id,
                                generation,
                                policies,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::AdmissionWebhooksLoadFailed {
                                cluster_id,
                                generation,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::AdmissionWebhooksLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadResourceQuotas {
            cluster_id,
            generation,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match fetch_resource_quotas_and_limits(&client, None).await {
                        Ok(policies) => {
                            let _ = tx.send(ClusterBridgeEvent::ResourceQuotasLoaded {
                                cluster_id,
                                generation,
                                policies,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::ResourceQuotasLoadFailed {
                                cluster_id,
                                generation,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::ResourceQuotasLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadNodes {
            cluster_id,
            generation,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match fetch_nodes(&client).await {
                        Ok(nodes) => {
                            let _ = tx.send(ClusterBridgeEvent::NodesLoaded {
                                cluster_id,
                                generation,
                                nodes,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::NodesLoadFailed {
                                cluster_id,
                                generation,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::NodesLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadEvents {
            cluster_id,
            generation,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match fetch_events(&client, None).await {
                        Ok(events) => {
                            let _ = tx.send(ClusterBridgeEvent::EventsLoaded {
                                cluster_id,
                                generation,
                                events,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::EventsLoadFailed {
                                cluster_id,
                                generation,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::EventsLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadResourceYaml {
            cluster_id,
            generation,
            kind,
            namespace,
            name,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match orbit_core::kubernetes::raw::fetch_resource_yaml(
                        &client,
                        namespace.as_deref(),
                        &kind,
                        &name,
                    )
                    .await
                    {
                        Ok(yaml) => {
                            let _ = tx.send(ClusterBridgeEvent::ResourceYamlLoaded {
                                cluster_id,
                                generation,
                                kind,
                                namespace,
                                name,
                                yaml,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::ResourceYamlLoadFailed {
                                cluster_id,
                                generation,
                                kind,
                                namespace,
                                name,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::ResourceYamlLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    kind,
                    namespace,
                    name,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadResourceForEdit {
            cluster_id,
            request_id,
            kind,
            namespace,
            name,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    let fetch_result = tokio::time::timeout(
                        orbit_core::kubernetes::raw::RESOURCE_YAML_FETCH_TIMEOUT,
                        orbit_core::kubernetes::raw::get_resource_raw(
                            &client,
                            namespace.as_deref(),
                            &kind,
                            &name,
                        ),
                    )
                    .await
                    .map_err(|_| {
                        format!(
                            "Timed out after {}s loading {kind} '{name}' for edit",
                            orbit_core::kubernetes::raw::RESOURCE_YAML_FETCH_TIMEOUT.as_secs()
                        )
                    })
                    .and_then(|res| {
                        res.map_err(|e| format!("Failed to load {kind} '{name}': {e}"))
                    });

                    match fetch_result {
                        Ok(raw_json) => {
                            match orbit_core::kubernetes::raw::format_raw_resource_yaml(&raw_json) {
                                Ok(yaml) => {
                                    let _ = tx.send(ClusterBridgeEvent::ResourceForEditLoaded {
                                        cluster_id,
                                        request_id,
                                        kind,
                                        namespace,
                                        name,
                                        raw_json,
                                        yaml,
                                    });
                                }
                                Err(message) => {
                                    let _ =
                                        tx.send(ClusterBridgeEvent::ResourceForEditLoadFailed {
                                            cluster_id,
                                            request_id,
                                            kind,
                                            namespace,
                                            name,
                                            message,
                                        });
                                }
                            }
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::ResourceForEditLoadFailed {
                                cluster_id,
                                request_id,
                                kind,
                                namespace,
                                name,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::ResourceForEditLoadFailed {
                    cluster_id: cluster_id.clone(),
                    request_id,
                    kind,
                    namespace,
                    name,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::ApplyResource {
            cluster_id,
            request_id,
            kind,
            namespace,
            name,
            raw_json,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    let target = format_target_label(namespace.as_deref(), &name);
                    match orbit_core::kubernetes::raw::apply_resource_with_timeout(
                        &client,
                        namespace.as_deref(),
                        &kind,
                        &name,
                        raw_json,
                    )
                    .await
                    {
                        Ok((updated_json, yaml)) => {
                            let _ = tx.send(ClusterBridgeEvent::ResourceApplied {
                                cluster_id,
                                request_id,
                                kind: kind.clone(),
                                namespace,
                                name,
                                raw_json: updated_json,
                                yaml,
                                message: format!("Updated {kind} '{target}'."),
                            });
                        }
                        Err((message, is_conflict)) => {
                            let _ = tx.send(ClusterBridgeEvent::ResourceApplyFailed {
                                cluster_id,
                                request_id,
                                kind,
                                namespace,
                                name,
                                message,
                                is_conflict,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::ResourceApplyFailed {
                    cluster_id: cluster_id.clone(),
                    request_id,
                    kind,
                    namespace,
                    name,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                    is_conflict: false,
                });
            }
        }
        ClusterBridgeCommand::CreateResource {
            cluster_id,
            request_id,
            kind,
            namespace,
            raw_json,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match orbit_core::kubernetes::raw::create_resource_with_timeout(
                        &client,
                        namespace.as_deref(),
                        &kind,
                        raw_json,
                    )
                    .await
                    {
                        Ok((created_json, yaml)) => {
                            let created_name = created_json
                                .get("metadata")
                                .and_then(|m| m.get("name"))
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or_default()
                                .to_string();
                            let created_ns = created_json
                                .get("metadata")
                                .and_then(|m| m.get("namespace"))
                                .and_then(serde_json::Value::as_str)
                                .map(ToString::to_string)
                                .or(namespace);
                            let target = format_target_label(created_ns.as_deref(), &created_name);
                            let _ = tx.send(ClusterBridgeEvent::ResourceCreated {
                                cluster_id,
                                request_id,
                                kind: kind.clone(),
                                namespace: created_ns,
                                name: created_name,
                                raw_json: created_json,
                                yaml,
                                message: format!("Created {kind} '{target}'."),
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::ResourceCreateFailed {
                                cluster_id,
                                request_id,
                                kind,
                                namespace,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::ResourceCreateFailed {
                    cluster_id: cluster_id.clone(),
                    request_id,
                    kind,
                    namespace,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::SaveNamespaceSelection {
            cluster_id,
            view_id,
            namespaces,
        } => {
            let mut guard = manager.write().await;
            if let Err(err) = guard
                .config
                .set_selected_namespaces_for_cluster_view(&cluster_id, &view_id, namespaces)
            {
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
        ClusterBridgeCommand::ScaleWorkload {
            cluster_id,
            namespace,
            kind,
            name,
            replicas,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match execute_scale_resource(&client, &namespace, &kind, &name, replicas).await
                    {
                        Ok(()) => {
                            let _ = tx.send(ClusterBridgeEvent::WorkloadActionSucceeded {
                                cluster_id,
                                action: WorkloadActionKind::Scale,
                                kind: kind.clone(),
                                namespace: namespace.clone(),
                                name: name.clone(),
                                message: format!(
                                    "Scaled {kind} '{namespace}/{name}' to {replicas} replica(s)."
                                ),
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::WorkloadActionFailed {
                                cluster_id,
                                action: WorkloadActionKind::Scale,
                                kind,
                                namespace,
                                name,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::WorkloadActionFailed {
                    cluster_id: cluster_id.clone(),
                    action: WorkloadActionKind::Scale,
                    kind,
                    namespace,
                    name,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::UpdateWorkloadImage {
            cluster_id,
            namespace,
            kind,
            name,
            container_name,
            image,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    let containers = vec![ContainerImageInfo {
                        name: container_name.clone(),
                        image: image.clone(),
                    }];
                    match execute_update_images_resource(
                        &client, &namespace, &kind, &name, containers,
                    )
                    .await
                    {
                        Ok(()) => {
                            let _ = tx.send(ClusterBridgeEvent::WorkloadActionSucceeded {
                                cluster_id,
                                action: WorkloadActionKind::UpdateImage,
                                kind: kind.clone(),
                                namespace: namespace.clone(),
                                name: name.clone(),
                                message: format!(
                                    "Updated {kind} '{namespace}/{name}' container '{container_name}' image to '{image}'."
                                ),
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::WorkloadActionFailed {
                                cluster_id,
                                action: WorkloadActionKind::UpdateImage,
                                kind,
                                namespace,
                                name,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::WorkloadActionFailed {
                    cluster_id: cluster_id.clone(),
                    action: WorkloadActionKind::UpdateImage,
                    kind,
                    namespace,
                    name,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::RestartWorkload {
            cluster_id,
            namespace,
            kind,
            name,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match execute_restart_resource(&client, &namespace, &kind, &name).await {
                        Ok(()) => {
                            let _ = tx.send(ClusterBridgeEvent::WorkloadActionSucceeded {
                                cluster_id,
                                action: WorkloadActionKind::Restart,
                                kind: kind.clone(),
                                namespace: namespace.clone(),
                                name: name.clone(),
                                message: format!(
                                    "Triggered rollout restart for {kind} '{namespace}/{name}'."
                                ),
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::WorkloadActionFailed {
                                cluster_id,
                                action: WorkloadActionKind::Restart,
                                kind,
                                namespace,
                                name,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::WorkloadActionFailed {
                    cluster_id: cluster_id.clone(),
                    action: WorkloadActionKind::Restart,
                    kind,
                    namespace,
                    name,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::RestartPod {
            cluster_id,
            namespace,
            name,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match execute_restart_pod(&client, &namespace, &name).await {
                        Ok(()) => {
                            let _ = tx.send(ClusterBridgeEvent::WorkloadActionSucceeded {
                                cluster_id,
                                action: WorkloadActionKind::RestartPod,
                                kind: "Pod".to_string(),
                                namespace: namespace.clone(),
                                name: name.clone(),
                                message: format!("Deleted Pod '{namespace}/{name}' for restart."),
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::WorkloadActionFailed {
                                cluster_id,
                                action: WorkloadActionKind::RestartPod,
                                kind: "Pod".to_string(),
                                namespace,
                                name,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::WorkloadActionFailed {
                    cluster_id: cluster_id.clone(),
                    action: WorkloadActionKind::RestartPod,
                    kind: "Pod".to_string(),
                    namespace,
                    name,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::TriggerCronJob {
            cluster_id,
            namespace,
            name,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match execute_trigger_cronjob(&client, &namespace, &name).await {
                        Ok(job_name) => {
                            let _ = tx.send(ClusterBridgeEvent::WorkloadActionSucceeded {
                                cluster_id,
                                action: WorkloadActionKind::TriggerCronJob,
                                kind: "CronJob".to_string(),
                                namespace: namespace.clone(),
                                name: name.clone(),
                                message: format!(
                                    "Triggered CronJob '{namespace}/{name}' as Job '{job_name}'."
                                ),
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::WorkloadActionFailed {
                                cluster_id,
                                action: WorkloadActionKind::TriggerCronJob,
                                kind: "CronJob".to_string(),
                                namespace,
                                name,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::WorkloadActionFailed {
                    cluster_id: cluster_id.clone(),
                    action: WorkloadActionKind::TriggerCronJob,
                    kind: "CronJob".to_string(),
                    namespace,
                    name,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::DeleteResource {
            cluster_id,
            namespace,
            kind,
            name,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };
            let normalized_ns = namespace
                .as_deref()
                .map(str::trim)
                .filter(|ns| !ns.is_empty())
                .map(str::to_string);
            let event_namespace = normalized_ns.clone().unwrap_or_default();

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    let target = format_target_label(normalized_ns.as_deref(), &name);
                    match execute_delete_resource(&client, normalized_ns.as_deref(), &kind, &name)
                        .await
                    {
                        Ok(()) => {
                            let _ = tx.send(ClusterBridgeEvent::WorkloadActionSucceeded {
                                cluster_id,
                                action: WorkloadActionKind::Delete,
                                kind: kind.clone(),
                                namespace: event_namespace,
                                name: name.clone(),
                                message: format!("Deleted {kind} '{target}'."),
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::WorkloadActionFailed {
                                cluster_id,
                                action: WorkloadActionKind::Delete,
                                kind,
                                namespace: event_namespace,
                                name,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::WorkloadActionFailed {
                    cluster_id: cluster_id.clone(),
                    action: WorkloadActionKind::Delete,
                    kind,
                    namespace: event_namespace,
                    name,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::StartLogStream {
            cluster_id,
            stream_id,
            namespace,
            workload_kind,
            workload_name,
            pod_filter,
            container_filter,
            tail_lines,
            include_unavailable_pods,
        } => {
            tracker.log_streams.stop(stream_id);

            let client = {
                let guard = manager.read().await;
                guard.active_client.clone()
            };
            let Some(client) = client else {
                let _ = event_tx.send(ClusterBridgeEvent::LogStreamStatus {
                    cluster_id: cluster_id.clone(),
                    stream_id,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                    is_error: true,
                });
                let _ = event_tx.send(ClusterBridgeEvent::LogStreamEnded {
                    cluster_id,
                    stream_id,
                });
                return;
            };

            let pods = match resolve_workload_pods(&client, &namespace, &workload_name, &workload_kind).await {
                Ok(pods) => pods,
                Err(err) => {
                    let _ = event_tx.send(ClusterBridgeEvent::LogStreamStatus {
                        cluster_id: cluster_id.clone(),
                        stream_id,
                        message: format!("Failed to resolve pods for {workload_kind} '{workload_name}': {err}"),
                        is_error: true,
                    });
                    let _ = event_tx.send(ClusterBridgeEvent::LogStreamEnded {
                        cluster_id,
                        stream_id,
                    });
                    return;
                }
            };

            let (selected_pods, excluded_unavailable_count) =
                select_streamable_pods(&pods, pod_filter.as_deref(), include_unavailable_pods);

            let _ = event_tx.send(ClusterBridgeEvent::LogTargetsResolved {
                cluster_id: cluster_id.clone(),
                stream_id,
                pods: pods.clone(),
                active_pod_count: selected_pods.len(),
                excluded_unavailable_count,
            });

            if selected_pods.is_empty() {
                let msg = if excluded_unavailable_count > 0 {
                    format!(
                        "No available pods to stream ({excluded_unavailable_count} starting or terminating pod(s) excluded). Enable \"Include unavailable\" to stream them."
                    )
                } else {
                    format!("No pods found for {workload_kind} '{workload_name}'.")
                };
                let _ = event_tx.send(ClusterBridgeEvent::LogStreamStatus {
                    cluster_id: cluster_id.clone(),
                    stream_id,
                    message: msg,
                    is_error: false,
                });
                let _ = event_tx.send(ClusterBridgeEvent::LogStreamEnded {
                    cluster_id,
                    stream_id,
                });
                return;
            }

            let normalized_container = container_filter
                .filter(|c| !c.is_empty() && c != "All" && c != "all");
            let normalized_tail = (tail_lines > 0).then_some(tail_lines);

            let (msg_tx, msg_rx) = mpsc::unbounded_channel::<LogStreamMessage>();
            let mut cancel_txs = Vec::new();
            let mut abort_handles = Vec::new();

            for pod_target in selected_pods {
                let containers_to_stream: Vec<Option<String>> = if let Some(ref c) = normalized_container {
                    if pod_target.containers.is_empty() || pod_target.containers.contains(c) {
                        vec![Some(c.clone())]
                    } else {
                        Vec::new()
                    }
                } else if pod_target.containers.len() > 1 {
                    pod_target.containers.iter().cloned().map(Some).collect()
                } else {
                    vec![pod_target.containers.first().cloned()]
                };

                for container in containers_to_stream {
                    let (cancel_tx, cancel_rx) = tokio::sync::oneshot::channel();
                    cancel_txs.push(cancel_tx);

                    let handle = tokio::spawn(stream_pod_logs(
                        client.clone(),
                        namespace.clone(),
                        pod_target.name.clone(),
                        container,
                        normalized_tail,
                        msg_tx.clone(),
                        cancel_rx,
                    ))
                    .abort_handle();
                    abort_handles.push(handle);
                }
            }

            drop(msg_tx);

            let fwd_tx = event_tx.clone();
            let fwd_cluster_id = cluster_id.clone();
            let fwd_handle = tokio::spawn(forward_log_stream_messages(
                fwd_cluster_id,
                stream_id,
                msg_rx,
                fwd_tx,
            ))
            .abort_handle();
            abort_handles.push(fwd_handle);

            tracker
                .log_streams
                .register(stream_id, cancel_txs, abort_handles);
        }
        ClusterBridgeCommand::StopLogStream { stream_id } => {
            tracker.log_streams.stop(stream_id);
        }
        ClusterBridgeCommand::LoadPortForwards {
            cluster_id,
            generation,
        } => {
            let port_forwards = get_persisted_for_cluster(&cluster_id);
            let _ = event_tx.send(ClusterBridgeEvent::PortForwardsLoaded {
                cluster_id: cluster_id.clone(),
                generation,
                port_forwards,
            });
            let is_active = {
                let guard = manager.read().await;
                guard.active_context.as_deref() == Some(cluster_id.as_str())
            };
            if is_active {
                let (pf_tx, pf_rx) = mpsc::unbounded_channel();
                spawn_port_forward_event_forwarder(
                    cluster_id.clone(),
                    pf_rx,
                    event_tx.clone(),
                );
                let manager_clone = manager.clone();
                tokio::spawn(async move {
                    restore_cluster_port_forwards(manager_clone, cluster_id, pf_tx).await;
                });
            }
        }
        ClusterBridgeCommand::StartPortForward {
            cluster_id,
            namespace,
            kind,
            name,
            local_port,
            remote_port,
        } => {
            let is_active = {
                let guard = manager.read().await;
                guard.active_context.as_deref() == Some(cluster_id.as_str())
            };
            if !is_active {
                let _ = event_tx.send(ClusterBridgeEvent::PortForwardFailed {
                    cluster_id,
                    id: None,
                    message: "No active Kubernetes context for port forwarding".to_string(),
                });
                return;
            }
            let (pf_tx, pf_rx) = mpsc::unbounded_channel();
            spawn_port_forward_event_forwarder(cluster_id, pf_rx, event_tx.clone());
            let manager_clone = manager.clone();
            let request = PortForwardRequest {
                namespace,
                kind,
                name,
                local_port,
                remote_port,
            };
            tokio::spawn(async move {
                start_port_forward_tunnel(manager_clone, request, pf_tx).await;
            });
        }
        ClusterBridgeCommand::StopPortForward { cluster_id, id } => {
            stop_port_forward_tunnel(manager, Some(&cluster_id), &id).await;
            let _ = event_tx.send(ClusterBridgeEvent::PortForwardStopped { cluster_id, id });
        }
        ClusterBridgeCommand::StopSelectedPortForwards { cluster_id, ids } => {
            for id in ids {
                stop_port_forward_tunnel(manager, Some(&cluster_id), &id).await;
                let _ = event_tx.send(ClusterBridgeEvent::PortForwardStopped {
                    cluster_id: cluster_id.clone(),
                    id,
                });
            }
        }
        ClusterBridgeCommand::StopAllPortForwards { cluster_id } => {
            stop_cluster_port_forwards(manager, &cluster_id).await;
            let _ = event_tx.send(ClusterBridgeEvent::PortForwardsCleared { cluster_id });
        }
        ClusterBridgeCommand::SyncActiveWatchers {
            cluster_id,
            generation,
            kinds,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };
            let Some(client) = client else {
                tracker.resource_watchers.stop_all();
                return;
            };
            let (health_tracker, watch_tx, cluster_cancel_rx) = tracker
                .resource_watchers
                .ensure_cluster_session(&cluster_id, generation, event_tx);
            tracker
                .resource_watchers
                .sync(&cluster_id, generation, &kinds, |kind| {
                    spawn_resource_watcher(
                        kind,
                        client.clone(),
                        health_tracker.clone(),
                        watch_tx.clone(),
                        cluster_cancel_rx.clone(),
                    )
                });
        }
    }
}

fn deleted_pod_security_placeholder(ns: &Namespace) -> PolicyInfo {
    PolicyInfo {
        uid: ns.metadata.uid.clone().unwrap_or_default(),
        name: ns.metadata.name.clone().unwrap_or_default(),
        r#type: "Pod Security".to_string(),
        scope: "Namespace".to_string(),
        namespace: ns.metadata.name.clone().unwrap_or_default(),
        status: String::new(),
        mode: String::new(),
        violations: 0,
        last_updated: String::new(),
        description: String::new(),
        rules: String::new(),
        kind: "PodSecurity".to_string(),
    }
}

fn spawn_cancel_relay(
    mut cluster_cancel_rx: watch::Receiver<bool>,
    kind_cancel_tx: watch::Sender<bool>,
) -> tokio::task::AbortHandle {
    tokio::spawn(async move {
        if *cluster_cancel_rx.borrow() {
            let _ = kind_cancel_tx.send(true);
            return;
        }
        loop {
            tokio::select! {
                _ = kind_cancel_tx.closed() => break,
                res = cluster_cancel_rx.changed() => {
                    if res.is_err() || *cluster_cancel_rx.borrow() {
                        let _ = kind_cancel_tx.send(true);
                        break;
                    }
                }
            }
        }
    })
    .abort_handle()
}

fn spawn_resource_watcher(
    kind: WatchResourceKind,
    client: kube::Client,
    health_tracker: Arc<WatcherHealthTracker>,
    watch_tx: mpsc::Sender<ResourceWatchPayload>,
    cluster_cancel_rx: watch::Receiver<bool>,
) -> ActiveResourceWatcher {
    let (cancel_tx, cancel_rx) = watch::channel(false);
    let mut handles = vec![spawn_cancel_relay(cluster_cancel_rx, cancel_tx.clone())];

    macro_rules! spawn_typed {
        ($k8s:ty, $id:expr, $prefix:expr, $mapper:expr, $wrap:expr) => {{
            let tx = watch_tx.clone();
            let ctx = TypedWatcherContext {
                watcher_id: $id.to_string(),
                client: client.clone(),
                tracker: health_tracker.clone(),
                cancel_rx: cancel_rx.clone(),
                key_prefix: $prefix,
            };
            let handle = tokio::spawn(watch_resource_typed::<$k8s, _, _, _, _>(
                ctx,
                $mapper,
                move |update| {
                    let tx = tx.clone();
                    let payload = ($wrap)(update);
                    async move { tx.send(payload).await.is_ok() }
                },
            ))
            .abort_handle();
            handles.push(handle);
        }};
    }

    match kind {
        WatchResourceKind::Namespaces => {
            spawn_typed!(Namespace, "namespaces:Namespace", None, map_namespace, ResourceWatchPayload::Namespaces);
        }
        WatchResourceKind::Deployments => {
            spawn_typed!(Deployment, "deployments:Deployment", None, map_deployment, ResourceWatchPayload::Deployments);
        }
        WatchResourceKind::StatefulSets => {
            spawn_typed!(StatefulSet, "statefulsets:StatefulSet", None, map_statefulset, ResourceWatchPayload::StatefulSets);
        }
        WatchResourceKind::DaemonSets => {
            spawn_typed!(DaemonSet, "daemonsets:DaemonSet", None, map_daemonset, ResourceWatchPayload::DaemonSets);
        }
        WatchResourceKind::ReplicaSets => {
            spawn_typed!(ReplicaSet, "replicasets:ReplicaSet", None, map_replicaset, ResourceWatchPayload::ReplicaSets);
        }
        WatchResourceKind::Jobs => {
            spawn_typed!(Job, "jobs:Job", None, map_job, ResourceWatchPayload::Jobs);
        }
        WatchResourceKind::CronJobs => {
            spawn_typed!(CronJob, "cronjobs:CronJob", None, map_cronjob, ResourceWatchPayload::CronJobs);
        }
        WatchResourceKind::Pods => {
            spawn_typed!(Pod, "pods:Pod", None, map_pod, ResourceWatchPayload::Pods);
            let tx = watch_tx.clone();
            let metrics_handle = tokio::spawn(poll_pod_metrics_typed(
                client,
                cancel_rx,
                move |metrics| {
                    let tx = tx.clone();
                    async move { tx.send(ResourceWatchPayload::PodMetrics(metrics)).await.is_ok() }
                },
            ))
            .abort_handle();
            handles.push(metrics_handle);
        }
        WatchResourceKind::Services => {
            spawn_typed!(Service, "services:Service", None, map_service, ResourceWatchPayload::Services);
            spawn_typed!(
                Endpoints,
                "services:Endpoints",
                None,
                extract_endpoints_summary,
                ResourceWatchPayload::ServiceEndpoints
            );
        }
        WatchResourceKind::Ingresses => {
            spawn_typed!(Ingress, "ingresses:Ingress", None, map_ingress, ResourceWatchPayload::Ingresses);
        }
        WatchResourceKind::ConfigMaps => {
            spawn_typed!(ConfigMap, "configmaps:ConfigMap", None, format_configmap, ResourceWatchPayload::ConfigMaps);
        }
        WatchResourceKind::Secrets => {
            spawn_typed!(Secret, "secrets:Secret", None, format_secret, ResourceWatchPayload::Secrets);
        }
        WatchResourceKind::PersistentVolumes => {
            spawn_typed!(PersistentVolume, "pvs:PersistentVolume", None, format_pv, ResourceWatchPayload::PersistentVolumes);
        }
        WatchResourceKind::PersistentVolumeClaims => {
            spawn_typed!(PersistentVolumeClaim, "pvcs:PersistentVolumeClaim", None, format_pvc, ResourceWatchPayload::PersistentVolumeClaims);
        }
        WatchResourceKind::StorageClasses => {
            spawn_typed!(StorageClass, "storageclasses:StorageClass", None, format_storage_class, ResourceWatchPayload::StorageClasses);
        }
        WatchResourceKind::Hpas => {
            spawn_typed!(HorizontalPodAutoscaler, "hpas:HorizontalPodAutoscaler", None, map_hpa, ResourceWatchPayload::Hpas);
        }
        WatchResourceKind::NetworkPolicies => {
            spawn_typed!(
                NetworkPolicy,
                "networkpolicies:NetworkPolicy",
                Some("NetworkPolicy"),
                format_network_policy,
                ResourceWatchPayload::NetworkPolicies
            );
        }
        WatchResourceKind::PodSecurity => {
            let tx = watch_tx.clone();
            let handle = tokio::spawn(watch_resource_typed_filtered::<Namespace, _, _, _, _, _>(
                TypedWatcherContext {
                    watcher_id: "podsecurity:Namespace".to_string(),
                    client,
                    tracker: health_tracker,
                    cancel_rx,
                    key_prefix: Some("PodSecurity"),
                },
                format_pod_security_namespace,
                deleted_pod_security_placeholder,
                move |update| {
                    let tx = tx.clone();
                    async move { tx.send(ResourceWatchPayload::PodSecurity(update)).await.is_ok() }
                },
            ))
            .abort_handle();
            handles.push(handle);
        }
        WatchResourceKind::ResourceQuotas => {
            spawn_typed!(
                ResourceQuota,
                "resourcequotas:ResourceQuota",
                Some("ResourceQuota"),
                format_resource_quota,
                |update| ResourceWatchPayload::ResourceQuotas {
                    prefix: "ResourceQuota",
                    update,
                }
            );
            spawn_typed!(
                LimitRange,
                "resourcequotas:LimitRange",
                Some("LimitRange"),
                format_limit_range,
                |update| ResourceWatchPayload::ResourceQuotas {
                    prefix: "LimitRange",
                    update,
                }
            );
        }
        WatchResourceKind::AdmissionWebhooks => {
            spawn_typed!(
                ValidatingWebhookConfiguration,
                "webhooks:ValidatingWebhookConfiguration",
                Some("ValidatingWebhookConfiguration"),
                format_val_webhook,
                |update| ResourceWatchPayload::AdmissionWebhooks {
                    prefix: "ValidatingWebhookConfiguration",
                    update,
                }
            );
            spawn_typed!(
                MutatingWebhookConfiguration,
                "webhooks:MutatingWebhookConfiguration",
                Some("MutatingWebhookConfiguration"),
                format_mut_webhook,
                |update| ResourceWatchPayload::AdmissionWebhooks {
                    prefix: "MutatingWebhookConfiguration",
                    update,
                }
            );
        }
        WatchResourceKind::SecurityOverview => {
            spawn_typed!(
                NetworkPolicy,
                "security:NetworkPolicy",
                Some("NetworkPolicy"),
                format_network_policy,
                |update| ResourceWatchPayload::SecurityOverview {
                    prefix: "NetworkPolicy",
                    update,
                }
            );
            spawn_typed!(
                ResourceQuota,
                "security:ResourceQuota",
                Some("ResourceQuota"),
                format_resource_quota,
                |update| ResourceWatchPayload::SecurityOverview {
                    prefix: "ResourceQuota",
                    update,
                }
            );
            spawn_typed!(
                LimitRange,
                "security:LimitRange",
                Some("LimitRange"),
                format_limit_range,
                |update| ResourceWatchPayload::SecurityOverview {
                    prefix: "LimitRange",
                    update,
                }
            );
            spawn_typed!(
                ValidatingWebhookConfiguration,
                "security:ValidatingWebhookConfiguration",
                Some("ValidatingWebhookConfiguration"),
                format_val_webhook,
                |update| ResourceWatchPayload::SecurityOverview {
                    prefix: "ValidatingWebhookConfiguration",
                    update,
                }
            );
            spawn_typed!(
                MutatingWebhookConfiguration,
                "security:MutatingWebhookConfiguration",
                Some("MutatingWebhookConfiguration"),
                format_mut_webhook,
                |update| ResourceWatchPayload::SecurityOverview {
                    prefix: "MutatingWebhookConfiguration",
                    update,
                }
            );
            let tx = watch_tx.clone();
            let handle = tokio::spawn(watch_resource_typed_filtered::<Namespace, _, _, _, _, _>(
                TypedWatcherContext {
                    watcher_id: "security:PodSecurity".to_string(),
                    client,
                    tracker: health_tracker,
                    cancel_rx,
                    key_prefix: Some("PodSecurity"),
                },
                format_pod_security_namespace,
                deleted_pod_security_placeholder,
                move |update| {
                    let tx = tx.clone();
                    async move {
                        tx.send(ResourceWatchPayload::SecurityOverview {
                            prefix: "PodSecurity",
                            update,
                        })
                        .await
                        .is_ok()
                    }
                },
            ))
            .abort_handle();
            handles.push(handle);
        }
        WatchResourceKind::Nodes => {
            spawn_typed!(Node, "nodes:Node", None, map_node, ResourceWatchPayload::Nodes);
        }
        WatchResourceKind::Events => {
            spawn_typed!(Event, "events:Event", None, format_event, ResourceWatchPayload::Events);
        }
    }

    ActiveResourceWatcher::new(cancel_tx, handles)
}

fn spawn_port_forward_event_forwarder(
    cluster_id: String,
    mut pf_rx: mpsc::UnboundedReceiver<PortForwardLifecycleEvent>,
    event_tx: mpsc::UnboundedSender<ClusterBridgeEvent>,
) {
    tokio::spawn(async move {
        while let Some(ev) = pf_rx.recv().await {
            let mapped = match ev {
                PortForwardLifecycleEvent::Started(port_forward) => {
                    ClusterBridgeEvent::PortForwardStarted {
                        cluster_id: cluster_id.clone(),
                        port_forward,
                    }
                }
                PortForwardLifecycleEvent::Stopped { id } => {
                    ClusterBridgeEvent::PortForwardStopped {
                        cluster_id: cluster_id.clone(),
                        id,
                    }
                }
                PortForwardLifecycleEvent::Error { id, message } => {
                    ClusterBridgeEvent::PortForwardFailed {
                        cluster_id: cluster_id.clone(),
                        id,
                        message,
                    }
                }
            };
            if event_tx.send(mapped).is_err() {
                break;
            }
        }
    });
}

pub fn start_cluster_bridge() -> ClusterBridge {
    let (command_tx, mut command_rx) = mpsc::unbounded_channel::<ClusterBridgeCommand>();
    let (event_tx, event_rx) = mpsc::unbounded_channel::<ClusterBridgeEvent>();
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

                while let Some(cmd) = command_rx.recv().await {
                    handle_bridge_command_with_tracker(
                        cmd,
                        &manager,
                        &thread_event_tx,
                        &mut tracker,
                    )
                    .await;
                }
            });
        });

    if let Err(err) = spawn_res {
        tracing::error!(error = %err, "Failed to spawn GPUI kube bridge thread");
        let _ = event_tx.send(ClusterBridgeEvent::ConnectionError {
            cluster_id: None,
            message: format!("Failed to spawn background bridge thread: {err}"),
            clusters: Vec::new(),
        });
    }

    ClusterBridge {
        command_tx,
        event_rx,
    }
}

#[cfg(test)]
#[path = "tests/bridge.rs"]
mod tests;
