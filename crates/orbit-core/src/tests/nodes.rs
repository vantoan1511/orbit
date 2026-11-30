use super::*;
use k8s_openapi::api::core::v1::{
    Container, NodeCondition, NodeSpec, NodeStatus, NodeSystemInfo, PodSpec, ResourceRequirements,
};
use k8s_openapi::apimachinery::pkg::api::resource::Quantity;
use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;
use std::collections::BTreeMap;

fn make_node(name: &str, cpu: &str, mem: &str) -> Node {
    let mut capacity = BTreeMap::new();
    capacity.insert("cpu".to_string(), Quantity(cpu.to_string()));
    capacity.insert("memory".to_string(), Quantity(mem.to_string()));
    capacity.insert("pods".to_string(), Quantity("110".to_string()));

    Node {
        metadata: ObjectMeta {
            name: Some(name.to_string()),
            ..Default::default()
        },
        status: Some(NodeStatus {
            conditions: Some(vec![NodeCondition {
                type_: "Ready".to_string(),
                status: "True".to_string(),
                ..Default::default()
            }]),
            capacity: Some(capacity),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn make_pod_with_requests(name: &str, node_name: &str, requests: &[(&str, &str)]) -> Pod {
    let containers = requests
        .iter()
        .enumerate()
        .map(|(idx, (cpu, mem))| {
            let mut req = BTreeMap::new();
            req.insert("cpu".to_string(), Quantity((*cpu).to_string()));
            req.insert("memory".to_string(), Quantity((*mem).to_string()));
            Container {
                name: format!("c-{idx}"),
                resources: Some(ResourceRequirements {
                    requests: Some(req),
                    ..Default::default()
                }),
                ..Default::default()
            }
        })
        .collect();

    Pod {
        metadata: ObjectMeta {
            name: Some(name.to_string()),
            namespace: Some("default".to_string()),
            ..Default::default()
        },
        spec: Some(PodSpec {
            node_name: Some(node_name.to_string()),
            containers,
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn make_node_metric(name: &str, cpu: &str, mem: &str) -> DynamicObject {
    let gvk = GroupVersionKind::gvk("metrics.k8s.io", "v1beta1", "NodeMetrics");
    let ar = ApiResource::from_gvk(&gvk);
    let mut obj = DynamicObject::new(name, &ar);
    obj.data = serde_json::json!({
        "usage": {
            "cpu": cpu,
            "memory": mem,
        }
    });
    obj
}

#[test]
fn test_parse_cpu_quantity() {
    assert_eq!(parse_cpu_quantity("2"), 2.0);
    assert_eq!(parse_cpu_quantity("250m"), 0.25);
    assert_eq!(parse_cpu_quantity("500u"), 0.0005);
    assert_eq!(parse_cpu_quantity("3141592n"), 0.003141592);
    assert_eq!(parse_cpu_quantity("0"), 0.0);
    assert_eq!(parse_cpu_quantity(""), 0.0);
    assert_eq!(parse_cpu_quantity("invalid"), 0.0);
}

#[test]
fn test_parse_memory_quantity() {
    assert_eq!(parse_memory_quantity("1Gi"), 1.0);
    assert_eq!(parse_memory_quantity("1024Mi"), 1.0);
    assert_eq!(parse_memory_quantity("1048576Ki"), 1.0);
    assert_eq!(parse_memory_quantity(""), 0.0);
}

#[test]
fn test_format_decimal_trimming() {
    assert_eq!(format_decimal(300.254, 2), "300.25");
    assert_eq!(format_decimal(300.200, 2), "300.2");
    assert_eq!(format_decimal(300.000, 2), "300");
    assert_eq!(format_decimal(0.0, 2), "0");
    assert_eq!(format_decimal(-0.0, 2), "0");
    assert_eq!(format_decimal(-0.0001, 2), "0");
    assert_eq!(format_decimal(2.25, 2), "2.25");
}

#[test]
fn test_map_node_extracts_status_role_capacity_and_cordoned_state() {
    let mut labels = BTreeMap::new();
    labels.insert(
        "node-role.kubernetes.io/control-plane".to_string(),
        "".to_string(),
    );
    labels.insert("kubernetes.io/os".to_string(), "linux".to_string());

    let mut capacity = BTreeMap::new();
    capacity.insert("cpu".to_string(), Quantity("8".to_string()));
    capacity.insert("memory".to_string(), Quantity("32Gi".to_string()));
    capacity.insert("pods".to_string(), Quantity("110".to_string()));

    let mut allocatable = BTreeMap::new();
    allocatable.insert("cpu".to_string(), Quantity("7800m".to_string()));
    allocatable.insert("memory".to_string(), Quantity("30Gi".to_string()));
    allocatable.insert("pods".to_string(), Quantity("110".to_string()));

    let node1 = Node {
        metadata: ObjectMeta {
            name: Some("node-1".to_string()),
            labels: Some(labels),
            ..Default::default()
        },
        spec: Some(NodeSpec {
            unschedulable: Some(true),
            ..Default::default()
        }),
        status: Some(NodeStatus {
            conditions: Some(vec![NodeCondition {
                type_: "Ready".to_string(),
                status: "True".to_string(),
                ..Default::default()
            }]),
            capacity: Some(capacity),
            allocatable: Some(allocatable),
            node_info: Some(NodeSystemInfo {
                kubelet_version: "v1.30.2".to_string(),
                ..Default::default()
            }),
            ..Default::default()
        }),
    };

    let mapped1 = map_node(&node1);
    assert_eq!(mapped1.name, "node-1");
    assert_eq!(mapped1.status, "Ready");
    assert_eq!(mapped1.role, "control-plane");
    assert_eq!(mapped1.version, "v1.30.2");
    assert_eq!(mapped1.cpu_total, "8");
    assert_eq!(mapped1.mem_total, "32");
    assert_eq!(mapped1.pods_limit, 110);
    assert!(mapped1.is_cordoned);
    assert!(
        mapped1
            .labels
            .contains(&"kubernetes.io/os=linux".to_string())
    );
    assert_eq!(mapped1.capacity.as_ref().map(|c| c.cpu.as_str()), Some("8"));
    assert_eq!(
        mapped1.allocatable.as_ref().map(|a| a.cpu.as_str()),
        Some("7800m")
    );

    let node2 = Node {
        metadata: ObjectMeta {
            name: Some("node-2".to_string()),
            ..Default::default()
        },
        spec: Some(NodeSpec {
            unschedulable: None,
            ..Default::default()
        }),
        status: Some(NodeStatus {
            conditions: Some(vec![NodeCondition {
                type_: "Ready".to_string(),
                status: "False".to_string(),
                ..Default::default()
            }]),
            ..Default::default()
        }),
    };

    let mapped2 = map_node(&node2);
    assert_eq!(mapped2.name, "node-2");
    assert_eq!(mapped2.status, "NotReady");
    assert_eq!(mapped2.role, "worker");
    assert_eq!(mapped2.version, "Unknown");
    assert!(!mapped2.is_cordoned);
}

#[test]
fn test_aggregate_nodes_prefers_metrics_server_and_falls_back_to_pod_requests() {
    let nodes = vec![
        make_node("node-metrics", "4", "16Gi"),
        make_node("node-fallback", "4", "16Gi"),
        make_node("node-empty", "4", "16Gi"),
    ];
    let pods = vec![
        make_pod_with_requests("p1", "node-metrics", &[("100m", "256Mi")]),
        make_pod_with_requests("p2", "node-fallback", &[("500m", "2Gi"), ("500m", "2Gi")]),
        make_pod_with_requests("p3", "node-fallback", &[("1", "4Gi")]),
    ];
    let metrics = vec![make_node_metric("node-metrics", "2", "8Gi")];

    let result = aggregate_nodes(&nodes, &pods, Some(&metrics));
    assert_eq!(result.len(), 3);

    // Node 0: prefers Metrics Server over pod requests
    assert_eq!(result[0].name, "node-metrics");
    assert_eq!(result[0].pods_count, 1);
    assert_eq!(result[0].cpu_used, "2");
    assert_eq!(result[0].cpu_pct, 50.0);
    assert_eq!(result[0].mem_used, "8");
    assert_eq!(result[0].mem_pct, 50.0);

    // Node 1: no NodeMetrics -> falls back to summed multi-container pod requests (2 cores, 8 GiB)
    assert_eq!(result[1].name, "node-fallback");
    assert_eq!(result[1].pods_count, 2);
    assert_eq!(result[1].cpu_used, "2");
    assert_eq!(result[1].cpu_pct, 50.0);
    assert_eq!(result[1].mem_used, "8");
    assert_eq!(result[1].mem_pct, 50.0);

    // Node 2: neither metrics nor pods -> 0.0
    assert_eq!(result[2].name, "node-empty");
    assert_eq!(result[2].pods_count, 0);
    assert_eq!(result[2].cpu_used, "0");
    assert_eq!(result[2].cpu_pct, 0.0);
    assert_eq!(result[2].mem_used, "0");
    assert_eq!(result[2].mem_pct, 0.0);
}

#[test]
fn test_aggregate_nodes_scales_linearly_across_150_nodes_and_300_pods() {
    let nodes: Vec<Node> = (0..150)
        .map(|i| make_node(&format!("node-{i}"), "4", "16Gi"))
        .collect();
    let pods: Vec<Pod> = (0..300)
        .map(|i| {
            make_pod_with_requests(
                &format!("pod-{i}"),
                &format!("node-{}", i % 150),
                &[("250m", "1Gi")],
            )
        })
        .collect();
    let metrics: Vec<DynamicObject> = (0..75)
        .map(|i| make_node_metric(&format!("node-{i}"), "1", "4Gi"))
        .collect();

    let result = aggregate_nodes(&nodes, &pods, Some(&metrics));
    assert_eq!(result.len(), 150);

    for (i, info) in result.iter().enumerate() {
        assert_eq!(info.pods_count, 2);
        if i < 75 {
            assert_eq!(info.cpu_used, "1");
            assert_eq!(info.cpu_pct, 25.0);
            assert_eq!(info.mem_used, "4");
            assert_eq!(info.mem_pct, 25.0);
        } else {
            // 2 pods * (250m, 1Gi) = (0.5 cores, 2 GiB) on (4 cores, 16 GiB) = 12.5%
            assert_eq!(info.cpu_used, "0.5");
            assert_eq!(info.cpu_pct, 12.5);
            assert_eq!(info.mem_used, "2");
            assert_eq!(info.mem_pct, 12.5);
        }
    }
}
