use serde_json::json;

use crate::kubernetes::edit_forms::{
    EditFormModel, EditMode, KeyValueEntry, LimitRangeItemEntry, apply_edit_form,
    extract_edit_form, format_editable_resource_yaml, is_valid_k8s_quantity, transition_edit_mode,
    validate_edit_form,
};

#[test]
fn test_extract_and_apply_resource_quota_round_trip() {
    let rq = json!({
        "apiVersion": "v1",
        "kind": "ResourceQuota",
        "metadata": {
            "name": "team-quota",
            "namespace": "prod",
            "uid": "rq-uid-1",
            "resourceVersion": "55",
            "labels": { "team": "core" }
        },
        "spec": {
            "hard": {
                "requests.cpu": "4",
                "limits.memory": "8Gi",
                "pods": "20"
            },
            "scopes": ["NotTerminating", "PriorityClass"],
            "scopeSelector": {
                "matchExpressions": [
                    { "operator": "In", "scopeName": "PriorityClass", "values": ["high"] }
                ]
            }
        },
        "status": {
            "used": { "pods": "5" }
        }
    });

    let mut form = extract_edit_form("ResourceQuota", &rq);
    match &mut form {
        EditFormModel::ResourceQuota(v) => {
            assert_eq!(v.hard.len(), 3);
            assert_eq!(v.scopes, vec!["NotTerminating"]);
            assert_eq!(v.preserved_unknown_scopes, vec!["PriorityClass"]);

            if let Some(cpu) = v.hard.iter_mut().find(|e| e.key == "requests.cpu") {
                cpu.value = "8".to_string();
            }
            v.scopes.push("NotBestEffort".to_string());
            v.labels.push(KeyValueEntry {
                key: "env".to_string(),
                value: "prod".to_string(),
            });
        }
        other => panic!("expected ResourceQuota, got {other:?}"),
    }

    assert!(validate_edit_form(&form).is_none());
    let updated = apply_edit_form(&rq, &form);

    assert_eq!(updated["metadata"]["uid"], "rq-uid-1");
    assert_eq!(updated["metadata"]["resourceVersion"], "55");
    assert_eq!(updated["metadata"]["labels"]["env"], "prod");
    assert_eq!(updated["spec"]["hard"]["requests.cpu"], "8");
    assert_eq!(updated["spec"]["hard"]["limits.memory"], "8Gi");
    assert_eq!(
        updated["spec"]["scopes"],
        json!(["NotTerminating", "NotBestEffort", "PriorityClass"])
    );
    // Untouched scopeSelector and status preserved
    assert_eq!(
        updated["spec"]["scopeSelector"]["matchExpressions"][0]["scopeName"],
        "PriorityClass"
    );
    assert_eq!(updated["status"]["used"]["pods"], "5");

    // Bidirectional YAML transition
    let yaml = format_editable_resource_yaml(&updated).expect("rq yaml");
    let edited_yaml = yaml
        .replace("pods: '20'", "pods: '30'")
        .replace("pods: \"20\"", "pods: \"30\"");
    let transition =
        transition_edit_mode(EditMode::Form, "ResourceQuota", &updated, &edited_yaml).expect("ok");
    match transition.form_model {
        Some(EditFormModel::ResourceQuota(v)) => {
            let pods = v.hard.iter().find(|e| e.key == "pods").expect("pods entry");
            assert_eq!(pods.value, "30");
        }
        other => panic!("expected ResourceQuota form, got {other:?}"),
    }
}

#[test]
fn test_extract_and_apply_limit_range_round_trip() {
    let lr = json!({
        "apiVersion": "v1",
        "kind": "LimitRange",
        "metadata": {
            "name": "default-limits",
            "namespace": "dev",
            "uid": "lr-uid-1",
            "resourceVersion": "19"
        },
        "spec": {
            "limits": [
                {
                    "type": "Container",
                    "default": { "cpu": "500m", "memory": "512Mi" },
                    "defaultRequest": { "cpu": "100m", "memory": "128Mi" },
                    "min": { "cpu": "50m" },
                    "max": { "cpu": "2", "memory": "4Gi" },
                    "maxLimitRequestRatio": { "cpu": "4" }
                },
                {
                    "type": "Pod",
                    "max": { "cpu": "8", "memory": "16Gi" }
                },
                {
                    "type": "PersistentVolumeClaim",
                    "min": { "storage": "1Gi" },
                    "max": { "storage": "100Gi" }
                }
            ]
        }
    });

    let mut form = extract_edit_form("LimitRange", &lr);
    match &mut form {
        EditFormModel::LimitRange(v) => {
            assert_eq!(v.limits.len(), 3);
            assert_eq!(v.limits[0].limit_type, "Container");
            assert_eq!(v.limits[0].default.len(), 2);
            assert_eq!(v.limits[0].default_request.len(), 2);
            assert_eq!(v.limits[0].min.len(), 1);
            assert_eq!(v.limits[0].max.len(), 2);
            assert_eq!(v.limits[0].max_limit_request_ratio.len(), 1);
            assert_eq!(v.limits[1].limit_type, "Pod");
            assert_eq!(v.limits[2].limit_type, "PersistentVolumeClaim");

            if let Some(cpu) = v.limits[0].default.iter_mut().find(|e| e.key == "cpu") {
                cpu.value = "1".to_string();
            }
            v.limits[2].max[0].value = "200Gi".to_string();
        }
        other => panic!("expected LimitRange, got {other:?}"),
    }

    assert!(validate_edit_form(&form).is_none());
    let updated = apply_edit_form(&lr, &form);

    assert_eq!(updated["metadata"]["uid"], "lr-uid-1");
    assert_eq!(updated["metadata"]["resourceVersion"], "19");
    assert_eq!(updated["spec"]["limits"][0]["default"]["cpu"], "1");
    assert_eq!(
        updated["spec"]["limits"][0]["maxLimitRequestRatio"]["cpu"],
        "4"
    );
    assert_eq!(updated["spec"]["limits"][2]["max"]["storage"], "200Gi");
}

#[test]
fn test_quota_and_limit_range_validation() {
    // Valid quantities
    for qty in ["0", "500m", "2", "512Mi", "10Gi", "100k", "1.5"] {
        assert!(
            is_valid_k8s_quantity(qty),
            "expected quantity '{qty}' to be valid"
        );
    }
    // Invalid quantities
    for bad in ["", "  ", "-1Gi", "-500m", "10bogus", "abc"] {
        assert!(
            !is_valid_k8s_quantity(bad),
            "expected quantity '{bad}' to be invalid"
        );
    }

    let rq = json!({
        "apiVersion": "v1",
        "kind": "ResourceQuota",
        "metadata": { "name": "q", "namespace": "default" },
        "spec": { "hard": { "pods": "10" } }
    });

    // Empty key
    let mut empty_key = extract_edit_form("ResourceQuota", &rq);
    if let EditFormModel::ResourceQuota(ref mut v) = empty_key {
        v.hard.push(KeyValueEntry {
            key: "  ".to_string(),
            value: "5".to_string(),
        });
    }
    assert!(validate_edit_form(&empty_key).is_some());

    // Duplicate key
    let mut dup_key = extract_edit_form("ResourceQuota", &rq);
    if let EditFormModel::ResourceQuota(ref mut v) = dup_key {
        v.hard.push(KeyValueEntry {
            key: "pods".to_string(),
            value: "20".to_string(),
        });
    }
    assert!(validate_edit_form(&dup_key).is_some());

    // Negative / invalid quantity
    let mut neg_qty = extract_edit_form("ResourceQuota", &rq);
    if let EditFormModel::ResourceQuota(ref mut v) = neg_qty {
        v.hard[0].value = "-1Gi".to_string();
    }
    assert!(validate_edit_form(&neg_qty).is_some());

    let mut bogus_qty = extract_edit_form("ResourceQuota", &rq);
    if let EditFormModel::ResourceQuota(ref mut v) = bogus_qty {
        v.hard[0].value = "10bogus".to_string();
    }
    assert!(validate_edit_form(&bogus_qty).is_some());

    // LimitRange validation: duplicate key & invalid quantity
    let lr = json!({
        "apiVersion": "v1",
        "kind": "LimitRange",
        "metadata": { "name": "lr", "namespace": "default" },
        "spec": { "limits": [] }
    });
    let mut bad_lr = extract_edit_form("LimitRange", &lr);
    if let EditFormModel::LimitRange(ref mut v) = bad_lr {
        v.limits.push(LimitRangeItemEntry {
            limit_type: "Container".to_string(),
            default: vec![
                KeyValueEntry {
                    key: "cpu".to_string(),
                    value: "500m".to_string(),
                },
                KeyValueEntry {
                    key: "cpu".to_string(),
                    value: "1".to_string(),
                },
            ],
            ..Default::default()
        });
    }
    assert!(validate_edit_form(&bad_lr).is_some());

    let mut bad_lr_qty = extract_edit_form("LimitRange", &lr);
    if let EditFormModel::LimitRange(ref mut v) = bad_lr_qty {
        v.limits.push(LimitRangeItemEntry {
            limit_type: "Pod".to_string(),
            max: vec![KeyValueEntry {
                key: "memory".to_string(),
                value: "10bogus".to_string(),
            }],
            ..Default::default()
        });
    }
    assert!(validate_edit_form(&bad_lr_qty).is_some());
}
