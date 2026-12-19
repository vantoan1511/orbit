use std::time::Duration;

use k8s_openapi::api::apps::v1::Deployment;
use k8s_openapi::api::core::v1::{Event, Node, Pod, Service};
use kube::api::{ApiResource, DynamicObject, GroupVersionKind, ListParams};
use kube::{Api, Client};
use serde::{Deserialize, Serialize};

use crate::kubernetes::events::format_event;
use crate::kubernetes::metrics::{format_cpu_cores, format_memory_mib, parse_pod_metric_obj};
use crate::kubernetes::models::EventInfo;
use crate::kubernetes::nodes::{format_decimal, parse_cpu_quantity, parse_memory_quantity};

const OVERVIEW_FETCH_TIMEOUT: Duration = Duration::from_secs(10);
const TOP_CONSUMER_LIMIT: usize = 5;
const WARNING_EVENT_LIMIT: usize = 5;
const BYTES_PER_GIB: f64 = 1024.0 * 1024.0 * 1024.0;
const MIB_PER_GIB: f64 = 1024.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ClusterOverallHealth {
    Healthy,
    Degraded,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct NodeHealthSummary {
    pub total: usize,
    pub ready: usize,
    pub not_ready: usize,
    pub cordoned: usize,
    pub unknown: usize,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PodHealthSummary {
    pub total: usize,
    pub running: usize,
    pub pending: usize,
    pub failed: usize,
    pub succeeded: usize,
    pub crash_loop: usize,
    pub other: usize,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DeploymentHealthSummary {
    pub total: usize,
    pub available: usize,
    pub progressing: usize,
    pub failed: usize,
    pub desired_replicas: i32,
    pub available_replicas: i32,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ServiceSummary {
    pub total: usize,
    pub cluster_ip: usize,
    pub node_port: usize,
    pub load_balancer: usize,
    pub external_name: usize,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ClusterOverviewSummary {
    pub k8s_version: Option<String>,
    pub overall_health: ClusterOverallHealth,
    pub nodes: NodeHealthSummary,
    pub pods: PodHealthSummary,
    pub deployments: DeploymentHealthSummary,
    pub services: ServiceSummary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TelemetrySource {
    /// Aggregated from live Metrics Server (`NodeMetrics` / `PodMetrics`).
    LiveMetrics,
    /// Fallback computed from Pod resource requests when Metrics Server is absent.
    PodRequests,
    #[default]
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ResourceUtilization {
    pub used: f64,
    pub allocatable: f64,
    /// Clamped percentage `0.0..=100.0`.
    pub percent: f64,
    pub formatted_used: String,
    pub formatted_allocatable: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ConsumerEntry {
    pub name: String,
    pub namespace: Option<String>,
    /// Numeric value in millicores (CPU) or bytes (Memory) for bar scaling & sorting.
    pub value_raw: u64,
    pub formatted_value: String,
    pub share_pct: u8,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ClusterTelemetry {
    pub source: TelemetrySource,
    pub cpu: ResourceUtilization,
    pub memory: ResourceUtilization,
    pub top_pods_cpu: Vec<ConsumerEntry>,
    pub top_pods_memory: Vec<ConsumerEntry>,
    pub top_nodes_cpu: Vec<ConsumerEntry>,
    pub top_nodes_memory: Vec<ConsumerEntry>,
    pub warning_events: Vec<EventInfo>,
    pub error: Option<String>,
}

pub fn summarize_nodes(nodes: &[Node]) -> NodeHealthSummary {
    let mut summary = NodeHealthSummary {
        total: nodes.len(),
        ..Default::default()
    };

    for node in nodes {
        if node.spec.as_ref().and_then(|s| s.unschedulable) == Some(true) {
            summary.cordoned += 1;
        }

        let ready_status = node
            .status
            .as_ref()
            .and_then(|s| s.conditions.as_ref())
            .and_then(|conditions| conditions.iter().find(|c| c.type_ == "Ready"))
            .map(|c| c.status.as_str());

        match ready_status {
            Some("True") => summary.ready += 1,
            Some("False") => summary.not_ready += 1,
            _ => summary.unknown += 1,
        }
    }

    summary
}

pub fn summarize_pods(pods: &[Pod]) -> PodHealthSummary {
    let mut summary = PodHealthSummary {
        total: pods.len(),
        ..Default::default()
    };

    for pod in pods {
        let status = pod.status.as_ref();
        let phase = status.and_then(|s| s.phase.as_deref());

        match phase {
            Some("Running") => summary.running += 1,
            Some("Pending") => summary.pending += 1,
            Some("Failed") => summary.failed += 1,
            Some("Succeeded") => summary.succeeded += 1,
            _ => summary.other += 1,
        }

        let has_crash_loop = status
            .map(|s| {
                let container_crash = s
                    .container_statuses
                    .as_deref()
                    .unwrap_or(&[])
                    .iter()
                    .any(is_crash_loop_container);
                let init_crash = s
                    .init_container_statuses
                    .as_deref()
                    .unwrap_or(&[])
                    .iter()
                    .any(is_crash_loop_container);
                container_crash || init_crash
            })
            .unwrap_or(false);

        if has_crash_loop {
            summary.crash_loop += 1;
        }
    }

    summary
}

fn is_crash_loop_container(cs: &k8s_openapi::api::core::v1::ContainerStatus) -> bool {
    cs.state
        .as_ref()
        .and_then(|state| state.waiting.as_ref())
        .and_then(|waiting| waiting.reason.as_deref())
        == Some("CrashLoopBackOff")
}

pub fn summarize_deployments(deployments: &[Deployment]) -> DeploymentHealthSummary {
    let mut summary = DeploymentHealthSummary {
        total: deployments.len(),
        ..Default::default()
    };

    for deployment in deployments {
        let desired = deployment
            .spec
            .as_ref()
            .and_then(|s| s.replicas)
            .unwrap_or(1)
            .max(0);
        let available = deployment
            .status
            .as_ref()
            .and_then(|s| s.available_replicas)
            .unwrap_or(0)
            .max(0);

        summary.desired_replicas += desired;
        summary.available_replicas += available;

        let conditions = deployment
            .status
            .as_ref()
            .and_then(|s| s.conditions.as_deref())
            .unwrap_or(&[]);

        let has_replica_failure = conditions
            .iter()
            .any(|c| c.type_ == "ReplicaFailure" && c.status == "True");
        let is_available = conditions
            .iter()
            .any(|c| c.type_ == "Available" && c.status == "True");
        let is_progressing = conditions
            .iter()
            .any(|c| c.type_ == "Progressing" && c.status == "True");

        if has_replica_failure {
            summary.failed += 1;
        } else if is_available || (desired > 0 && available >= desired) {
            summary.available += 1;
        } else if is_progressing || desired > available {
            summary.progressing += 1;
        } else {
            summary.available += 1;
        }
    }

    summary
}

pub fn summarize_services(services: &[Service]) -> ServiceSummary {
    let mut summary = ServiceSummary {
        total: services.len(),
        ..Default::default()
    };

    for service in services {
        let service_type = service
            .spec
            .as_ref()
            .and_then(|s| s.type_.as_deref())
            .unwrap_or("ClusterIP");

        match service_type {
            "NodePort" => summary.node_port += 1,
            "LoadBalancer" => summary.load_balancer += 1,
            "ExternalName" => summary.external_name += 1,
            _ => summary.cluster_ip += 1,
        }
    }

    summary
}

pub fn compute_overall_health(
    nodes: &NodeHealthSummary,
    pods: &PodHealthSummary,
    deployments: &DeploymentHealthSummary,
) -> ClusterOverallHealth {
    if nodes.not_ready > 0
        || pods.failed > 0
        || pods.crash_loop > 0
        || deployments.failed > 0
    {
        ClusterOverallHealth::Degraded
    } else if nodes.error.is_some() && pods.error.is_some() && deployments.error.is_some() {
        ClusterOverallHealth::Unknown
    } else {
        ClusterOverallHealth::Healthy
    }
}

pub fn build_cluster_overview_summary(
    k8s_version: Option<String>,
    nodes: Result<&[Node], String>,
    pods: Result<&[Pod], String>,
    deployments: Result<&[Deployment], String>,
    services: Result<&[Service], String>,
) -> ClusterOverviewSummary {
    let nodes_summary = match nodes {
        Ok(list) => summarize_nodes(list),
        Err(err) => NodeHealthSummary {
            error: Some(err),
            ..Default::default()
        },
    };
    let pods_summary = match pods {
        Ok(list) => summarize_pods(list),
        Err(err) => PodHealthSummary {
            error: Some(err),
            ..Default::default()
        },
    };
    let deployments_summary = match deployments {
        Ok(list) => summarize_deployments(list),
        Err(err) => DeploymentHealthSummary {
            error: Some(err),
            ..Default::default()
        },
    };
    let services_summary = match services {
        Ok(list) => summarize_services(list),
        Err(err) => ServiceSummary {
            error: Some(err),
            ..Default::default()
        },
    };

    let overall_health =
        compute_overall_health(&nodes_summary, &pods_summary, &deployments_summary);

    ClusterOverviewSummary {
        k8s_version,
        overall_health,
        nodes: nodes_summary,
        pods: pods_summary,
        deployments: deployments_summary,
        services: services_summary,
    }
}

pub async fn fetch_cluster_overview(
    client: &Client,
    k8s_version: Option<String>,
) -> ClusterOverviewSummary {
    let nodes_api: Api<Node> = Api::all(client.clone());
    let pods_api: Api<Pod> = Api::all(client.clone());
    let deployments_api: Api<Deployment> = Api::all(client.clone());
    let services_api: Api<Service> = Api::all(client.clone());

    let (nodes_res, pods_res, deployments_res, services_res) = tokio::join!(
        fetch_list(&nodes_api, "nodes"),
        fetch_list(&pods_api, "pods"),
        fetch_list(&deployments_api, "deployments"),
        fetch_list(&services_api, "services"),
    );

    build_cluster_overview_summary(
        k8s_version,
        nodes_res.as_deref().map_err(Clone::clone),
        pods_res.as_deref().map_err(Clone::clone),
        deployments_res.as_deref().map_err(Clone::clone),
        services_res.as_deref().map_err(Clone::clone),
    )
}

pub fn build_cluster_telemetry(
    nodes: Result<&[Node], String>,
    pods: Result<&[Pod], String>,
    node_metrics: Result<&[DynamicObject], String>,
    pod_metrics: Result<&[DynamicObject], String>,
    events: Result<&[Event], String>,
) -> ClusterTelemetry {
    let mut errors = Vec::new();
    let node_list = match nodes {
        Ok(list) => list,
        Err(err) => {
            errors.push(format!("nodes: {err}"));
            &[]
        }
    };
    let pod_list = match pods {
        Ok(list) => list,
        Err(err) => {
            errors.push(format!("pods: {err}"));
            &[]
        }
    };

    let (alloc_cpu_cores, alloc_mem_gib) = sum_node_allocatable(node_list);
    let warning_events = match events {
        Ok(list) => collect_warning_events(list),
        Err(err) => {
            tracing::debug!(error = %err, "Overview warning events unavailable");
            Vec::new()
        }
    };

    let mut telemetry = match node_metrics {
        Ok(metrics) => {
            let ((top_nodes_cpu, top_nodes_memory), total_cpu_cores, total_mem_gib) =
                aggregate_node_metrics(metrics, alloc_cpu_cores, alloc_mem_gib);
            let (top_pods_cpu, top_pods_memory) = match pod_metrics {
                Ok(pm) => rank_pod_consumers(pm, alloc_cpu_cores, alloc_mem_gib),
                Err(err) => {
                    tracing::debug!(error = %err, "Overview pod metrics unavailable");
                    (Vec::new(), Vec::new())
                }
            };
            ClusterTelemetry {
                source: TelemetrySource::LiveMetrics,
                cpu: build_cpu_utilization(total_cpu_cores, alloc_cpu_cores),
                memory: build_memory_utilization(total_mem_gib, alloc_mem_gib),
                top_pods_cpu,
                top_pods_memory,
                top_nodes_cpu,
                top_nodes_memory,
                warning_events,
                error: None,
            }
        }
        Err(err) => {
            tracing::debug!(error = %err, "NodeMetrics unavailable; falling back to pod requests");
            let (req_cpu_cores, req_mem_gib) = sum_pod_requests(pod_list);
            let source = if node_list.is_empty() && pod_list.is_empty() && !errors.is_empty() {
                TelemetrySource::Unavailable
            } else {
                TelemetrySource::PodRequests
            };
            ClusterTelemetry {
                source,
                cpu: build_cpu_utilization(req_cpu_cores, alloc_cpu_cores),
                memory: build_memory_utilization(req_mem_gib, alloc_mem_gib),
                top_pods_cpu: Vec::new(),
                top_pods_memory: Vec::new(),
                top_nodes_cpu: Vec::new(),
                top_nodes_memory: Vec::new(),
                warning_events,
                error: None,
            }
        }
    };

    if !errors.is_empty() {
        telemetry.error = Some(errors.join("; "));
    }

    telemetry
}

fn sum_node_allocatable(nodes: &[Node]) -> (f64, f64) {
    let mut cpu_cores = 0.0;
    let mut mem_gib = 0.0;
    for node in nodes {
        let alloc = node.status.as_ref().and_then(|s| s.allocatable.as_ref());
        if let Some(map) = alloc {
            if let Some(cpu) = map.get("cpu") {
                cpu_cores += parse_cpu_quantity(&cpu.0);
            }
            if let Some(mem) = map.get("memory") {
                mem_gib += parse_memory_quantity(&mem.0);
            }
        }
    }
    (cpu_cores, mem_gib)
}

fn sum_pod_requests(pods: &[Pod]) -> (f64, f64) {
    let mut cpu_cores = 0.0;
    let mut mem_gib = 0.0;
    for pod in pods {
        if matches!(
            pod.status.as_ref().and_then(|s| s.phase.as_deref()),
            Some("Succeeded" | "Failed")
        ) {
            continue;
        }
        let Some(spec) = pod.spec.as_ref() else {
            continue;
        };
        for container in &spec.containers {
            let Some(requests) = container.resources.as_ref().and_then(|r| r.requests.as_ref())
            else {
                continue;
            };
            if let Some(cpu) = requests.get("cpu") {
                cpu_cores += parse_cpu_quantity(&cpu.0);
            }
            if let Some(mem) = requests.get("memory") {
                mem_gib += parse_memory_quantity(&mem.0);
            }
        }
    }
    (cpu_cores, mem_gib)
}

fn utilization_percent(used: f64, allocatable: f64) -> f64 {
    if !used.is_finite() || !allocatable.is_finite() || allocatable <= 0.0 {
        return 0.0;
    }
    ((used / allocatable) * 100.0).clamp(0.0, 100.0)
}

fn share_percent(value: f64, total: f64) -> u8 {
    utilization_percent(value, total).round() as u8
}

fn format_memory_gib_or_mib(gib: f64) -> String {
    if gib >= 1.0 {
        format!("{}Gi", format_decimal(gib, 2))
    } else {
        format_memory_mib(gib * MIB_PER_GIB)
    }
}

fn build_cpu_utilization(used_cores: f64, alloc_cores: f64) -> ResourceUtilization {
    ResourceUtilization {
        used: used_cores,
        allocatable: alloc_cores,
        percent: utilization_percent(used_cores, alloc_cores),
        formatted_used: format_cpu_cores(used_cores),
        formatted_allocatable: format_cpu_cores(alloc_cores),
    }
}

fn build_memory_utilization(used_gib: f64, alloc_gib: f64) -> ResourceUtilization {
    ResourceUtilization {
        used: used_gib,
        allocatable: alloc_gib,
        percent: utilization_percent(used_gib, alloc_gib),
        formatted_used: format_memory_gib_or_mib(used_gib),
        formatted_allocatable: format_memory_gib_or_mib(alloc_gib),
    }
}

fn rank_top_entries(mut entries: Vec<ConsumerEntry>) -> Vec<ConsumerEntry> {
    entries.sort_by(|a, b| b.value_raw.cmp(&a.value_raw).then_with(|| a.name.cmp(&b.name)));
    entries.truncate(TOP_CONSUMER_LIMIT);
    entries
}

fn aggregate_node_metrics(
    metrics: &[DynamicObject],
    alloc_cpu_cores: f64,
    alloc_mem_gib: f64,
) -> ((Vec<ConsumerEntry>, Vec<ConsumerEntry>), f64, f64) {
    let mut total_cpu = 0.0;
    let mut total_mem_gib = 0.0;
    let mut cpu_entries = Vec::with_capacity(metrics.len());
    let mut mem_entries = Vec::with_capacity(metrics.len());

    for obj in metrics {
        let Some(name) = obj.metadata.name.clone() else {
            continue;
        };
        let Some(usage) = obj.data.get("usage") else {
            continue;
        };
        let cpu_cores = usage
            .get("cpu")
            .and_then(|v| v.as_str())
            .map(parse_cpu_quantity)
            .unwrap_or(0.0);
        let mem_gib = usage
            .get("memory")
            .and_then(|v| v.as_str())
            .map(parse_memory_quantity)
            .unwrap_or(0.0);

        total_cpu += cpu_cores;
        total_mem_gib += mem_gib;

        cpu_entries.push(ConsumerEntry {
            name: name.clone(),
            namespace: None,
            value_raw: (cpu_cores * 1000.0).max(0.0).round() as u64,
            formatted_value: format_cpu_cores(cpu_cores),
            share_pct: share_percent(cpu_cores, alloc_cpu_cores),
        });
        mem_entries.push(ConsumerEntry {
            name,
            namespace: None,
            value_raw: (mem_gib * BYTES_PER_GIB).max(0.0).round() as u64,
            formatted_value: format_memory_gib_or_mib(mem_gib),
            share_pct: share_percent(mem_gib, alloc_mem_gib),
        });
    }

    (
        (rank_top_entries(cpu_entries), rank_top_entries(mem_entries)),
        total_cpu,
        total_mem_gib,
    )
}

fn rank_pod_consumers(
    pod_metrics: &[DynamicObject],
    alloc_cpu_cores: f64,
    alloc_mem_gib: f64,
) -> (Vec<ConsumerEntry>, Vec<ConsumerEntry>) {
    let mut cpu_entries = Vec::with_capacity(pod_metrics.len());
    let mut mem_entries = Vec::with_capacity(pod_metrics.len());

    for obj in pod_metrics {
        let Some(item) = parse_pod_metric_obj(obj) else {
            continue;
        };
        let cpu_cores = item.cpu_cores.unwrap_or(0.0);
        let mem_bytes = item.memory_bytes.unwrap_or(0.0);
        let mem_gib = mem_bytes / BYTES_PER_GIB;
        let namespace = (!item.namespace.is_empty()).then_some(item.namespace);

        cpu_entries.push(ConsumerEntry {
            name: item.name.clone(),
            namespace: namespace.clone(),
            value_raw: (cpu_cores * 1000.0).max(0.0).round() as u64,
            formatted_value: item.cpu,
            share_pct: share_percent(cpu_cores, alloc_cpu_cores),
        });
        mem_entries.push(ConsumerEntry {
            name: item.name,
            namespace,
            value_raw: mem_bytes.max(0.0).round() as u64,
            formatted_value: item.memory,
            share_pct: share_percent(mem_gib, alloc_mem_gib),
        });
    }

    (rank_top_entries(cpu_entries), rank_top_entries(mem_entries))
}

fn collect_warning_events(events: &[Event]) -> Vec<EventInfo> {
    let mut warnings: Vec<(Option<i64>, EventInfo)> = events
        .iter()
        .filter(|e| e.type_.as_deref() == Some("Warning"))
        .map(|e| {
            let ts = e
                .last_timestamp
                .as_ref()
                .or(e.first_timestamp.as_ref())
                .or(e.metadata.creation_timestamp.as_ref())
                .map(|t| t.0.timestamp());
            (ts, format_event(e))
        })
        .collect();

    warnings.sort_by_key(|b| std::cmp::Reverse(b.0));
    warnings
        .into_iter()
        .take(WARNING_EVENT_LIMIT)
        .map(|(_, info)| info)
        .collect()
}

pub async fn fetch_cluster_telemetry(client: &Client) -> ClusterTelemetry {
    let nodes_api: Api<Node> = Api::all(client.clone());
    let pods_api: Api<Pod> = Api::all(client.clone());
    let events_api: Api<Event> = Api::all(client.clone());
    let node_metrics_ar =
        ApiResource::from_gvk(&GroupVersionKind::gvk("metrics.k8s.io", "v1beta1", "NodeMetrics"));
    let pod_metrics_ar =
        ApiResource::from_gvk(&GroupVersionKind::gvk("metrics.k8s.io", "v1beta1", "PodMetrics"));
    let node_metrics_api: Api<DynamicObject> = Api::all_with(client.clone(), &node_metrics_ar);
    let pod_metrics_api: Api<DynamicObject> = Api::all_with(client.clone(), &pod_metrics_ar);

    let (nodes_res, pods_res, node_metrics_res, pod_metrics_res, events_res) = tokio::join!(
        fetch_list(&nodes_api, "nodes"),
        fetch_list(&pods_api, "pods"),
        fetch_list(&node_metrics_api, "node metrics"),
        fetch_list(&pod_metrics_api, "pod metrics"),
        fetch_list(&events_api, "events"),
    );

    build_cluster_telemetry(
        nodes_res.as_deref().map_err(Clone::clone),
        pods_res.as_deref().map_err(Clone::clone),
        node_metrics_res.as_deref().map_err(Clone::clone),
        pod_metrics_res.as_deref().map_err(Clone::clone),
        events_res.as_deref().map_err(Clone::clone),
    )
}

async fn fetch_list<K>(api: &Api<K>, resource_name: &str) -> Result<Vec<K>, String>
where
    K: kube::Resource + Clone + serde::de::DeserializeOwned + std::fmt::Debug,
{
    match tokio::time::timeout(OVERVIEW_FETCH_TIMEOUT, api.list(&ListParams::default())).await {
        Ok(Ok(list)) => Ok(list.items),
        Ok(Err(err)) => Err(err.to_string()),
        Err(_) => Err(format!(
            "Timed out fetching {resource_name} after {}s",
            OVERVIEW_FETCH_TIMEOUT.as_secs()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use k8s_openapi::api::apps::v1::{DeploymentCondition, DeploymentSpec, DeploymentStatus};
    use k8s_openapi::api::core::v1::{
        ContainerState, ContainerStateWaiting, ContainerStatus, NodeCondition, NodeSpec,
        NodeStatus, PodSpec, PodStatus, ServiceSpec,
    };

    fn make_node(ready_status: Option<&str>, unschedulable: Option<bool>) -> Node {
        let conditions = ready_status.map(|status| {
            vec![NodeCondition {
                type_: "Ready".to_string(),
                status: status.to_string(),
                ..Default::default()
            }]
        });
        Node {
            spec: Some(NodeSpec {
                unschedulable,
                ..Default::default()
            }),
            status: Some(NodeStatus {
                conditions,
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    fn make_pod(phase: &str, crash_loop: bool) -> Pod {
        let container_statuses = if crash_loop {
            Some(vec![ContainerStatus {
                name: "app".to_string(),
                state: Some(ContainerState {
                    waiting: Some(ContainerStateWaiting {
                        reason: Some("CrashLoopBackOff".to_string()),
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            }])
        } else {
            None
        };
        Pod {
            spec: Some(PodSpec::default()),
            status: Some(PodStatus {
                phase: Some(phase.to_string()),
                container_statuses,
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    fn make_deployment(
        desired: i32,
        available_replicas: i32,
        condition_type: &str,
        condition_status: &str,
    ) -> Deployment {
        Deployment {
            spec: Some(DeploymentSpec {
                replicas: Some(desired),
                ..Default::default()
            }),
            status: Some(DeploymentStatus {
                available_replicas: Some(available_replicas),
                conditions: Some(vec![DeploymentCondition {
                    type_: condition_type.to_string(),
                    status: condition_status.to_string(),
                    ..Default::default()
                }]),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    fn make_service(service_type: Option<&str>) -> Service {
        Service {
            spec: Some(ServiceSpec {
                type_: service_type.map(ToString::to_string),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn test_summarize_nodes_pods_deployments_services_and_overall_health() {
        let nodes = vec![
            make_node(Some("True"), None),
            make_node(Some("False"), None),
            make_node(Some("True"), Some(true)),
            make_node(None, None),
        ];
        let pods = vec![
            make_pod("Running", false),
            make_pod("Pending", false),
            make_pod("Failed", false),
            make_pod("Succeeded", false),
            make_pod("Running", true),
        ];
        let deployments = vec![
            make_deployment(2, 2, "Available", "True"),
            make_deployment(3, 1, "Progressing", "True"),
            make_deployment(2, 0, "ReplicaFailure", "True"),
        ];
        let services = vec![
            make_service(Some("ClusterIP")),
            make_service(Some("NodePort")),
            make_service(Some("LoadBalancer")),
            make_service(Some("ExternalName")),
        ];

        let summary = build_cluster_overview_summary(
            Some("v1.31.1".to_string()),
            Ok(&nodes),
            Ok(&pods),
            Ok(&deployments),
            Ok(&services),
        );

        assert_eq!(summary.k8s_version.as_deref(), Some("v1.31.1"));
        assert_eq!(summary.nodes.total, 4);
        assert_eq!(summary.nodes.ready, 2);
        assert_eq!(summary.nodes.not_ready, 1);
        assert_eq!(summary.nodes.cordoned, 1);
        assert_eq!(summary.nodes.unknown, 1);
        assert!(summary.nodes.error.is_none());

        assert_eq!(summary.pods.total, 5);
        assert_eq!(summary.pods.running, 2);
        assert_eq!(summary.pods.crash_loop, 1);
        assert_eq!(summary.pods.pending, 1);
        assert_eq!(summary.pods.failed, 1);
        assert_eq!(summary.pods.succeeded, 1);
        assert_eq!(summary.pods.other, 0);
        assert!(summary.pods.error.is_none());

        assert_eq!(summary.deployments.total, 3);
        assert_eq!(summary.deployments.available, 1);
        assert_eq!(summary.deployments.progressing, 1);
        assert_eq!(summary.deployments.failed, 1);
        assert_eq!(summary.deployments.desired_replicas, 7);
        assert_eq!(summary.deployments.available_replicas, 3);
        assert!(summary.deployments.error.is_none());

        assert_eq!(summary.services.total, 4);
        assert_eq!(summary.services.cluster_ip, 1);
        assert_eq!(summary.services.node_port, 1);
        assert_eq!(summary.services.load_balancer, 1);
        assert_eq!(summary.services.external_name, 1);
        assert_eq!(
            summary.services.cluster_ip
                + summary.services.node_port
                + summary.services.load_balancer
                + summary.services.external_name,
            4
        );
        assert_eq!(summary.overall_health, ClusterOverallHealth::Degraded);

        let healthy_nodes = vec![make_node(Some("True"), None)];
        let healthy_pods = vec![make_pod("Running", false)];
        let healthy_deployments = vec![make_deployment(1, 1, "Available", "True")];
        let healthy_services = vec![make_service(None)];
        let healthy_summary = build_cluster_overview_summary(
            Some("v1.31.1".to_string()),
            Ok(&healthy_nodes),
            Ok(&healthy_pods),
            Ok(&healthy_deployments),
            Ok(&healthy_services),
        );
        assert_eq!(
            healthy_summary.overall_health,
            ClusterOverallHealth::Healthy
        );
    }

    #[test]
    fn test_build_cluster_overview_summary_preserves_partial_results_on_rbac_error() {
        let ready_nodes = vec![make_node(Some("True"), None)];
        let deps = vec![make_deployment(1, 1, "Available", "True")];
        let svcs = vec![make_service(Some("ClusterIP"))];

        let summary = build_cluster_overview_summary(
            Some("v1.30.0".to_string()),
            Ok(&ready_nodes),
            Err("Forbidden: pods is forbidden".to_string()),
            Ok(&deps),
            Ok(&svcs),
        );

        assert_eq!(summary.nodes.total, 1);
        assert_eq!(
            summary.pods.error.as_deref(),
            Some("Forbidden: pods is forbidden")
        );
        assert_eq!(summary.pods.total, 0);
        assert_eq!(summary.deployments.total, 1);
        assert_eq!(summary.services.total, 1);
        assert_eq!(summary.overall_health, ClusterOverallHealth::Healthy);
    }

    fn make_allocatable_node(name: &str, cpu: &str, memory: &str) -> Node {
        use k8s_openapi::apimachinery::pkg::api::resource::Quantity;
        use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;
        use std::collections::BTreeMap;

        let mut allocatable = BTreeMap::new();
        allocatable.insert("cpu".to_string(), Quantity(cpu.to_string()));
        allocatable.insert("memory".to_string(), Quantity(memory.to_string()));
        Node {
            metadata: ObjectMeta {
                name: Some(name.to_string()),
                ..Default::default()
            },
            status: Some(NodeStatus {
                allocatable: Some(allocatable),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    fn make_request_pod(name: &str, namespace: &str, cpu: &str, memory: &str) -> Pod {
        use k8s_openapi::api::core::v1::{Container, ResourceRequirements};
        use k8s_openapi::apimachinery::pkg::api::resource::Quantity;
        use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;
        use std::collections::BTreeMap;

        let mut requests = BTreeMap::new();
        requests.insert("cpu".to_string(), Quantity(cpu.to_string()));
        requests.insert("memory".to_string(), Quantity(memory.to_string()));
        Pod {
            metadata: ObjectMeta {
                name: Some(name.to_string()),
                namespace: Some(namespace.to_string()),
                ..Default::default()
            },
            spec: Some(PodSpec {
                containers: vec![Container {
                    name: "app".to_string(),
                    resources: Some(ResourceRequirements {
                        requests: Some(requests),
                        ..Default::default()
                    }),
                    ..Default::default()
                }],
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    fn make_node_metric(name: &str, cpu: &str, memory: &str) -> DynamicObject {
        let ar = ApiResource::from_gvk(&GroupVersionKind::gvk(
            "metrics.k8s.io",
            "v1beta1",
            "NodeMetrics",
        ));
        let mut obj = DynamicObject::new(name, &ar);
        obj.data = serde_json::json!({
            "usage": {
                "cpu": cpu,
                "memory": memory,
            }
        });
        obj
    }

    fn make_pod_metric(name: &str, namespace: &str, cpu: &str, memory: &str) -> DynamicObject {
        let ar = ApiResource::from_gvk(&GroupVersionKind::gvk(
            "metrics.k8s.io",
            "v1beta1",
            "PodMetrics",
        ));
        let mut obj = DynamicObject::new(name, &ar);
        obj.metadata.namespace = Some(namespace.to_string());
        obj.data = serde_json::json!({
            "containers": [{
                "name": "app",
                "usage": {
                    "cpu": cpu,
                    "memory": memory,
                }
            }]
        });
        obj
    }

    fn make_event(name: &str, event_type: &str, ts_secs: i64) -> Event {
        use chrono::{TimeZone, Utc};
        use k8s_openapi::api::core::v1::ObjectReference;
        use k8s_openapi::apimachinery::pkg::apis::meta::v1::{ObjectMeta, Time};

        let ts = Utc.timestamp_opt(ts_secs, 0).single().expect("valid ts");
        Event {
            metadata: ObjectMeta {
                name: Some(name.to_string()),
                namespace: Some("default".to_string()),
                ..Default::default()
            },
            involved_object: ObjectReference {
                kind: Some("Pod".to_string()),
                name: Some(format!("pod-{name}")),
                ..Default::default()
            },
            type_: Some(event_type.to_string()),
            reason: Some("BackOff".to_string()),
            message: Some(format!("msg-{name}")),
            last_timestamp: Some(Time(ts)),
            ..Default::default()
        }
    }

    #[test]
    fn test_build_cluster_telemetry_live_metrics_ranks_top_5_consumers_and_warnings() {
        let nodes: Vec<Node> = (1..=6)
            .map(|i| make_allocatable_node(&format!("node-{i}"), "2", "4Gi"))
            .collect();
        let node_metrics: Vec<DynamicObject> = (1..=6)
            .map(|i| {
                make_node_metric(
                    &format!("node-{i}"),
                    &format!("{}m", i * 200),
                    &format!("{}Mi", (7 - i) * 256),
                )
            })
            .collect();
        let pod_metrics: Vec<DynamicObject> = (1..=7)
            .map(|i| {
                make_pod_metric(
                    &format!("pod-{i}"),
                    "prod",
                    &format!("{}m", i * 100),
                    &format!("{}Mi", (8 - i) * 128),
                )
            })
            .collect();
        let events = vec![
            make_event("n1", "Normal", 1_700_000_900),
            make_event("w1", "Warning", 1_700_000_100),
            make_event("w2", "Warning", 1_700_000_200),
            make_event("w3", "Warning", 1_700_000_300),
            make_event("w4", "Warning", 1_700_000_400),
            make_event("w5", "Warning", 1_700_000_500),
            make_event("w6", "Warning", 1_700_000_600),
        ];

        let telemetry = build_cluster_telemetry(
            Ok(&nodes),
            Ok(&[]),
            Ok(&node_metrics),
            Ok(&pod_metrics),
            Ok(&events),
        );

        assert_eq!(telemetry.source, TelemetrySource::LiveMetrics);
        // Total CPU used = (0.2 + 0.4 + 0.6 + 0.8 + 1.0 + 1.2) = 4.2 cores / 12 cores = 35%
        assert!((telemetry.cpu.percent - 35.0).abs() < 0.01);
        // Total Mem used = (6 + 5 + 4 + 3 + 2 + 1) * 256Mi = 5.25Gi / 24Gi = 21.875%
        assert!((telemetry.memory.percent - 21.875).abs() < 0.01);

        assert_eq!(telemetry.top_pods_cpu.len(), 5);
        assert_eq!(telemetry.top_pods_cpu[0].name, "pod-7");
        assert_eq!(telemetry.top_pods_cpu[4].name, "pod-3");

        assert_eq!(telemetry.top_pods_memory.len(), 5);
        assert_eq!(telemetry.top_pods_memory[0].name, "pod-1");
        assert_eq!(telemetry.top_pods_memory[4].name, "pod-5");

        assert_eq!(telemetry.top_nodes_cpu.len(), 5);
        assert_eq!(telemetry.top_nodes_cpu[0].name, "node-6");
        assert_eq!(telemetry.top_nodes_cpu[4].name, "node-2");

        assert_eq!(telemetry.top_nodes_memory.len(), 5);
        assert_eq!(telemetry.top_nodes_memory[0].name, "node-1");
        assert_eq!(telemetry.top_nodes_memory[4].name, "node-5");

        assert_eq!(telemetry.warning_events.len(), 5);
        assert!(telemetry.warning_events.iter().all(|e| e.r#type == "Warning"));
        assert_eq!(telemetry.warning_events[0].name, "w6");
        assert_eq!(telemetry.warning_events[4].name, "w2");
    }

    #[test]
    fn test_build_cluster_telemetry_falls_back_to_pod_requests_when_metrics_absent() {
        let nodes = vec![make_allocatable_node("node-1", "4", "8Gi")];
        let mut finished_job_pod = make_request_pod("job-done", "prod", "2", "4Gi");
        finished_job_pod.status = Some(PodStatus {
            phase: Some("Succeeded".to_string()),
            ..Default::default()
        });
        let mut failed_job_pod = make_request_pod("job-fail", "prod", "1", "2Gi");
        failed_job_pod.status = Some(PodStatus {
            phase: Some("Failed".to_string()),
            ..Default::default()
        });
        let pods = vec![
            make_request_pod("api", "prod", "500m", "1Gi"),
            make_request_pod("worker", "prod", "1500m", "3Gi"),
            finished_job_pod,
            failed_job_pod,
        ];

        let telemetry = build_cluster_telemetry(
            Ok(&nodes),
            Ok(&pods),
            Err("NotFound".to_string()),
            Err("NotFound".to_string()),
            Ok(&[]),
        );

        assert_eq!(telemetry.source, TelemetrySource::PodRequests);
        assert!((telemetry.cpu.percent - 50.0).abs() < 0.01);
        assert!((telemetry.memory.percent - 50.0).abs() < 0.01);
        assert!(telemetry.top_pods_cpu.is_empty());
        assert!(telemetry.top_pods_memory.is_empty());
        assert!(telemetry.top_nodes_cpu.is_empty());
        assert!(telemetry.top_nodes_memory.is_empty());
    }

    #[test]
    fn test_build_cluster_telemetry_handles_zero_allocatable_without_nan() {
        let telemetry = build_cluster_telemetry(
            Ok(&[]),
            Ok(&[]),
            Err("unavailable".to_string()),
            Err("unavailable".to_string()),
            Ok(&[]),
        );

        assert_eq!(telemetry.cpu.percent, 0.0);
        assert_eq!(telemetry.memory.percent, 0.0);
        assert!(telemetry.cpu.percent.is_finite());
        assert!(telemetry.memory.percent.is_finite());
    }
}
