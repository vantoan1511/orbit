use super::*;
use k8s_openapi::api::core::v1::{
    Container, ContainerState, ContainerStateRunning, ContainerStateWaiting, ContainerStatus,
    PodSpec, PodStatus,
};
use k8s_openapi::apimachinery::pkg::apis::meta::v1::{ObjectMeta, Time};
use kube::error::ErrorResponse;

fn make_pod(name: &str, phase: &str, terminating: bool, waiting_only: bool) -> Pod {
    let container_statuses = if waiting_only {
        Some(vec![ContainerStatus {
            name: "app".to_string(),
            state: Some(ContainerState {
                waiting: Some(ContainerStateWaiting {
                    reason: Some("ContainerCreating".to_string()),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        }])
    } else {
        Some(vec![ContainerStatus {
            name: "app".to_string(),
            state: Some(ContainerState {
                running: Some(ContainerStateRunning::default()),
                ..Default::default()
            }),
            ..Default::default()
        }])
    };

    Pod {
        metadata: ObjectMeta {
            name: Some(name.to_string()),
            deletion_timestamp: if terminating {
                Some(Time(chrono::Utc::now()))
            } else {
                None
            },
            ..Default::default()
        },
        spec: Some(PodSpec {
            containers: vec![Container {
                name: "app".to_string(),
                ..Default::default()
            }],
            ..Default::default()
        }),
        status: Some(PodStatus {
            phase: Some(phase.to_string()),
            container_statuses,
            ..Default::default()
        }),
    }
}

#[test]
fn test_is_pod_log_available_excludes_terminating_and_pending_pods() {
    let running = make_pod("pod-run", "Running", false, false);
    assert!(is_pod_log_available(&running));

    let succeeded = make_pod("pod-done", "Succeeded", false, false);
    assert!(is_pod_log_available(&succeeded));

    let terminating = make_pod("pod-term", "Running", true, false);
    assert!(!is_pod_log_available(&terminating));

    let pending = make_pod("pod-pend", "Pending", false, false);
    assert!(!is_pod_log_available(&pending));

    let waiting = make_pod("pod-wait", "Running", false, true);
    assert!(!is_pod_log_available(&waiting));
}

#[test]
fn test_select_streamable_pods_respects_include_unavailable_and_pod_filter() {
    let targets = vec![
        WorkloadPodTarget {
            name: "pod-a".to_string(),
            containers: vec!["app".to_string()],
            phase: "Running".to_string(),
            is_terminating: false,
            is_available: true,
        },
        WorkloadPodTarget {
            name: "pod-b".to_string(),
            containers: vec!["app".to_string()],
            phase: "Pending".to_string(),
            is_terminating: false,
            is_available: false,
        },
        WorkloadPodTarget {
            name: "pod-c".to_string(),
            containers: vec!["app".to_string()],
            phase: "Running".to_string(),
            is_terminating: false,
            is_available: true,
        },
    ];

    let (selected, excluded) = select_streamable_pods(&targets, None, false);
    assert_eq!(excluded, 1);
    assert_eq!(selected.len(), 2);
    assert_eq!(selected[0].name, "pod-a");
    assert_eq!(selected[1].name, "pod-c");

    let (selected_all, excluded_all) = select_streamable_pods(&targets, None, true);
    assert_eq!(excluded_all, 0);
    assert_eq!(selected_all.len(), 3);

    let (filtered, excluded_filtered) = select_streamable_pods(&targets, Some("pod-a"), false);
    assert_eq!(excluded_filtered, 1);
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].name, "pod-a");
}

#[test]
fn test_parse_k8s_log_line_splits_rfc3339_timestamp_and_message() {
    let (ts, msg) = parse_k8s_log_line("2026-11-25T12:00:00.123456Z hello world");
    assert_eq!(ts, Some("2026-11-25T12:00:00.123456Z"));
    assert_eq!(msg, "hello world");

    let (ts2, msg2) = parse_k8s_log_line("plain line without timestamp");
    assert_eq!(ts2, None);
    assert_eq!(msg2, "plain line without timestamp");
}

#[test]
fn test_format_logs_as_json_and_csv_escapes_special_characters() {
    let rows = vec![
        LogExportRow {
            timestamp: Some("2026-11-25T12:00:00Z".to_string()),
            pod: "pod-a".to_string(),
            container: "app".to_string(),
            message: "hello, \"world\"\nline2".to_string(),
        },
        LogExportRow {
            timestamp: None,
            pod: "pod-b".to_string(),
            container: "sidecar".to_string(),
            message: "ok".to_string(),
        },
    ];

    let Ok(json) = format_logs_as_json(&rows) else {
        panic!("json serialization failed");
    };
    let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&json) else {
        panic!("invalid json output");
    };
    assert_eq!(parsed.as_array().map(Vec::len), Some(2));
    assert_eq!(parsed[0]["pod"], "pod-a");

    let csv = format_logs_as_csv(&rows);
    assert!(csv.starts_with("timestamp,pod,container,message\n"));
    assert!(csv.contains("\"hello, \"\"world\"\"\nline2\""));
    assert!(csv.contains(",pod-b,sidecar,ok\n"));
}

#[test]
fn test_extract_waiting_container_message() {
    let err = kube::Error::Api(ErrorResponse {
        status: "Failure".to_string(),
        message: "container \"app\" in pod \"p\" is waiting to start: ImagePullBackOff".to_string(),
        reason: "BadRequest".to_string(),
        code: 400,
    });
    assert!(extract_waiting_container_message(&err).is_some());

    let other = kube::Error::Api(ErrorResponse {
        status: "Failure".to_string(),
        message: "pods \"p\" not found".to_string(),
        reason: "NotFound".to_string(),
        code: 404,
    });
    assert!(extract_waiting_container_message(&other).is_none());
}

#[test]
fn test_reconnect_backoff_delay_exponential_with_cap() {
    use std::time::Duration;

    assert_eq!(reconnect_backoff_delay(0), Duration::from_secs(1));
    assert_eq!(reconnect_backoff_delay(1), Duration::from_secs(1));
    assert_eq!(reconnect_backoff_delay(2), Duration::from_secs(2));
    assert_eq!(reconnect_backoff_delay(3), Duration::from_secs(4));
    assert_eq!(reconnect_backoff_delay(4), Duration::from_secs(8));
    assert_eq!(reconnect_backoff_delay(5), Duration::from_secs(15));
    assert_eq!(reconnect_backoff_delay(10), Duration::from_secs(15));
}

#[test]
fn test_classify_log_stream_error_handles_non_retryable_waiting_watcher_and_transient() {
    let forbidden = kube::Error::Api(ErrorResponse {
        status: "Failure".to_string(),
        message: "pods \"p\" is forbidden".to_string(),
        reason: "Forbidden".to_string(),
        code: 403,
    });
    assert_eq!(
        classify_log_stream_error(&forbidden),
        LogStreamErrorKind::NonRetryable
    );

    let not_found = kube::Error::Api(ErrorResponse {
        status: "Failure".to_string(),
        message: "pods \"p\" not found".to_string(),
        reason: "NotFound".to_string(),
        code: 404,
    });
    assert_eq!(
        classify_log_stream_error(&not_found),
        LogStreamErrorKind::NonRetryable
    );

    let waiting = kube::Error::Api(ErrorResponse {
        status: "Failure".to_string(),
        message: "container \"app\" in pod \"p\" is waiting to start: ContainerCreating"
            .to_string(),
        reason: "BadRequest".to_string(),
        code: 400,
    });
    assert_eq!(
        classify_log_stream_error(&waiting),
        LogStreamErrorKind::ContainerWaiting
    );

    let fsnotify = kube::Error::Api(ErrorResponse {
        status: "Failure".to_string(),
        message: "failed to create fsnotify watcher: too many open files".to_string(),
        reason: "InternalError".to_string(),
        code: 500,
    });
    assert_eq!(
        classify_log_stream_error(&fsnotify),
        LogStreamErrorKind::FileWatcherLimit
    );

    let inotify = kube::Error::Api(ErrorResponse {
        status: "Failure".to_string(),
        message: "inotify max_user_watches reached".to_string(),
        reason: "InternalError".to_string(),
        code: 500,
    });
    assert_eq!(
        classify_log_stream_error(&inotify),
        LogStreamErrorKind::FileWatcherLimit
    );

    let transient = kube::Error::Api(ErrorResponse {
        status: "Failure".to_string(),
        message: "connection reset".to_string(),
        reason: "InternalError".to_string(),
        code: 500,
    });
    assert_eq!(
        classify_log_stream_error(&transient),
        LogStreamErrorKind::Transient
    );
}

#[test]
fn test_next_since_timestamp_updates_only_on_valid_rfc3339() {
    let prev = Some("2026-11-25T12:00:00Z");
    assert_eq!(
        next_since_timestamp(prev, "2026-11-25T12:00:05.500Z next log line"),
        Some("2026-11-25T12:00:05.500Z".to_string())
    );
    assert_eq!(
        next_since_timestamp(prev, "plain line without timestamp"),
        Some("2026-11-25T12:00:00Z".to_string())
    );
    assert_eq!(next_since_timestamp(None, "plain line"), None);
}

#[test]
fn test_next_reconnect_attempt_backs_off_on_immediate_eof_and_resets_after_stable_stream() {
    let short = Duration::from_millis(50);
    let stable = Duration::from_secs(LOG_RECONNECT_STABLE_RESET_SECS);

    let a1 = next_reconnect_attempt(0, short);
    let a2 = next_reconnect_attempt(a1, short);
    let a3 = next_reconnect_attempt(a2, short);
    let a4 = next_reconnect_attempt(a3, short);
    let a5 = next_reconnect_attempt(a4, short);

    assert_eq!((a1, a2, a3, a4, a5), (1, 2, 3, 4, 5));
    assert_eq!(reconnect_backoff_delay(a1), Duration::from_secs(1));
    assert_eq!(reconnect_backoff_delay(a2), Duration::from_secs(2));
    assert_eq!(reconnect_backoff_delay(a3), Duration::from_secs(4));
    assert_eq!(reconnect_backoff_delay(a4), Duration::from_secs(8));
    assert_eq!(reconnect_backoff_delay(a5), Duration::from_secs(15));

    assert_eq!(next_reconnect_attempt(a5, stable), 1);
}

#[test]
fn test_is_previous_container_not_found_error() {
    let missing_prev = kube::Error::Api(ErrorResponse {
        status: "Failure".to_string(),
        message: "previous terminated container \"app\" in pod \"p\" not found".to_string(),
        reason: "BadRequest".to_string(),
        code: 400,
    });
    assert!(is_previous_container_not_found_error(&missing_prev));

    let not_found_404 = kube::Error::Api(ErrorResponse {
        status: "Failure".to_string(),
        message: "previous terminated container \"app\" in pod \"p\" not found".to_string(),
        reason: "NotFound".to_string(),
        code: 404,
    });
    assert!(!is_previous_container_not_found_error(&not_found_404));

    let waiting = kube::Error::Api(ErrorResponse {
        status: "Failure".to_string(),
        message: "container \"app\" in pod \"p\" is waiting to start: ContainerCreating"
            .to_string(),
        reason: "BadRequest".to_string(),
        code: 400,
    });
    assert!(!is_previous_container_not_found_error(&waiting));
}

#[test]
fn test_classify_log_stream_error_previous_not_found() {
    let missing_prev = kube::Error::Api(ErrorResponse {
        status: "Failure".to_string(),
        message: "previous terminated container \"app\" in pod \"p\" not found".to_string(),
        reason: "BadRequest".to_string(),
        code: 400,
    });
    assert_eq!(
        classify_log_stream_error(&missing_prev),
        LogStreamErrorKind::PreviousContainerNotFound
    );
}

#[test]
fn test_build_log_params_since_seconds_omits_tail_lines_and_respects_since_time() {
    let container = Some("app".to_string());

    let lp_since = build_log_params(
        &container,
        LogStreamOptions {
            tail_lines: Some(50),
            since_seconds: Some(900),
            previous: false,
        },
        None,
        true,
    );
    assert_eq!(lp_since.since_seconds, Some(900));
    assert_eq!(lp_since.tail_lines, None);
    assert_eq!(lp_since.since_time, None);
    assert!(lp_since.follow);
    assert!(!lp_since.previous);

    let lp_prev = build_log_params(
        &container,
        LogStreamOptions {
            tail_lines: Some(50),
            since_seconds: None,
            previous: true,
        },
        None,
        true,
    );
    assert!(lp_prev.previous);
    assert!(!lp_prev.follow);
    assert_eq!(lp_prev.tail_lines, Some(50));
    assert_eq!(lp_prev.since_seconds, None);

    let lp_cursor = build_log_params(
        &container,
        LogStreamOptions {
            tail_lines: Some(50),
            since_seconds: Some(900),
            previous: false,
        },
        chrono::DateTime::parse_from_rfc3339("2026-12-19T12:00:00Z")
            .ok()
            .map(|dt| dt.with_timezone(&chrono::Utc)),
        true,
    );
    assert!(lp_cursor.since_time.is_some());
    assert_eq!(lp_cursor.since_seconds, None);
    assert_eq!(lp_cursor.tail_lines, None);
}

#[test]
fn test_is_terminal_pod_phase_detects_succeeded_and_failed() {
    assert!(is_terminal_pod_phase(&make_pod(
        "p",
        "Succeeded",
        false,
        false
    )));
    assert!(is_terminal_pod_phase(&make_pod(
        "p", "Failed", false, false
    )));
    assert!(!is_terminal_pod_phase(&make_pod(
        "p", "Running", false, false
    )));
    assert!(!is_terminal_pod_phase(&make_pod(
        "p", "Pending", false, false
    )));
    assert!(!is_terminal_pod_phase(&make_pod(
        "p", "Unknown", false, false
    )));

    let no_status = Pod {
        metadata: ObjectMeta {
            name: Some("p".to_string()),
            ..Default::default()
        },
        spec: None,
        status: None,
    };
    assert!(!is_terminal_pod_phase(&no_status));
}

#[test]
fn test_reconnect_cursor_skips_trailing_second_overlap_and_preserves_later_subsecond_lines() {
    let mut cursor = LogReconnectCursor::default();
    cursor.record_delivered("2026-12-25T12:00:05.100Z a");
    cursor.record_delivered("2026-12-25T12:00:05.750Z b");

    let mut filter = cursor.begin_reconnect_filter();
    assert!(!filter.should_emit("2026-12-25T12:00:05.100Z a"));
    assert!(!filter.should_emit("2026-12-25T12:00:05.750Z b"));
    assert!(filter.should_emit("2026-12-25T12:00:05.900Z c"));
    assert!(filter.should_emit("2026-12-25T12:00:06.050Z d"));
}

#[test]
fn test_reconnect_cursor_handles_duplicate_lines_at_identical_nanosecond_timestamp() {
    let mut cursor = LogReconnectCursor::default();
    cursor.record_delivered("2026-12-25T12:00:05.500Z ok");
    cursor.record_delivered("2026-12-25T12:00:05.500Z ok");
    cursor.record_delivered("2026-12-25T12:00:05.500Z done");

    let mut filter = cursor.begin_reconnect_filter();
    assert!(!filter.should_emit("2026-12-25T12:00:05.500Z ok"));
    assert!(!filter.should_emit("2026-12-25T12:00:05.500Z ok"));
    assert!(!filter.should_emit("2026-12-25T12:00:05.500Z done"));
    assert!(filter.should_emit("2026-12-25T12:00:05.500Z ok"));

    cursor.record_delivered("2026-12-25T12:00:05.500Z ok");
    let mut second_filter = cursor.begin_reconnect_filter();
    assert!(!second_filter.should_emit("2026-12-25T12:00:05.500Z ok"));
    assert!(!second_filter.should_emit("2026-12-25T12:00:05.500Z ok"));
    assert!(!second_filter.should_emit("2026-12-25T12:00:05.500Z ok"));
    assert!(!second_filter.should_emit("2026-12-25T12:00:05.500Z done"));
}

#[test]
fn test_reconnect_cursor_is_idempotent_across_consecutive_empty_reconnects() {
    let mut cursor = LogReconnectCursor::default();
    cursor.record_delivered("2026-12-25T12:00:05.100Z a");
    cursor.record_delivered("2026-12-25T12:00:05.750Z b");

    let mut f1 = cursor.begin_reconnect_filter();
    assert!(!f1.should_emit("2026-12-25T12:00:05.100Z a"));
    assert!(!f1.should_emit("2026-12-25T12:00:05.750Z b"));

    let mut f2 = cursor.begin_reconnect_filter();
    assert!(!f2.should_emit("2026-12-25T12:00:05.100Z a"));
    assert!(!f2.should_emit("2026-12-25T12:00:05.750Z b"));
}

#[test]
fn test_reconnect_cursor_handles_timezone_equivalence_and_untimestamped_lines() {
    let empty_cursor = LogReconnectCursor::default();
    let mut empty_filter = empty_cursor.begin_reconnect_filter();
    assert!(empty_filter.should_emit("plain message"));

    let mut cursor = LogReconnectCursor::default();
    cursor.record_delivered("2026-12-25T14:00:05.500+02:00 hello");

    let mut filter = cursor.begin_reconnect_filter();
    assert!(!filter.should_emit("2026-12-25T12:00:05.500000000Z hello"));
    assert!(filter.should_emit("plain message"));
}

mod mock_log_server {
    use std::collections::{HashMap, VecDeque};
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    pub struct MockResponse {
        pub status: u16,
        pub content_type: &'static str,
        pub body: String,
    }

    pub struct MockLogServer {
        addr: std::net::SocketAddr,
        recorded_targets: Arc<Mutex<Vec<String>>>,
        handle: tokio::task::JoinHandle<()>,
    }

    impl MockLogServer {
        pub async fn start(routes: HashMap<String, VecDeque<MockResponse>>) -> Self {
            let Ok(listener) = TcpListener::bind("127.0.0.1:0").await else {
                panic!("failed to bind mock log server");
            };
            let Ok(addr) = listener.local_addr() else {
                panic!("failed to read mock log server addr");
            };
            let recorded_targets = Arc::new(Mutex::new(Vec::new()));
            let recorded_clone = Arc::clone(&recorded_targets);
            let routes = Arc::new(Mutex::new(routes));

            let handle = tokio::spawn(async move {
                loop {
                    let Ok((mut socket, _)) = listener.accept().await else {
                        break;
                    };
                    let recorded = Arc::clone(&recorded_clone);
                    let routes = Arc::clone(&routes);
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
                            .unwrap_or("/")
                            .to_string();
                        let path = target.split('?').next().unwrap_or("/").to_string();

                        if let Ok(mut guard) = recorded.lock() {
                            guard.push(target);
                        }

                        let resp = routes
                            .lock()
                            .ok()
                            .and_then(|mut map| map.get_mut(&path).and_then(VecDeque::pop_front))
                            .unwrap_or(MockResponse {
                                status: 404,
                                content_type: "application/json",
                                body: serde_json::json!({
                                    "kind": "Status",
                                    "apiVersion": "v1",
                                    "status": "Failure",
                                    "message": format!("not found: {path}"),
                                    "reason": "NotFound",
                                    "code": 404
                                })
                                .to_string(),
                            });

                        let reason = match resp.status {
                            200 => "OK",
                            404 => "Not Found",
                            500 => "Internal Server Error",
                            _ => "Error",
                        };
                        let http_resp = format!(
                            "HTTP/1.1 {} {reason}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            resp.status,
                            resp.content_type,
                            resp.body.len(),
                            resp.body
                        );
                        let _ = socket.write_all(http_resp.as_bytes()).await;
                        let _ = socket.shutdown().await;
                    });
                }
            });

            Self {
                addr,
                recorded_targets,
                handle,
            }
        }

        pub fn client(&self) -> kube::Client {
            let Ok(uri) = format!("http://127.0.0.1:{}", self.addr.port()).parse::<http::Uri>()
            else {
                panic!("invalid mock server uri");
            };
            let config = kube::Config::new(uri);
            let Ok(client) = kube::Client::try_from(config) else {
                panic!("failed to build kube client");
            };
            client
        }

        pub fn recorded_targets(&self) -> Vec<String> {
            self.recorded_targets
                .lock()
                .map(|g| g.clone())
                .unwrap_or_default()
        }
    }

    impl Drop for MockLogServer {
        fn drop(&mut self) {
            self.handle.abort();
        }
    }
}

fn pod_status_json(name: &str, phase: &str) -> String {
    serde_json::json!({
        "apiVersion": "v1",
        "kind": "Pod",
        "metadata": { "name": name, "namespace": "default" },
        "spec": { "containers": [{ "name": "app", "image": "busybox" }] },
        "status": { "phase": phase }
    })
    .to_string()
}

fn k8s_status_error_json(code: u16, reason: &str, message: &str) -> String {
    serde_json::json!({
        "kind": "Status",
        "apiVersion": "v1",
        "status": "Failure",
        "message": message,
        "reason": reason,
        "code": code
    })
    .to_string()
}

async fn run_stream_to_end(client: kube::Client, pod_name: &str) -> Vec<LogStreamMessage> {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let (_cancel_tx, cancel_rx) = oneshot::channel();
    let handle = tokio::spawn(stream_pod_logs(
        client,
        "default".to_string(),
        pod_name.to_string(),
        Some("app".to_string()),
        LogStreamOptions::default(),
        tx,
        cancel_rx,
    ));

    let mut messages = Vec::new();
    let result = tokio::time::timeout(Duration::from_secs(10), async {
        while let Some(msg) = rx.recv().await {
            let is_ended = matches!(msg, LogStreamMessage::Ended { .. });
            messages.push(msg);
            if is_ended {
                break;
            }
        }
    })
    .await;
    assert!(
        result.is_ok(),
        "stream_pod_logs timed out waiting for Ended"
    );
    let _ = handle.await;
    messages
}

fn collect_delivered_lines(messages: &[LogStreamMessage]) -> Vec<String> {
    messages
        .iter()
        .filter_map(|m| match m {
            LogStreamMessage::Lines { lines, .. } => Some(lines.as_slice()),
            _ => None,
        })
        .flatten()
        .cloned()
        .collect()
}

#[tokio::test]
async fn test_stream_pod_logs_ends_cleanly_for_succeeded_pod_without_reconnecting() {
    use mock_log_server::{MockLogServer, MockResponse};
    use std::collections::{HashMap, VecDeque};

    let mut routes = HashMap::new();
    routes.insert(
        "/api/v1/namespaces/default/pods/job-ok/log".to_string(),
        VecDeque::from([MockResponse {
            status: 200,
            content_type: "text/plain",
            body: "2026-12-25T12:00:01.100Z first\n2026-12-25T12:00:02.200Z second\n".to_string(),
        }]),
    );
    routes.insert(
        "/api/v1/namespaces/default/pods/job-ok".to_string(),
        VecDeque::from([MockResponse {
            status: 200,
            content_type: "application/json",
            body: pod_status_json("job-ok", "Succeeded"),
        }]),
    );

    let server = MockLogServer::start(routes).await;
    let messages = run_stream_to_end(server.client(), "job-ok").await;

    assert!(
        messages
            .iter()
            .any(|m| matches!(m, LogStreamMessage::Connected { .. }))
    );
    assert!(
        messages
            .iter()
            .any(|m| matches!(m, LogStreamMessage::Ended { .. }))
    );
    assert!(
        !messages
            .iter()
            .any(|m| matches!(m, LogStreamMessage::Reconnecting { .. }))
    );
    assert_eq!(
        collect_delivered_lines(&messages),
        vec![
            "2026-12-25T12:00:01.100Z first".to_string(),
            "2026-12-25T12:00:02.200Z second".to_string(),
        ]
    );

    let log_hits = server
        .recorded_targets()
        .into_iter()
        .filter(|t| t.starts_with("/api/v1/namespaces/default/pods/job-ok/log"))
        .count();
    assert_eq!(log_hits, 1);
}

#[tokio::test]
async fn test_stream_pod_logs_ends_cleanly_for_failed_pod_without_reconnecting() {
    use mock_log_server::{MockLogServer, MockResponse};
    use std::collections::{HashMap, VecDeque};

    let mut routes = HashMap::new();
    routes.insert(
        "/api/v1/namespaces/default/pods/job-fail/log".to_string(),
        VecDeque::from([MockResponse {
            status: 200,
            content_type: "text/plain",
            body: "2026-12-25T12:00:01.100Z boom\n".to_string(),
        }]),
    );
    routes.insert(
        "/api/v1/namespaces/default/pods/job-fail".to_string(),
        VecDeque::from([MockResponse {
            status: 200,
            content_type: "application/json",
            body: pod_status_json("job-fail", "Failed"),
        }]),
    );

    let server = MockLogServer::start(routes).await;
    let messages = run_stream_to_end(server.client(), "job-fail").await;

    assert!(
        messages
            .iter()
            .any(|m| matches!(m, LogStreamMessage::Ended { .. }))
    );
    assert!(
        !messages
            .iter()
            .any(|m| matches!(m, LogStreamMessage::Reconnecting { .. }))
    );
    let log_hits = server
        .recorded_targets()
        .into_iter()
        .filter(|t| t.starts_with("/api/v1/namespaces/default/pods/job-fail/log"))
        .count();
    assert_eq!(log_hits, 1);
}

#[tokio::test]
async fn test_stream_pod_logs_ends_cleanly_when_pod_deleted_after_eof() {
    use mock_log_server::{MockLogServer, MockResponse};
    use std::collections::{HashMap, VecDeque};

    let mut routes = HashMap::new();
    routes.insert(
        "/api/v1/namespaces/default/pods/gone/log".to_string(),
        VecDeque::from([MockResponse {
            status: 200,
            content_type: "text/plain",
            body: "2026-12-25T12:00:01.100Z last\n".to_string(),
        }]),
    );
    routes.insert(
        "/api/v1/namespaces/default/pods/gone".to_string(),
        VecDeque::from([MockResponse {
            status: 404,
            content_type: "application/json",
            body: k8s_status_error_json(404, "NotFound", "pods \"gone\" not found"),
        }]),
    );

    let server = MockLogServer::start(routes).await;
    let messages = run_stream_to_end(server.client(), "gone").await;

    assert!(
        messages
            .iter()
            .any(|m| matches!(m, LogStreamMessage::Ended { .. }))
    );
    assert!(
        !messages
            .iter()
            .any(|m| matches!(m, LogStreamMessage::Reconnecting { .. }))
    );
    let log_hits = server
        .recorded_targets()
        .into_iter()
        .filter(|t| t.starts_with("/api/v1/namespaces/default/pods/gone/log"))
        .count();
    assert_eq!(log_hits, 1);
}

#[tokio::test]
async fn test_stream_pod_logs_reconnects_on_running_pod_and_deduplicates_trailing_second() {
    use mock_log_server::{MockLogServer, MockResponse};
    use std::collections::{HashMap, VecDeque};

    let mut routes = HashMap::new();
    routes.insert(
        "/api/v1/namespaces/default/pods/app/log".to_string(),
        VecDeque::from([
            MockResponse {
                status: 200,
                content_type: "text/plain",
                body: "2026-12-25T12:00:05.100Z line1\n2026-12-25T12:00:05.750Z line2\n".to_string(),
            },
            MockResponse {
                status: 200,
                content_type: "text/plain",
                body: "2026-12-25T12:00:05.100Z line1\n2026-12-25T12:00:05.750Z line2\n2026-12-25T12:00:05.900Z line3\n2026-12-25T12:00:06.100Z line4\n".to_string(),
            },
        ]),
    );
    routes.insert(
        "/api/v1/namespaces/default/pods/app".to_string(),
        VecDeque::from([
            MockResponse {
                status: 200,
                content_type: "application/json",
                body: pod_status_json("app", "Running"),
            },
            MockResponse {
                status: 200,
                content_type: "application/json",
                body: pod_status_json("app", "Succeeded"),
            },
        ]),
    );

    let server = MockLogServer::start(routes).await;
    let messages = run_stream_to_end(server.client(), "app").await;

    let reconnect_count = messages
        .iter()
        .filter(|m| matches!(m, LogStreamMessage::Reconnecting { .. }))
        .count();
    assert_eq!(reconnect_count, 1);
    assert!(
        messages
            .iter()
            .any(|m| matches!(m, LogStreamMessage::Ended { .. }))
    );

    assert_eq!(
        collect_delivered_lines(&messages),
        vec![
            "2026-12-25T12:00:05.100Z line1".to_string(),
            "2026-12-25T12:00:05.750Z line2".to_string(),
            "2026-12-25T12:00:05.900Z line3".to_string(),
            "2026-12-25T12:00:06.100Z line4".to_string(),
        ]
    );

    let log_targets: Vec<String> = server
        .recorded_targets()
        .into_iter()
        .filter(|t| t.starts_with("/api/v1/namespaces/default/pods/app/log"))
        .collect();
    assert_eq!(log_targets.len(), 2);
    assert!(
        log_targets[1].contains("sinceTime=2026-12-25T12%3A00%3A05Z")
            || log_targets[1].contains("sinceTime=2026-12-25T12:00:05Z"),
        "expected whole-second sinceTime in reconnect query, got: {}",
        log_targets[1]
    );
}

#[tokio::test]
async fn test_stream_pod_logs_falls_back_to_reconnect_when_pod_phase_check_fails() {
    use mock_log_server::{MockLogServer, MockResponse};
    use std::collections::{HashMap, VecDeque};

    let mut routes = HashMap::new();
    routes.insert(
        "/api/v1/namespaces/default/pods/flaky/log".to_string(),
        VecDeque::from([
            MockResponse {
                status: 200,
                content_type: "text/plain",
                body: "2026-12-25T12:00:01.100Z one\n".to_string(),
            },
            MockResponse {
                status: 200,
                content_type: "text/plain",
                body: "2026-12-25T12:00:01.100Z one\n2026-12-25T12:00:02.100Z two\n".to_string(),
            },
        ]),
    );
    routes.insert(
        "/api/v1/namespaces/default/pods/flaky".to_string(),
        VecDeque::from([
            MockResponse {
                status: 500,
                content_type: "application/json",
                body: k8s_status_error_json(500, "InternalError", "apiserver hiccup"),
            },
            MockResponse {
                status: 200,
                content_type: "application/json",
                body: pod_status_json("flaky", "Succeeded"),
            },
        ]),
    );

    let server = MockLogServer::start(routes).await;
    let messages = run_stream_to_end(server.client(), "flaky").await;

    let reconnect_count = messages
        .iter()
        .filter(|m| matches!(m, LogStreamMessage::Reconnecting { .. }))
        .count();
    assert_eq!(reconnect_count, 1);
    assert!(
        messages
            .iter()
            .any(|m| matches!(m, LogStreamMessage::Ended { .. }))
    );
    assert_eq!(
        collect_delivered_lines(&messages),
        vec![
            "2026-12-25T12:00:01.100Z one".to_string(),
            "2026-12-25T12:00:02.100Z two".to_string(),
        ]
    );
}

#[tokio::test]
async fn test_stream_pod_logs_file_watcher_limit_snapshot_deduplicates_trailing_second() {
    use mock_log_server::{MockLogServer, MockResponse};
    use std::collections::{HashMap, VecDeque};

    let mut routes = HashMap::new();
    routes.insert(
        "/api/v1/namespaces/default/pods/watch-limit/log".to_string(),
        VecDeque::from([
            // Attempt 1 follow stream delivers line1 and line2 then hits EOF
            MockResponse {
                status: 200,
                content_type: "text/plain",
                body: "2026-12-25T12:00:05.100Z line1\n2026-12-25T12:00:05.750Z line2\n".to_string(),
            },
            // Attempt 2 follow open fails with fsnotify watcher limit
            MockResponse {
                status: 500,
                content_type: "application/json",
                body: k8s_status_error_json(
                    500,
                    "InternalError",
                    "failed to create fsnotify watcher: too many open files",
                ),
            },
            // Snapshot fallback fetch replays line1/line2 plus new subsecond line3
            MockResponse {
                status: 200,
                content_type: "text/plain",
                body: "2026-12-25T12:00:05.100Z line1\n2026-12-25T12:00:05.750Z line2\n2026-12-25T12:00:05.900Z line3\n".to_string(),
            },
            // Attempt 3 follow stream replays line1-line3 plus line4
            MockResponse {
                status: 200,
                content_type: "text/plain",
                body: "2026-12-25T12:00:05.100Z line1\n2026-12-25T12:00:05.750Z line2\n2026-12-25T12:00:05.900Z line3\n2026-12-25T12:00:06.100Z line4\n".to_string(),
            },
        ]),
    );
    routes.insert(
        "/api/v1/namespaces/default/pods/watch-limit".to_string(),
        VecDeque::from([
            MockResponse {
                status: 200,
                content_type: "application/json",
                body: pod_status_json("watch-limit", "Running"),
            },
            MockResponse {
                status: 200,
                content_type: "application/json",
                body: pod_status_json("watch-limit", "Succeeded"),
            },
        ]),
    );

    let server = MockLogServer::start(routes).await;
    let messages = run_stream_to_end(server.client(), "watch-limit").await;

    assert!(
        messages
            .iter()
            .any(|m| matches!(m, LogStreamMessage::Ended { .. }))
    );
    assert_eq!(
        collect_delivered_lines(&messages),
        vec![
            "2026-12-25T12:00:05.100Z line1".to_string(),
            "2026-12-25T12:00:05.750Z line2".to_string(),
            "2026-12-25T12:00:05.900Z line3".to_string(),
            "2026-12-25T12:00:06.100Z line4".to_string(),
        ]
    );
}
