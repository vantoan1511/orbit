use std::collections::HashMap;
use std::time::Duration;

use k8s_openapi::api::core::v1::{Node, Pod};
use kube::{
    api::{Api, ApiResource, DynamicObject, GroupVersionKind, ListParams, Patch, PatchParams},
    Client,
};

use crate::kubernetes::{models, namespaces::format_age, workloads::format_mutation_result};
pub use crate::kubernetes::node_drain::{
    build_eviction_body, classify_pod_for_drain, drain_node, is_not_found_error,
    is_pdb_retryable_error, validate_drain_options, DrainPhase, DrainPodProgress,
    DrainProgressUpdate, DrainReport, NodeDrainOptions, PodDrainDisposition, PodEvictionStatus,
    DEFAULT_DRAIN_TIMEOUT_SECS, MAX_DRAIN_TIMEOUT_SECS, MAX_GRACE_PERIOD_SECS,
    MIN_DRAIN_TIMEOUT_SECS,
};

pub const NODE_FETCH_TIMEOUT: Duration = Duration::from_secs(10);
pub const NODE_MUTATION_TIMEOUT: Duration = Duration::from_secs(15);

/// Formats a float up to `max_decimals` places, stripping unnecessary trailing zeros and decimal point.
pub fn format_decimal(val: f64, max_decimals: usize) -> String {
    if !val.is_finite() || val.abs() == 0.0 {
        return "0".to_string();
    }
    let formatted = format!("{:.prec$}", val, prec = max_decimals);
    if formatted.contains('.') {
        let trimmed = formatted.trim_end_matches('0').trim_end_matches('.');
        if trimmed == "-0" || trimmed.is_empty() {
            "0".to_string()
        } else {
            trimmed.to_string()
        }
    } else if formatted == "-0" {
        "0".to_string()
    } else {
        formatted
    }
}

/// Parses a Kubernetes CPU quantity string (e.g. "2", "250m", "500u", "3141592n") into fractional CPU cores.
/// Returns `0.0` for empty, unrecognized, or invalid quantity formats.
pub fn parse_cpu_quantity(q: &str) -> f64 {
    let q = q.trim();
    if let Some(stripped) = q.strip_suffix('n') {
        stripped.parse::<f64>().unwrap_or(0.0) / 1_000_000_000.0
    } else if let Some(stripped) = q.strip_suffix('u') {
        stripped.parse::<f64>().unwrap_or(0.0) / 1_000_000.0
    } else if let Some(stripped) = q.strip_suffix('m') {
        stripped.parse::<f64>().unwrap_or(0.0) / 1000.0
    } else {
        q.parse::<f64>().unwrap_or(0.0)
    }
}

/// Parses a Kubernetes memory quantity string (e.g. "1Gi", "1024Mi", "1048576Ki") into GiB.
pub fn parse_memory_quantity(q: &str) -> f64 {
    let q = q.trim();
    if q.is_empty() {
        return 0.0;
    }

    if let Some(stripped) = q.strip_suffix("Ki") {
        let val = stripped.parse::<f64>().unwrap_or(0.0);
        val * 1024.0 / (1024.0 * 1024.0 * 1024.0)
    } else if let Some(stripped) = q.strip_suffix("Mi") {
        let val = stripped.parse::<f64>().unwrap_or(0.0);
        val * 1024.0 * 1024.0 / (1024.0 * 1024.0 * 1024.0)
    } else if let Some(stripped) = q.strip_suffix("Gi") {
        stripped.parse::<f64>().unwrap_or(0.0)
    } else if let Some(stripped) = q.strip_suffix("Ti") {
        let val = stripped.parse::<f64>().unwrap_or(0.0);
        val * 1024.0
    } else if let Some(stripped) = q.strip_suffix("Pi") {
        let val = stripped.parse::<f64>().unwrap_or(0.0);
        val * 1024.0 * 1024.0
    } else if let Some(stripped) = q.strip_suffix("Ei") {
        let val = stripped.parse::<f64>().unwrap_or(0.0);
        val * 1024.0 * 1024.0 * 1024.0
    } else if let Some(stripped) = q.strip_suffix('k') {
        let val = stripped.parse::<f64>().unwrap_or(0.0);
        val * 1000.0 / (1024.0 * 1024.0 * 1024.0)
    } else if let Some(stripped) = q.strip_suffix('M') {
        let val = stripped.parse::<f64>().unwrap_or(0.0);
        val * 1000.0 * 1000.0 / (1024.0 * 1024.0 * 1024.0)
    } else if let Some(stripped) = q.strip_suffix('G') {
        let val = stripped.parse::<f64>().unwrap_or(0.0);
        val * 1000.0 * 1000.0 * 1000.0 / (1024.0 * 1024.0 * 1024.0)
    } else if let Some(stripped) = q.strip_suffix('T') {
        let val = stripped.parse::<f64>().unwrap_or(0.0);
        val * 1000.0 * 1000.0 * 1000.0 * 1000.0 / (1024.0 * 1024.0 * 1024.0)
    } else if let Some(stripped) = q.strip_suffix('P') {
        let val = stripped.parse::<f64>().unwrap_or(0.0);
        val * 1000.0 * 1000.0 * 1000.0 * 1000.0 * 1000.0 / (1024.0 * 1024.0 * 1024.0)
    } else if let Some(stripped) = q.strip_suffix('E') {
        let val = stripped.parse::<f64>().unwrap_or(0.0);
        val * 1000.0 * 1000.0 * 1000.0 * 1000.0 * 1000.0 * 1000.0 / (1024.0 * 1024.0 * 1024.0)
    } else {
        let val = q.parse::<f64>().unwrap_or(0.0);
        if q.parse::<f64>().is_err() {
            tracing::warn!(quantity = %q, "parse_memory_quantity: unrecognised suffix, treating as bytes");
        }
        val / (1024.0 * 1024.0 * 1024.0)
    }
}

fn map_node_resources(
    resources: Option<&std::collections::BTreeMap<String, k8s_openapi::apimachinery::pkg::api::resource::Quantity>>,
) -> Option<models::NodeResources> {
    resources.map(|m| models::NodeResources {
        cpu: m.get("cpu").map(|q| q.0.clone()).unwrap_or_else(|| "-".to_string()),
        memory: m.get("memory").map(|q| q.0.clone()).unwrap_or_else(|| "-".to_string()),
        pods: m.get("pods").map(|q| q.0.clone()).unwrap_or_else(|| "-".to_string()),
        ephemeral_storage: m.get("ephemeral-storage").map(|q| q.0.clone()),
    })
}

/// Maps a raw Kubernetes `Node` into a `models::NodeInfo` representation.
pub fn map_node(node: &Node) -> models::NodeInfo {
    map_node_with_capacity(node).0
}

fn map_node_with_capacity(node: &Node) -> (models::NodeInfo, f64, f64) {
    let name = node.metadata.name.clone().unwrap_or_default();

    let status = if let Some(status_ref) = &node.status {
        if let Some(conditions) = &status_ref.conditions {
            conditions
                .iter()
                .find(|c| c.type_ == "Ready")
                .map(|c| {
                    if c.status == "True" {
                        "Ready".to_string()
                    } else {
                        "NotReady".to_string()
                    }
                })
                .unwrap_or_else(|| "Unknown".to_string())
        } else {
            "Unknown".to_string()
        }
    } else {
        "Unknown".to_string()
    };

    let mut role = "worker".to_string();
    let has_control_plane_role = node.metadata.labels.as_ref().is_some_and(|labels_map| {
        labels_map.contains_key("node-role.kubernetes.io/control-plane")
            || labels_map.contains_key("node-role.kubernetes.io/master")
    });
    if has_control_plane_role {
        role = "control-plane".to_string();
    }

    let version = node
        .status
        .as_ref()
        .and_then(|s| s.node_info.as_ref())
        .map(|ni| ni.kubelet_version.clone())
        .unwrap_or_else(|| "Unknown".to_string());

    let uptime = format_age(&node.metadata.creation_timestamp);
    let created_at = node
        .metadata
        .creation_timestamp
        .as_ref()
        .map(|t| t.0.to_rfc3339());

    let mut labels = Vec::new();
    if let Some(map) = &node.metadata.labels {
        for (k, v) in map {
            labels.push(format!("{}={}", k, v));
        }
    }
    labels.sort();
    let labels_map = node.metadata.labels.clone().unwrap_or_default();
    let annotations = node.metadata.annotations.clone().unwrap_or_default();

    let pods_limit = node
        .status
        .as_ref()
        .and_then(|s| s.capacity.as_ref())
        .and_then(|c| c.get("pods"))
        .and_then(|q| q.0.parse::<i32>().ok())
        .unwrap_or(110);

    let cpu_total_str = node
        .status
        .as_ref()
        .and_then(|s| s.capacity.as_ref())
        .and_then(|c| c.get("cpu"))
        .map(|q| q.0.clone())
        .unwrap_or_else(|| "0".to_string());
    let cpu_total_val = parse_cpu_quantity(&cpu_total_str);

    let mem_total_str = node
        .status
        .as_ref()
        .and_then(|s| s.capacity.as_ref())
        .and_then(|c| c.get("memory"))
        .map(|q| q.0.clone())
        .unwrap_or_else(|| "0".to_string());
    let mem_total_val = parse_memory_quantity(&mem_total_str);

    let is_cordoned = node
        .spec
        .as_ref()
        .and_then(|s| s.unschedulable)
        .unwrap_or(false);

    let system_info = node.status.as_ref().and_then(|s| s.node_info.as_ref()).cloned();

    let addresses = node
        .status
        .as_ref()
        .and_then(|s| s.addresses.as_ref())
        .cloned()
        .unwrap_or_default();

    let conditions = node
        .status
        .as_ref()
        .and_then(|s| s.conditions.as_ref())
        .cloned()
        .unwrap_or_default();

    let taints = node
        .spec
        .as_ref()
        .and_then(|s| s.taints.as_ref())
        .cloned()
        .unwrap_or_default();

    let capacity = map_node_resources(node.status.as_ref().and_then(|s| s.capacity.as_ref()));
    let allocatable = map_node_resources(node.status.as_ref().and_then(|s| s.allocatable.as_ref()));

    let images_count = node
        .status
        .as_ref()
        .and_then(|s| s.images.as_ref())
        .map(|imgs| imgs.len())
        .unwrap_or(0);

    let info = models::NodeInfo {
        name,
        status,
        role,
        version,
        cpu_pct: 0.0,
        cpu_used: "0".to_string(),
        cpu_total: format!("{:.0}", cpu_total_val),
        mem_pct: 0.0,
        mem_used: "0".to_string(),
        mem_total: format!("{:.0}", mem_total_val),
        pods_count: 0,
        pods_limit,
        uptime,
        created_at,
        labels,
        labels_map,
        annotations,
        is_cordoned,
        node_info: system_info,
        addresses,
        conditions,
        taints,
        capacity,
        allocatable,
        images_count,
    };

    (info, cpu_total_val, mem_total_val)
}

#[derive(Default)]
struct NodePodAggregate {
    pods_count: i32,
    requested_cpu_cores: f64,
    requested_mem_gib: f64,
}

/// Aggregates Kubernetes `Node`, `Pod`, and optional `NodeMetrics` lists in O(N + P + M)
/// using indexed lookups without cloning per-node pod vectors.
pub fn aggregate_nodes(
    nodes: &[Node],
    pods: &[Pod],
    node_metrics: Option<&[DynamicObject]>,
) -> Vec<models::NodeInfo> {
    let mut pods_by_node: HashMap<&str, NodePodAggregate> = HashMap::new();
    for pod in pods {
        let Some(spec) = pod.spec.as_ref() else {
            continue;
        };
        let Some(node_name) = spec.node_name.as_deref() else {
            continue;
        };
        let entry = pods_by_node.entry(node_name).or_default();
        entry.pods_count += 1;
        for container in &spec.containers {
            if let Some(requests) = container.resources.as_ref().and_then(|r| r.requests.as_ref()) {
                if let Some(cpu) = requests.get("cpu") {
                    entry.requested_cpu_cores += parse_cpu_quantity(&cpu.0);
                }
                if let Some(mem) = requests.get("memory") {
                    entry.requested_mem_gib += parse_memory_quantity(&mem.0);
                }
            }
        }
    }

    let metrics_by_node: HashMap<&str, (f64, f64)> = node_metrics
        .unwrap_or(&[])
        .iter()
        .filter_map(|metric| {
            let node_name = metric.metadata.name.as_deref()?;
            let usage = metric.data.get("usage")?;
            let cpu = usage
                .get("cpu")
                .and_then(|v| v.as_str())
                .map(parse_cpu_quantity)
                .unwrap_or(0.0);
            let mem = usage
                .get("memory")
                .and_then(|v| v.as_str())
                .map(parse_memory_quantity)
                .unwrap_or(0.0);
            Some((node_name, (cpu, mem)))
        })
        .collect();

    let mut list = Vec::with_capacity(nodes.len());
    for node in nodes {
        let (mut info, cpu_total_val, mem_total_val) = map_node_with_capacity(node);
        let pod_agg = pods_by_node.get(info.name.as_str());
        let pods_count = pod_agg.map(|agg| agg.pods_count).unwrap_or(0);

        // Usage calculation precedence:
        // 1. Real NodeMetrics from Metrics Server
        // 2. Sum of Pod resource requests (fallback when Metrics Server is unavailable)
        // 3. 0.0 default when neither metrics nor scheduled pods exist for this node
        let (actual_cpu_cores, actual_mem_gib) = metrics_by_node
            .get(info.name.as_str())
            .copied()
            .or_else(|| pod_agg.map(|agg| (agg.requested_cpu_cores, agg.requested_mem_gib)))
            .unwrap_or((0.0, 0.0));

        let cpu_pct = if cpu_total_val > 0.0 {
            ((actual_cpu_cores / cpu_total_val) * 1000.0).round() / 10.0
        } else {
            0.0
        };
        let mem_pct = if mem_total_val > 0.0 {
            ((actual_mem_gib / mem_total_val) * 1000.0).round() / 10.0
        } else {
            0.0
        };

        info.cpu_pct = cpu_pct;
        info.cpu_used = format_decimal(actual_cpu_cores, 2);
        info.mem_pct = mem_pct;
        info.mem_used = format_decimal(actual_mem_gib, 2);
        info.pods_count = pods_count;

        list.push(info);
    }

    list
}

pub async fn list_nodes(client: &Client) -> Result<Vec<models::NodeInfo>, kube::Error> {
    let nodes_api: Api<Node> = Api::all(client.clone());
    let pods_api: Api<Pod> = Api::all(client.clone());
    let gvk = GroupVersionKind::gvk("metrics.k8s.io", "v1beta1", "NodeMetrics");
    let ar = ApiResource::from_gvk(&gvk);
    let metrics_api: Api<DynamicObject> = Api::all_with(client.clone(), &ar);

    let lp = ListParams::default();
    let (nodes_res, pods_res, metrics_res) = tokio::join!(
        nodes_api.list(&lp),
        pods_api.list(&lp),
        metrics_api.list(&lp),
    );

    let nodes = nodes_res?;
    let pods = match pods_res {
        Ok(list) => list.items,
        Err(e) => {
            tracing::warn!(error = %e, "Could not list pods for node metrics calculation (RBAC?)");
            Vec::new()
        }
    };
    let node_metrics = match metrics_res {
        Ok(list) => Some(list.items),
        Err(e) => {
            tracing::warn!(error = %e, "Could not fetch node metrics (Metrics Server installed?)");
            None
        }
    };

    Ok(aggregate_nodes(&nodes.items, &pods, node_metrics.as_deref()))
}

pub async fn fetch_nodes(client: &Client) -> Result<Vec<models::NodeInfo>, String> {
    match tokio::time::timeout(NODE_FETCH_TIMEOUT, list_nodes(client)).await {
        Ok(Ok(list)) => Ok(list),
        Ok(Err(kube::Error::Api(api_err))) => Err(api_err.message),
        Ok(Err(err)) => Err(err.to_string()),
        Err(_) => Err("Timed out fetching nodes after 10s".to_string()),
    }
}

pub fn build_cordon_patch(unschedulable: bool) -> serde_json::Value {
    serde_json::json!({
        "spec": {
            "unschedulable": unschedulable
        }
    })
}

async fn set_node_unschedulable(
    client: &Client,
    node_name: &str,
    unschedulable: bool,
) -> Result<(), kube::Error> {
    let nodes_api: Api<Node> = Api::all(client.clone());
    let patch = build_cordon_patch(unschedulable);
    nodes_api
        .patch(node_name, &PatchParams::default(), &Patch::Merge(&patch))
        .await?;
    Ok(())
}

pub async fn cordon_node(client: &Client, node_name: &str) -> Result<(), kube::Error> {
    set_node_unschedulable(client, node_name, true).await
}

pub async fn uncordon_node(client: &Client, node_name: &str) -> Result<(), kube::Error> {
    set_node_unschedulable(client, node_name, false).await
}

pub async fn execute_cordon_node(client: &Client, node_name: &str) -> Result<(), String> {
    let res = tokio::time::timeout(NODE_MUTATION_TIMEOUT, cordon_node(client, node_name)).await;
    format_mutation_result(res, &format!("Timed out cordoning node '{node_name}' after 15s"))
}

pub async fn execute_uncordon_node(client: &Client, node_name: &str) -> Result<(), String> {
    let res = tokio::time::timeout(NODE_MUTATION_TIMEOUT, uncordon_node(client, node_name)).await;
    format_mutation_result(res, &format!("Timed out uncordoning node '{node_name}' after 15s"))
}

#[cfg(test)]
#[path = "../tests/nodes.rs"]
mod tests;
