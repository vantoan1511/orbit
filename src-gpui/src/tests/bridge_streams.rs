use std::sync::Arc;
use std::time::{Duration, Instant};

use orbit_core::config::{OrbitConfig, TestConfigDirGuard};
use orbit_core::kubernetes::manager::KubeManager;
use orbit_core::kubernetes::port_forward::PortForwardLifecycleEvent;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::{RwLock, mpsc, oneshot};

use super::*;
use crate::bridge::{BridgeTaskTracker, handle_bridge_command_with_tracker};
use crate::state::{ClusterBridgeCommand, ClusterBridgeEvent};

fn manager_with_active_context(ctx: &str) -> Arc<RwLock<KubeManager>> {
    let mut mgr = KubeManager::new_empty(OrbitConfig::default());
    let uri = "http://127.0.0.1:1".parse().expect("valid mock uri");
    let client = kube::Client::try_from(kube::Config::new(uri)).expect("mock kube client");
    mgr.register_pooled_connection(
        ctx.to_string(),
        client,
        &orbit_core::kubernetes::manager::ClusterSwitchOutcome {
            context_name: ctx.to_string(),
            healthy: true,
            k8s_version: Some("v1.31.0".to_string()),
            error_message: None,
        },
        true,
    );
    Arc::new(RwLock::new(mgr))
}

fn manager_with_mock_client(ctx: &str, addr: std::net::SocketAddr) -> Arc<RwLock<KubeManager>> {
    let uri = format!("http://127.0.0.1:{}", addr.port())
        .parse()
        .expect("valid mock uri");
    let client = kube::Client::try_from(kube::Config::new(uri)).expect("mock kube client");
    let mut mgr = KubeManager::new_empty(OrbitConfig::default());
    mgr.register_pooled_connection(
        ctx.to_string(),
        client,
        &orbit_core::kubernetes::manager::ClusterSwitchOutcome {
            context_name: ctx.to_string(),
            healthy: true,
            k8s_version: Some("v1.31.0".to_string()),
            error_message: None,
        },
        true,
    );
    Arc::new(RwLock::new(mgr))
}

async fn spawn_stalled_server() -> (std::net::SocketAddr, tokio::task::AbortHandle) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind stalled listener");
    let addr = listener.local_addr().expect("listener addr");
    let handle = tokio::spawn(async move {
        let mut sockets = Vec::new();
        while let Ok((socket, _)) = listener.accept().await {
            sockets.push(socket);
        }
    })
    .abort_handle();
    (addr, handle)
}

async fn spawn_pod_and_held_log_server() -> (
    std::net::SocketAddr,
    oneshot::Receiver<()>,
    tokio::task::AbortHandle,
) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock k8s listener");
    let addr = listener.local_addr().expect("listener addr");
    let (log_closed_tx, log_closed_rx) = oneshot::channel();
    let log_closed_tx = Arc::new(tokio::sync::Mutex::new(Some(log_closed_tx)));

    let handle = tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let log_closed_tx = Arc::clone(&log_closed_tx);
            tokio::spawn(async move {
                let mut buf = Vec::with_capacity(1024);
                let mut tmp = [0u8; 1024];
                loop {
                    let Ok(n) = socket.read(&mut tmp).await else {
                        return;
                    };
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                        break;
                    }
                }

                let req_str = String::from_utf8_lossy(&buf);
                let target = req_str
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("/");
                let path = target.split('?').next().unwrap_or("/");

                if path == "/api/v1/namespaces/default/pods/web-1" {
                    let body = serde_json::json!({
                        "apiVersion": "v1",
                        "kind": "Pod",
                        "metadata": { "name": "web-1", "namespace": "default" },
                        "spec": { "containers": [{ "name": "app", "image": "nginx:latest" }] },
                        "status": {
                            "phase": "Running",
                            "conditions": [{ "type": "Ready", "status": "True" }]
                        }
                    })
                    .to_string();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = socket.write_all(resp.as_bytes()).await;
                } else if path == "/api/v1/namespaces/default/pods/web-1/log" {
                    let headers = "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nTransfer-Encoding: chunked\r\n\r\n";
                    let _ = socket.write_all(headers.as_bytes()).await;
                    let mut drain = [0u8; 64];
                    loop {
                        match socket.read(&mut drain).await {
                            Ok(0) | Err(_) => break,
                            Ok(_) => {}
                        }
                    }
                    if let Some(tx) = log_closed_tx.lock().await.take() {
                        let _ = tx.send(());
                    }
                } else {
                    let _ = socket
                        .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
                        .await;
                }
            });
        }
    })
    .abort_handle();

    (addr, log_closed_rx, handle)
}

fn sample_start_log_request(cluster_id: &str, stream_id: u64) -> StartLogStreamRequest {
    StartLogStreamRequest {
        cluster_id: cluster_id.to_string(),
        stream_id,
        namespace: "default".to_string(),
        workload_kind: "Pod".to_string(),
        workload_name: "web-1".to_string(),
        pod_filter: None,
        container_filter: None,
        tail_lines: 50,
        since_seconds: None,
        previous: false,
        include_unavailable_pods: false,
    }
}

#[tokio::test]
async fn test_load_port_forwards_tracks_background_tasks_in_tracker() {
    let _guard = TestConfigDirGuard::new("gpui_bridge_streams_load_pf_tracked");
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    let inactive_manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let mut inactive_tracker = BridgeTaskTracker::default();
    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::LoadPortForwards {
            cluster_id: "ctx-a".to_string(),
            generation: 1,
        },
        &inactive_manager,
        &event_tx,
        &mut inactive_tracker,
    )
    .await;
    assert_eq!(inactive_tracker.tracked_task_count(), 0);
    let _ = event_rx.recv().await;

    let active_manager = manager_with_active_context("ctx-a");
    let mut active_tracker = BridgeTaskTracker::default();
    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::LoadPortForwards {
            cluster_id: "ctx-a".to_string(),
            generation: 2,
        },
        &active_manager,
        &event_tx,
        &mut active_tracker,
    )
    .await;
    assert_eq!(active_tracker.tracked_task_count(), 2);

    let loaded = tokio::time::timeout(Duration::from_secs(2), event_rx.recv())
        .await
        .expect("timed out waiting for PortForwardsLoaded");
    assert!(matches!(
        loaded,
        Some(ClusterBridgeEvent::PortForwardsLoaded {
            cluster_id,
            generation: 2,
            ..
        }) if cluster_id == "ctx-a"
    ));

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::DisconnectCluster { cluster_id: None, generation: 3 },
        &active_manager,
        &event_tx,
        &mut active_tracker,
    )
    .await;
    assert_eq!(active_tracker.tracked_task_count(), 0);
}

#[tokio::test]
async fn test_start_port_forward_tracks_background_tasks_and_cancels_on_disconnect() {
    let _guard = TestConfigDirGuard::new("gpui_bridge_streams_start_pf_tracked");
    let manager = manager_with_active_context("ctx-a");
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let mut tracker = BridgeTaskTracker::default();

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::StartPortForward {
            cluster_id: "ctx-a".to_string(),
            namespace: "default".to_string(),
            kind: "Service".to_string(),
            name: String::new(),
            local_port: 8080,
            remote_port: 80,
        },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;
    assert_eq!(tracker.tracked_task_count(), 2);

    let ev = tokio::time::timeout(Duration::from_secs(2), event_rx.recv())
        .await
        .expect("timed out waiting for PortForwardFailed");
    assert!(matches!(
        ev,
        Some(ClusterBridgeEvent::PortForwardFailed {
            cluster_id,
            ..
        }) if cluster_id == "ctx-a"
    ));

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::DisconnectCluster { cluster_id: None, generation: 1 },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;
    assert_eq!(tracker.tracked_task_count(), 0);
}

#[tokio::test]
async fn test_port_forward_event_forwarder_aborted_on_tracker_cancel_all() {
    let mut tracker = BridgeTaskTracker::default();
    let (pf_tx, pf_rx) = mpsc::unbounded_channel();
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    spawn_port_forward_event_forwarder(&mut tracker, "ctx-a".to_string(), pf_rx, event_tx);
    assert_eq!(tracker.tracked_task_count(), 1);

    pf_tx
        .send(PortForwardLifecycleEvent::Stopped {
            id: "pf-1".to_string(),
        })
        .expect("send lifecycle event");
    let ev = tokio::time::timeout(Duration::from_secs(2), event_rx.recv())
        .await
        .expect("timed out waiting for PortForwardStopped");
    assert!(matches!(
        ev,
        Some(ClusterBridgeEvent::PortForwardStopped { cluster_id, id })
            if cluster_id == "ctx-a" && id == "pf-1"
    ));

    tracker.cancel_all();
    tokio::task::yield_now().await;

    assert!(pf_tx.is_closed());
    assert_eq!(tracker.tracked_task_count(), 0);
}

#[tokio::test]
async fn test_start_log_stream_dispatches_non_blocking_on_stalled_cluster() {
    let (addr, server_handle) = spawn_stalled_server().await;
    let manager = manager_with_mock_client("stalled-ctx", addr);
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let mut tracker = BridgeTaskTracker::default();

    let started_at = Instant::now();
    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::StartLogStream {
            cluster_id: "stalled-ctx".to_string(),
            stream_id: 42,
            namespace: "default".to_string(),
            workload_kind: "Pod".to_string(),
            workload_name: "web-1".to_string(),
            pod_filter: None,
            container_filter: None,
            tail_lines: 50,
            since_seconds: None,
            previous: false,
            include_unavailable_pods: false,
        },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;
    assert!(
        started_at.elapsed() < Duration::from_millis(500),
        "StartLogStream must not block the bridge command loop while resolving pods"
    );
    assert_eq!(tracker.log_streams.active_count(), 1);

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::RefreshClusters,
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;
    let ev = tokio::time::timeout(Duration::from_secs(2), event_rx.recv())
        .await
        .expect("timed out waiting for ContextsLoaded");
    assert!(matches!(
        ev,
        Some(ClusterBridgeEvent::ContextsLoaded { .. })
    ));

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::StopLogStream { stream_id: 42 },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;
    tokio::time::sleep(Duration::from_millis(30)).await;

    assert_eq!(tracker.log_streams.active_count(), 0);
    assert!(
        event_rx.try_recv().is_err(),
        "cancelled in-flight resolution must not emit stale events"
    );
    server_handle.abort();
}

#[tokio::test]
async fn test_start_log_stream_times_out_pod_resolution_and_emits_error_and_ended() {
    let (addr, server_handle) = spawn_stalled_server().await;
    let manager = manager_with_mock_client("stalled-ctx", addr);
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let mut tracker = BridgeTaskTracker::default();

    let started_at = Instant::now();
    handle_start_log_stream(
        sample_start_log_request("stalled-ctx", 9),
        &manager,
        &event_tx,
        &mut tracker,
        Duration::from_millis(50),
    )
    .await;
    assert!(started_at.elapsed() < Duration::from_millis(500));

    let ev1 = tokio::time::timeout(Duration::from_secs(2), event_rx.recv())
        .await
        .expect("timed out waiting for timeout status");
    match ev1 {
        Some(ClusterBridgeEvent::LogStreamStatus {
            stream_id: 9,
            is_error: true,
            message,
            ..
        }) => {
            assert!(
                message.contains("Timed out"),
                "unexpected message: {message}"
            );
            assert!(message.contains("web-1"), "unexpected message: {message}");
        }
        other => panic!("expected timeout LogStreamStatus, got {other:?}"),
    }

    let ev2 = tokio::time::timeout(Duration::from_secs(2), event_rx.recv())
        .await
        .expect("timed out waiting for LogStreamEnded");
    assert!(matches!(
        ev2,
        Some(ClusterBridgeEvent::LogStreamEnded { stream_id: 9, .. })
    ));
    server_handle.abort();
}

#[tokio::test]
async fn test_start_log_stream_restart_same_stream_id_cancels_inflight_resolution() {
    let (addr, server_handle) = spawn_stalled_server().await;
    let manager = manager_with_mock_client("stalled-ctx", addr);
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let mut tracker = BridgeTaskTracker::default();

    // First attempt with a long timeout that would not fire before the test completes.
    handle_start_log_stream(
        sample_start_log_request("stalled-ctx", 7),
        &manager,
        &event_tx,
        &mut tracker,
        Duration::from_secs(30),
    )
    .await;
    assert_eq!(tracker.log_streams.active_count(), 1);

    // Second attempt for the same stream_id cancels the first and times out quickly.
    handle_start_log_stream(
        sample_start_log_request("stalled-ctx", 7),
        &manager,
        &event_tx,
        &mut tracker,
        Duration::from_millis(50),
    )
    .await;
    assert_eq!(tracker.log_streams.active_count(), 1);

    let ev1 = tokio::time::timeout(Duration::from_secs(2), event_rx.recv())
        .await
        .expect("timed out waiting for second attempt timeout status");
    assert!(matches!(
        ev1,
        Some(ClusterBridgeEvent::LogStreamStatus {
            stream_id: 7,
            is_error: true,
            ..
        })
    ));
    let ev2 = tokio::time::timeout(Duration::from_secs(2), event_rx.recv())
        .await
        .expect("timed out waiting for second attempt ended event");
    assert!(matches!(
        ev2,
        Some(ClusterBridgeEvent::LogStreamEnded { stream_id: 7, .. })
    ));
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(event_rx.try_recv().is_err());
    server_handle.abort();
}

#[tokio::test]
async fn test_start_log_stream_resolves_and_cleans_up_child_tasks_on_stop() {
    let (addr, log_closed_rx, server_handle) = spawn_pod_and_held_log_server().await;
    let manager = manager_with_mock_client("mock-ctx", addr);
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let mut tracker = BridgeTaskTracker::default();

    handle_start_log_stream(
        sample_start_log_request("mock-ctx", 11),
        &manager,
        &event_tx,
        &mut tracker,
        LOG_STREAM_RESOLVE_TIMEOUT,
    )
    .await;

    let ev = tokio::time::timeout(Duration::from_secs(2), event_rx.recv())
        .await
        .expect("timed out waiting for LogTargetsResolved");
    assert!(matches!(
        ev,
        Some(ClusterBridgeEvent::LogTargetsResolved {
            stream_id: 11,
            active_pod_count: 1,
            ..
        })
    ));

    // Give the spawned stream_pod_logs worker a moment to establish the /log connection.
    tokio::time::sleep(Duration::from_millis(50)).await;

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::StopLogStream { stream_id: 11 },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;
    assert_eq!(tracker.log_streams.active_count(), 0);

    tokio::time::timeout(Duration::from_secs(1), log_closed_rx)
        .await
        .expect("child stream_pod_logs TCP connection should close promptly on StopLogStream")
        .expect("log_closed_tx dropped unexpectedly");
    server_handle.abort();
}
