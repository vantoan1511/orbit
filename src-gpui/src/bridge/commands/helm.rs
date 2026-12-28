use std::sync::Arc;

use orbit_core::helm::{get_helm_release_detail, list_helm_releases};
use orbit_core::kubernetes::manager::KubeManager;
use tokio::sync::{RwLock, mpsc};

use super::super::BridgeTaskTracker;
use crate::state::{ClusterBridgeCommand, ClusterBridgeEvent};

pub(super) async fn handle(
    cmd: ClusterBridgeCommand,
    manager: &Arc<RwLock<KubeManager>>,
    event_tx: &mpsc::UnboundedSender<ClusterBridgeEvent>,
    tracker: &mut BridgeTaskTracker,
) -> Option<ClusterBridgeCommand> {
    match cmd {
        ClusterBridgeCommand::LoadHelmReleases {
            cluster_id,
            generation,
            namespaces,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match list_helm_releases(&client, namespaces.as_deref()).await {
                        Ok(releases) => {
                            let _ = tx.send(ClusterBridgeEvent::HelmReleasesLoaded {
                                cluster_id,
                                generation,
                                releases,
                            });
                        }
                        Err(err) => {
                            let _ = tx.send(ClusterBridgeEvent::HelmReleasesLoadFailed {
                                cluster_id,
                                generation,
                                forbidden: err.is_forbidden(),
                                message: err.to_string(),
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::HelmReleasesLoadFailed {
                    cluster_id,
                    generation,
                    forbidden: false,
                    message: "No active Kubernetes client for this cluster".to_string(),
                });
            }
            None
        }
        ClusterBridgeCommand::LoadHelmReleaseDetail {
            cluster_id,
            generation,
            namespace,
            name,
            revision,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };

            if let Some(client) = client {
                let tx = event_tx.clone();
                tracker.spawn(async move {
                    match get_helm_release_detail(&client, &namespace, &name, revision).await {
                        Ok(detail) => {
                            let _ = tx.send(ClusterBridgeEvent::HelmReleaseDetailLoaded {
                                cluster_id,
                                generation,
                                detail,
                            });
                        }
                        Err(err) => {
                            let _ = tx.send(ClusterBridgeEvent::HelmReleaseDetailLoadFailed {
                                cluster_id,
                                generation,
                                namespace,
                                name,
                                revision,
                                forbidden: err.is_forbidden(),
                                message: err.to_string(),
                            });
                        }
                    }
                });
            } else {
                let _ = event_tx.send(ClusterBridgeEvent::HelmReleaseDetailLoadFailed {
                    cluster_id,
                    generation,
                    namespace,
                    name,
                    revision,
                    forbidden: false,
                    message: "No active Kubernetes client for this cluster".to_string(),
                });
            }
            None
        }
        other => Some(other),
    }
}
