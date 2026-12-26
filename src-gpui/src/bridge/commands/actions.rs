use std::sync::Arc;

use orbit_core::kubernetes::batch::execute_trigger_cronjob;
use orbit_core::kubernetes::delete::{execute_delete_resource, format_target_label};
use orbit_core::kubernetes::manager::KubeManager;
use orbit_core::kubernetes::models::ContainerImageInfo;
use orbit_core::kubernetes::nodes::{drain_node, execute_cordon_node, execute_uncordon_node};
use orbit_core::kubernetes::rollouts::{
    execute_fetch_rollout_history, execute_rollback_workload, execute_set_deployment_paused,
};
use orbit_core::kubernetes::workloads::{
    execute_restart_pod, execute_restart_resource, execute_scale_resource,
    execute_update_images_resource,
};
use tokio::sync::{RwLock, mpsc};

use super::super::*;
use crate::state::{
    BulkActionTarget, BulkWorkloadActionKind, ClusterBridgeCommand, ClusterBridgeEvent,
    WorkloadActionKind,
};

const MAX_BULK_CONCURRENCY: usize = 8;

pub(crate) fn aggregate_bulk_action_results_with_targets(
    results: impl IntoIterator<Item = (Option<BulkActionTarget>, Result<(), String>)>,
) -> (usize, usize, Option<String>, Vec<BulkActionTarget>) {
    let mut succeeded = 0usize;
    let mut failed = 0usize;
    let mut first_error = None;
    let mut failed_targets = Vec::new();
    for (target, result) in results {
        match result {
            Ok(()) => succeeded += 1,
            Err(err) => {
                failed += 1;
                if first_error.is_none() {
                    first_error = Some(err);
                }
                if let Some(target) = target {
                    failed_targets.push(target);
                }
            }
        }
    }
    (succeeded, failed, first_error, failed_targets)
}

#[cfg(test)]
pub(crate) fn aggregate_bulk_action_results(
    results: impl IntoIterator<Item = Result<(), String>>,
) -> (usize, usize, Option<String>) {
    let (succeeded, failed, first_error, _) =
        aggregate_bulk_action_results_with_targets(results.into_iter().map(|res| (None, res)));
    (succeeded, failed, first_error)
}

async fn execute_single_bulk_target(
    client: kube::Client,
    kind: String,
    action: BulkWorkloadActionKind,
    target: BulkActionTarget,
) -> Result<(), String> {
    let effective_kind = target.kind.as_deref().unwrap_or(&kind);
    let normalized_ns = target
        .namespace
        .as_deref()
        .map(str::trim)
        .filter(|ns| !ns.is_empty())
        .map(str::to_string);

    match action {
        BulkWorkloadActionKind::Redeploy => {
            let ns = normalized_ns.as_deref().ok_or_else(|| {
                format!("Missing namespace for {effective_kind} '{}'", target.name)
            })?;
            execute_restart_resource(&client, ns, effective_kind, &target.name).await
        }
        BulkWorkloadActionKind::RestartPod => {
            let ns = normalized_ns
                .as_deref()
                .ok_or_else(|| format!("Missing namespace for Pod '{}'", target.name))?;
            execute_restart_pod(&client, ns, &target.name).await
        }
        BulkWorkloadActionKind::Scale { replicas } => {
            let ns = normalized_ns.as_deref().ok_or_else(|| {
                format!("Missing namespace for {effective_kind} '{}'", target.name)
            })?;
            execute_scale_resource(&client, ns, effective_kind, &target.name, replicas).await
        }
        BulkWorkloadActionKind::Delete => {
            execute_delete_resource(
                &client,
                normalized_ns.as_deref(),
                effective_kind,
                &target.name,
            )
            .await
        }
    }
}

pub(super) async fn handle(
    cmd: ClusterBridgeCommand,
    manager: &Arc<RwLock<KubeManager>>,
    event_tx: &mpsc::UnboundedSender<ClusterBridgeEvent>,
    tracker: &mut BridgeTaskTracker,
) -> Option<ClusterBridgeCommand> {
    match cmd {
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
        ClusterBridgeCommand::ExecuteBulkWorkloadAction {
            cluster_id,
            kind,
            action,
            targets,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    let all_targets = targets.clone();
                    let mut join_set = tokio::task::JoinSet::new();
                    let mut results: Vec<(Option<BulkActionTarget>, Result<(), String>)> =
                        Vec::with_capacity(targets.len());
                    let mut iter = targets.into_iter();

                    for target in iter.by_ref().take(MAX_BULK_CONCURRENCY) {
                        let c = client.clone();
                        let k = kind.clone();
                        join_set.spawn(async move {
                            let res = execute_single_bulk_target(c, k, action, target.clone()).await;
                            (target, res)
                        });
                    }

                    while let Some(joined) = join_set.join_next().await {
                        match joined {
                            Ok((target, res)) => results.push((Some(target), res)),
                            Err(err) => results.push((None, Err(format!("Task failed: {err}")))),
                        }
                        if let Some(next_target) = iter.next() {
                            let c = client.clone();
                            let k = kind.clone();
                            join_set.spawn(async move {
                                let res = execute_single_bulk_target(
                                    c,
                                    k,
                                    action,
                                    next_target.clone(),
                                )
                                .await;
                                (next_target, res)
                            });
                        }
                    }

                    let (succeeded, failed, first_error, failed_targets) =
                        aggregate_bulk_action_results_with_targets(results);
                    let _ = tx.send(ClusterBridgeEvent::BulkWorkloadActionCompleted {
                        cluster_id,
                        kind,
                        action,
                        targets: all_targets,
                        failed_targets,
                        succeeded,
                        failed,
                        first_error,
                    });
                });
            } else {
                let failed = targets.len().max(1);
                let _ = event_tx.send(ClusterBridgeEvent::BulkWorkloadActionCompleted {
                    cluster_id: cluster_id.clone(),
                    kind,
                    action,
                    failed_targets: targets.clone(),
                    targets,
                    succeeded: 0,
                    failed,
                    first_error: Some(format!(
                        "No active Kubernetes client for cluster '{cluster_id}'"
                    )),
                });
            }
        }
        ClusterBridgeCommand::LoadRolloutHistory {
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
                    match execute_fetch_rollout_history(&client, &namespace, &kind, &name).await {
                        Ok(snapshot) => {
                            let _ = tx.send(ClusterBridgeEvent::RolloutHistoryLoaded {
                                cluster_id,
                                generation,
                                kind,
                                namespace,
                                name,
                                snapshot,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::RolloutHistoryLoadFailed {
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
                let _ = event_tx.send(ClusterBridgeEvent::RolloutHistoryLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    kind,
                    namespace,
                    name,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::SetDeploymentPaused {
            cluster_id,
            namespace,
            name,
            paused,
        } => {
            let action = if paused {
                WorkloadActionKind::PauseRollout
            } else {
                WorkloadActionKind::ResumeRollout
            };
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match execute_set_deployment_paused(&client, &namespace, &name, paused).await {
                        Ok(()) => {
                            let verb = if paused { "Paused" } else { "Resumed" };
                            let _ = tx.send(ClusterBridgeEvent::WorkloadActionSucceeded {
                                cluster_id,
                                action,
                                kind: "Deployment".to_string(),
                                namespace: namespace.clone(),
                                name: name.clone(),
                                message: format!("{verb} rollout for Deployment '{namespace}/{name}'."),
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::WorkloadActionFailed {
                                cluster_id,
                                action,
                                kind: "Deployment".to_string(),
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
                    action,
                    kind: "Deployment".to_string(),
                    namespace,
                    name,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::RollbackWorkload {
            cluster_id,
            kind,
            namespace,
            name,
            revision,
            rollback_patch,
            change_cause,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match execute_rollback_workload(
                        &client,
                        &namespace,
                        &kind,
                        &name,
                        revision,
                        rollback_patch,
                        change_cause,
                    )
                    .await
                    {
                        Ok(()) => {
                            let _ = tx.send(ClusterBridgeEvent::WorkloadActionSucceeded {
                                cluster_id,
                                action: WorkloadActionKind::Rollback,
                                kind: kind.clone(),
                                namespace: namespace.clone(),
                                name: name.clone(),
                                message: format!(
                                    "Rolled back {kind} '{namespace}/{name}' to revision #{revision}."
                                ),
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::WorkloadActionFailed {
                                cluster_id,
                                action: WorkloadActionKind::Rollback,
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
                    action: WorkloadActionKind::Rollback,
                    kind,
                    namespace,
                    name,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::CordonNode { cluster_id, name } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };
            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match execute_cordon_node(&client, &name).await {
                        Ok(()) => {
                            let _ = tx.send(ClusterBridgeEvent::WorkloadActionSucceeded {
                                cluster_id,
                                action: WorkloadActionKind::CordonNode,
                                kind: "Node".to_string(),
                                namespace: String::new(),
                                name: name.clone(),
                                message: format!("Cordoned Node '{name}' (unschedulable)."),
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::WorkloadActionFailed {
                                cluster_id,
                                action: WorkloadActionKind::CordonNode,
                                kind: "Node".to_string(),
                                namespace: String::new(),
                                name,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::WorkloadActionFailed {
                    cluster_id: cluster_id.clone(),
                    action: WorkloadActionKind::CordonNode,
                    kind: "Node".to_string(),
                    namespace: String::new(),
                    name,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::UncordonNode { cluster_id, name } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };
            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match execute_uncordon_node(&client, &name).await {
                        Ok(()) => {
                            let _ = tx.send(ClusterBridgeEvent::WorkloadActionSucceeded {
                                cluster_id,
                                action: WorkloadActionKind::UncordonNode,
                                kind: "Node".to_string(),
                                namespace: String::new(),
                                name: name.clone(),
                                message: format!("Uncordoned Node '{name}' (schedulable)."),
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::WorkloadActionFailed {
                                cluster_id,
                                action: WorkloadActionKind::UncordonNode,
                                kind: "Node".to_string(),
                                namespace: String::new(),
                                name,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::WorkloadActionFailed {
                    cluster_id: cluster_id.clone(),
                    action: WorkloadActionKind::UncordonNode,
                    kind: "Node".to_string(),
                    namespace: String::new(),
                    name,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::DrainNode {
            cluster_id,
            drain_id,
            name,
            options,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };
            if let Some(client) = client {
                let cancel_rx = tracker.register_drain_for_cluster(&cluster_id, drain_id);
                let tx = event_tx.clone();
                let task_cluster_id = cluster_id.clone();
                tracker.spawn_for_cluster(task_cluster_id, async move {
                    let tx_progress = tx.clone();
                    let cluster_progress = cluster_id.clone();
                    let node_progress = name.clone();
                    let report = drain_node(&client, &name, &options, cancel_rx, |update| {
                        let _ = tx_progress.send(ClusterBridgeEvent::NodeDrainProgress {
                            cluster_id: cluster_progress.clone(),
                            drain_id,
                            node_name: node_progress.clone(),
                            update,
                        });
                    })
                    .await;
                    let _ = tx.send(ClusterBridgeEvent::NodeDrainFinished {
                        cluster_id,
                        drain_id,
                        report,
                    });
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::NodeDrainFinished {
                    cluster_id: cluster_id.clone(),
                    drain_id,
                    report: orbit_core::kubernetes::nodes::DrainReport {
                        node_name: name,
                        cordoned: false,
                        cancelled: false,
                        evicted: 0,
                        skipped: 0,
                        failed: 0,
                        pods: Vec::new(),
                        error: Some(format!(
                            "No active Kubernetes client for cluster '{cluster_id}'"
                        )),
                    },
                });
            }
        }
        ClusterBridgeCommand::CancelNodeDrain { drain_id } => {
            tracker.cancel_drain(drain_id);
        }
        other => return Some(other),
    }
    None
}
