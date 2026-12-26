use std::sync::Arc;
use std::time::Duration;

use orbit_core::kubernetes::logs::{
    LogStreamMessage, LogStreamOptions, resolve_workload_pods, select_streamable_pods,
    stream_pod_logs,
};
use orbit_core::kubernetes::manager::KubeManager;
use orbit_core::kubernetes::port_forward::{
    PortForwardRequest, get_persisted_for_cluster, restore_cluster_port_forwards,
    start_port_forward_tunnel, stop_cluster_port_forwards, stop_port_forward_tunnel,
};
use orbit_core::terminal::{
    OpenLocalTerminalParams, OpenPodTerminalParams, TerminalDimensions, TerminalStreamEvent,
};
use tokio::sync::{RwLock, mpsc, oneshot};

use super::super::*;
use crate::state::{ClusterBridgeCommand, ClusterBridgeEvent};

pub const LOG_STREAM_RESOLVE_TIMEOUT: Duration = Duration::from_secs(10);

struct StartLogStreamRequest {
    cluster_id: String,
    stream_id: u64,
    namespace: String,
    workload_kind: String,
    workload_name: String,
    pod_filter: Option<String>,
    container_filter: Option<String>,
    tail_lines: i64,
    since_seconds: Option<i64>,
    previous: bool,
    include_unavailable_pods: bool,
}

#[derive(Default)]
struct LogStreamChildrenGuard {
    cancel_txs: Vec<oneshot::Sender<()>>,
    abort_handles: Vec<tokio::task::AbortHandle>,
}

impl Drop for LogStreamChildrenGuard {
    fn drop(&mut self) {
        for tx in self.cancel_txs.drain(..) {
            let _ = tx.send(());
        }
        for handle in self.abort_handles.drain(..) {
            handle.abort();
        }
    }
}

async fn handle_start_log_stream(
    req: StartLogStreamRequest,
    manager: &Arc<RwLock<KubeManager>>,
    event_tx: &mpsc::UnboundedSender<ClusterBridgeEvent>,
    tracker: &mut BridgeTaskTracker,
    resolve_timeout: Duration,
) {
    tracker.log_streams.stop(req.stream_id);

    let client = {
        let guard = manager.read().await;
        guard.active_client_for_context(&req.cluster_id)
    };
    let Some(client) = client else {
        let _ = event_tx.send(ClusterBridgeEvent::LogStreamStatus {
            cluster_id: req.cluster_id.clone(),
            stream_id: req.stream_id,
            message: format!(
                "No active Kubernetes client for cluster '{}'",
                req.cluster_id
            ),
            is_error: true,
        });
        let _ = event_tx.send(ClusterBridgeEvent::LogStreamEnded {
            cluster_id: req.cluster_id,
            stream_id: req.stream_id,
        });
        return;
    };

    let (stop_tx, mut stop_rx) = oneshot::channel::<()>();
    let stream_id = req.stream_id;
    let stream_cluster_id = req.cluster_id.clone();
    let tx = event_tx.clone();

    // Register the supervisor before yielding so StopLogStream / restart / cancel_all
    // always aborts in-flight resolution and drops any spawned child log workers.
    let supervisor = tokio::spawn(async move {
        let resolve_result = tokio::select! {
            biased;
            _ = &mut stop_rx => return,
            res = tokio::time::timeout(
                resolve_timeout,
                resolve_workload_pods(
                    &client,
                    &req.namespace,
                    &req.workload_name,
                    &req.workload_kind,
                ),
            ) => res,
        };

        let pods = match resolve_result {
            Ok(Ok(pods)) => pods,
            Ok(Err(err)) => {
                let _ = tx.send(ClusterBridgeEvent::LogStreamStatus {
                    cluster_id: req.cluster_id.clone(),
                    stream_id,
                    message: format!(
                        "Failed to resolve pods for {} '{}': {err}",
                        req.workload_kind, req.workload_name
                    ),
                    is_error: true,
                });
                let _ = tx.send(ClusterBridgeEvent::LogStreamEnded {
                    cluster_id: req.cluster_id,
                    stream_id,
                });
                return;
            }
            Err(_) => {
                let _ = tx.send(ClusterBridgeEvent::LogStreamStatus {
                    cluster_id: req.cluster_id.clone(),
                    stream_id,
                    message: format!(
                        "Timed out after {}s resolving pods for {} '{}'",
                        resolve_timeout.as_secs(),
                        req.workload_kind,
                        req.workload_name
                    ),
                    is_error: true,
                });
                let _ = tx.send(ClusterBridgeEvent::LogStreamEnded {
                    cluster_id: req.cluster_id,
                    stream_id,
                });
                return;
            }
        };

        let (selected_pods, excluded_unavailable_count) = select_streamable_pods(
            &pods,
            req.pod_filter.as_deref(),
            req.include_unavailable_pods || req.previous,
        );

        let _ = tx.send(ClusterBridgeEvent::LogTargetsResolved {
            cluster_id: req.cluster_id.clone(),
            stream_id,
            pods,
            active_pod_count: selected_pods.len(),
            excluded_unavailable_count,
        });

        if selected_pods.is_empty() {
            let msg = if excluded_unavailable_count > 0 {
                format!(
                    "No available pods to stream ({excluded_unavailable_count} starting or terminating pod(s) excluded). Enable \"Include unavailable\" to stream them."
                )
            } else {
                format!(
                    "No pods found for {} '{}'.",
                    req.workload_kind, req.workload_name
                )
            };
            let _ = tx.send(ClusterBridgeEvent::LogStreamStatus {
                cluster_id: req.cluster_id.clone(),
                stream_id,
                message: msg,
                is_error: false,
            });
            let _ = tx.send(ClusterBridgeEvent::LogStreamEnded {
                cluster_id: req.cluster_id,
                stream_id,
            });
            return;
        }

        let normalized_container = req
            .container_filter
            .filter(|c| !c.is_empty() && c != "All" && c != "all");
        let normalized_tail = (req.tail_lines > 0).then_some(req.tail_lines);
        let options = LogStreamOptions {
            tail_lines: normalized_tail,
            since_seconds: req.since_seconds,
            previous: req.previous,
        };

        let (msg_tx, msg_rx) = mpsc::unbounded_channel::<LogStreamMessage>();
        let mut children = LogStreamChildrenGuard::default();

        for pod_target in selected_pods {
            let containers_to_stream: Vec<Option<String>> =
                if let Some(ref c) = normalized_container {
                    if pod_target.containers.is_empty() || pod_target.containers.contains(c) {
                        vec![Some(c.clone())]
                    } else {
                        Vec::new()
                    }
                } else if pod_target.containers.len() > 1 {
                    pod_target.containers.iter().cloned().map(Some).collect()
                } else {
                    vec![pod_target.containers.first().cloned()]
                };

            for container in containers_to_stream {
                let (cancel_tx, cancel_rx) = oneshot::channel();
                children.cancel_txs.push(cancel_tx);

                let handle = tokio::spawn(stream_pod_logs(
                    client.clone(),
                    req.namespace.clone(),
                    pod_target.name.clone(),
                    container,
                    options,
                    msg_tx.clone(),
                    cancel_rx,
                ))
                .abort_handle();
                children.abort_handles.push(handle);
            }
        }

        drop(msg_tx);

        tokio::select! {
            biased;
            _ = &mut stop_rx => {}
            _ = forward_log_stream_messages(req.cluster_id, stream_id, msg_rx, tx) => {}
        }
    });

    tracker.log_streams.register(
        stream_cluster_id,
        stream_id,
        vec![stop_tx],
        vec![supervisor.abort_handle()],
    );
}

pub(crate) fn map_terminal_stream_event(event: TerminalStreamEvent) -> ClusterBridgeEvent {
    match event {
        TerminalStreamEvent::Started { session_id, shell } => {
            ClusterBridgeEvent::TerminalStarted { session_id, shell }
        }
        TerminalStreamEvent::Output { session_id, data } => {
            ClusterBridgeEvent::TerminalOutput { session_id, data }
        }
        TerminalStreamEvent::Closed {
            session_id,
            exit_code,
        } => ClusterBridgeEvent::TerminalClosed {
            session_id,
            exit_code,
        },
        TerminalStreamEvent::Error {
            session_id,
            message,
        } => ClusterBridgeEvent::TerminalError {
            session_id,
            message,
        },
    }
}

fn spawn_terminal_event_forwarder(
    mut rx: mpsc::UnboundedReceiver<TerminalStreamEvent>,
    event_tx: mpsc::UnboundedSender<ClusterBridgeEvent>,
) {
    tokio::spawn(async move {
        while let Some(event) = rx.recv().await {
            if event_tx.send(map_terminal_stream_event(event)).is_err() {
                break;
            }
        }
    });
}

pub(super) async fn handle(
    cmd: ClusterBridgeCommand,
    manager: &Arc<RwLock<KubeManager>>,
    event_tx: &mpsc::UnboundedSender<ClusterBridgeEvent>,
    tracker: &mut BridgeTaskTracker,
) -> Option<ClusterBridgeCommand> {
    match cmd {
        ClusterBridgeCommand::StartLogStream {
            cluster_id,
            stream_id,
            namespace,
            workload_kind,
            workload_name,
            pod_filter,
            container_filter,
            tail_lines,
            since_seconds,
            previous,
            include_unavailable_pods,
        } => {
            handle_start_log_stream(
                StartLogStreamRequest {
                    cluster_id,
                    stream_id,
                    namespace,
                    workload_kind,
                    workload_name,
                    pod_filter,
                    container_filter,
                    tail_lines,
                    since_seconds,
                    previous,
                    include_unavailable_pods,
                },
                manager,
                event_tx,
                tracker,
                LOG_STREAM_RESOLVE_TIMEOUT,
            )
            .await;
        }
        ClusterBridgeCommand::StopLogStream { stream_id } => {
            tracker.log_streams.stop(stream_id);
        }
        ClusterBridgeCommand::LoadPortForwards {
            cluster_id,
            generation,
        } => {
            let port_forwards = get_persisted_for_cluster(&cluster_id);
            let _ = event_tx.send(ClusterBridgeEvent::PortForwardsLoaded {
                cluster_id: cluster_id.clone(),
                generation,
                port_forwards,
            });
            let is_connected = {
                let guard = manager.read().await;
                guard.is_cluster_connected(&cluster_id)
            };
            if is_connected {
                let (pf_tx, pf_rx) = mpsc::unbounded_channel();
                spawn_port_forward_event_forwarder(
                    tracker,
                    cluster_id.clone(),
                    pf_rx,
                    event_tx.clone(),
                );
                let manager_clone = manager.clone();
                let task_cluster_id = cluster_id.clone();
                tracker.spawn_for_cluster(task_cluster_id, async move {
                    restore_cluster_port_forwards(manager_clone, cluster_id, pf_tx).await;
                });
            }
        }
        ClusterBridgeCommand::StartPortForward {
            cluster_id,
            namespace,
            kind,
            name,
            local_port,
            remote_port,
        } => {
            let is_connected = {
                let guard = manager.read().await;
                guard.is_cluster_connected(&cluster_id)
            };
            if !is_connected {
                let _ = event_tx.send(ClusterBridgeEvent::PortForwardFailed {
                    cluster_id,
                    id: None,
                    message: "No active Kubernetes context for port forwarding".to_string(),
                });
                return None;
            }
            let (pf_tx, pf_rx) = mpsc::unbounded_channel();
            spawn_port_forward_event_forwarder(
                tracker,
                cluster_id.clone(),
                pf_rx,
                event_tx.clone(),
            );
            let manager_clone = manager.clone();
            let request = PortForwardRequest {
                namespace,
                kind,
                name,
                local_port,
                remote_port,
            };
            let task_cluster_id = cluster_id.clone();
            tracker.spawn_for_cluster(task_cluster_id, async move {
                start_port_forward_tunnel(manager_clone, request, pf_tx, Some(cluster_id)).await;
            });
        }
        ClusterBridgeCommand::StopPortForward { cluster_id, id } => {
            stop_port_forward_tunnel(manager, Some(&cluster_id), &id).await;
            let _ = event_tx.send(ClusterBridgeEvent::PortForwardStopped { cluster_id, id });
        }
        ClusterBridgeCommand::StopSelectedPortForwards { cluster_id, ids } => {
            for id in ids {
                stop_port_forward_tunnel(manager, Some(&cluster_id), &id).await;
                let _ = event_tx.send(ClusterBridgeEvent::PortForwardStopped {
                    cluster_id: cluster_id.clone(),
                    id,
                });
            }
        }
        ClusterBridgeCommand::StopAllPortForwards { cluster_id } => {
            stop_cluster_port_forwards(manager, &cluster_id).await;
            let _ = event_tx.send(ClusterBridgeEvent::PortForwardsCleared { cluster_id });
        }
        ClusterBridgeCommand::SyncActiveWatchers {
            cluster_id,
            generation,
            kinds,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };
            let Some(client) = client else {
                tracker.resource_watchers.stop_cluster(&cluster_id);
                return None;
            };
            let (health_tracker, watch_tx, cluster_cancel_rx) = tracker
                .resource_watchers
                .ensure_cluster_session(&cluster_id, generation, event_tx);
            tracker
                .resource_watchers
                .sync(&cluster_id, generation, &kinds, |kind| {
                    spawn_resource_watcher(
                        kind,
                        client.clone(),
                        health_tracker.clone(),
                        watch_tx.clone(),
                        cluster_cancel_rx.clone(),
                    )
                });
        }
        ClusterBridgeCommand::OpenLocalTerminal {
            session_id,
            shell,
            cols,
            rows,
        } => {
            let config_shell = {
                let guard = manager.read().await;
                guard.config.default_terminal_shell()
            };
            let (term_tx, term_rx) = mpsc::unbounded_channel();
            spawn_terminal_event_forwarder(term_rx, event_tx.clone());
            tracker.terminals.open_local(
                OpenLocalTerminalParams {
                    session_id,
                    shell,
                    size: TerminalDimensions { cols, rows },
                },
                config_shell,
                term_tx,
            );
        }
        ClusterBridgeCommand::OpenPodTerminal {
            cluster_id,
            session_id,
            namespace,
            pod,
            container,
            cols,
            rows,
        } => {
            let client = {
                let guard = manager.read().await;
                guard.active_client_for_context(&cluster_id)
            };
            let Some(client) = client else {
                let _ = event_tx.send(ClusterBridgeEvent::TerminalError {
                    session_id,
                    message: format!("No active Kubernetes client for cluster '{cluster_id}'"),
                });
                return None;
            };
            let (term_tx, term_rx) = mpsc::unbounded_channel();
            spawn_terminal_event_forwarder(term_rx, event_tx.clone());
            tracker.terminals.open_pod(
                client,
                OpenPodTerminalParams {
                    session_id,
                    cluster_id,
                    namespace,
                    pod,
                    container,
                    size: TerminalDimensions { cols, rows },
                },
                term_tx,
            );
        }
        ClusterBridgeCommand::SendTerminalInput { session_id, data } => {
            tracker.terminals.send_input(&session_id, data);
        }
        ClusterBridgeCommand::ResizeTerminal {
            session_id,
            cols,
            rows,
        } => {
            tracker
                .terminals
                .resize(&session_id, TerminalDimensions { cols, rows });
        }
        ClusterBridgeCommand::CloseTerminal { session_id } => {
            tracker.terminals.close_session(&session_id);
        }
        other => return Some(other),
    }
    None
}

#[cfg(test)]
#[path = "../../tests/bridge_streams.rs"]
mod tests;
