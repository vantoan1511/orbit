use std::collections::VecDeque;
use std::time::Duration;

use k8s_openapi::api::core::v1::Pod;
use k8s_openapi::api::policy::v1::Eviction;
use k8s_openapi::apimachinery::pkg::apis::meta::v1::{DeleteOptions, ObjectMeta};
use k8s_openapi::Resource;
use kube::{
    api::{Api, ListParams, PostParams},
    Client,
};
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinSet;
use tokio::time::Instant;

pub use crate::kubernetes::delete::is_not_found_error;
use crate::kubernetes::nodes::execute_cordon_node;

pub const DEFAULT_DRAIN_TIMEOUT_SECS: u64 = 300;
pub const MIN_DRAIN_TIMEOUT_SECS: u64 = 10;
pub const MAX_DRAIN_TIMEOUT_SECS: u64 = 3600;
pub const MAX_GRACE_PERIOD_SECS: i64 = 86_400;

const DRAIN_CONCURRENCY: usize = 4;
const EVICTION_POLL_INTERVAL: Duration = Duration::from_secs(1);
const PDB_RETRY_BACKOFF_SECS: [u64; 3] = [2, 3, 5];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeDrainOptions {
    /// None = respect each pod's own terminationGracePeriodSeconds.
    pub grace_period_seconds: Option<i64>,
    /// Skip DaemonSet-owned pods instead of blocking drain. Default: true.
    pub ignore_daemonsets: bool,
    /// Allow evicting pods using emptyDir volumes. Default: false.
    pub delete_empty_dir_data: bool,
    /// Allow evicting standalone pods not managed by a controller. Default: false.
    pub force: bool,
    /// Overall drain timeout in seconds (validated 10..=3600). Default: 300.
    pub timeout_seconds: u64,
}

impl Default for NodeDrainOptions {
    fn default() -> Self {
        Self {
            grace_period_seconds: None,
            ignore_daemonsets: true,
            delete_empty_dir_data: false,
            force: false,
            timeout_seconds: DEFAULT_DRAIN_TIMEOUT_SECS,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PodDrainDisposition {
    Evict,
    Skip { reason: String },
    Block { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PodEvictionStatus {
    Pending,
    Evicting,
    WaitingPdb { attempts: u32, message: String },
    Evicted,
    Skipped { reason: String },
    Failed { message: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrainPodProgress {
    pub namespace: String,
    pub name: String,
    pub status: PodEvictionStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrainPhase {
    Validating,
    Cordoning,
    Evicting,
    Completed,
    CompletedWithErrors,
    Cancelled,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrainProgressUpdate {
    pub phase: DrainPhase,
    pub cordoned: bool,
    pub total_evictable: usize,
    pub evicted_count: usize,
    pub skipped_count: usize,
    pub failed_count: usize,
    pub retrying_count: usize,
    pub pods: Vec<DrainPodProgress>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrainReport {
    pub node_name: String,
    pub cordoned: bool,
    pub cancelled: bool,
    pub evicted: usize,
    pub skipped: usize,
    pub failed: usize,
    pub pods: Vec<DrainPodProgress>,
    pub error: Option<String>,
}

pub fn validate_drain_options(node_name: &str, options: &NodeDrainOptions) -> Result<(), String> {
    if node_name.trim().is_empty() {
        return Err("Node name must not be empty.".to_string());
    }
    if let Some(grace) = options.grace_period_seconds {
        if !(0..=MAX_GRACE_PERIOD_SECS).contains(&grace) {
            return Err(format!(
                "Grace period must be between 0 and {MAX_GRACE_PERIOD_SECS} seconds."
            ));
        }
    }
    if !(MIN_DRAIN_TIMEOUT_SECS..=MAX_DRAIN_TIMEOUT_SECS).contains(&options.timeout_seconds) {
        return Err(format!(
            "Drain timeout must be between {MIN_DRAIN_TIMEOUT_SECS} and {MAX_DRAIN_TIMEOUT_SECS} seconds."
        ));
    }
    Ok(())
}

/// Builds a serialized `policy/v1` `Eviction` JSON body.
/// Avoids `kube::Api::evict()` in kube 0.98.0 which omits apiVersion/kind and uses snake_case `delete_options`.
pub fn build_eviction_body(
    namespace: &str,
    pod_name: &str,
    grace_period_seconds: Option<i64>,
) -> Result<Vec<u8>, String> {
    let delete_options = grace_period_seconds.map(|g| DeleteOptions {
        grace_period_seconds: Some(g),
        ..Default::default()
    });
    let eviction = Eviction {
        metadata: ObjectMeta {
            name: Some(pod_name.to_string()),
            namespace: Some(namespace.to_string()),
            ..Default::default()
        },
        delete_options,
    };
    let mut value = serde_json::to_value(&eviction)
        .map_err(|err| format!("Failed to serialize eviction payload: {err}"))?;
    if let Some(obj) = value.as_object_mut() {
        obj.insert(
            "apiVersion".to_string(),
            serde_json::Value::String(Eviction::API_VERSION.to_string()),
        );
        obj.insert(
            "kind".to_string(),
            serde_json::Value::String(Eviction::KIND.to_string()),
        );
    }
    serde_json::to_vec(&value)
        .map_err(|err| format!("Failed to encode eviction payload JSON: {err}"))
}

pub fn classify_pod_for_drain(pod: &Pod, options: &NodeDrainOptions) -> PodDrainDisposition {
    if pod
        .metadata
        .annotations
        .as_ref()
        .is_some_and(|a| a.contains_key("kubernetes.io/config.mirror"))
    {
        return PodDrainDisposition::Skip {
            reason: "Mirror pod".to_string(),
        };
    }

    if let Some(phase) = pod.status.as_ref().and_then(|s| s.phase.as_deref()) {
        if phase == "Succeeded" || phase == "Failed" {
            return PodDrainDisposition::Skip {
                reason: "Terminated".to_string(),
            };
        }
    }

    let owners = pod.metadata.owner_references.as_deref().unwrap_or(&[]);
    let is_daemonset = owners.iter().any(|o| o.kind == "DaemonSet");
    if is_daemonset {
        return if options.ignore_daemonsets {
            PodDrainDisposition::Skip {
                reason: "DaemonSet".to_string(),
            }
        } else {
            PodDrainDisposition::Block {
                reason: "DaemonSet-managed pod (enable 'Ignore DaemonSets' to skip)".to_string(),
            }
        };
    }

    if owners.is_empty() && !options.force {
        return PodDrainDisposition::Block {
            reason: "Standalone pod not managed by a controller (enable 'Force standalone pods' to evict)".to_string(),
        };
    }

    let has_empty_dir = pod
        .spec
        .as_ref()
        .and_then(|s| s.volumes.as_deref())
        .is_some_and(|vols| vols.iter().any(|v| v.empty_dir.is_some()));
    if has_empty_dir && !options.delete_empty_dir_data {
        return PodDrainDisposition::Block {
            reason: "Pod uses emptyDir local storage (enable 'Delete emptyDir data' to evict)".to_string(),
        };
    }

    PodDrainDisposition::Evict
}

pub fn is_pdb_retryable_error(error: &kube::Error) -> bool {
    matches!(error, kube::Error::Api(err) if err.code == 429 || err.reason == "TooManyRequests")
}

fn format_kube_error(error: &kube::Error) -> String {
    match error {
        kube::Error::Api(api_err) => api_err.message.clone(),
        other => other.to_string(),
    }
}

fn build_progress_update(
    phase: DrainPhase,
    cordoned: bool,
    total_evictable: usize,
    pods: &[DrainPodProgress],
    message: Option<String>,
) -> DrainProgressUpdate {
    let mut evicted_count = 0;
    let mut skipped_count = 0;
    let mut failed_count = 0;
    let mut retrying_count = 0;
    for pod in pods {
        match pod.status {
            PodEvictionStatus::Evicted => evicted_count += 1,
            PodEvictionStatus::Skipped { .. } => skipped_count += 1,
            PodEvictionStatus::Failed { .. } => failed_count += 1,
            PodEvictionStatus::WaitingPdb { .. } => retrying_count += 1,
            PodEvictionStatus::Pending | PodEvictionStatus::Evicting => {}
        }
    }
    DrainProgressUpdate {
        phase,
        cordoned,
        total_evictable,
        evicted_count,
        skipped_count,
        failed_count,
        retrying_count,
        pods: pods.to_vec(),
        message,
    }
}

fn build_report(
    node_name: &str,
    cordoned: bool,
    cancelled: bool,
    pods: Vec<DrainPodProgress>,
    error: Option<String>,
) -> DrainReport {
    let evicted = pods
        .iter()
        .filter(|p| matches!(p.status, PodEvictionStatus::Evicted))
        .count();
    let skipped = pods
        .iter()
        .filter(|p| matches!(p.status, PodEvictionStatus::Skipped { .. }))
        .count();
    let failed = pods
        .iter()
        .filter(|p| matches!(p.status, PodEvictionStatus::Failed { .. }))
        .count();
    DrainReport {
        node_name: node_name.to_string(),
        cordoned,
        cancelled,
        evicted,
        skipped,
        failed,
        pods,
        error,
    }
}

async fn sleep_interruptible(duration: Duration, cancel_rx: &mut watch::Receiver<bool>) -> bool {
    tokio::select! {
        _ = tokio::time::sleep(duration) => false,
        res = cancel_rx.changed() => res.is_err() || *cancel_rx.borrow(),
    }
}

async fn wait_for_pod_deletion(
    pods_api: &Api<Pod>,
    pod_name: &str,
    deadline: Instant,
    cancel_rx: &mut watch::Receiver<bool>,
) -> PodEvictionStatus {
    loop {
        if *cancel_rx.borrow() {
            return PodEvictionStatus::Failed {
                message: "Cancelled while waiting for termination".to_string(),
            };
        }
        let now = Instant::now();
        if now >= deadline {
            return PodEvictionStatus::Failed {
                message: "Timed out waiting for pod to terminate".to_string(),
            };
        }

        match tokio::time::timeout_at(deadline, pods_api.get_opt(pod_name)).await {
            Ok(Ok(None)) => return PodEvictionStatus::Evicted,
            Ok(Ok(Some(_))) => {}
            Ok(Err(err)) if is_not_found_error(&err) => return PodEvictionStatus::Evicted,
            Ok(Err(err)) => {
                tracing::warn!(pod = %pod_name, error = %err, "Error polling pod during drain");
            }
            Err(_) => {
                return PodEvictionStatus::Failed {
                    message: "Timed out waiting for pod to terminate".to_string(),
                };
            }
        }

        let remaining = deadline.saturating_duration_since(Instant::now());
        if sleep_interruptible(remaining.min(EVICTION_POLL_INTERVAL), cancel_rx).await {
            return PodEvictionStatus::Failed {
                message: "Cancelled while waiting for termination".to_string(),
            };
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn evict_single_pod(
    client: Client,
    idx: usize,
    namespace: String,
    pod_name: String,
    grace_period_seconds: Option<i64>,
    deadline: Instant,
    mut cancel_rx: watch::Receiver<bool>,
    tx: mpsc::UnboundedSender<(usize, PodEvictionStatus)>,
) {
    let body = match build_eviction_body(&namespace, &pod_name, grace_period_seconds) {
        Ok(b) => b,
        Err(message) => {
            let _ = tx.send((idx, PodEvictionStatus::Failed { message }));
            return;
        }
    };

    let pods_api: Api<Pod> = Api::namespaced(client, &namespace);
    let _ = tx.send((idx, PodEvictionStatus::Evicting));

    let mut pdb_attempts: u32 = 0;
    loop {
        if *cancel_rx.borrow() {
            let _ = tx.send((
                idx,
                PodEvictionStatus::Failed {
                    message: "Cancelled".to_string(),
                },
            ));
            return;
        }
        if Instant::now() >= deadline {
            let _ = tx.send((
                idx,
                PodEvictionStatus::Failed {
                    message: if pdb_attempts > 0 {
                        format!("Timed out waiting for PodDisruptionBudget after {pdb_attempts} retries")
                    } else {
                        "Drain timeout reached before eviction succeeded".to_string()
                    },
                },
            ));
            return;
        }

        let pp = PostParams::default();
        let evict_fut = pods_api.create_subresource::<kube::core::Status>(
            "eviction",
            &pod_name,
            &pp,
            body.clone(),
        );
        let result = tokio::select! {
            res = tokio::time::timeout_at(deadline, evict_fut) => res,
            changed = cancel_rx.changed() => {
                if changed.is_err() || *cancel_rx.borrow() {
                    let _ = tx.send((
                        idx,
                        PodEvictionStatus::Failed {
                            message: "Cancelled".to_string(),
                        },
                    ));
                    return;
                }
                continue;
            }
        };

        match result {
            Ok(Ok(_)) => {
                let status = wait_for_pod_deletion(&pods_api, &pod_name, deadline, &mut cancel_rx).await;
                let _ = tx.send((idx, status));
                return;
            }
            Ok(Err(err)) if is_not_found_error(&err) => {
                let _ = tx.send((idx, PodEvictionStatus::Evicted));
                return;
            }
            Ok(Err(err)) if is_pdb_retryable_error(&err) => {
                pdb_attempts = pdb_attempts.saturating_add(1);
                let message = format_kube_error(&err);
                let _ = tx.send((
                    idx,
                    PodEvictionStatus::WaitingPdb {
                        attempts: pdb_attempts,
                        message,
                    },
                ));
                let backoff_idx = (pdb_attempts.saturating_sub(1) as usize)
                    .min(PDB_RETRY_BACKOFF_SECS.len() - 1);
                let delay = Duration::from_secs(PDB_RETRY_BACKOFF_SECS[backoff_idx]);
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero()
                    || sleep_interruptible(remaining.min(delay), &mut cancel_rx).await
                {
                    let reason = if *cancel_rx.borrow() {
                        "Cancelled while waiting for PodDisruptionBudget".to_string()
                    } else {
                        format!(
                            "Timed out waiting for PodDisruptionBudget after {pdb_attempts} retries"
                        )
                    };
                    let _ = tx.send((idx, PodEvictionStatus::Failed { message: reason }));
                    return;
                }
            }
            Ok(Err(err)) => {
                let _ = tx.send((
                    idx,
                    PodEvictionStatus::Failed {
                        message: format_kube_error(&err),
                    },
                ));
                return;
            }
            Err(_) => {
                let _ = tx.send((
                    idx,
                    PodEvictionStatus::Failed {
                        message: "Drain timeout reached during eviction".to_string(),
                    },
                ));
                return;
            }
        }
    }
}

pub async fn drain_node(
    client: &Client,
    node_name: &str,
    options: &NodeDrainOptions,
    mut cancel_rx: watch::Receiver<bool>,
    mut on_progress: impl FnMut(DrainProgressUpdate) + Send,
) -> DrainReport {
    if let Err(err) = validate_drain_options(node_name, options) {
        on_progress(build_progress_update(
            DrainPhase::Failed,
            false,
            0,
            &[],
            Some(err.clone()),
        ));
        return build_report(node_name, false, false, Vec::new(), Some(err));
    }

    on_progress(build_progress_update(
        DrainPhase::Validating,
        false,
        0,
        &[],
        Some("Inspecting scheduled pods...".to_string()),
    ));

    let pods_api: Api<Pod> = Api::all(client.clone());
    let lp = ListParams::default().fields(&format!("spec.nodeName={node_name}"));
    let pod_list = match tokio::time::timeout(
        Duration::from_secs(15),
        pods_api.list(&lp),
    )
    .await
    {
        Ok(Ok(list)) => list.items,
        Ok(Err(err)) => {
            let msg = format!("Failed to list pods on node '{node_name}': {}", format_kube_error(&err));
            on_progress(build_progress_update(
                DrainPhase::Failed,
                false,
                0,
                &[],
                Some(msg.clone()),
            ));
            return build_report(node_name, false, false, Vec::new(), Some(msg));
        }
        Err(_) => {
            let msg = format!("Timed out listing pods on node '{node_name}'.");
            on_progress(build_progress_update(
                DrainPhase::Failed,
                false,
                0,
                &[],
                Some(msg.clone()),
            ));
            return build_report(node_name, false, false, Vec::new(), Some(msg));
        }
    };

    let mut progress_pods: Vec<DrainPodProgress> = Vec::with_capacity(pod_list.len());
    let mut evict_queue: VecDeque<usize> = VecDeque::new();
    let mut blockers: Vec<String> = Vec::new();

    for pod in &pod_list {
        let namespace = pod
            .metadata
            .namespace
            .clone()
            .unwrap_or_else(|| "default".to_string());
        let name = pod.metadata.name.clone().unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        match classify_pod_for_drain(pod, options) {
            PodDrainDisposition::Evict => {
                let idx = progress_pods.len();
                progress_pods.push(DrainPodProgress {
                    namespace,
                    name,
                    status: PodEvictionStatus::Pending,
                });
                evict_queue.push_back(idx);
            }
            PodDrainDisposition::Skip { reason } => {
                progress_pods.push(DrainPodProgress {
                    namespace,
                    name,
                    status: PodEvictionStatus::Skipped { reason },
                });
            }
            PodDrainDisposition::Block { reason } => {
                blockers.push(format!("{namespace}/{name}: {reason}"));
            }
        }
    }

    if !blockers.is_empty() {
        let preview = blockers.iter().take(5).cloned().collect::<Vec<_>>().join("; ");
        let suffix = if blockers.len() > 5 {
            format!(" (+{} more)", blockers.len() - 5)
        } else {
            String::new()
        };
        let msg = format!("Cannot drain node '{node_name}' before resolving blocking pods: {preview}{suffix}");
        on_progress(build_progress_update(
            DrainPhase::Failed,
            false,
            evict_queue.len(),
            &progress_pods,
            Some(msg.clone()),
        ));
        return build_report(node_name, false, false, progress_pods, Some(msg));
    }

    let total_evictable = evict_queue.len();
    on_progress(build_progress_update(
        DrainPhase::Cordoning,
        false,
        total_evictable,
        &progress_pods,
        Some(format!("Cordoning node '{node_name}'...")),
    ));

    if let Err(err) = execute_cordon_node(client, node_name).await {
        let msg = format!("Failed to cordon node '{node_name}': {err}");
        on_progress(build_progress_update(
            DrainPhase::Failed,
            false,
            total_evictable,
            &progress_pods,
            Some(msg.clone()),
        ));
        return build_report(node_name, false, false, progress_pods, Some(msg));
    }

    on_progress(build_progress_update(
        DrainPhase::Evicting,
        true,
        total_evictable,
        &progress_pods,
        None,
    ));

    let deadline = Instant::now() + Duration::from_secs(options.timeout_seconds);
    let (tx, mut rx) = mpsc::unbounded_channel::<(usize, PodEvictionStatus)>();
    let mut join_set = JoinSet::new();
    let mut cancelled = *cancel_rx.borrow();

    while (!evict_queue.is_empty() && !cancelled) || !join_set.is_empty() {
        while !cancelled && join_set.len() < DRAIN_CONCURRENCY {
            let Some(idx) = evict_queue.pop_front() else {
                break;
            };
            let pod = &progress_pods[idx];
            join_set.spawn(evict_single_pod(
                client.clone(),
                idx,
                pod.namespace.clone(),
                pod.name.clone(),
                options.grace_period_seconds,
                deadline,
                cancel_rx.clone(),
                tx.clone(),
            ));
        }

        tokio::select! {
            Some((idx, status)) = rx.recv() => {
                if let Some(entry) = progress_pods.get_mut(idx) {
                    entry.status = status;
                }
                on_progress(build_progress_update(
                    DrainPhase::Evicting,
                    true,
                    total_evictable,
                    &progress_pods,
                    None,
                ));
            }
            Some(_) = join_set.join_next(), if !join_set.is_empty() => {}
            res = cancel_rx.changed(), if !cancelled => {
                if res.is_err() || *cancel_rx.borrow() {
                    cancelled = true;
                }
            }
        }
    }

    drop(tx);
    while let Some((idx, status)) = rx.recv().await {
        if let Some(entry) = progress_pods.get_mut(idx) {
            entry.status = status;
        }
    }

    let failed_count = progress_pods
        .iter()
        .filter(|p| matches!(p.status, PodEvictionStatus::Failed { .. }))
        .count();
    let (final_phase, error_msg) = if cancelled {
        (
            DrainPhase::Cancelled,
            Some("Drain cancelled by user. Node remains cordoned.".to_string()),
        )
    } else if failed_count > 0 {
        (
            DrainPhase::CompletedWithErrors,
            Some(format!(
                "Drain completed with {failed_count} failed eviction(s). Node remains cordoned."
            )),
        )
    } else {
        (DrainPhase::Completed, None)
    };

    on_progress(build_progress_update(
        final_phase,
        true,
        total_evictable,
        &progress_pods,
        error_msg.clone(),
    ));

    build_report(node_name, true, cancelled, progress_pods, error_msg)
}
