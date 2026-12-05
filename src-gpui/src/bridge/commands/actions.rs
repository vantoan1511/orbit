use std::sync::Arc;

use orbit_core::kubernetes::batch::execute_trigger_cronjob;
use orbit_core::kubernetes::delete::{execute_delete_resource, format_target_label};
use orbit_core::kubernetes::manager::KubeManager;
use orbit_core::kubernetes::models::ContainerImageInfo;
use orbit_core::kubernetes::workloads::{
    execute_restart_pod, execute_restart_resource, execute_scale_resource,
    execute_update_images_resource,
};
use tokio::sync::{RwLock, mpsc};

use crate::state::{
    ClusterBridgeCommand, ClusterBridgeEvent, WorkloadActionKind,
};
use super::super::*;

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
        other => return Some(other),
    }
    None
}
