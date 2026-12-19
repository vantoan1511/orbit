use std::sync::Arc;

use orbit_core::kubernetes::batch::{fetch_cronjobs, fetch_jobs};
use orbit_core::kubernetes::manager::KubeManager;
use orbit_core::kubernetes::namespaces::fetch_namespaces;
use orbit_core::kubernetes::overview::{fetch_cluster_overview, fetch_cluster_telemetry};
use orbit_core::kubernetes::workloads::{
    fetch_daemonsets, fetch_deployments, fetch_pods, fetch_replicasets, fetch_statefulsets,
};
use orbit_core::kubernetes::workloads_overview::fetch_workloads_overview;
use tokio::sync::{RwLock, mpsc};

use super::super::*;
use crate::state::{ClusterBridgeCommand, ClusterBridgeEvent};

pub(super) async fn handle(
    cmd: ClusterBridgeCommand,
    manager: &Arc<RwLock<KubeManager>>,
    event_tx: &mpsc::UnboundedSender<ClusterBridgeEvent>,
    tracker: &mut BridgeTaskTracker,
) -> Option<ClusterBridgeCommand> {
    match cmd {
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
        ClusterBridgeCommand::LoadOverviewTelemetry {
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
                    let telemetry = fetch_cluster_telemetry(&client).await;
                    let _ = tx.send(ClusterBridgeEvent::OverviewTelemetryLoaded {
                        cluster_id,
                        generation,
                        telemetry,
                    });
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::OverviewTelemetryLoadFailed {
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
        other => return Some(other),
    }
    None
}
