use orbit_core::kubernetes::port_forward::PortForwardLifecycleEvent;
use tokio::sync::mpsc;

use super::tasks::BridgeTaskTracker;
use crate::state::ClusterBridgeEvent;

pub(super) fn spawn_port_forward_event_forwarder(
    tracker: &mut BridgeTaskTracker,
    cluster_id: String,
    mut pf_rx: mpsc::UnboundedReceiver<PortForwardLifecycleEvent>,
    event_tx: mpsc::UnboundedSender<ClusterBridgeEvent>,
) {
    let cluster_key = cluster_id.clone();
    tracker.spawn_for_cluster(cluster_key, async move {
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
