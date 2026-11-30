use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[derive(Clone, Default)]
pub struct MockK8sConfig {
    pub resource_count: usize,
    pub delay: Duration,
    pub routes: HashMap<String, (u16, String)>,
}

pub struct MockK8sServer {
    addr: std::net::SocketAddr,
    recorded_paths: Arc<Mutex<Vec<String>>>,
    max_in_flight: Arc<AtomicUsize>,
    handle: tokio::task::JoinHandle<()>,
}

impl MockK8sServer {
    pub async fn start(config: MockK8sConfig) -> Result<Self, Box<dyn std::error::Error>> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let recorded_paths: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let recorded_clone = Arc::clone(&recorded_paths);
        let in_flight = Arc::new(AtomicUsize::new(0));
        let max_in_flight = Arc::new(AtomicUsize::new(0));
        let max_in_flight_clone = Arc::clone(&max_in_flight);
        let config = Arc::new(config);

        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let recorded = Arc::clone(&recorded_clone);
                let in_flight = Arc::clone(&in_flight);
                let max_in_flight = Arc::clone(&max_in_flight_clone);
                let cfg = Arc::clone(&config);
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
                    let path = req_str
                        .lines()
                        .next()
                        .and_then(|line| line.split_whitespace().nth(1))
                        .unwrap_or("/")
                        .split('?')
                        .next()
                        .unwrap_or("/")
                        .to_string();

                    if let Ok(mut guard) = recorded.lock() {
                        guard.push(path.clone());
                    }

                    let current = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                    max_in_flight.fetch_max(current, Ordering::SeqCst);

                    if !cfg.delay.is_zero() {
                        tokio::time::sleep(cfg.delay).await;
                    }

                    in_flight.fetch_sub(1, Ordering::SeqCst);

                    let (status, body) = if let Some(custom) = cfg.routes.get(&path) {
                        custom.clone()
                    } else {
                        default_response_for_path(&path, cfg.resource_count)
                    };

                    let reason = match status {
                        200 => "OK",
                        404 => "Not Found",
                        403 => "Forbidden",
                        _ => "Error",
                    };
                    let response = format!(
                        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = socket.write_all(response.as_bytes()).await;
                    let _ = socket.shutdown().await;
                });
            }
        });

        Ok(Self {
            addr,
            recorded_paths,
            max_in_flight,
            handle,
        })
    }

    pub fn client(&self) -> Result<kube::Client, Box<dyn std::error::Error>> {
        let uri: http::Uri = format!("http://127.0.0.1:{}", self.addr.port()).parse()?;
        let config = kube::Config::new(uri);
        Ok(kube::Client::try_from(config)?)
    }

    pub fn recorded_paths(&self) -> Vec<String> {
        self.recorded_paths
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn max_in_flight(&self) -> usize {
        self.max_in_flight.load(Ordering::SeqCst)
    }
}

impl Drop for MockK8sServer {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

fn default_response_for_path(path: &str, count: usize) -> (u16, String) {
    let body = match path {
        "/api/v1/nodes" => make_node_list(count),
        "/api/v1/pods" => make_pod_list(count),
        "/api/v1/services" => make_service_list(count),
        "/api/v1/endpoints" => make_endpoints_list(count),
        "/apis/apps/v1/deployments" => make_deployment_list(count),
        "/apis/apps/v1/statefulsets" => make_statefulset_list(count),
        "/apis/apps/v1/daemonsets" => make_daemonset_list(count),
        "/apis/apps/v1/replicasets" => make_replicaset_list(count),
        "/apis/batch/v1/jobs" => make_job_list(count),
        "/apis/batch/v1/cronjobs" => make_cronjob_list(count),
        "/apis/autoscaling/v2/horizontalpodautoscalers" => make_hpa_list(count),
        p if p.starts_with("/apis/metrics.k8s.io/v1beta1/node") => make_node_metrics_list(count),
        p if p.starts_with("/apis/metrics.k8s.io/v1beta1/pod") => make_pod_metrics_list(count),
        _ => {
            let not_found = json!({
                "kind": "Status",
                "apiVersion": "v1",
                "status": "Failure",
                "message": format!("not found: {path}"),
                "reason": "NotFound",
                "code": 404
            });
            return (404, not_found.to_string());
        }
    };
    (200, body.to_string())
}

fn make_node_list(count: usize) -> Value {
    let items: Vec<Value> = (0..count)
        .map(|i| {
            json!({
                "metadata": { "name": format!("node-{i}") },
                "status": {
                    "conditions": [{ "type": "Ready", "status": "True" }],
                    "capacity": { "cpu": "4", "memory": "16Gi", "pods": "110" },
                    "nodeInfo": { "kubeletVersion": "v1.30.0" }
                }
            })
        })
        .collect();
    json!({ "apiVersion": "v1", "kind": "NodeList", "items": items })
}

fn make_pod_list(count: usize) -> Value {
    let items: Vec<Value> = (0..count)
        .map(|i| {
            let node_idx = if count > 0 { i % count } else { 0 };
            json!({
                "metadata": { "name": format!("pod-{i}"), "namespace": "default" },
                "spec": {
                    "nodeName": format!("node-{node_idx}"),
                    "containers": [{
                        "name": "app",
                        "image": "nginx:1.27",
                        "resources": { "requests": { "cpu": "100m", "memory": "128Mi" } }
                    }]
                },
                "status": { "phase": "Running" }
            })
        })
        .collect();
    json!({ "apiVersion": "v1", "kind": "PodList", "items": items })
}

fn make_service_list(count: usize) -> Value {
    let items: Vec<Value> = (0..count)
        .map(|i| {
            json!({
                "metadata": { "name": format!("svc-{i}"), "namespace": "default" },
                "spec": {
                    "type": "ClusterIP",
                    "clusterIP": format!("10.96.0.{}", (i % 250) + 1),
                    "ports": [{ "port": 80, "protocol": "TCP" }]
                }
            })
        })
        .collect();
    json!({ "apiVersion": "v1", "kind": "ServiceList", "items": items })
}

fn make_endpoints_list(count: usize) -> Value {
    let items: Vec<Value> = (0..count)
        .map(|i| {
            json!({
                "metadata": { "name": format!("svc-{i}"), "namespace": "default" },
                "subsets": [{
                    "addresses": [{ "ip": format!("10.244.0.{}", (i % 250) + 1) }],
                    "ports": [{ "port": 8080 }]
                }]
            })
        })
        .collect();
    json!({ "apiVersion": "v1", "kind": "EndpointsList", "items": items })
}

fn make_deployment_list(count: usize) -> Value {
    let items: Vec<Value> = (0..count)
        .map(|i| {
            json!({
                "metadata": { "name": format!("deploy-{i}"), "namespace": "default" },
                "spec": {
                    "replicas": 1,
                    "selector": { "matchLabels": { "app": format!("deploy-{i}") } },
                    "template": {
                        "metadata": { "labels": { "app": format!("deploy-{i}") } },
                        "spec": { "containers": [{ "name": "app", "image": "nginx:1.27" }] }
                    }
                },
                "status": { "replicas": 1, "availableReplicas": 1, "updatedReplicas": 1 }
            })
        })
        .collect();
    json!({ "apiVersion": "apps/v1", "kind": "DeploymentList", "items": items })
}

fn make_statefulset_list(count: usize) -> Value {
    let items: Vec<Value> = (0..count)
        .map(|i| {
            json!({
                "metadata": { "name": format!("sts-{i}"), "namespace": "default" },
                "spec": {
                    "replicas": 1,
                    "serviceName": format!("sts-{i}"),
                    "selector": { "matchLabels": { "app": format!("sts-{i}") } },
                    "template": {
                        "metadata": { "labels": { "app": format!("sts-{i}") } },
                        "spec": { "containers": [{ "name": "db", "image": "postgres:16" }] }
                    }
                },
                "status": { "replicas": 1, "readyReplicas": 1 }
            })
        })
        .collect();
    json!({ "apiVersion": "apps/v1", "kind": "StatefulSetList", "items": items })
}

fn make_daemonset_list(count: usize) -> Value {
    let items: Vec<Value> = (0..count)
        .map(|i| {
            json!({
                "metadata": { "name": format!("ds-{i}"), "namespace": "default" },
                "spec": {
                    "selector": { "matchLabels": { "app": format!("ds-{i}") } },
                    "template": {
                        "metadata": { "labels": { "app": format!("ds-{i}") } },
                        "spec": { "containers": [{ "name": "agent", "image": "busybox:1.36" }] }
                    }
                },
                "status": { "desiredNumberScheduled": 1, "currentNumberScheduled": 1, "numberReady": 1, "numberMisscheduled": 0 }
            })
        })
        .collect();
    json!({ "apiVersion": "apps/v1", "kind": "DaemonSetList", "items": items })
}

fn make_replicaset_list(count: usize) -> Value {
    let items: Vec<Value> = (0..count)
        .map(|i| {
            json!({
                "metadata": { "name": format!("rs-{i}"), "namespace": "default" },
                "spec": { "replicas": 1, "selector": { "matchLabels": { "app": format!("rs-{i}") } } },
                "status": { "replicas": 1, "readyReplicas": 1 }
            })
        })
        .collect();
    json!({ "apiVersion": "apps/v1", "kind": "ReplicaSetList", "items": items })
}

fn make_job_list(count: usize) -> Value {
    let items: Vec<Value> = (0..count)
        .map(|i| {
            json!({
                "metadata": { "name": format!("job-{i}"), "namespace": "default" },
                "spec": {
                    "completions": 1,
                    "template": {
                        "spec": { "containers": [{ "name": "worker", "image": "busybox:1.36" }] }
                    }
                },
                "status": { "succeeded": 1 }
            })
        })
        .collect();
    json!({ "apiVersion": "batch/v1", "kind": "JobList", "items": items })
}

fn make_cronjob_list(count: usize) -> Value {
    let items: Vec<Value> = (0..count)
        .map(|i| {
            json!({
                "metadata": { "name": format!("cj-{i}"), "namespace": "default" },
                "spec": {
                    "schedule": "*/5 * * * *",
                    "jobTemplate": {
                        "spec": {
                            "template": {
                                "spec": { "containers": [{ "name": "worker", "image": "busybox:1.36" }] }
                            }
                        }
                    }
                }
            })
        })
        .collect();
    json!({ "apiVersion": "batch/v1", "kind": "CronJobList", "items": items })
}

fn make_hpa_list(count: usize) -> Value {
    let items: Vec<Value> = (0..count)
        .map(|i| {
            json!({
                "metadata": { "name": format!("hpa-{i}"), "namespace": "default" },
                "spec": {
                    "maxReplicas": 5,
                    "scaleTargetRef": { "apiVersion": "apps/v1", "kind": "Deployment", "name": format!("deploy-{i}") }
                },
                "status": { "currentReplicas": 1, "desiredReplicas": 1 }
            })
        })
        .collect();
    json!({ "apiVersion": "autoscaling/v2", "kind": "HorizontalPodAutoscalerList", "items": items })
}

fn make_node_metrics_list(count: usize) -> Value {
    let items: Vec<Value> = (0..count)
        .map(|i| {
            json!({
                "apiVersion": "metrics.k8s.io/v1beta1",
                "kind": "NodeMetrics",
                "metadata": { "name": format!("node-{i}") },
                "usage": { "cpu": "500m", "memory": "4Gi" }
            })
        })
        .collect();
    json!({ "apiVersion": "metrics.k8s.io/v1beta1", "kind": "NodeMetricsList", "items": items })
}

fn make_pod_metrics_list(count: usize) -> Value {
    let items: Vec<Value> = (0..count)
        .map(|i| {
            json!({
                "apiVersion": "metrics.k8s.io/v1beta1",
                "kind": "PodMetrics",
                "metadata": { "name": format!("pod-{i}"), "namespace": "default" },
                "containers": [{
                    "name": "app",
                    "usage": { "cpu": "50m", "memory": "64Mi" }
                }]
            })
        })
        .collect();
    json!({ "apiVersion": "metrics.k8s.io/v1beta1", "kind": "PodMetricsList", "items": items })
}
