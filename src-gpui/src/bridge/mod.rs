use std::sync::Arc;
use std::time::Duration;

use orbit_core::kubernetes::manager::KubeManager;
use tokio::sync::{RwLock, mpsc};

use crate::state::{ClusterBridgeCommand, ClusterBridgeEvent};

mod commands;
mod log_stream;
mod port_forward;
mod tasks;
mod watchers;

pub use commands::*;
pub use log_stream::*;
use port_forward::*;
pub use tasks::*;
pub use watchers::*;

pub const WATCH_CHANNEL_CAPACITY: usize = 64;
pub const WATCH_BRIDGE_COALESCE_INTERVAL: Duration = Duration::from_millis(150);
const WATCHER_GIVE_UP_CHECK_INTERVAL: Duration = Duration::from_secs(5);
pub const LOG_BRIDGE_FLUSH_INTERVAL: Duration = Duration::from_millis(16);
pub const LOG_BRIDGE_MAX_BATCH_LINES: usize = 1_000;
const BRIDGE_PORT_FORWARD_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);
const BRIDGE_RUNTIME_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);

pub(crate) async fn shutdown_bridge_resources(
    manager: &Arc<RwLock<KubeManager>>,
    tracker: &mut BridgeTaskTracker,
) {
    tracker.cancel_all();
    tracker.terminals.close_all();
    if tokio::time::timeout(
        BRIDGE_PORT_FORWARD_SHUTDOWN_TIMEOUT,
        orbit_core::kubernetes::port_forward::stop_all_active_port_forwards(manager),
    )
    .await
    .is_err()
    {
        tracing::warn!(
            timeout_secs = BRIDGE_PORT_FORWARD_SHUTDOWN_TIMEOUT.as_secs(),
            "Timed out stopping active port forwards during bridge shutdown"
        );
    }
}
pub struct ClusterBridge {
    pub command_tx: mpsc::UnboundedSender<ClusterBridgeCommand>,
    pub event_rx: mpsc::UnboundedReceiver<ClusterBridgeEvent>,
}

pub struct ClusterBridgeWorkerEndpoints {
    pub command_rx: mpsc::UnboundedReceiver<ClusterBridgeCommand>,
    pub event_tx: mpsc::UnboundedSender<ClusterBridgeEvent>,
}

pub fn create_cluster_bridge_channels() -> (ClusterBridge, ClusterBridgeWorkerEndpoints) {
    let (command_tx, command_rx) = mpsc::unbounded_channel::<ClusterBridgeCommand>();
    let (event_tx, event_rx) = mpsc::unbounded_channel::<ClusterBridgeEvent>();
    (
        ClusterBridge {
            command_tx,
            event_rx,
        },
        ClusterBridgeWorkerEndpoints {
            command_rx,
            event_tx,
        },
    )
}

pub fn spawn_cluster_bridge_thread(
    endpoints: ClusterBridgeWorkerEndpoints,
) -> Option<std::thread::JoinHandle<()>> {
    let ClusterBridgeWorkerEndpoints {
        mut command_rx,
        event_tx,
    } = endpoints;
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
                        generation: 0,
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
                    if matches!(cmd, ClusterBridgeCommand::Shutdown) {
                        break;
                    }
                    handle_bridge_command_with_tracker(
                        cmd,
                        &manager,
                        &thread_event_tx,
                        &mut tracker,
                    )
                    .await;
                }
                shutdown_bridge_resources(&manager, &mut tracker).await;
            });
            rt.shutdown_timeout(BRIDGE_RUNTIME_SHUTDOWN_TIMEOUT);
        });

    match spawn_res {
        Ok(handle) => Some(handle),
        Err(err) => {
            tracing::error!(error = %err, "Failed to spawn GPUI kube bridge thread");
            let _ = event_tx.send(ClusterBridgeEvent::ConnectionError {
                generation: 0,
                cluster_id: None,
                message: format!("Failed to spawn background bridge thread: {err}"),
                clusters: Vec::new(),
            });
            None
        }
    }
}

#[allow(dead_code)]
pub fn start_cluster_bridge() -> ClusterBridge {
    let (bridge, endpoints) = create_cluster_bridge_channels();
    spawn_cluster_bridge_thread(endpoints);
    bridge
}

#[cfg(test)]
#[path = "../tests/bridge.rs"]
mod tests;
