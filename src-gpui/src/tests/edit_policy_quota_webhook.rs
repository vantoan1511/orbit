use orbit_core::kubernetes::edit_forms::{EditFormModel, EditMode, validate_edit_form};
use orbit_core::kubernetes::raw::format_raw_resource_yaml;
use serde_json::json;

use crate::navigation::EditTabTarget;
use crate::views::edit::{
    EditFormSubTab, EditSessionState, apply_input_value_to_form, collect_form_input_specs,
};

fn target(kind: &str, ns: Option<&str>, name: &str) -> EditTabTarget {
    EditTabTarget {
        kind: kind.to_string(),
        namespace: ns.map(ToOwned::to_owned),
        name: name.to_string(),
    }
}

#[test]
fn test_network_policy_edit_session_uses_structured_form_and_validates() {
    let raw = json!({
        "apiVersion": "networking.k8s.io/v1",
        "kind": "NetworkPolicy",
        "metadata": {
            "name": "api-netpol",
            "namespace": "prod",
            "uid": "np-uid",
            "labels": { "app": "api" }
        },
        "spec": {
            "podSelector": {
                "matchLabels": { "app": "api" },
                "matchExpressions": [{ "key": "tier", "operator": "In", "values": ["backend"] }]
            },
            "policyTypes": ["Ingress", "Egress"],
            "ingress": [{
                "from": [{
                    "ipBlock": { "cidr": "10.0.0.0/8", "except": ["10.0.1.0/24"] }
                }],
                "ports": [{ "protocol": "TCP", "port": 8080, "endPort": 8090 }]
            }]
        }
    });

    let mut session = EditSessionState::new(target("NetworkPolicy", Some("prod"), "api-netpol"), 1);
    assert_eq!(session.active_sub_tab, EditFormSubTab::General);

    let yaml = format_raw_resource_yaml(&raw).expect("np yaml");
    assert!(session.apply_loaded(1, raw, yaml));
    assert!(matches!(
        session.form_model,
        Some(EditFormModel::NetworkPolicy(_))
    ));
    assert!(session.form_validation_error.is_none());

    let form = session.form_model.as_mut().expect("np form");
    let specs = collect_form_input_specs(form);
    assert!(
        specs
            .iter()
            .any(|(id, val, _)| id == "nprule:in:0:peer:0:cidr" && val == "10.0.0.0/8")
    );
    assert!(
        specs
            .iter()
            .any(|(id, val, _)| id == "list:np-in-0-p-0-except:0" && val == "10.0.1.0/24")
    );
    assert!(
        specs
            .iter()
            .any(|(id, val, _)| id == "nprule:in:0:port:0:port" && val == "8080")
    );

    // Invalid CIDR triggers form_validation_error without discarding unsaved edits
    apply_input_value_to_form(form, "nprule:in:0:peer:0:cidr", "not-a-cidr".to_string());
    session.form_validation_error = session.form_model.as_ref().and_then(validate_edit_form);
    assert!(session.form_validation_error.is_some());
    assert!(session.begin_save(2).is_err());

    // Valid edit clears error and syncs bidirectionally on Form -> YAML -> Form
    let form = session.form_model.as_mut().expect("np form");
    apply_input_value_to_form(form, "nprule:in:0:peer:0:cidr", "172.16.0.0/12".to_string());
    apply_input_value_to_form(form, "nprule:in:0:port:0:end_port", "8099".to_string());
    apply_input_value_to_form(
        form,
        "list:np-in-0-p-0-except:0",
        "172.16.1.0/24".to_string(),
    );
    session.form_validation_error = session.form_model.as_ref().and_then(validate_edit_form);
    assert!(session.form_validation_error.is_none());

    // Apply form into raw_data/yaml and switch to YAML then back to Form
    let saved_payload = session.begin_save(3).expect("valid payload");
    assert_eq!(
        saved_payload["spec"]["ingress"][0]["from"][0]["ipBlock"]["cidr"],
        "172.16.0.0/12"
    );
    assert_eq!(
        saved_payload["spec"]["ingress"][0]["ports"][0]["endPort"],
        8099
    );
    assert_eq!(
        saved_payload["spec"]["podSelector"]["matchExpressions"][0]["key"],
        "tier"
    );

    // Reset status to Ready to test mode switch
    session.status = crate::views::edit::EditTabStatus::Ready;
    assert!(session.switch_mode(EditMode::Yaml).is_ok());
    assert!(session.yaml_content.contains("172.16.0.0/12"));
    assert!(session.switch_mode(EditMode::Form).is_ok());
    match session.form_model.as_ref() {
        Some(EditFormModel::NetworkPolicy(v)) => {
            assert_eq!(v.ingress_rules[0].peers[0].ip_block_cidr, "172.16.0.0/12");
            assert_eq!(v.ingress_rules[0].ports[0].end_port, "8099");
        }
        other => panic!("expected NetworkPolicy form, got {other:?}"),
    }
}

#[test]
fn test_resource_quota_edit_session_round_trip_and_validation() {
    let raw = json!({
        "apiVersion": "v1",
        "kind": "ResourceQuota",
        "metadata": { "name": "team-quota", "namespace": "prod", "uid": "rq-uid" },
        "spec": {
            "hard": { "requests.cpu": "4", "pods": "20" },
            "scopes": ["NotTerminating"],
            "scopeSelector": {
                "matchExpressions": [{ "operator": "In", "scopeName": "PriorityClass", "values": ["high"] }]
            }
        }
    });

    let mut session = EditSessionState::new(target("ResourceQuota", Some("prod"), "team-quota"), 1);
    assert_eq!(session.active_sub_tab, EditFormSubTab::General);

    let yaml = format_raw_resource_yaml(&raw).expect("rq yaml");
    assert!(session.apply_loaded(1, raw, yaml));
    assert!(matches!(
        session.form_model,
        Some(EditFormModel::ResourceQuota(_))
    ));

    let form = session.form_model.as_mut().expect("rq form");
    let specs = collect_form_input_specs(form);
    assert!(
        specs
            .iter()
            .any(|(id, val, _)| id == "kv:hard:0:key" && !val.is_empty())
    );

    // Invalid quantity triggers inline validation error
    apply_input_value_to_form(form, "kv:hard:0:value", "invalid-qty".to_string());
    session.form_validation_error = session.form_model.as_ref().and_then(validate_edit_form);
    assert!(session.form_validation_error.is_some());
    assert!(session.begin_save(2).is_err());

    // Valid quantity clears error and preserves scopeSelector
    let form = session.form_model.as_mut().expect("rq form");
    apply_input_value_to_form(form, "kv:hard:0:value", "12".to_string());
    session.form_validation_error = session.form_model.as_ref().and_then(validate_edit_form);
    assert!(session.form_validation_error.is_none());

    let saved = session.begin_save(3).expect("valid rq payload");
    assert_eq!(
        saved["spec"]["scopeSelector"]["matchExpressions"][0]["scopeName"],
        "PriorityClass"
    );
    session.status = crate::views::edit::EditTabStatus::Ready;
    assert!(session.switch_mode(EditMode::Yaml).is_ok());
    assert!(session.switch_mode(EditMode::Form).is_ok());
    assert!(matches!(
        session.form_model,
        Some(EditFormModel::ResourceQuota(_))
    ));
}

#[test]
fn test_limit_range_edit_session_round_trip_and_validation() {
    let raw = json!({
        "apiVersion": "v1",
        "kind": "LimitRange",
        "metadata": { "name": "default-lr", "namespace": "dev" },
        "spec": {
            "limits": [{
                "type": "Container",
                "default": { "cpu": "500m" },
                "max": { "memory": "2Gi" }
            }]
        }
    });

    let mut session = EditSessionState::new(target("LimitRange", Some("dev"), "default-lr"), 1);
    assert_eq!(session.active_sub_tab, EditFormSubTab::Limits);

    let yaml = format_raw_resource_yaml(&raw).expect("lr yaml");
    assert!(session.apply_loaded(1, raw, yaml));
    assert!(matches!(
        session.form_model,
        Some(EditFormModel::LimitRange(_))
    ));

    let form = session.form_model.as_mut().expect("lr form");
    let specs = collect_form_input_specs(form);
    assert!(
        specs
            .iter()
            .any(|(id, val, _)| id == "kv:lr-0-default:0:value" && val == "500m")
    );
    assert!(
        specs
            .iter()
            .any(|(id, val, _)| id == "kv:lr-0-max:0:value" && val == "2Gi")
    );

    // Invalid quantity rejected
    apply_input_value_to_form(form, "kv:lr-0-default:0:value", "-500m".to_string());
    session.form_validation_error = session.form_model.as_ref().and_then(validate_edit_form);
    assert!(session.form_validation_error.is_some());

    // Valid edit succeeds
    let form = session.form_model.as_mut().expect("lr form");
    apply_input_value_to_form(form, "kv:lr-0-default:0:value", "1".to_string());
    session.form_validation_error = session.form_model.as_ref().and_then(validate_edit_form);
    assert!(session.form_validation_error.is_none());

    let saved = session.begin_save(2).expect("valid lr payload");
    assert_eq!(saved["spec"]["limits"][0]["default"]["cpu"], "1");
}

#[test]
fn test_admission_webhook_edit_session_both_kinds_and_validation() {
    for kind in [
        "MutatingWebhookConfiguration",
        "ValidatingWebhookConfiguration",
    ] {
        let raw = json!({
            "apiVersion": "admissionregistration.k8s.io/v1",
            "kind": kind,
            "metadata": { "name": "policy-wh", "uid": "wh-uid" },
            "webhooks": [{
                "name": "check.example.com",
                "failurePolicy": "Fail",
                "sideEffects": "None",
                "timeoutSeconds": 10,
                "reinvocationPolicy": "IfNeeded",
                "admissionReviewVersions": ["v1"],
                "clientConfig": {
                    "caBundle": "QUJD",
                    "service": {
                        "namespace": "kube-system",
                        "name": "wh-svc",
                        "path": "/check",
                        "port": 443
                    }
                },
                "rules": [{
                    "apiGroups": ["apps"],
                    "apiVersions": ["v1"],
                    "operations": ["CREATE"],
                    "resources": ["deployments"],
                    "scope": "Namespaced"
                }]
            }]
        });

        let mut session = EditSessionState::new(target(kind, None, "policy-wh"), 1);
        assert_eq!(session.active_sub_tab, EditFormSubTab::Webhooks);

        let yaml = format_raw_resource_yaml(&raw).expect("wh yaml");
        assert!(session.apply_loaded(1, raw, yaml));
        assert!(matches!(
            session.form_model,
            Some(EditFormModel::AdmissionWebhook(_))
        ));

        let form = session.form_model.as_mut().expect("wh form");
        let specs = collect_form_input_specs(form);
        assert!(
            specs
                .iter()
                .any(|(id, val, _)| id == "wh:0:timeout_seconds" && val == "10")
        );
        assert!(
            specs
                .iter()
                .any(|(id, val, _)| id == "whrule:0:0:resources" && val == "deployments")
        );

        // Out-of-range timeoutSeconds triggers inline validation error
        apply_input_value_to_form(form, "wh:0:timeout_seconds", "45".to_string());
        session.form_validation_error = session.form_model.as_ref().and_then(validate_edit_form);
        assert!(session.form_validation_error.is_some());
        assert!(session.begin_save(2).is_err());

        // Empty name triggers validation error
        let form = session.form_model.as_mut().expect("wh form");
        apply_input_value_to_form(form, "wh:0:timeout_seconds", "15".to_string());
        apply_input_value_to_form(form, "wh:0:name", "  ".to_string());
        session.form_validation_error = session.form_model.as_ref().and_then(validate_edit_form);
        assert!(session.form_validation_error.is_some());

        // Valid values pass and preserve caBundle + reinvocationPolicy
        let form = session.form_model.as_mut().expect("wh form");
        apply_input_value_to_form(form, "wh:0:name", "check-v2.example.com".to_string());
        apply_input_value_to_form(form, "wh:0:svc_port", "8443".to_string());
        apply_input_value_to_form(form, "whrule:0:0:operations", "CREATE, UPDATE".to_string());
        session.form_validation_error = session.form_model.as_ref().and_then(validate_edit_form);
        assert!(session.form_validation_error.is_none());

        let saved = session.begin_save(3).expect("valid wh payload");
        assert_eq!(saved["webhooks"][0]["name"], "check-v2.example.com");
        assert_eq!(saved["webhooks"][0]["timeoutSeconds"], 15);
        assert_eq!(
            saved["webhooks"][0]["clientConfig"]["service"]["port"],
            8443
        );
        assert_eq!(saved["webhooks"][0]["clientConfig"]["caBundle"], "QUJD");
        assert_eq!(saved["webhooks"][0]["reinvocationPolicy"], "IfNeeded");

        session.status = crate::views::edit::EditTabStatus::Ready;
        assert!(session.switch_mode(EditMode::Yaml).is_ok());
        assert!(session.yaml_content.contains("check-v2.example.com"));
        assert!(session.switch_mode(EditMode::Form).is_ok());
    }
}
