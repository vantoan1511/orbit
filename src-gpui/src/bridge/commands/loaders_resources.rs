use std::sync::Arc;

use orbit_core::kubernetes::configmaps::fetch_configmaps;
use orbit_core::kubernetes::diagnostics::fetch_resource_context;
use orbit_core::kubernetes::events::{fetch_events, fetch_resource_events};
use orbit_core::kubernetes::hpa::fetch_hpas;
use orbit_core::kubernetes::ingresses::fetch_ingresses;
use orbit_core::kubernetes::manager::KubeManager;
use orbit_core::kubernetes::nodes::fetch_nodes;
use orbit_core::kubernetes::policies::{
    fetch_admission_webhooks, fetch_network_policies, fetch_pod_security_policies, fetch_policies,
    fetch_resource_quotas_and_limits,
};
use orbit_core::kubernetes::rbac::{
    fetch_cluster_role_bindings, fetch_cluster_roles, fetch_role_bindings, fetch_roles,
    fetch_service_accounts,
};
use orbit_core::kubernetes::secrets::fetch_secrets;
use orbit_core::kubernetes::services::fetch_services;
use orbit_core::kubernetes::storage::{fetch_pvcs, fetch_pvs, fetch_storage_classes};
use orbit_core::kubernetes::storage_overview::fetch_storage_overview;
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
        ClusterBridgeCommand::LoadServiceAccounts {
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
                    match fetch_service_accounts(&client, None).await {
                        Ok(service_accounts) => {
                            let _ = tx.send(ClusterBridgeEvent::ServiceAccountsLoaded {
                                cluster_id,
                                generation,
                                service_accounts,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::ServiceAccountsLoadFailed {
                                cluster_id,
                                generation,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::ServiceAccountsLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadRoles {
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
                    match fetch_roles(&client, None).await {
                        Ok(roles) => {
                            let _ = tx.send(ClusterBridgeEvent::RolesLoaded {
                                cluster_id,
                                generation,
                                roles,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::RolesLoadFailed {
                                cluster_id,
                                generation,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::RolesLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadRoleBindings {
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
                    match fetch_role_bindings(&client, None).await {
                        Ok(role_bindings) => {
                            let _ = tx.send(ClusterBridgeEvent::RoleBindingsLoaded {
                                cluster_id,
                                generation,
                                role_bindings,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::RoleBindingsLoadFailed {
                                cluster_id,
                                generation,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::RoleBindingsLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadClusterRoles {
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
                    match fetch_cluster_roles(&client).await {
                        Ok(cluster_roles) => {
                            let _ = tx.send(ClusterBridgeEvent::ClusterRolesLoaded {
                                cluster_id,
                                generation,
                                cluster_roles,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::ClusterRolesLoadFailed {
                                cluster_id,
                                generation,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::ClusterRolesLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadClusterRoleBindings {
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
                    match fetch_cluster_role_bindings(&client).await {
                        Ok(cluster_role_bindings) => {
                            let _ = tx.send(ClusterBridgeEvent::ClusterRoleBindingsLoaded {
                                cluster_id,
                                generation,
                                cluster_role_bindings,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::ClusterRoleBindingsLoadFailed {
                                cluster_id,
                                generation,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::ClusterRoleBindingsLoadFailed {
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
        ClusterBridgeCommand::LoadResourceEvents {
            cluster_id,
            generation,
            namespace,
            object_name,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match fetch_resource_events(
                        &client,
                        namespace.as_deref(),
                        object_name.as_deref(),
                    )
                    .await
                    {
                        Ok(events) => {
                            let _ = tx.send(ClusterBridgeEvent::ResourceEventsLoaded {
                                cluster_id,
                                generation,
                                events,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::ResourceEventsLoadFailed {
                                cluster_id,
                                generation,
                                message,
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::ResourceEventsLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        ClusterBridgeCommand::LoadResourceContext {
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
                    match fetch_resource_context(&client, &kind, &namespace, &name).await {
                        Ok(snapshot) => {
                            let _ = tx.send(ClusterBridgeEvent::ResourceContextLoaded {
                                cluster_id,
                                generation,
                                kind,
                                namespace,
                                name,
                                snapshot,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(ClusterBridgeEvent::ResourceContextLoadFailed {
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
                let _ = event_tx.send(ClusterBridgeEvent::ResourceContextLoadFailed {
                    cluster_id: cluster_id.clone(),
                    generation,
                    kind,
                    namespace,
                    name,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
            }
        }
        other => return Some(other),
    }
    None
}
