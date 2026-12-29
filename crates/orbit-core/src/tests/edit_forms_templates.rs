use super::*;
use crate::kubernetes::edit_forms::{
    EditFormModel, apply_edit_form, extract_edit_form, format_editable_resource_yaml,
    validate_edit_form,
};
use crate::kubernetes::models::ResourceApiScope;
use crate::kubernetes::raw::resolve_resource_scope;

const CREATABLE_KINDS: &[&str] = &[
    "Pod",
    "Deployment",
    "StatefulSet",
    "DaemonSet",
    "ReplicaSet",
    "Job",
    "CronJob",
    "Service",
    "Ingress",
    "NetworkPolicy",
    "HorizontalPodAutoscaler",
    "ConfigMap",
    "Secret",
    "PersistentVolumeClaim",
    "ResourceQuota",
    "LimitRange",
    "PersistentVolume",
    "StorageClass",
    "Namespace",
    "MutatingWebhookConfiguration",
    "ValidatingWebhookConfiguration",
];

#[test]
fn test_default_resource_manifest_covers_all_21_creatable_kinds_and_round_trips_edit_form() {
    assert_eq!(CREATABLE_KINDS.len(), 21);

    for kind in CREATABLE_KINDS {
        let manifest = default_resource_manifest(kind, Some("staging"))
            .unwrap_or_else(|| panic!("expected default manifest for {kind}"));

        assert_eq!(
            manifest.get("kind").and_then(Value::as_str),
            Some(*kind),
            "kind mismatch for {kind}"
        );
        assert!(
            manifest
                .get("apiVersion")
                .and_then(Value::as_str)
                .is_some_and(|v| !v.is_empty()),
            "apiVersion missing for {kind}"
        );

        let scope = resolve_resource_scope(kind).expect("known scope");
        let meta_ns = manifest
            .get("metadata")
            .and_then(|m| m.get("namespace"))
            .and_then(Value::as_str);
        match scope {
            ResourceApiScope::Namespaced => {
                assert_eq!(meta_ns, Some("staging"), "namespace mismatch for {kind}");
            }
            ResourceApiScope::ClusterScoped => {
                assert_eq!(
                    meta_ns, None,
                    "cluster-scoped kind {kind} should not set metadata.namespace"
                );
            }
        }

        let form = extract_edit_form(kind, &manifest);
        assert!(
            !matches!(form, EditFormModel::MetadataFallback(_)),
            "expected dedicated EditFormModel for {kind}, got MetadataFallback"
        );
        assert_eq!(
            validate_edit_form(&form),
            None,
            "starter manifest for {kind} should pass validate_edit_form"
        );

        let applied = apply_edit_form(&manifest, &form);
        let yaml = format_editable_resource_yaml(&applied)
            .unwrap_or_else(|e| panic!("YAML formatting failed for {kind}: {e}"));
        assert!(yaml.contains(&format!("kind: {kind}")));
    }
}

#[test]
fn test_default_resource_manifest_defaults_namespace_and_rejects_non_creatable() {
    let pod_none = default_resource_manifest("Pod", None).expect("Pod manifest");
    assert_eq!(pod_none["metadata"]["namespace"], "default");

    let pod_blank = default_resource_manifest("Pod", Some("   ")).expect("Pod manifest");
    assert_eq!(pod_blank["metadata"]["namespace"], "default");

    assert!(default_resource_manifest("Node", None).is_none());
    assert!(default_resource_manifest("Policy", Some("default")).is_none());
    assert!(default_resource_manifest("UnknownKind", Some("default")).is_none());
}

#[test]
fn test_default_resource_manifest_supports_rbac_kinds() {
    use crate::kubernetes::delete::{resolve_delete_scope, validate_delete_input};

    let rbac_cases = [
        ("ServiceAccount", "v1", ResourceApiScope::Namespaced),
        ("Role", "rbac.authorization.k8s.io/v1", ResourceApiScope::Namespaced),
        ("RoleBinding", "rbac.authorization.k8s.io/v1", ResourceApiScope::Namespaced),
        ("ClusterRole", "rbac.authorization.k8s.io/v1", ResourceApiScope::ClusterScoped),
        ("ClusterRoleBinding", "rbac.authorization.k8s.io/v1", ResourceApiScope::ClusterScoped),
    ];

    for (kind, expected_api, expected_scope) in rbac_cases {
        assert_eq!(resolve_resource_scope(kind), Some(expected_scope));
        assert_eq!(resolve_delete_scope(kind), Some(expected_scope));

        match expected_scope {
            ResourceApiScope::Namespaced => {
                assert!(validate_delete_input(None, kind, "demo").is_err());
                assert_eq!(
                    validate_delete_input(Some("staging"), kind, "demo"),
                    Ok(ResourceApiScope::Namespaced)
                );
            }
            ResourceApiScope::ClusterScoped => {
                assert_eq!(
                    validate_delete_input(None, kind, "demo"),
                    Ok(ResourceApiScope::ClusterScoped)
                );
            }
        }

        let manifest = default_resource_manifest(kind, Some("staging"))
            .unwrap_or_else(|| panic!("expected default manifest for {kind}"));
        assert_eq!(manifest["apiVersion"], expected_api);
        assert_eq!(manifest["kind"], kind);

        match expected_scope {
            ResourceApiScope::Namespaced => {
                assert_eq!(manifest["metadata"]["namespace"], "staging");
            }
            ResourceApiScope::ClusterScoped => {
                assert!(manifest["metadata"].get("namespace").is_none());
            }
        }

        if kind == "RoleBinding" {
            assert_eq!(manifest["roleRef"]["name"], "pod-reader");
        } else if kind == "ClusterRoleBinding" {
            assert_eq!(manifest["roleRef"]["name"], "view");
        }
    }
}
