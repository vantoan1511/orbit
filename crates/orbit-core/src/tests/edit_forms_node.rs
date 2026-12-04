use serde_json::json;

use crate::kubernetes::edit_forms::{
    EditFormModel, EditMode, KeyValueEntry, NodeTaintEntry, apply_edit_form, extract_edit_form,
    format_editable_resource_yaml, transition_edit_mode, validate_edit_form,
};

#[test]
fn test_node_extract_apply_round_trip_preserves_spec_status_and_readonly_context() {
    let node = json!({
        "apiVersion": "v1",
        "kind": "Node",
        "metadata": {
            "name": "worker-node-01",
            "uid": "node-uid-1",
            "resourceVersion": "99",
            "labels": { "kubernetes.io/hostname": "worker-node-01", "role": "compute" },
            "annotations": { "node.alpha.kubernetes.io/ttl": "0" }
        },
        "spec": {
            "podCIDR": "10.244.1.0/24",
            "providerID": "aws:///us-east-1a/i-1234567890abcdef0",
            "unschedulable": true,
            "taints": [
                { "key": "dedicated", "value": "gpu", "effect": "NoSchedule" }
            ]
        },
        "status": {
            "capacity": { "cpu": "8", "memory": "32Gi" }
        }
    });

    let mut form = extract_edit_form("Node", &node);
    match &mut form {
        EditFormModel::Node(v) => {
            assert_eq!(v.name, "worker-node-01");
            assert_eq!(v.pod_cidr, "10.244.1.0/24");
            assert!(v.unschedulable);
            assert_eq!(v.taints.len(), 1);
            assert_eq!(v.taints[0].key, "dedicated");
            assert_eq!(v.taints[0].value, "gpu");
            assert_eq!(v.taints[0].effect, "NoSchedule");

            // Mutate read-only fields to verify apply_node_form ignores them
            v.name = "hacked-name".to_string();
            v.pod_cidr = "192.168.0.0/16".to_string();

            v.taints.push(NodeTaintEntry {
                key: "maintenance".to_string(),
                value: String::new(),
                effect: "NoExecute".to_string(),
            });
            v.labels.push(KeyValueEntry {
                key: "tier".to_string(),
                value: "gpu".to_string(),
            });
        }
        other => panic!("expected Node, got {other:?}"),
    }

    assert!(validate_edit_form(&form).is_none());
    let updated = apply_edit_form(&node, &form);

    assert_eq!(updated["metadata"]["name"], "worker-node-01");
    assert_eq!(updated["metadata"]["uid"], "node-uid-1");
    assert_eq!(updated["metadata"]["resourceVersion"], "99");
    assert_eq!(updated["metadata"]["labels"]["tier"], "gpu");
    assert_eq!(updated["spec"]["podCIDR"], "10.244.1.0/24");
    assert_eq!(
        updated["spec"]["providerID"],
        "aws:///us-east-1a/i-1234567890abcdef0"
    );
    assert_eq!(updated["spec"]["unschedulable"], true);
    assert_eq!(updated["spec"]["taints"].as_array().map(Vec::len), Some(2));
    assert!(updated["spec"]["taints"][1].get("value").is_none());
    assert_eq!(updated["status"]["capacity"]["cpu"], "8");
}

#[test]
fn test_node_unschedulable_false_omits_or_sets_cleanly_and_empty_taints_removed() {
    let node = json!({
        "apiVersion": "v1",
        "kind": "Node",
        "metadata": { "name": "worker-02" },
        "spec": {
            "podCIDRs": ["10.244.2.0/24"],
            "unschedulable": true,
            "taints": [{ "key": "node.kubernetes.io/unschedulable", "effect": "NoSchedule" }]
        }
    });

    let mut form = extract_edit_form("Node", &node);
    if let EditFormModel::Node(ref mut v) = form {
        assert_eq!(v.pod_cidr, "10.244.2.0/24");
        v.unschedulable = false;
        v.taints.clear();
    }
    assert!(validate_edit_form(&form).is_none());
    let updated = apply_edit_form(&node, &form);
    assert!(updated["spec"].get("unschedulable").is_none());
    assert!(updated["spec"].get("taints").is_none());
}

#[test]
fn test_node_validation_rejects_empty_taint_key_duplicate_taint_and_invalid_effect() {
    let node = json!({
        "apiVersion": "v1",
        "kind": "Node",
        "metadata": { "name": "worker-03" },
        "spec": {
            "taints": [{ "key": "gpu", "value": "true", "effect": "NoSchedule" }]
        }
    });

    // Empty key
    let mut empty_key = extract_edit_form("Node", &node);
    if let EditFormModel::Node(ref mut v) = empty_key {
        v.taints.push(NodeTaintEntry {
            key: "   ".to_string(),
            value: "x".to_string(),
            effect: "NoSchedule".to_string(),
        });
    }
    assert!(validate_edit_form(&empty_key).is_some());

    // Duplicate (key, effect)
    let mut dup = extract_edit_form("Node", &node);
    if let EditFormModel::Node(ref mut v) = dup {
        v.taints.push(NodeTaintEntry {
            key: "gpu".to_string(),
            value: "other".to_string(),
            effect: "NoSchedule".to_string(),
        });
    }
    assert!(validate_edit_form(&dup).is_some());

    // Invalid effect
    let mut bad_effect = extract_edit_form("Node", &node);
    if let EditFormModel::Node(ref mut v) = bad_effect {
        v.taints[0].effect = "EvictNow".to_string();
    }
    assert!(validate_edit_form(&bad_effect).is_some());
}

#[test]
fn test_node_bidirectional_yaml_mode_transition() {
    let node = json!({
        "apiVersion": "v1",
        "kind": "Node",
        "metadata": { "name": "worker-04" },
        "spec": { "unschedulable": false }
    });
    let yaml = format_editable_resource_yaml(&node).expect("node yaml");
    let edited = yaml.replace("unschedulable: false", "unschedulable: true");
    let transition =
        transition_edit_mode(EditMode::Form, "Node", &node, &edited).expect("node form");
    match transition.form_model {
        Some(EditFormModel::Node(v)) => assert!(v.unschedulable),
        other => panic!("expected Node form, got {other:?}"),
    }
}
