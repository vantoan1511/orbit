use std::sync::Arc;

use orbit_core::kubernetes::delete::format_target_label;
use orbit_core::kubernetes::manager::KubeManager;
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
        ClusterBridgeCommand::DryRunApplyResource {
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
                    match orbit_core::kubernetes::raw::dry_run_apply_resource_with_timeout(
                        &client,
                        namespace.as_deref(),
                        &kind,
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
        ClusterBridgeCommand::DryRunCreateResource {
            cluster_id,
            request_id,
            kind,
            namespace,
            raw_json,
        } => {
            let name = raw_json
                .get("metadata")
                .and_then(|m| m.get("name"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string();
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match orbit_core::kubernetes::raw::dry_run_create_resource_with_timeout(
                        &client,
                        namespace.as_deref(),
                        &kind,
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
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::DryRunPreviewFailed {
                                cluster_id,
                                request_id,
                                kind,
                                namespace,
                                name,
                                message,
                                is_conflict: false,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::DryRunPreviewFailed {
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
        other => return Some(other),
    }
    None
}
