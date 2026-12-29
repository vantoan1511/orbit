use std::collections::BTreeMap;

use k8s_openapi::api::core::v1::{LocalObjectReference, ObjectReference, ServiceAccount};
use k8s_openapi::api::rbac::v1::{
    AggregationRule, ClusterRole, ClusterRoleBinding, PolicyRule, Role, RoleBinding, RoleRef,
    Subject,
};
use k8s_openapi::apimachinery::pkg::apis::meta::v1::{LabelSelector, ObjectMeta};

use super::*;

fn meta(name: &str, namespace: Option<&str>, uid: &str) -> ObjectMeta {
    let mut labels = BTreeMap::new();
    labels.insert("app".to_string(), "demo".to_string());
    let mut annotations = BTreeMap::new();
    annotations.insert("note".to_string(), "rbac-test".to_string());
    ObjectMeta {
        name: Some(name.to_string()),
        namespace: namespace.map(ToString::to_string),
        uid: Some(uid.to_string()),
        labels: Some(labels),
        annotations: Some(annotations),
        ..Default::default()
    }
}

#[test]
fn map_service_account_extracts_secrets_pull_secrets_and_automount() {
    let sa = ServiceAccount {
        metadata: meta("cert-manager", Some("cert-mgr"), "uid-sa-1"),
        secrets: Some(vec![
            ObjectReference {
                name: Some("cert-manager-token-abc".to_string()),
                ..Default::default()
            },
            ObjectReference {
                name: None,
                ..Default::default()
            },
        ]),
        image_pull_secrets: Some(vec![LocalObjectReference {
            name: "ghcr-pull".to_string(),
        }]),
        automount_service_account_token: Some(false),
    };

    let info = map_service_account(&sa);
    assert_eq!(info.uid, "uid-sa-1");
    assert_eq!(info.name, "cert-manager");
    assert_eq!(info.namespace, "cert-mgr");
    assert_eq!(info.secrets, vec!["cert-manager-token-abc".to_string()]);
    assert_eq!(info.image_pull_secrets, vec!["ghcr-pull".to_string()]);
    assert_eq!(info.automount_service_account_token, Some(false));
    assert_eq!(info.labels.get("app").map(String::as_str), Some("demo"));
    assert_eq!(
        info.annotations.get("note").map(String::as_str),
        Some("rbac-test")
    );
}

#[test]
fn map_role_and_cluster_role_format_rules_and_aggregation() {
    let role = Role {
        metadata: meta("pod-reader", Some("default"), "uid-role-1"),
        rules: Some(vec![
            PolicyRule {
                api_groups: Some(vec!["".to_string()]),
                resources: Some(vec!["pods".to_string(), "pods/log".to_string()]),
                resource_names: Some(vec!["web-0".to_string()]),
                non_resource_urls: None,
                verbs: vec!["get".to_string(), "list".to_string(), "watch".to_string()],
            },
            PolicyRule {
                api_groups: Some(vec!["apps".to_string()]),
                resources: Some(vec!["deployments".to_string()]),
                resource_names: None,
                non_resource_urls: None,
                verbs: vec!["get".to_string()],
            },
        ]),
    };

    let role_info = map_role(&role);
    assert_eq!(role_info.name, "pod-reader");
    assert_eq!(role_info.namespace, "default");
    assert_eq!(role_info.rules.len(), 2);
    assert_eq!(role_info.rules[0].resource_names, vec!["web-0".to_string()]);
    assert!(role_info.rules_summary.contains("core"));
    assert!(role_info.rules_summary.contains("pods"));
    assert!(role_info.rules_summary.contains("+1 more"));

    let cluster_role = ClusterRole {
        metadata: meta("cluster-admin", None, "uid-cr-1"),
        rules: Some(vec![PolicyRule {
            api_groups: Some(vec!["*".to_string()]),
            resources: Some(vec!["*".to_string()]),
            resource_names: None,
            non_resource_urls: Some(vec!["/healthz".to_string()]),
            verbs: vec!["*".to_string()],
        }]),
        aggregation_rule: Some(AggregationRule {
            cluster_role_selectors: Some(vec![LabelSelector::default(), LabelSelector::default()]),
        }),
    };

    let cr_info = map_cluster_role(&cluster_role);
    assert_eq!(cr_info.name, "cluster-admin");
    assert_eq!(cr_info.aggregation_selector_count, 2);
    assert_eq!(cr_info.rules[0].non_resource_urls, vec!["/healthz"]);
    assert!(cr_info.rules_summary.contains("*:* (*)"));

    let empty_role = Role {
        metadata: meta("empty-role", Some("default"), "uid-role-empty"),
        rules: None,
    };
    assert_eq!(map_role(&empty_role).rules_summary, "No rules");
}

#[test]
fn map_role_binding_and_cluster_role_binding_extract_ref_and_subjects() {
    let rb = RoleBinding {
        metadata: meta("read-pods", Some("default"), "uid-rb-1"),
        role_ref: RoleRef {
            api_group: "rbac.authorization.k8s.io".to_string(),
            kind: "Role".to_string(),
            name: "pod-reader".to_string(),
        },
        subjects: Some(vec![
            Subject {
                kind: "ServiceAccount".to_string(),
                name: "cert-manager".to_string(),
                namespace: Some("cert-mgr".to_string()),
                api_group: None,
            },
            Subject {
                kind: "User".to_string(),
                name: "alice".to_string(),
                namespace: None,
                api_group: Some("rbac.authorization.k8s.io".to_string()),
            },
        ]),
    };

    let rb_info = map_role_binding(&rb);
    assert_eq!(rb_info.role_ref.kind, "Role");
    assert_eq!(rb_info.role_ref.name, "pod-reader");
    assert_eq!(rb_info.subjects.len(), 2);
    assert_eq!(rb_info.subjects_summary, "2 (SA, User)");

    let crb = ClusterRoleBinding {
        metadata: meta("admin-binding", None, "uid-crb-1"),
        role_ref: RoleRef {
            api_group: "rbac.authorization.k8s.io".to_string(),
            kind: "ClusterRole".to_string(),
            name: "cluster-admin".to_string(),
        },
        subjects: None,
    };
    let crb_info = map_cluster_role_binding(&crb);
    assert_eq!(crb_info.role_ref.kind, "ClusterRole");
    assert_eq!(crb_info.subjects_summary, "0");
}

#[test]
fn combine_rbac_batch_results_handles_all_ok_partial_403_and_all_err() {
    let sa = ServiceAccount {
        metadata: meta("default", Some("default"), "uid-1"),
        ..Default::default()
    };

    let partial = combine_rbac_batch_results::<&str>(
        Ok(vec![sa.clone()]),
        Err("403 Forbidden: roles"),
        Ok(vec![]),
        Some(Err("403 Forbidden: clusterroles")),
        Some(Ok(vec![])),
    )
    .expect("partial success should return snapshot");
    assert_eq!(partial.service_accounts.len(), 1);
    assert_eq!(partial.warnings.len(), 2);
    assert!(partial.warnings[0].contains("Roles"));
    assert!(partial.warnings[1].contains("ClusterRoles"));

    let all_failed = combine_rbac_batch_results::<&str>(
        Err("sa err"),
        Err("role err"),
        Err("rb err"),
        Some(Err("cr err")),
        Some(Err("crb err")),
    );
    assert_eq!(all_failed, Err("sa err"));
}
