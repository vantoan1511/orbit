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

fn make_drain_pod(
    namespace: &str,
    name: &str,
    phase: Option<&str>,
    owner_kind: Option<&str>,
    is_mirror: bool,
    has_empty_dir: bool,
) -> Pod {
    let mut annotations = BTreeMap::new();
    if is_mirror {
        annotations.insert(
            "kubernetes.io/config.mirror".to_string(),
            "mirror-uid-123".to_string(),
        );
    }
    let owner_references = owner_kind.map(|kind| {
        vec![k8s_openapi::apimachinery::pkg::apis::meta::v1::OwnerReference {
            api_version: "apps/v1".to_string(),
            kind: kind.to_string(),
            name: "controller".to_string(),
            uid: "uid-1".to_string(),
            ..Default::default()
        }]
    });
    let volumes = if has_empty_dir {
        Some(vec![k8s_openapi::api::core::v1::Volume {
            name: "cache".to_string(),
            empty_dir: Some(k8s_openapi::api::core::v1::EmptyDirVolumeSource::default()),
            ..Default::default()
        }])
    } else {
        None
    };

    Pod {
        metadata: ObjectMeta {
            name: Some(name.to_string()),
            namespace: Some(namespace.to_string()),
            annotations: if annotations.is_empty() {
                None
            } else {
                Some(annotations)
            },
            owner_references,
            ..Default::default()
        },
        spec: Some(PodSpec {
            node_name: Some("worker-1".to_string()),
            volumes,
            ..Default::default()
        }),
        status: phase.map(|p| k8s_openapi::api::core::v1::PodStatus {
            phase: Some(p.to_string()),
            ..Default::default()
        }),
    }
}

#[test]
fn test_build_cordon_patch_sets_unschedulable_boolean() {
    assert_eq!(
        build_cordon_patch(true),
        serde_json::json!({ "spec": { "unschedulable": true } })
    );
    assert_eq!(
        build_cordon_patch(false),
        serde_json::json!({ "spec": { "unschedulable": false } })
    );
}

#[test]
fn test_build_eviction_body_uses_policy_v1_and_camel_case_delete_options() {
    let body = build_eviction_body("prod", "web-1", Some(45)).expect("eviction body");
    let json: serde_json::Value = serde_json::from_slice(&body).expect("valid json");
    assert_eq!(json["apiVersion"], "policy/v1");
    assert_eq!(json["kind"], "Eviction");
    assert_eq!(json["metadata"]["name"], "web-1");
    assert_eq!(json["metadata"]["namespace"], "prod");
    assert_eq!(json["deleteOptions"]["gracePeriodSeconds"], 45);
    assert!(json.get("delete_options").is_none());

    let default_grace_body =
        build_eviction_body("prod", "web-2", None).expect("eviction body without grace");
    let default_json: serde_json::Value =
        serde_json::from_slice(&default_grace_body).expect("valid json");
    assert_eq!(default_json["apiVersion"], "policy/v1");
    assert_eq!(default_json["kind"], "Eviction");
    assert_eq!(default_json["metadata"]["name"], "web-2");
    assert_eq!(default_json["metadata"]["namespace"], "prod");
    assert!(default_json.get("deleteOptions").is_none());
}

#[test]
fn test_classify_pod_for_drain_handles_mirror_terminated_daemonset_emptydir_and_standalone() {
    let default_opts = NodeDrainOptions::default();

    // Mirror pod is always skipped
    let mirror = make_drain_pod("kube-system", "kube-apiserver", Some("Running"), None, true, true);
    assert!(matches!(
        classify_pod_for_drain(&mirror, &default_opts),
        PodDrainDisposition::Skip { .. }
    ));

    // Terminated pods are always skipped
    let succeeded = make_drain_pod("default", "job-done", Some("Succeeded"), None, false, false);
    assert!(matches!(
        classify_pod_for_drain(&succeeded, &default_opts),
        PodDrainDisposition::Skip { .. }
    ));
    let failed = make_drain_pod("default", "job-fail", Some("Failed"), None, false, false);
    assert!(matches!(
        classify_pod_for_drain(&failed, &default_opts),
        PodDrainDisposition::Skip { .. }
    ));

    // DaemonSet pod: skipped when ignore_daemonsets=true, blocked when false
    let ds_pod = make_drain_pod(
        "kube-system",
        "fluentd-abc",
        Some("Running"),
        Some("DaemonSet"),
        false,
        false,
    );
    assert!(matches!(
        classify_pod_for_drain(&ds_pod, &default_opts),
        PodDrainDisposition::Skip { .. }
    ));
    let strict_ds_opts = NodeDrainOptions {
        ignore_daemonsets: false,
        ..Default::default()
    };
    assert!(matches!(
        classify_pod_for_drain(&ds_pod, &strict_ds_opts),
        PodDrainDisposition::Block { .. }
    ));

    // Standalone pod: blocked when force=false, evicted when true
    let standalone = make_drain_pod("default", "debug-pod", Some("Running"), None, false, false);
    assert!(matches!(
        classify_pod_for_drain(&standalone, &default_opts),
        PodDrainDisposition::Block { .. }
    ));
    let force_opts = NodeDrainOptions {
        force: true,
        ..Default::default()
    };
    assert_eq!(
        classify_pod_for_drain(&standalone, &force_opts),
        PodDrainDisposition::Evict
    );

    // emptyDir pod: blocked when delete_empty_dir_data=false, evicted when true
    let empty_dir_pod = make_drain_pod(
        "default",
        "api-1",
        Some("Running"),
        Some("ReplicaSet"),
        false,
        true,
    );
    assert!(matches!(
        classify_pod_for_drain(&empty_dir_pod, &default_opts),
        PodDrainDisposition::Block { .. }
    ));
    let empty_dir_opts = NodeDrainOptions {
        delete_empty_dir_data: true,
        ..Default::default()
    };
    assert_eq!(
        classify_pod_for_drain(&empty_dir_pod, &empty_dir_opts),
        PodDrainDisposition::Evict
    );

    // Regular ReplicaSet-owned pod: evicted with defaults
    let regular = make_drain_pod(
        "default",
        "web-1",
        Some("Running"),
        Some("ReplicaSet"),
        false,
        false,
    );
    assert_eq!(
        classify_pod_for_drain(&regular, &default_opts),
        PodDrainDisposition::Evict
    );
}

#[test]
fn test_validate_drain_options_rejects_negative_grace_period_and_out_of_range_timeout() {
    let valid = NodeDrainOptions::default();
    assert!(validate_drain_options("worker-1", &valid).is_ok());

    assert!(validate_drain_options("   ", &valid).is_err());

    let neg_grace = NodeDrainOptions {
        grace_period_seconds: Some(-1),
        ..Default::default()
    };
    assert!(validate_drain_options("worker-1", &neg_grace).is_err());

    let huge_grace = NodeDrainOptions {
        grace_period_seconds: Some(MAX_GRACE_PERIOD_SECS + 1),
        ..Default::default()
    };
    assert!(validate_drain_options("worker-1", &huge_grace).is_err());

    let low_timeout = NodeDrainOptions {
        timeout_seconds: MIN_DRAIN_TIMEOUT_SECS - 1,
        ..Default::default()
    };
    assert!(validate_drain_options("worker-1", &low_timeout).is_err());

    let high_timeout = NodeDrainOptions {
        timeout_seconds: MAX_DRAIN_TIMEOUT_SECS + 1,
        ..Default::default()
    };
    assert!(validate_drain_options("worker-1", &high_timeout).is_err());
}

#[test]
fn test_is_pdb_retryable_error_detects_429_and_not_found_detects_404() {
    let err_429 = kube::Error::Api(kube::error::ErrorResponse {
        status: "Failure".to_string(),
        message: "Cannot evict pod as it would violate the pod's disruption budget.".to_string(),
        reason: "TooManyRequests".to_string(),
        code: 429,
    });
    let err_404 = kube::Error::Api(kube::error::ErrorResponse {
        status: "Failure".to_string(),
        message: "pods \"web-1\" not found".to_string(),
        reason: "NotFound".to_string(),
        code: 404,
    });
    let err_403 = kube::Error::Api(kube::error::ErrorResponse {
        status: "Failure".to_string(),
        message: "forbidden".to_string(),
        reason: "Forbidden".to_string(),
        code: 403,
    });

    assert!(is_pdb_retryable_error(&err_429));
    assert!(!is_not_found_error(&err_429));

    assert!(is_not_found_error(&err_404));
    assert!(!is_pdb_retryable_error(&err_404));

    assert!(!is_pdb_retryable_error(&err_403));
    assert!(!is_not_found_error(&err_403));
}
