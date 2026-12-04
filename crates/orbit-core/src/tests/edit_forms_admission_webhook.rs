use serde_json::json;

use crate::kubernetes::edit_forms::{
    EditFormModel, EditMode, KeyValueEntry, WebhookClientConfigMode, apply_edit_form,
    extract_edit_form, format_editable_resource_yaml, transition_edit_mode, validate_edit_form,
};

#[test]
fn test_extract_and_apply_mutating_and_validating_webhooks_round_trip() {
    let mutating = json!({
        "apiVersion": "admissionregistration.k8s.io/v1",
        "kind": "MutatingWebhookConfiguration",
        "metadata": {
            "name": "sidecar-injector",
            "uid": "mw-uid-1",
            "resourceVersion": "88",
            "labels": { "app": "injector" }
        },
        "webhooks": [
            {
                "name": "inject.example.com",
                "failurePolicy": "Fail",
                "sideEffects": "None",
                "timeoutSeconds": 10,
                "matchPolicy": "Equivalent",
                "reinvocationPolicy": "IfNeeded",
                "admissionReviewVersions": ["v1", "v1beta1"],
                "matchConditions": [
                    { "name": "exclude-leases", "expression": "!(request.resource.group == 'coordination.k8s.io')" }
                ],
                "clientConfig": {
                    "caBundle": "LS0tLS1CRUdJTiBDRVJUSUZJQ0FURS0tLS0t",
                    "service": {
                        "namespace": "istio-system",
                        "name": "istiod",
                        "path": "/inject",
                        "port": 443
                    }
                },
                "namespaceSelector": {
                    "matchLabels": { "istio-injection": "enabled" },
                    "matchExpressions": [
                        { "key": "env", "operator": "In", "values": ["prod"] }
                    ]
                },
                "objectSelector": {
                    "matchLabels": { "inject": "true" }
                },
                "rules": [
                    {
                        "apiGroups": [""],
                        "apiVersions": ["v1"],
                        "operations": ["CREATE"],
                        "resources": ["pods"],
                        "scope": "Namespaced"
                    }
                ]
            }
        ]
    });

    let mut form = extract_edit_form("MutatingWebhookConfiguration", &mutating);
    match &mut form {
        EditFormModel::AdmissionWebhook(v) => {
            assert_eq!(v.kind, "MutatingWebhookConfiguration");
            assert_eq!(v.webhooks.len(), 1);
            let wh = &mut v.webhooks[0];
            assert_eq!(wh.name, "inject.example.com");
            assert_eq!(wh.failure_policy, "Fail");
            assert_eq!(wh.side_effects, "None");
            assert_eq!(wh.timeout_seconds, "10");
            assert_eq!(wh.match_policy, "Equivalent");
            assert_eq!(wh.admission_review_versions, "v1, v1beta1");
            assert_eq!(wh.client_mode, WebhookClientConfigMode::Service);
            assert_eq!(wh.service_namespace, "istio-system");
            assert_eq!(wh.service_name, "istiod");
            assert_eq!(wh.service_path, "/inject");
            assert_eq!(wh.service_port, "443");
            assert_eq!(wh.namespace_selector[0].key, "istio-injection");
            assert_eq!(wh.object_selector[0].key, "inject");
            assert_eq!(wh.rules.len(), 1);
            assert_eq!(wh.rules[0].resources, "pods");
            assert_eq!(wh.rules[0].scope, "Namespaced");

            // Mutate edited fields
            wh.failure_policy = "Ignore".to_string();
            wh.timeout_seconds = "15".to_string();
            wh.service_port = "8443".to_string();
            wh.rules[0].operations = "CREATE, UPDATE".to_string();
            v.labels.push(KeyValueEntry {
                key: "managed".to_string(),
                value: "orbit".to_string(),
            });
        }
        other => panic!("expected AdmissionWebhook, got {other:?}"),
    }

    assert!(validate_edit_form(&form).is_none());
    let updated = apply_edit_form(&mutating, &form);

    // Server metadata & untouched webhook fields preserved
    assert_eq!(updated["metadata"]["uid"], "mw-uid-1");
    assert_eq!(updated["metadata"]["resourceVersion"], "88");
    assert_eq!(updated["metadata"]["labels"]["managed"], "orbit");
    assert_eq!(updated["webhooks"][0]["reinvocationPolicy"], "IfNeeded");
    assert_eq!(
        updated["webhooks"][0]["matchConditions"][0]["name"],
        "exclude-leases"
    );
    assert_eq!(
        updated["webhooks"][0]["clientConfig"]["caBundle"],
        "LS0tLS1CRUdJTiBDRVJUSUZJQ0FURS0tLS0t"
    );
    assert_eq!(
        updated["webhooks"][0]["namespaceSelector"]["matchExpressions"][0]["key"],
        "env"
    );

    // Edited fields applied
    assert_eq!(updated["webhooks"][0]["failurePolicy"], "Ignore");
    assert_eq!(updated["webhooks"][0]["timeoutSeconds"], 15);
    assert_eq!(
        updated["webhooks"][0]["clientConfig"]["service"]["port"],
        8443
    );
    assert_eq!(
        updated["webhooks"][0]["rules"][0]["operations"],
        json!(["CREATE", "UPDATE"])
    );
    assert_eq!(updated["webhooks"][0]["rules"][0]["apiGroups"], json!([""]));

    // ValidatingWebhookConfiguration with URL clientConfig
    let validating = json!({
        "apiVersion": "admissionregistration.k8s.io/v1",
        "kind": "ValidatingWebhookConfiguration",
        "metadata": { "name": "policy-validator" },
        "webhooks": [
            {
                "name": "validate.example.com",
                "failurePolicy": "Fail",
                "sideEffects": "NoneOnDryRun",
                "timeoutSeconds": 5,
                "admissionReviewVersions": ["v1"],
                "clientConfig": {
                    "caBundle": "QUJD",
                    "url": "https://validator.example.com/validate"
                },
                "rules": [
                    {
                        "apiGroups": ["apps"],
                        "apiVersions": ["v1"],
                        "operations": ["CREATE", "UPDATE"],
                        "resources": ["deployments"],
                        "scope": "*"
                    }
                ]
            }
        ]
    });

    let mut val_form = extract_edit_form("ValidatingWebhookConfiguration", &validating);
    match &mut val_form {
        EditFormModel::AdmissionWebhook(v) => {
            assert_eq!(v.kind, "ValidatingWebhookConfiguration");
            assert_eq!(v.webhooks[0].client_mode, WebhookClientConfigMode::Url);
            assert_eq!(v.webhooks[0].url, "https://validator.example.com/validate");
            v.webhooks[0].url = "https://validator.example.com/v2/validate".to_string();
        }
        other => panic!("expected AdmissionWebhook, got {other:?}"),
    }

    assert!(validate_edit_form(&val_form).is_none());
    let val_updated = apply_edit_form(&validating, &val_form);
    assert_eq!(
        val_updated["webhooks"][0]["clientConfig"]["url"],
        "https://validator.example.com/v2/validate"
    );
    assert_eq!(
        val_updated["webhooks"][0]["clientConfig"]["caBundle"],
        "QUJD"
    );
    assert!(
        val_updated["webhooks"][0]["clientConfig"]
            .get("service")
            .is_none()
    );

    // Bidirectional YAML transition
    let yaml = format_editable_resource_yaml(&val_updated).expect("webhook yaml");
    let edited_yaml = yaml.replace("timeoutSeconds: 5", "timeoutSeconds: 12");
    let transition = transition_edit_mode(
        EditMode::Form,
        "ValidatingWebhookConfiguration",
        &val_updated,
        &edited_yaml,
    )
    .expect("ok");
    match transition.form_model {
        Some(EditFormModel::AdmissionWebhook(v)) => {
            assert_eq!(v.webhooks[0].timeout_seconds, "12");
        }
        other => panic!("expected AdmissionWebhook form, got {other:?}"),
    }
}

#[test]
fn test_admission_webhook_validation() {
    let base = json!({
        "apiVersion": "admissionregistration.k8s.io/v1",
        "kind": "ValidatingWebhookConfiguration",
        "metadata": { "name": "test-wh" },
        "webhooks": [{
            "name": "check.example.com",
            "failurePolicy": "Fail",
            "sideEffects": "None",
            "timeoutSeconds": 10,
            "admissionReviewVersions": ["v1"],
            "clientConfig": {
                "service": {
                    "namespace": "default",
                    "name": "webhook-svc",
                    "path": "/validate",
                    "port": 443
                }
            }
        }]
    });

    // Missing webhook name
    let mut missing_name = extract_edit_form("ValidatingWebhookConfiguration", &base);
    if let EditFormModel::AdmissionWebhook(ref mut v) = missing_name {
        v.webhooks[0].name = "  ".to_string();
    }
    assert!(validate_edit_form(&missing_name).is_some());

    // timeoutSeconds out of range (0, 31, abc)
    for bad_timeout in ["0", "31", "abc"] {
        let mut form = extract_edit_form("ValidatingWebhookConfiguration", &base);
        if let EditFormModel::AdmissionWebhook(ref mut v) = form {
            v.webhooks[0].timeout_seconds = bad_timeout.to_string();
        }
        assert!(
            validate_edit_form(&form).is_some(),
            "expected timeout '{bad_timeout}' to fail validation"
        );
    }

    // Missing service.namespace
    let mut missing_ns = extract_edit_form("ValidatingWebhookConfiguration", &base);
    if let EditFormModel::AdmissionWebhook(ref mut v) = missing_ns {
        v.webhooks[0].service_namespace = String::new();
    }
    assert!(validate_edit_form(&missing_ns).is_some());

    // Missing service.name
    let mut missing_svc = extract_edit_form("ValidatingWebhookConfiguration", &base);
    if let EditFormModel::AdmissionWebhook(ref mut v) = missing_svc {
        v.webhooks[0].service_name = String::new();
    }
    assert!(validate_edit_form(&missing_svc).is_some());

    // Invalid service.path (not starting with '/')
    let mut bad_path = extract_edit_form("ValidatingWebhookConfiguration", &base);
    if let EditFormModel::AdmissionWebhook(ref mut v) = bad_path {
        v.webhooks[0].service_path = "validate".to_string();
    }
    assert!(validate_edit_form(&bad_path).is_some());

    // Invalid service.port
    let mut bad_port = extract_edit_form("ValidatingWebhookConfiguration", &base);
    if let EditFormModel::AdmissionWebhook(ref mut v) = bad_port {
        v.webhooks[0].service_port = "70000".to_string();
    }
    assert!(validate_edit_form(&bad_port).is_some());

    // URL mode: empty or invalid scheme
    for bad_url in ["", "ftp://example.com", "https://"] {
        let mut form = extract_edit_form("ValidatingWebhookConfiguration", &base);
        if let EditFormModel::AdmissionWebhook(ref mut v) = form {
            v.webhooks[0].client_mode = WebhookClientConfigMode::Url;
            v.webhooks[0].url = bad_url.to_string();
        }
        assert!(
            validate_edit_form(&form).is_some(),
            "expected URL '{bad_url}' to fail validation"
        );
    }
}
