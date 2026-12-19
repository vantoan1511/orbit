use std::sync::Arc;

use orbit_core::kubernetes::crds::{
    apply_dynamic_resource, delete_dynamic_resource, discover_crds,
    dry_run_apply_dynamic_resource, fetch_dynamic_resource_yaml, format_dynamic_yaml,
    get_dynamic_resource_raw, list_dynamic_resources,
};
use orbit_core::kubernetes::manager::KubeManager;
use tokio::sync::{RwLock, mpsc};

use super::super::*;
use crate::state::{ClusterBridgeCommand, ClusterBridgeEvent, WorkloadActionKind};

pub(super) async fn handle(
    cmd: ClusterBridgeCommand,
    manager: &Arc<RwLock<KubeManager>>,
    event_tx: &mpsc::UnboundedSender<ClusterBridgeEvent>,
    tracker: &mut BridgeTaskTracker,
) -> Option<ClusterBridgeCommand> {
    match cmd {
        ClusterBridgeCommand::LoadCrds {
            cluster_id,
            generation,
            force_refresh,
        } => {
            if !force_refresh {
                let cached = {
                    let guard = manager.read().await;
                    guard.cached_crds(&cluster_id).cloned()
                };
                if let Some(crds) = cached {
                    let _ = event_tx.send(ClusterBridgeEvent::CrdsLoaded {
                        cluster_id,
                        generation,
                        crds,
                    });
                    return None;
                }
            }

            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                let mgr = Arc::clone(manager);
                tracker.spawn(async move {
                    match discover_crds(&client).await {
                        Ok(crds) => {
                            {
                                let mut guard = mgr.write().await;
                                guard.set_cached_crds(cluster_id.clone(), crds.clone());
                            }
                            let _ = tx.send(ClusterBridgeEvent::CrdsLoaded {
                                cluster_id,
                                generation,
                                crds,
                            });
                        }
                        Err(err) => {
                            let _ = tx.send(ClusterBridgeEvent::CrdsLoadFailed {
                                cluster_id,
                                generation,
                                forbidden: err.is_forbidden(),
                                message: err.message().to_string(),
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::CrdsLoadFailed {
                    cluster_id,
                    generation,
                    forbidden: false,
                    message: "No active Kubernetes client for this cluster".to_string(),
                });
            }
            None
        }
        ClusterBridgeCommand::LoadDynamicResources {
            cluster_id,
            generation,
            spec,
        } => {
            let (client, columns) = {
                let guard = manager.read().await;
                let client = guard.active_client_for_context(&cluster_id);
                let columns = guard
                    .cached_crds(&cluster_id)
                    .and_then(|crds| {
                        crds.iter()
                            .find(|c| {
                                c.name == spec.crd_name
                                    || (c.group == spec.group && c.plural == spec.plural)
                            })
                            .and_then(|c| c.preferred_version_info())
                            .map(|v| v.printer_columns.clone())
                    })
                    .unwrap_or_default();
                (client, columns)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match list_dynamic_resources(&client, &spec, &columns).await {
                        Ok(items) => {
                            let _ = tx.send(ClusterBridgeEvent::DynamicResourcesLoaded {
                                cluster_id,
                                generation,
                                spec,
                                items,
                            });
                        }
                        Err(err) => {
                            let _ = tx.send(ClusterBridgeEvent::DynamicResourcesLoadFailed {
                                cluster_id,
                                generation,
                                spec,
                                forbidden: err.is_forbidden(),
                                message: err.message().to_string(),
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::DynamicResourcesLoadFailed {
                    cluster_id,
                    generation,
                    spec,
                    forbidden: false,
                    message: "No active Kubernetes client for this cluster".to_string(),
                });
            }
            None
        }
        ClusterBridgeCommand::LoadDynamicResourceYaml {
            cluster_id,
            generation,
            spec,
            namespace,
            name,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };
            let kind = spec.kind.clone();
            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match fetch_dynamic_resource_yaml(&client, &spec, namespace.as_deref(), &name)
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
                    cluster_id,
                    generation,
                    kind,
                    namespace,
                    name,
                    message: "No active Kubernetes client for this cluster".to_string(),
                });
            }
            None
        }
        ClusterBridgeCommand::LoadDynamicResourceForEdit {
            cluster_id,
            request_id,
            spec,
            namespace,
            name,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };
            let kind = spec.kind.clone();
            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match get_dynamic_resource_raw(&client, &spec, namespace.as_deref(), &name)
                        .await
                    {
                        Ok(raw_json) => match format_dynamic_yaml(&raw_json) {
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
                                let _ = tx.send(ClusterBridgeEvent::ResourceForEditLoadFailed {
                                    cluster_id,
                                    request_id,
                                    kind,
                                    namespace,
                                    name,
                                    message,
                                });
                            }
                        },
                        Err(err) => {
                            let _ = tx.send(ClusterBridgeEvent::ResourceForEditLoadFailed {
                                cluster_id,
                                request_id,
                                kind,
                                namespace,
                                name,
                                message: err.message().to_string(),
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::ResourceForEditLoadFailed {
                    cluster_id,
                    request_id,
                    kind,
                    namespace,
                    name,
                    message: "No active Kubernetes client for this cluster".to_string(),
                });
            }
            None
        }
        ClusterBridgeCommand::DryRunApplyDynamicResource {
            cluster_id,
            request_id,
            spec,
            namespace,
            name,
            raw_json,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };
            let kind = spec.kind.clone();
            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match dry_run_apply_dynamic_resource(
                        &client,
                        &spec,
                        namespace.as_deref(),
                        &name,
                        raw_json,
                    )
                    .await
                    {
                        Ok(diff) => {
                            let _ = tx.send(ClusterBridgeEvent::DryRunPreviewReady {
                                cluster_id,
                                request_id,
                                kind,
                                namespace,
                                name,
                                diff,
                            });
                        }
                        Err((message, is_conflict)) => {
                            let _ = tx.send(ClusterBridgeEvent::DryRunPreviewFailed {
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
                let _ = event_tx.send(ClusterBridgeEvent::DryRunPreviewFailed {
                    cluster_id,
                    request_id,
                    kind,
                    namespace,
                    name,
                    message: "No active Kubernetes client for this cluster".to_string(),
                    is_conflict: false,
                });
            }
            None
        }
        ClusterBridgeCommand::ApplyDynamicResource {
            cluster_id,
            request_id,
            spec,
            namespace,
            name,
            raw_json,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };
            let kind = spec.kind.clone();
            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match apply_dynamic_resource(
                        &client,
                        &spec,
                        namespace.as_deref(),
                        &name,
                        raw_json.clone(),
                    )
                    .await
                    {
                        Ok(message) => {
                            let updated_raw =
                                get_dynamic_resource_raw(&client, &spec, namespace.as_deref(), &name)
                                    .await
                                    .unwrap_or(raw_json);
                            let yaml = format_dynamic_yaml(&updated_raw).unwrap_or_default();
                            let _ = tx.send(ClusterBridgeEvent::ResourceApplied {
                                cluster_id,
                                request_id,
                                kind,
                                namespace,
                                name,
                                raw_json: updated_raw,
                                yaml,
                                message,
                            });
                        }
                        Err(message) => {
                            let is_conflict = message.to_ascii_lowercase().contains("conflict")
                                || message.contains("409");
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
                    cluster_id,
                    request_id,
                    kind,
                    namespace,
                    name,
                    message: "No active Kubernetes client for this cluster".to_string(),
                    is_conflict: false,
                });
            }
            None
        }
        ClusterBridgeCommand::DeleteDynamicResource {
            cluster_id,
            spec,
            namespace,
            name,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };
            let kind = spec.kind.clone();
            let event_namespace = namespace
                .as_deref()
                .map(str::trim)
                .unwrap_or_default()
                .to_string();
            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match delete_dynamic_resource(&client, &spec, namespace.as_deref(), &name).await
                    {
                        Ok(message) => {
                            let _ = tx.send(ClusterBridgeEvent::WorkloadActionSucceeded {
                                cluster_id,
                                action: WorkloadActionKind::Delete,
                                kind,
                                namespace: event_namespace,
                                name,
                                message,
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
                    cluster_id,
                    action: WorkloadActionKind::Delete,
                    kind,
                    namespace: event_namespace,
                    name,
                    message: "No active Kubernetes client for this cluster".to_string(),
                });
            }
            None
        }
        other => Some(other),
    }
}
