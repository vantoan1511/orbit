use std::sync::Arc;
use futures_util::{AsyncBufReadExt, StreamExt};
use kube::{api::{Api, LogParams}, Client};
use k8s_openapi::api::core::v1::Pod;
use k8s_openapi::api::apps::v1::{Deployment, StatefulSet, DaemonSet, ReplicaSet};
use k8s_openapi::api::batch::v1::Job;
use tokio::sync::Mutex;
use crate::ipc::bridge::{Bridge, WsWriter};
use crate::ipc::events::OrbitEvent;

const HTTP_STATUS_BAD_REQUEST: u16 = 400;
const CONTAINER_WAITING_TO_START_SUBSTRING: &str = "waiting to start";
const LOG_LINE_SYSTEM_PREFIX: &str = "[Orbit]";

#[derive(Clone)]
enum LogMatcher {
    Plain(String),
    Regex(regex::Regex),
}

#[derive(Clone)]
pub struct LogFilter {
    matcher: LogMatcher,
    exclude: bool,
}

impl LogFilter {
    pub fn from_params(query: Option<String>, is_regex: bool, is_exclude: bool) -> Option<Self> {
        let q = query?;
        if q.trim().is_empty() {
            return None;
        }
        let matcher = if is_regex {
            let re = regex::RegexBuilder::new(&q)
                .case_insensitive(true)
                .build()
                .ok()?;
            LogMatcher::Regex(re)
        } else {
            LogMatcher::Plain(q.to_lowercase())
        };
        Some(Self {
            matcher,
            exclude: is_exclude,
        })
    }

    pub fn matches(&self, raw_line: &str) -> bool {
        let body = strip_rfc3339_prefix(raw_line);
        let matched = match &self.matcher {
            LogMatcher::Plain(needle) => body.to_lowercase().contains(needle.as_str()),
            LogMatcher::Regex(re) => re.is_match(body),
        };
        if self.exclude { !matched } else { matched }
    }
}

fn strip_rfc3339_prefix(line: &str) -> &str {
    if let Some((prefix, rest)) = line.split_once(' ')
        && chrono::DateTime::parse_from_rfc3339(prefix).is_ok()
    {
        return rest;
    }
    line
}

#[allow(clippy::too_many_arguments)]
pub async fn stream_pod_logs(
    client: Client,
    writer: Arc<Mutex<WsWriter>>,
    token: String,
    namespace: String,
    pod_name: String,
    container: Option<String>,
    tail_lines: Option<i64>,
    filter: Option<LogFilter>,
    mut cancel_rx: tokio::sync::oneshot::Receiver<()>,
) {
    let pods: Api<Pod> = Api::namespaced(client, &namespace);
    let effective_tail_lines = if filter.is_some() { None } else { tail_lines };
    let lp = LogParams {
        follow: true,
        container: container.clone(),
        tail_lines: effective_tail_lines,
        timestamps: true,
        ..Default::default()
    };

    let log_stream = match pods.log_stream(&pod_name, &lp).await {
        Ok(s) => s,
        Err(e) => {
            if let Some(msg) = extract_waiting_container_message(&e) {
                let _ = Bridge::send_event(
                    &writer,
                    &token,
                    &OrbitEvent::LogLinesChunkReceived {
                        pod: pod_name.clone(),
                        container: container.clone().unwrap_or_default(),
                        lines: vec![format!("{} {}", LOG_LINE_SYSTEM_PREFIX, msg)],
                    },
                ).await;
                return;
            }

            tracing::error!(pod = %pod_name, error = %e, "Failed to open log stream");
            let _ = Bridge::send_event(
                &writer,
                &token,
                &OrbitEvent::ErrorOccurred {
                    message: format!("Failed to stream logs for pod {}: {}", pod_name, e),
                },
            ).await;
            return;
        }
    };

    let mut lines = log_stream.lines();
    let mut buffer: Vec<String> = Vec::new();
    let mut interval = tokio::time::interval(std::time::Duration::from_millis(100));

    loop {
        tokio::select! {
            _ = &mut cancel_rx => {
                break;
            }
            _ = interval.tick() => {
                if !buffer.is_empty() {
                    let chunk = std::mem::take(&mut buffer);
                    let _ = Bridge::send_event(
                        &writer,
                        &token,
                        &OrbitEvent::LogLinesChunkReceived {
                            pod: pod_name.clone(),
                            container: container.clone().unwrap_or_default(),
                            lines: chunk,
                        },
                    ).await;
                }
            }
            res = lines.next() => {
                match res {
                    Some(Ok(line)) => {
                        if let Some(ref f) = filter
                            && !f.matches(&line)
                        {
                            continue;
                        }
                        buffer.push(line);
                        if buffer.len() >= 500 {
                            let chunk = std::mem::take(&mut buffer);
                            let _ = Bridge::send_event(
                                &writer,
                                &token,
                                &OrbitEvent::LogLinesChunkReceived {
                                    pod: pod_name.clone(),
                                    container: container.clone().unwrap_or_default(),
                                    lines: chunk,
                                },
                            ).await;
                        }
                    }
                    Some(Err(e)) => {
                        tracing::error!(pod = %pod_name, error = %e, "Error reading log stream");
                        break;
                    }
                    None => {
                        break;
                    }
                }
            }
        }
    }

    if !buffer.is_empty() {
        let _ = Bridge::send_event(
            &writer,
            &token,
            &OrbitEvent::LogLinesChunkReceived {
                pod: pod_name,
                container: container.unwrap_or_default(),
                lines: buffer,
            },
        ).await;
    }
}

pub async fn get_workload_pods(
    client: &Client,
    namespace: &str,
    workload_name: &str,
    workload_kind: &str,
) -> Result<Vec<String>, kube::Error> {
    if workload_kind == "Pod" {
        return Ok(vec![workload_name.to_string()]);
    }

    let pods_api: Api<Pod> = Api::namespaced(client.clone(), namespace);
    let mut pod_names = Vec::new();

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

    if let Some(sel) = selector {
        let mut parts = Vec::new();
        if let Some(match_labels) = sel.match_labels {
            for (k, v) in match_labels {
                parts.push(format!("{}={}", k, v));
            }
        }
        if let Some(match_expressions) = sel.match_expressions {
            for req in match_expressions {
                let key = req.key;
                match req.operator.as_str() {
                    "In" => {
                        if let Some(values) = req.values {
                            parts.push(format!("{} in ({})", key, values.join(",")));
                        }
                    }
                    "NotIn" => {
                        if let Some(values) = req.values {
                            parts.push(format!("{} notin ({})", key, values.join(",")));
                        }
                    }
                    "Exists" => {
                        parts.push(key);
                    }
                    "DoesNotExist" => {
                        parts.push(format!("!{}", key));
                    }
                    _ => {}
                }
            }
        }
        let selector_str = parts.join(",");
        let lp = kube::api::ListParams::default().labels(&selector_str);
        let list = pods_api.list(&lp).await?;
        for p in list {
            if let Some(name) = p.metadata.name {
                pod_names.push(name);
            }
        }
    }

    Ok(pod_names)
}

pub fn extract_waiting_container_message(err: &kube::Error) -> Option<&str> {
    if let kube::Error::Api(api_err) = err
        && api_err.code == HTTP_STATUS_BAD_REQUEST
        && api_err.message.contains(CONTAINER_WAITING_TO_START_SUBSTRING)
    {
        return Some(&api_err.message);
    }
    None
}

#[cfg(test)]
#[path = "../tests/logs.rs"]
mod tests;
