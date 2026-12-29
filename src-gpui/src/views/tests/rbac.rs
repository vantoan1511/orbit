use std::collections::BTreeMap;

use orbit_core::kubernetes::models::{
    ClusterRoleBindingInfo, ClusterRoleInfo, RbacRoleRef, RbacSubject, RoleBindingInfo, RoleInfo,
    ServiceAccountInfo,
};

use super::*;
use crate::components::ResourceDrawerTarget;
use crate::state::{NamespaceFilterState, ServiceAccountsLoadStatus, ServiceAccountsState};

fn sample_sa(name: &str, ns: &str) -> ServiceAccountInfo {
    ServiceAccountInfo {
        uid: format!("uid-{name}"),
        name: name.to_string(),
        namespace: ns.to_string(),
        secrets: vec!["tok-1".to_string()],
        image_pull_secrets: vec!["regcred".to_string()],
        automount_service_account_token: Some(true),
        age: "2d".to_string(),
        labels: BTreeMap::new(),
        annotations: BTreeMap::new(),
    }
}

#[test]
fn rbac_verb_risk_classification_marks_destructive_and_write_verbs() {
    assert_eq!(classify_rbac_verb("*"), RbacVerbRisk::Danger);
    assert_eq!(classify_rbac_verb("delete"), RbacVerbRisk::Danger);
    assert_eq!(classify_rbac_verb("impersonate"), RbacVerbRisk::Danger);
    assert_eq!(classify_rbac_verb("create"), RbacVerbRisk::Warning);
    assert_eq!(classify_rbac_verb("patch"), RbacVerbRisk::Warning);
    assert_eq!(classify_rbac_verb("get"), RbacVerbRisk::ReadOnly);
    assert_eq!(classify_rbac_verb("list"), RbacVerbRisk::ReadOnly);
}

#[test]
fn resolve_role_ref_and_subject_drawer_targets_handle_scopes_and_unknowns() {
    let role_ref = RbacRoleRef {
        api_group: "rbac.authorization.k8s.io".to_string(),
        kind: "Role".to_string(),
        name: "pod-reader".to_string(),
    };
    assert_eq!(
        resolve_role_ref_drawer_target(&role_ref, Some("default")),
        Some(ResourceDrawerTarget::Role {
            name: "pod-reader".to_string(),
            namespace: "default".to_string(),
        })
    );
    assert_eq!(resolve_role_ref_drawer_target(&role_ref, None), None);

    let cr_ref = RbacRoleRef {
        api_group: "rbac.authorization.k8s.io".to_string(),
        kind: "ClusterRole".to_string(),
        name: "cluster-admin".to_string(),
    };
    assert_eq!(
        resolve_role_ref_drawer_target(&cr_ref, Some("default")),
        Some(ResourceDrawerTarget::ClusterRole {
            name: "cluster-admin".to_string(),
        })
    );
    assert_eq!(
        resolve_role_ref_drawer_target(&cr_ref, None),
        Some(ResourceDrawerTarget::ClusterRole {
            name: "cluster-admin".to_string(),
        })
    );

    let sa_with_ns = RbacSubject {
        kind: "ServiceAccount".to_string(),
        name: "cert-manager".to_string(),
        namespace: Some("cert-mgr".to_string()),
        api_group: None,
    };
    assert_eq!(
        resolve_subject_drawer_target(&sa_with_ns, None),
        Some(ResourceDrawerTarget::ServiceAccount {
            name: "cert-manager".to_string(),
            namespace: "cert-mgr".to_string(),
        })
    );

    let sa_inherited = RbacSubject {
        kind: "ServiceAccount".to_string(),
        name: "default".to_string(),
        namespace: None,
        api_group: None,
    };
    assert_eq!(
        resolve_subject_drawer_target(&sa_inherited, Some("prod")),
        Some(ResourceDrawerTarget::ServiceAccount {
            name: "default".to_string(),
            namespace: "prod".to_string(),
        })
    );
    assert_eq!(resolve_subject_drawer_target(&sa_inherited, None), None);

    let user_subject = RbacSubject {
        kind: "User".to_string(),
        name: "alice".to_string(),
        namespace: None,
        api_group: None,
    };
    assert_eq!(resolve_subject_drawer_target(&user_subject, Some("prod")), None);
}

#[test]
fn rbac_table_filtering_sorting_and_presentation_modes_work() {
    let items = vec![sample_sa("zeta", "default"), sample_sa("alpha", "kube-system")];
    let mut ns_filter = NamespaceFilterState::default();
    let all_rows = filter_and_sort_service_accounts(&items, &ns_filter, None);
    assert_eq!(all_rows.len(), 2);
    assert_eq!(all_rows[0].name, "alpha");

    ns_filter.cluster_id = Some("ctx".to_string());
    ns_filter.toggle_namespace_for_view(
        crate::navigation::WorkspaceView::ServiceAccounts,
        "default",
    );
    let filtered = filter_and_sort_service_accounts(&items, &ns_filter, None);
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].name, "zeta");

    let mut state = ServiceAccountsState::default();
    assert_eq!(
        service_accounts_presentation_mode(&state),
        RbacPresentationMode::Table
    );
    state.status = ServiceAccountsLoadStatus::Error;
    assert_eq!(
        service_accounts_presentation_mode(&state),
        RbacPresentationMode::ErrorCard
    );
    state.service_accounts.push(sample_sa("default", "default"));
    assert_eq!(
        service_accounts_presentation_mode(&state),
        RbacPresentationMode::Table
    );

    let role = RoleInfo {
        uid: "u1".to_string(),
        name: "pod-reader".to_string(),
        namespace: "default".to_string(),
        rules: vec![],
        rules_summary: "core: pods (get)".to_string(),
        age: "1d".to_string(),
        labels: BTreeMap::new(),
        annotations: BTreeMap::new(),
    };
    assert!(role_matches_search(&role, "pods"));
    assert!(!role_matches_search(&role, "secrets"));

    let cr = ClusterRoleInfo {
        uid: "u2".to_string(),
        name: "cluster-admin".to_string(),
        rules: vec![],
        rules_summary: "*:* (*)".to_string(),
        aggregation_selector_count: 0,
        age: "90d".to_string(),
        labels: BTreeMap::new(),
        annotations: BTreeMap::new(),
    };
    assert!(cluster_role_matches_search(&cr, "admin"));

    let rb = RoleBindingInfo {
        uid: "u3".to_string(),
        name: "read-pods".to_string(),
        namespace: "default".to_string(),
        role_ref: RbacRoleRef {
            api_group: "rbac.authorization.k8s.io".to_string(),
            kind: "Role".to_string(),
            name: "pod-reader".to_string(),
        },
        subjects: vec![RbacSubject {
            kind: "User".to_string(),
            name: "alice".to_string(),
            namespace: None,
            api_group: None,
        }],
        subjects_summary: "1 (User)".to_string(),
        age: "1d".to_string(),
        labels: BTreeMap::new(),
        annotations: BTreeMap::new(),
    };
    assert!(role_binding_matches_search(&rb, "alice"));
    assert!(role_binding_matches_search(&rb, "pod-reader"));

    let crb = ClusterRoleBindingInfo {
        uid: "u4".to_string(),
        name: "admin-binding".to_string(),
        role_ref: RbacRoleRef {
            api_group: "rbac.authorization.k8s.io".to_string(),
            kind: "ClusterRole".to_string(),
            name: "cluster-admin".to_string(),
        },
        subjects: vec![],
        subjects_summary: "0".to_string(),
        age: "90d".to_string(),
        labels: BTreeMap::new(),
        annotations: BTreeMap::new(),
    };
    assert!(cluster_role_binding_matches_search(&crb, "cluster-admin"));
}
