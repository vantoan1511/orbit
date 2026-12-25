use std::cmp::Ordering;
use std::collections::HashMap;
use std::time::Duration;

use futures_util::{AsyncBufReadExt, StreamExt};
use k8s_openapi::api::apps::v1::{DaemonSet, Deployment, ReplicaSet, StatefulSet};
use k8s_openapi::api::batch::v1::Job;
use k8s_openapi::api::core::v1::Pod;
use k8s_openapi::apimachinery::pkg::apis::meta::v1::LabelSelector;
use kube::{
    Client,
    api::{Api, ListParams, LogParams},
};
use tokio::sync::{mpsc, oneshot};

const HTTP_STATUS_BAD_REQUEST: u16 = 400;
const HTTP_STATUS_FORBIDDEN: u16 = 403;
const HTTP_STATUS_NOT_FOUND: u16 = 404;
const CONTAINER_WAITING_TO_START_SUBSTRING: &str = "waiting to start";
const LOG_BATCH_INTERVAL_MS: u64 = 100;
const LOG_BATCH_MAX_LINES: usize = 500;
const MAX_DEDUP_LINES_PER_TIMESTAMP: usize = 1_024;
pub const LOG_RECONNECT_INITIAL_BACKOFF_SECS: u64 = 1;
pub const LOG_RECONNECT_MAX_BACKOFF_SECS: u64 = 15;
pub const LOG_RECONNECT_STABLE_RESET_SECS: u64 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LogStreamOptions {
    pub tail_lines: Option<i64>,
    pub since_seconds: Option<i64>,
    pub previous: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogStreamErrorKind {
    NonRetryable,
    ContainerWaiting,
    FileWatcherLimit,
    PreviousContainerNotFound,
    Transient,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WorkloadPodTarget {
    pub name: String,
    pub containers: Vec<String>,
    pub phase: String,
    pub is_terminating: bool,
    pub is_available: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogStreamMessage {
    Lines {
        pod: String,
        container: String,
        lines: Vec<String>,
    },
    SystemNotice {
        pod: String,
        container: String,
        message: String,
    },
    Error {
        pod: String,
        message: String,
    },
    Reconnecting {
        pod: String,
        container: String,
        attempt: u32,
        delay_secs: u64,
        reason: String,
    },
    Connected {
        pod: String,
        container: String,
    },
    PreviousUnavailable {
        pod: String,
        container: String,
        message: String,
    },
    Ended {
        pod: String,
        container: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LogExportRow {
    pub timestamp: Option<String>,
    pub pod: String,
    pub container: String,
    pub message: String,
}

enum StreamEofAction {
    EndStream,
    Reconnect,
}

#[derive(Debug, Clone, Default)]
pub struct LogReconnectCursor {
    last_timestamp: Option<chrono::DateTime<chrono::Utc>>,
    lines_at_last_timestamp: HashMap<String, usize>,
    lines_at_last_timestamp_total: usize,
}

impl LogReconnectCursor {
    #[must_use]
    pub fn since_time(&self) -> Option<chrono::DateTime<chrono::Utc>> {
        self.last_timestamp
    }

    pub fn record_delivered(&mut self, line: &str) {
        let (Some(ts), msg) = parse_k8s_log_line_utc(line) else {
            return;
        };
        if self.last_timestamp.is_none_or(|prev| ts > prev) {
            self.last_timestamp = Some(ts);
            self.lines_at_last_timestamp.clear();
            self.lines_at_last_timestamp.insert(msg.to_string(), 1);
            self.lines_at_last_timestamp_total = 1;
        } else if self.last_timestamp == Some(ts)
            && self.lines_at_last_timestamp_total < MAX_DEDUP_LINES_PER_TIMESTAMP
        {
            *self
                .lines_at_last_timestamp
                .entry(msg.to_string())
                .or_insert(0) += 1;
            self.lines_at_last_timestamp_total += 1;
        }
    }

    #[must_use]
    pub fn begin_reconnect_filter(&self) -> LogReconnectFilter {
        LogReconnectFilter {
            cutoff: self.last_timestamp,
            remaining_at_cutoff: self.lines_at_last_timestamp.clone(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct LogReconnectFilter {
    cutoff: Option<chrono::DateTime<chrono::Utc>>,
    remaining_at_cutoff: HashMap<String, usize>,
}

impl LogReconnectFilter {
    pub fn should_emit(&mut self, line: &str) -> bool {
        let Some(cutoff) = self.cutoff else {
            return true;
        };
        let (Some(ts), msg) = parse_k8s_log_line_utc(line) else {
            return true;
        };
        match ts.cmp(&cutoff) {
            Ordering::Less => false,
            Ordering::Equal => {
                if let Some(count) = self.remaining_at_cutoff.get_mut(msg)
                    && *count > 0
                {
                    *count -= 1;
                    return false;
                }
                true
            }
            Ordering::Greater => {
                self.cutoff = None;
                self.remaining_at_cutoff.clear();
                true
            }
        }
    }
}

fn parse_k8s_log_line_utc(line: &str) -> (Option<chrono::DateTime<chrono::Utc>>, &str) {
    if let Some((head, rest)) = line.split_once(' ')
        && let Ok(dt) = chrono::DateTime::parse_from_rfc3339(head)
    {
        return (Some(dt.with_timezone(&chrono::Utc)), rest);
    }
    (None, line)
}

#[must_use]
pub fn is_terminal_pod_phase(pod: &Pod) -> bool {
    matches!(
        pod.status.as_ref().and_then(|s| s.phase.as_deref()),
        Some("Succeeded" | "Failed")
    )
}

async fn classify_eof_action(pods: &Api<Pod>, pod_name: &str) -> StreamEofAction {
    match pods.get(pod_name).await {
        Ok(pod) if is_terminal_pod_phase(&pod) => StreamEofAction::EndStream,
        Ok(pod) => {
            tracing::debug!(
                pod = %pod_name,
                phase = ?pod.status.as_ref().and_then(|s| s.phase.as_deref()),
                "Pod is non-terminal after log EOF; will reconnect"
            );
            StreamEofAction::Reconnect
        }
        Err(kube::Error::Api(api_err)) if api_err.code == HTTP_STATUS_NOT_FOUND => {
            StreamEofAction::EndStream
        }
        Err(err) => {
            tracing::debug!(
                pod = %pod_name,
                error = %err,
                "Failed to check pod phase after log EOF; falling back to reconnect"
            );
            StreamEofAction::Reconnect
        }
    }
}

#[must_use]
pub fn is_pod_log_available(pod: &Pod) -> bool {
    if pod.metadata.deletion_timestamp.is_some() {
        return false;
    }

    let phase = pod
        .status
        .as_ref()
        .and_then(|s| s.phase.as_deref())
        .unwrap_or("");

    if phase.is_empty() || phase == "Pending" || phase == "Unknown" {
        return false;
    }

    if let Some(statuses) = pod
        .status
        .as_ref()
        .and_then(|s| s.container_statuses.as_ref())
        && !statuses.is_empty()
    {
        let all_waiting = statuses.iter().all(|cs| {
            cs.state.as_ref().is_some_and(|st| {
                st.waiting.is_some() && st.running.is_none() && st.terminated.is_none()
            })
        });
        if all_waiting {
            return false;
        }
    }

    matches!(phase, "Running" | "Succeeded" | "Failed")
}

#[must_use]
pub fn pod_to_workload_target(pod: &Pod) -> Option<WorkloadPodTarget> {
    let name = pod.metadata.name.clone()?;
    let mut containers: Vec<String> = pod
        .spec
        .as_ref()
        .map(|s| s.containers.iter().map(|c| c.name.clone()).collect())
        .unwrap_or_default();

    if containers.is_empty()
        && let Some(statuses) = pod
            .status
            .as_ref()
            .and_then(|s| s.container_statuses.as_ref())
    {
        containers = statuses.iter().map(|cs| cs.name.clone()).collect();
    }

    let phase = pod
        .status
        .as_ref()
        .and_then(|s| s.phase.clone())
        .unwrap_or_else(|| "Unknown".to_string());

    let is_terminating = pod.metadata.deletion_timestamp.is_some();
    let is_available = is_pod_log_available(pod);

    Some(WorkloadPodTarget {
        name,
        containers,
        phase,
        is_terminating,
        is_available,
    })
}

#[must_use]
pub fn select_streamable_pods(
    pods: &[WorkloadPodTarget],
    pod_filter: Option<&str>,
    include_unavailable: bool,
) -> (Vec<WorkloadPodTarget>, usize) {
    let excluded_unavailable_count = if include_unavailable {
        0
    } else {
        pods.iter().filter(|p| !p.is_available).count()
    };

    let normalized_filter = pod_filter.filter(|f| !f.is_empty() && *f != "All" && *f != "all");

    let selected = pods
        .iter()
        .filter(|p| include_unavailable || p.is_available)
        .filter(|p| normalized_filter.is_none_or(|target| p.name == target))
        .cloned()
        .collect();

    (selected, excluded_unavailable_count)
}

#[must_use]
pub fn build_label_selector(selector: &LabelSelector) -> String {
    let mut parts = Vec::new();
    if let Some(match_labels) = &selector.match_labels {
        let mut pairs: Vec<(&String, &String)> = match_labels.iter().collect();
        pairs.sort_by_key(|(a, _)| *a);
        for (k, v) in pairs {
            parts.push(format!("{k}={v}"));
        }
    }
    if let Some(match_expressions) = &selector.match_expressions {
        for req in match_expressions {
            let key = &req.key;
            match req.operator.as_str() {
                "In" => {
                    if let Some(values) = &req.values {
                        parts.push(format!("{key} in ({})", values.join(",")));
                    }
                }
                "NotIn" => {
                    if let Some(values) = &req.values {
                        parts.push(format!("{key} notin ({})", values.join(",")));
                    }
                }
                "Exists" => {
                    parts.push(key.clone());
                }
                "DoesNotExist" => {
                    parts.push(format!("!{key}"));
                }
                _ => {}
            }
        }
    }
    parts.join(",")
}

pub async fn resolve_workload_pods(
    client: &Client,
    namespace: &str,
    workload_name: &str,
    workload_kind: &str,
) -> Result<Vec<WorkloadPodTarget>, kube::Error> {
    let pods_api: Api<Pod> = Api::namespaced(client.clone(), namespace);

    if workload_kind == "Pod" {
        let pod = pods_api.get(workload_name).await?;
        return Ok(pod_to_workload_target(&pod).into_iter().collect());
    }

    let selector = match workload_kind {
        "Deployment" => {
            let api: Api<Deployment> = Api::namespaced(client.clone(), namespace);
            api.get(workload_name).await?.spec.map(|s| s.selector)
        }
        "StatefulSet" => {
            let api: Api<StatefulSet> = Api::namespaced(client.clone(), namespace);
            api.get(workload_name).await?.spec.map(|s| s.selector)
        }
        "DaemonSet" => {
            let api: Api<DaemonSet> = Api::namespaced(client.clone(), namespace);
            api.get(workload_name).await?.spec.map(|s| s.selector)
        }
        "ReplicaSet" => {
            let api: Api<ReplicaSet> = Api::namespaced(client.clone(), namespace);
            api.get(workload_name).await?.spec.map(|s| s.selector)
        }
        "Job" => {
            let api: Api<Job> = Api::namespaced(client.clone(), namespace);
            api.get(workload_name).await?.spec.and_then(|s| s.selector)
        }
        _ => None,
    };

    let Some(sel) = selector else {
        return Ok(Vec::new());
    };

    let selector_str = build_label_selector(&sel);
    let lp = if selector_str.is_empty() {
        ListParams::default()
    } else {
        ListParams::default().labels(&selector_str)
    };
    let list = pods_api.list(&lp).await?;
    let mut targets: Vec<WorkloadPodTarget> =
        list.iter().filter_map(pod_to_workload_target).collect();
    targets.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(targets)
}

fn build_log_params(
    container: &Option<String>,
    options: LogStreamOptions,
    since_time: Option<chrono::DateTime<chrono::Utc>>,
    follow: bool,
) -> LogParams {
    let (since_seconds, tail_lines) = if since_time.is_some() {
        (None, None)
    } else if options.since_seconds.is_some() {
        (options.since_seconds, None)
    } else {
        (None, options.tail_lines)
    };
    LogParams {
        follow: follow && !options.previous,
        container: container.clone(),
        previous: options.previous,
        since_time,
        since_seconds,
        tail_lines,
        timestamps: true,
        ..Default::default()
    }
}

async fn sleep_or_cancel(delay: Duration, cancel_rx: &mut oneshot::Receiver<()>) -> bool {
    tokio::select! {
        _ = &mut *cancel_rx => true,
        _ = tokio::time::sleep(delay) => false,
    }
}

fn flush_log_buffer(
    buffer: &mut Vec<String>,
    tx: &mpsc::UnboundedSender<LogStreamMessage>,
    pod_name: &str,
    container_label: &str,
) {
    if !buffer.is_empty() {
        let chunk = std::mem::take(buffer);
        let _ = tx.send(LogStreamMessage::Lines {
            pod: pod_name.to_string(),
            container: container_label.to_string(),
            lines: chunk,
        });
    }
}

pub async fn stream_pod_logs(
    client: Client,
    namespace: String,
    pod_name: String,
    container: Option<String>,
    options: LogStreamOptions,
    tx: mpsc::UnboundedSender<LogStreamMessage>,
    mut cancel_rx: oneshot::Receiver<()>,
) {
    let container_label = container.clone().unwrap_or_default();
    let pods: Api<Pod> = Api::namespaced(client, &namespace);

    if options.previous {
        let lp = build_log_params(&container, options, None, false);
        match pods.logs(&pod_name, &lp).await {
            Ok(text) => {
                let snap_lines: Vec<String> = text
                    .lines()
                    .filter(|l| !l.is_empty())
                    .map(str::to_string)
                    .collect();
                if !snap_lines.is_empty() {
                    let _ = tx.send(LogStreamMessage::Lines {
                        pod: pod_name.clone(),
                        container: container_label.clone(),
                        lines: snap_lines,
                    });
                }
            }
            Err(e) if is_previous_container_not_found_error(&e) => {
                let _ = tx.send(LogStreamMessage::PreviousUnavailable {
                    pod: pod_name.clone(),
                    container: container_label.clone(),
                    message: format!(
                        "No previous terminated container logs available for pod {pod_name}."
                    ),
                });
            }
            Err(e) => {
                let _ = tx.send(LogStreamMessage::Error {
                    pod: pod_name.clone(),
                    message: format!("Failed to fetch previous logs for pod {pod_name}: {e}"),
                });
            }
        }
        let _ = tx.send(LogStreamMessage::Ended {
            pod: pod_name,
            container: container_label,
        });
        return;
    }

    let mut attempt: u32 = 0;
    let mut cursor = LogReconnectCursor::default();
    let mut fetched_watcher_limit_snapshot = false;

    loop {
        let lp = build_log_params(&container, options, cursor.since_time(), true);
        let log_stream = match pods.log_stream(&pod_name, &lp).await {
            Ok(s) => s,
            Err(e) => {
                let kind = classify_log_stream_error(&e);
                let reason = match kind {
                    LogStreamErrorKind::NonRetryable => {
                        tracing::error!(pod = %pod_name, error = %e, "Non-retryable log stream error");
                        let _ = tx.send(LogStreamMessage::Error {
                            pod: pod_name.clone(),
                            message: format!("Failed to stream logs for pod {pod_name}: {e}"),
                        });
                        break;
                    }
                    LogStreamErrorKind::PreviousContainerNotFound => {
                        let _ = tx.send(LogStreamMessage::PreviousUnavailable {
                            pod: pod_name.clone(),
                            container: container_label.clone(),
                            message: format!(
                                "No previous terminated container logs available for pod {pod_name}."
                            ),
                        });
                        break;
                    }
                    LogStreamErrorKind::FileWatcherLimit => {
                        if !fetched_watcher_limit_snapshot {
                            let snapshot_lp =
                                build_log_params(&container, options, cursor.since_time(), false);
                            match pods.logs(&pod_name, &snapshot_lp).await {
                                Ok(text) => {
                                    let mut overlap_filter = cursor.begin_reconnect_filter();
                                    let snap_lines: Vec<String> = text
                                        .lines()
                                        .filter(|l| !l.is_empty())
                                        .filter(|l| overlap_filter.should_emit(l))
                                        .map(|l| {
                                            cursor.record_delivered(l);
                                            l.to_string()
                                        })
                                        .collect();
                                    if !snap_lines.is_empty() {
                                        let _ = tx.send(LogStreamMessage::Lines {
                                            pod: pod_name.clone(),
                                            container: container_label.clone(),
                                            lines: snap_lines,
                                        });
                                    }
                                }
                                Err(snap_err) => {
                                    tracing::debug!(
                                        pod = %pod_name,
                                        error = %snap_err,
                                        "Snapshot log fetch failed during file watcher limit"
                                    );
                                }
                            }
                            fetched_watcher_limit_snapshot = true;
                        }
                        "Container file watcher limit reached (showing latest snapshot)".to_string()
                    }
                    LogStreamErrorKind::ContainerWaiting => extract_waiting_container_message(&e)
                        .unwrap_or("Container is waiting to start")
                        .to_string(),
                    LogStreamErrorKind::Transient => {
                        tracing::warn!(pod = %pod_name, error = %e, "Log stream open failed, will retry");
                        format!("Failed to stream logs for pod {pod_name}: {e}")
                    }
                };

                attempt = attempt.saturating_add(1);
                let delay = reconnect_backoff_delay(attempt);
                let _ = tx.send(LogStreamMessage::Reconnecting {
                    pod: pod_name.clone(),
                    container: container_label.clone(),
                    attempt,
                    delay_secs: delay.as_secs(),
                    reason,
                });
                if sleep_or_cancel(delay, &mut cancel_rx).await {
                    break;
                }
                continue;
            }
        };

        let stream_opened_at = std::time::Instant::now();
        fetched_watcher_limit_snapshot = false;
        let _ = tx.send(LogStreamMessage::Connected {
            pod: pod_name.clone(),
            container: container_label.clone(),
        });

        let mut overlap_filter = cursor.begin_reconnect_filter();
        let mut lines = log_stream.lines();
        let mut buffer: Vec<String> = Vec::new();
        let mut interval = tokio::time::interval(Duration::from_millis(LOG_BATCH_INTERVAL_MS));
        let mut cancelled = false;
        let mut clean_eof = false;
        let disconnect_reason: String;

        loop {
            tokio::select! {
                _ = &mut cancel_rx => {
                    cancelled = true;
                    disconnect_reason = String::new();
                    break;
                }
                _ = interval.tick() => {
                    flush_log_buffer(&mut buffer, &tx, &pod_name, &container_label);
                }
                res = lines.next() => {
                    match res {
                        Some(Ok(line)) => {
                            if !overlap_filter.should_emit(&line) {
                                continue;
                            }
                            cursor.record_delivered(&line);
                            buffer.push(line);
                            if buffer.len() >= LOG_BATCH_MAX_LINES {
                                flush_log_buffer(&mut buffer, &tx, &pod_name, &container_label);
                            }
                        }
                        Some(Err(e)) => {
                            tracing::warn!(pod = %pod_name, error = %e, "Error reading log stream, will retry");
                            disconnect_reason = format!("Error reading log stream for pod {pod_name}: {e}");
                            break;
                        }
                        None => {
                            clean_eof = true;
                            disconnect_reason = "Log stream ended".to_string();
                            break;
                        }
                    }
                }
            }
        }

        flush_log_buffer(&mut buffer, &tx, &pod_name, &container_label);
        if cancelled {
            break;
        }

        if clean_eof {
            let action = tokio::select! {
                _ = &mut cancel_rx => break,
                action = classify_eof_action(&pods, &pod_name) => action,
            };
            if matches!(action, StreamEofAction::EndStream) {
                break;
            }
        }

        attempt = next_reconnect_attempt(attempt, stream_opened_at.elapsed());
        let delay = reconnect_backoff_delay(attempt);
        let _ = tx.send(LogStreamMessage::Reconnecting {
            pod: pod_name.clone(),
            container: container_label.clone(),
            attempt,
            delay_secs: delay.as_secs(),
            reason: disconnect_reason,
        });
        if sleep_or_cancel(delay, &mut cancel_rx).await {
            break;
        }
    }

    let _ = tx.send(LogStreamMessage::Ended {
        pod: pod_name,
        container: container_label,
    });
}

#[must_use]
pub fn reconnect_backoff_delay(attempt: u32) -> Duration {
    let exp = attempt.saturating_sub(1).min(31);
    let secs = LOG_RECONNECT_INITIAL_BACKOFF_SECS
        .saturating_mul(1_u64 << exp)
        .min(LOG_RECONNECT_MAX_BACKOFF_SECS);
    Duration::from_secs(secs)
}

#[must_use]
pub fn next_reconnect_attempt(current_attempt: u32, stream_duration: Duration) -> u32 {
    if stream_duration >= Duration::from_secs(LOG_RECONNECT_STABLE_RESET_SECS) {
        1
    } else {
        current_attempt.saturating_add(1)
    }
}

#[must_use]
pub fn is_fsnotify_or_file_limit_error(err: &kube::Error) -> bool {
    let text = match err {
        kube::Error::Api(api_err) => api_err.message.to_ascii_lowercase(),
        _ => err.to_string().to_ascii_lowercase(),
    };
    text.contains("too many open files")
        || text.contains("fsnotify")
        || text.contains("inotify")
        || text.contains("max_user_watches")
        || text.contains("max_user_instances")
}

#[must_use]
pub fn is_previous_container_not_found_error(err: &kube::Error) -> bool {
    if let kube::Error::Api(api_err) = err
        && api_err.code == HTTP_STATUS_BAD_REQUEST
    {
        let msg = api_err.message.to_ascii_lowercase();
        return msg.contains("previous terminated container") && msg.contains("not found");
    }
    false
}

#[must_use]
pub fn classify_log_stream_error(err: &kube::Error) -> LogStreamErrorKind {
    if let kube::Error::Api(api_err) = err
        && (api_err.code == HTTP_STATUS_FORBIDDEN || api_err.code == HTTP_STATUS_NOT_FOUND)
    {
        return LogStreamErrorKind::NonRetryable;
    }
    if is_previous_container_not_found_error(err) {
        return LogStreamErrorKind::PreviousContainerNotFound;
    }
    if extract_waiting_container_message(err).is_some() {
        return LogStreamErrorKind::ContainerWaiting;
    }
    if is_fsnotify_or_file_limit_error(err) {
        return LogStreamErrorKind::FileWatcherLimit;
    }
    LogStreamErrorKind::Transient
}

#[must_use]
pub fn next_since_timestamp(prev: Option<&str>, line: &str) -> Option<String> {
    match parse_k8s_log_line(line).0 {
        Some(ts) => Some(ts.to_string()),
        None => prev.map(str::to_string),
    }
}

#[must_use]
pub fn parse_k8s_log_line(line: &str) -> (Option<&str>, &str) {
    if let Some((head, rest)) = line.split_once(' ')
        && chrono::DateTime::parse_from_rfc3339(head).is_ok()
    {
        return (Some(head), rest);
    }
    (None, line)
}

#[must_use]
pub fn extract_waiting_container_message(err: &kube::Error) -> Option<&str> {
    if let kube::Error::Api(api_err) = err
        && api_err.code == HTTP_STATUS_BAD_REQUEST
        && api_err
            .message
            .contains(CONTAINER_WAITING_TO_START_SUBSTRING)
    {
        return Some(&api_err.message);
    }
    None
}

pub fn format_logs_as_json(rows: &[LogExportRow]) -> Result<String, serde_json::Error> {
    serde_json::to_string_pretty(rows)
}

fn escape_csv_field(field: &str) -> String {
    if field.contains([',', '"', '\n', '\r']) {
        let escaped = field.replace('"', "\"\"");
        format!("\"{escaped}\"")
    } else {
        field.to_string()
    }
}

#[must_use]
pub fn format_logs_as_csv(rows: &[LogExportRow]) -> String {
    let mut out = String::from("timestamp,pod,container,message\n");
    for row in rows {
        let ts = row.timestamp.as_deref().unwrap_or("");
        out.push_str(&escape_csv_field(ts));
        out.push(',');
        out.push_str(&escape_csv_field(&row.pod));
        out.push(',');
        out.push_str(&escape_csv_field(&row.container));
        out.push(',');
        out.push_str(&escape_csv_field(&row.message));
        out.push('\n');
    }
    out
}

#[cfg(test)]
#[path = "tests/logs.rs"]
mod tests;
