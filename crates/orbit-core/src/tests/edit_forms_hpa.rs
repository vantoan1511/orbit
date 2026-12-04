use serde_json::json;

use crate::kubernetes::edit_forms::{
    EditFormModel, EditMode, HpaMetricEntry, HpaMetricTargetType, KeyValueEntry, apply_edit_form,
    extract_edit_form, format_editable_resource_yaml, transition_edit_mode, validate_edit_form,
};

#[test]
fn test_hpa_v2_extract_apply_round_trip_preserves_behavior_and_non_resource_metrics() {
    let hpa = json!({
        "apiVersion": "autoscaling/v2",
        "kind": "HorizontalPodAutoscaler",
        "metadata": {
            "name": "web-hpa",
            "namespace": "prod",
            "uid": "hpa-uid-1",
            "resourceVersion": "33",
            "labels": { "app": "web" }
        },
        "spec": {
            "scaleTargetRef": {
                "apiVersion": "apps/v1",
                "kind": "Deployment",
                "name": "web"
            },
            "minReplicas": 2,
            "maxReplicas": 10,
            "metrics": [
                {
                    "type": "Resource",
                    "resource": {
                        "name": "cpu",
                        "target": { "type": "Utilization", "averageUtilization": 75 }
                    }
                },
                {
                    "type": "Resource",
                    "resource": {
                        "name": "memory",
                        "target": { "type": "AverageValue", "averageValue": "256Mi" }
                    }
                },
                {
                    "type": "Pods",
                    "pods": {
                        "metric": { "name": "packets-per-second" },
                        "target": { "type": "AverageValue", "averageValue": "1k" }
                    }
                }
            ],
            "behavior": {
                "scaleDown": { "stabilizationWindowSeconds": 300 }
            }
        },
        "status": {
            "currentReplicas": 3,
            "desiredReplicas": 3
        }
    });

    let mut form = extract_edit_form("HorizontalPodAutoscaler", &hpa);
    match &mut form {
        EditFormModel::HorizontalPodAutoscaler(v) => {
            assert!(!v.is_v1);
            assert_eq!(v.min_replicas, "2");
            assert_eq!(v.max_replicas, "10");
            assert_eq!(v.target_api_version, "apps/v1");
            assert_eq!(v.target_kind, "Deployment");
            assert_eq!(v.target_name, "web");
            assert_eq!(v.metrics.len(), 2);
            assert_eq!(v.metrics[0].resource_name, "cpu");
            assert_eq!(v.metrics[0].target_type, HpaMetricTargetType::Utilization);
            assert_eq!(v.metrics[0].target_value, "75");
            assert_eq!(v.metrics[1].resource_name, "memory");
            assert_eq!(v.metrics[1].target_type, HpaMetricTargetType::AverageValue);
            assert_eq!(v.metrics[1].target_value, "256Mi");

            v.min_replicas = "3".to_string();
            v.max_replicas = "15".to_string();
            v.metrics[0].target_value = "80".to_string();
            v.labels.push(KeyValueEntry {
                key: "tier".to_string(),
                value: "frontend".to_string(),
            });
        }
        other => panic!("expected HorizontalPodAutoscaler, got {other:?}"),
    }

    assert!(validate_edit_form(&form).is_none());
    let updated = apply_edit_form(&hpa, &form);

    assert_eq!(updated["metadata"]["uid"], "hpa-uid-1");
    assert_eq!(updated["metadata"]["resourceVersion"], "33");
    assert_eq!(updated["metadata"]["labels"]["tier"], "frontend");
    assert_eq!(updated["spec"]["minReplicas"], 3);
    assert_eq!(updated["spec"]["maxReplicas"], 15);
    assert_eq!(
        updated["spec"]["metrics"][0]["resource"]["target"]["averageUtilization"],
        80
    );
    assert_eq!(
        updated["spec"]["metrics"][1]["resource"]["target"]["averageValue"],
        "256Mi"
    );
    // Non-Resource metric and behavior preserved
    assert_eq!(updated["spec"]["metrics"][2]["type"], "Pods");
    assert_eq!(
        updated["spec"]["metrics"][2]["pods"]["metric"]["name"],
        "packets-per-second"
    );
    assert_eq!(
        updated["spec"]["behavior"]["scaleDown"]["stabilizationWindowSeconds"],
        300
    );
    assert_eq!(updated["status"]["currentReplicas"], 3);
}

#[test]
fn test_hpa_v1_target_cpu_utilization_percentage_fallback_round_trip() {
    let hpa_v1 = json!({
        "apiVersion": "autoscaling/v1",
        "kind": "HorizontalPodAutoscaler",
        "metadata": { "name": "legacy-hpa", "namespace": "default" },
        "spec": {
            "scaleTargetRef": {
                "apiVersion": "apps/v1",
                "kind": "Deployment",
                "name": "legacy-app"
            },
            "minReplicas": 1,
            "maxReplicas": 5,
            "targetCPUUtilizationPercentage": 70
        }
    });

    let mut form = extract_edit_form("HorizontalPodAutoscaler", &hpa_v1);
    match &mut form {
        EditFormModel::HorizontalPodAutoscaler(v) => {
            assert!(v.is_v1);
            assert_eq!(v.metrics.len(), 1);
            assert_eq!(v.metrics[0].resource_name, "cpu");
            assert_eq!(v.metrics[0].target_type, HpaMetricTargetType::Utilization);
            assert_eq!(v.metrics[0].target_value, "70");

            v.metrics[0].target_value = "85".to_string();
        }
        other => panic!("expected HorizontalPodAutoscaler, got {other:?}"),
    }

    assert!(validate_edit_form(&form).is_none());
    let updated = apply_edit_form(&hpa_v1, &form);
    assert_eq!(updated["spec"]["targetCPUUtilizationPercentage"], 85);
    assert!(updated["spec"].get("metrics").is_none());
}

#[test]
fn test_hpa_validation_rejects_invalid_replica_bounds_missing_target_ref_and_invalid_metric_targets()
 {
    let hpa = json!({
        "apiVersion": "autoscaling/v2",
        "kind": "HorizontalPodAutoscaler",
        "metadata": { "name": "api-hpa", "namespace": "default" },
        "spec": {
            "scaleTargetRef": { "apiVersion": "apps/v1", "kind": "Deployment", "name": "api" },
            "minReplicas": 2,
            "maxReplicas": 5,
            "metrics": [{
                "type": "Resource",
                "resource": {
                    "name": "cpu",
                    "target": { "type": "Utilization", "averageUtilization": 80 }
                }
            }]
        }
    });

    // minReplicas > maxReplicas
    let mut bad_bounds = extract_edit_form("HorizontalPodAutoscaler", &hpa);
    if let EditFormModel::HorizontalPodAutoscaler(ref mut v) = bad_bounds {
        v.min_replicas = "6".to_string();
    }
    assert!(validate_edit_form(&bad_bounds).is_some());

    // maxReplicas < 1
    let mut zero_max = extract_edit_form("HorizontalPodAutoscaler", &hpa);
    if let EditFormModel::HorizontalPodAutoscaler(ref mut v) = zero_max {
        v.max_replicas = "0".to_string();
    }
    assert!(validate_edit_form(&zero_max).is_some());

    // Missing scaleTargetRef.name
    let mut missing_target = extract_edit_form("HorizontalPodAutoscaler", &hpa);
    if let EditFormModel::HorizontalPodAutoscaler(ref mut v) = missing_target {
        v.target_name = "  ".to_string();
    }
    assert!(validate_edit_form(&missing_target).is_some());

    // Invalid Utilization target
    let mut bad_util = extract_edit_form("HorizontalPodAutoscaler", &hpa);
    if let EditFormModel::HorizontalPodAutoscaler(ref mut v) = bad_util {
        v.metrics[0].target_value = "0".to_string();
    }
    assert!(validate_edit_form(&bad_util).is_some());

    // Invalid AverageValue quantity
    let mut bad_qty = extract_edit_form("HorizontalPodAutoscaler", &hpa);
    if let EditFormModel::HorizontalPodAutoscaler(ref mut v) = bad_qty {
        v.metrics.push(HpaMetricEntry {
            resource_name: "memory".to_string(),
            target_type: HpaMetricTargetType::AverageValue,
            target_value: "not-a-qty".to_string(),
        });
    }
    assert!(validate_edit_form(&bad_qty).is_some());
}

#[test]
fn test_hpa_bidirectional_yaml_mode_transition() {
    let hpa = json!({
        "apiVersion": "autoscaling/v2",
        "kind": "HorizontalPodAutoscaler",
        "metadata": { "name": "web-hpa", "namespace": "default" },
        "spec": {
            "scaleTargetRef": { "apiVersion": "apps/v1", "kind": "Deployment", "name": "web" },
            "minReplicas": 1,
            "maxReplicas": 4
        }
    });
    let yaml = format_editable_resource_yaml(&hpa).expect("hpa yaml");
    let edited = yaml.replace("maxReplicas: 4", "maxReplicas: 12");
    let transition = transition_edit_mode(EditMode::Form, "HorizontalPodAutoscaler", &hpa, &edited)
        .expect("hpa form");
    match transition.form_model {
        Some(EditFormModel::HorizontalPodAutoscaler(v)) => assert_eq!(v.max_replicas, "12"),
        other => panic!("expected HorizontalPodAutoscaler form, got {other:?}"),
    }
}
