use super::*;
use crate::components::{
    ActionToastKind, ActionToastState, ResourceDrawerState, WorkloadActionModalState,
};
use crate::navigation::WorkspaceView;
use crate::shell::coordinator::apply_workload_action_event;
use crate::state::{
    BulkActionTarget, BulkWorkloadActionKind, ClusterBridgeEvent, WorkspaceResourcesState,
};

#[test]
fn test_bulk_action_capabilities_by_workspace_view() {
    assert_eq!(
        bulk_action_capabilities_for_view(WorkspaceView::Deployments),
        &[
            BulkActionCapability::Redeploy,
            BulkActionCapability::Scale,
            BulkActionCapability::Delete,
        ]
    );
    assert_eq!(
        bulk_action_capabilities_for_view(WorkspaceView::StatefulSets),
        &[
            BulkActionCapability::Redeploy,
            BulkActionCapability::Scale,
            BulkActionCapability::Delete,
        ]
    );
    assert_eq!(
        bulk_action_capabilities_for_view(WorkspaceView::DaemonSets),
        &[BulkActionCapability::Redeploy, BulkActionCapability::Delete]
    );
    assert_eq!(
        bulk_action_capabilities_for_view(WorkspaceView::ReplicaSets),
        &[BulkActionCapability::Scale, BulkActionCapability::Delete]
    );
    assert_eq!(
        bulk_action_capabilities_for_view(WorkspaceView::Pods),
        &[
            BulkActionCapability::Restart,
            BulkActionCapability::Terminate,
        ]
    );

    for delete_only in [
        WorkspaceView::ConfigMaps,
        WorkspaceView::Secrets,
        WorkspaceView::Services,
        WorkspaceView::Ingresses,
        WorkspaceView::Nodes,
        WorkspaceView::Jobs,
        WorkspaceView::CronJobs,
        WorkspaceView::Namespaces,
        WorkspaceView::PersistentVolumes,
        WorkspaceView::PersistentVolumeClaims,
        WorkspaceView::StorageClasses,
        WorkspaceView::Hpas,
        WorkspaceView::NetworkPolicies,
        WorkspaceView::ResourceQuotas,
        WorkspaceView::AdmissionWebhooks,
    ] {
        assert_eq!(
            bulk_action_capabilities_for_view(delete_only),
            &[BulkActionCapability::Delete],
            "expected Delete-only for {delete_only:?}"
        );
    }

    assert!(bulk_action_capabilities_for_view(WorkspaceView::Events).is_empty());
    assert!(bulk_action_capabilities_for_view(WorkspaceView::PodSecurity).is_empty());
    assert!(resource_kind_for_view(WorkspaceView::Events).is_some());
    assert!(resource_kind_for_view(WorkspaceView::PodSecurity).is_some());
    assert!(resource_kind_for_view(WorkspaceView::PortForward).is_none());
}

#[test]
fn test_parse_checked_row_keys_into_bulk_targets() {
    let namespaced =
        parse_checked_row_keys_into_bulk_targets(["prod/api", "default/web", "   "], false);
    assert_eq!(
        namespaced,
        vec![
            BulkActionTarget {
                kind: None,
                namespace: Some("default".to_string()),
                name: "web".to_string(),
            },
            BulkActionTarget {
                kind: None,
                namespace: Some("prod".to_string()),
                name: "api".to_string(),
            },
        ]
    );

    let cluster_scoped = parse_checked_row_keys_into_bulk_targets(["node-2", "node-1"], true);
    assert_eq!(
        cluster_scoped,
        vec![
            BulkActionTarget {
                kind: None,
                namespace: None,
                name: "node-1".to_string(),
            },
            BulkActionTarget {
                kind: None,
                namespace: None,
                name: "node-2".to_string(),
            },
        ]
    );

    // Multi-kind views preserve exact per-row Kubernetes kind
    let quota_targets = parse_checked_row_keys_for_view(
        WorkspaceView::ResourceQuotas,
        ["LimitRange/prod/mem-limits", "ResourceQuota/default/cpu-q"],
    );
    assert_eq!(
        quota_targets,
        vec![
            BulkActionTarget {
                kind: Some("LimitRange".to_string()),
                namespace: Some("prod".to_string()),
                name: "mem-limits".to_string(),
            },
            BulkActionTarget {
                kind: Some("ResourceQuota".to_string()),
                namespace: Some("default".to_string()),
                name: "cpu-q".to_string(),
            },
        ]
    );

    let webhook_targets = parse_checked_row_keys_for_view(
        WorkspaceView::AdmissionWebhooks,
        [
            "ValidatingWebhookConfiguration/gatekeeper",
            "MutatingWebhookConfiguration/sidecar-injector",
        ],
    );
    assert_eq!(
        webhook_targets,
        vec![
            BulkActionTarget {
                kind: Some("MutatingWebhookConfiguration".to_string()),
                namespace: None,
                name: "sidecar-injector".to_string(),
            },
            BulkActionTarget {
                kind: Some("ValidatingWebhookConfiguration".to_string()),
                namespace: None,
                name: "gatekeeper".to_string(),
            },
        ]
    );

    // Cluster-scoped RBAC views parse bare names with namespace: None
    let cr_targets =
        parse_checked_row_keys_for_view(WorkspaceView::ClusterRoles, ["cluster-admin", "view"]);
    assert_eq!(
        cr_targets,
        vec![
            BulkActionTarget {
                kind: None,
                namespace: None,
                name: "cluster-admin".to_string(),
            },
            BulkActionTarget {
                kind: None,
                namespace: None,
                name: "view".to_string(),
            },
        ]
    );

    let crb_targets = parse_checked_row_keys_for_view(
        WorkspaceView::ClusterRoleBindings,
        ["admins-binding"],
    );
    assert_eq!(
        crb_targets,
        vec![BulkActionTarget {
            kind: None,
            namespace: None,
            name: "admins-binding".to_string(),
        }]
    );
}

#[test]
fn test_bulk_workload_action_modal_and_completion_clears_selection_and_toasts() {
    let targets = vec![
        BulkActionTarget {
            kind: None,
            namespace: Some("default".to_string()),
            name: "web".to_string(),
        },
        BulkActionTarget {
            kind: None,
            namespace: Some("default".to_string()),
            name: "api".to_string(),
        },
    ];

    let mut modal = WorkloadActionModalState::default();
    modal.open_bulk_scale("prod", "Deployment", targets.clone(), 1);
    assert!(modal.is_open());
    if let WorkloadActionDialogState::Scale(scale) = &modal.dialog {
        assert_eq!(scale.bulk_targets.len(), 2);
        assert!(scale.can_submit());
    } else {
        panic!("expected Scale dialog");
    }

    modal.open_bulk_confirm(
        "prod",
        BulkWorkloadActionKind::Delete,
        "Deployment",
        targets,
    );
    assert!(modal.is_open());
    if let WorkloadActionDialogState::Confirm(confirm) = &modal.dialog {
        assert_eq!(confirm.title(), "Confirm Bulk Delete");
        assert!(confirm.can_submit());
    } else {
        panic!("expected Confirm dialog");
    }

    let mut resources = WorkspaceResourcesState::default();
    let _ = resources.deployments.begin_load_for_cluster("ctx-1");
    resources
        .deployments
        .table
        .set_row_checked("default/web", true);
    resources
        .deployments
        .table
        .set_row_checked("default/api", true);
    let mut drawer = ResourceDrawerState::default();
    let mut toast = ActionToastState::default();

    let outcome = apply_workload_action_event(
        Some("ctx-1"),
        &mut modal,
        &mut toast,
        &mut drawer,
        &mut resources,
        &ClusterBridgeEvent::BulkWorkloadActionCompleted {
            cluster_id: "ctx-1".to_string(),
            kind: "Deployment".to_string(),
            action: BulkWorkloadActionKind::Delete,
            targets: vec![],
            failed_targets: vec![],
            succeeded: 1,
            failed: 1,
            first_error: Some("forbidden".to_string()),
        },
    );

    let (_, toast_kind, refresh_cmds) = outcome.expect("expected bulk outcome");
    assert_eq!(toast_kind, ActionToastKind::Warning);
    assert!(!modal.is_open());
    assert_eq!(resources.deployments.table.checked_row_count(), 0);
    assert_eq!(refresh_cmds.len(), 1);
}

#[test]
fn test_apply_edit_bridge_event_handles_dynamic_crd_edit_tabs() {
    use crate::navigation::EditTabTarget;
    use crate::shell::coordinator::apply_edit_bridge_event;
    use crate::state::WorkspaceTabsState;
    use crate::views::edit::{EditTabEntry, EditTabStatus};
    use orbit_core::kubernetes::crds::{CrdScope, DynamicResourceSpec};
    use std::collections::HashMap;

    let spec = DynamicResourceSpec {
        crd_name: "certificates.cert-manager.io".to_string(),
        group: "cert-manager.io".to_string(),
        version: "v1".to_string(),
        kind: "Certificate".to_string(),
        plural: "certificates".to_string(),
        scope: CrdScope::Namespaced,
    };
    let target = EditTabTarget::new_dynamic_edit(spec, Some("default".to_string()), "tls");
    let mut tabs = WorkspaceTabsState::new();
    let mut edit_tabs = HashMap::new();
    let mut resources = WorkspaceResourcesState::default();
    let mut drawer = ResourceDrawerState::default();
    let mut toast = ActionToastState::default();

    edit_tabs.insert(target.clone(), EditTabEntry::new(target.clone(), 42));

    let raw_json = serde_json::json!({
        "apiVersion": "cert-manager.io/v1",
        "kind": "Certificate",
        "metadata": { "name": "tls", "namespace": "default" }
    });
    let yaml = "apiVersion: cert-manager.io/v1\nkind: Certificate\n".to_string();

    let _ = apply_edit_bridge_event(
        &mut tabs,
        &mut edit_tabs,
        &mut resources,
        &mut drawer,
        &mut toast,
        Some("c1"),
        &ClusterBridgeEvent::ResourceForEditLoaded {
            cluster_id: "c1".to_string(),
            request_id: 42,
            kind: "Certificate".to_string(),
            namespace: Some("default".to_string()),
            name: "tls".to_string(),
            raw_json: raw_json.clone(),
            yaml: yaml.clone(),
        },
    );
    assert_eq!(edit_tabs[&target].session.status, EditTabStatus::Ready);

    // Save request succeeds via save_request_id fallback
    edit_tabs
        .get_mut(&target)
        .expect("entry")
        .session
        .save_request_id = Some(99);
    edit_tabs.get_mut(&target).expect("entry").session.status = EditTabStatus::Saving;
    let _ = apply_edit_bridge_event(
        &mut tabs,
        &mut edit_tabs,
        &mut resources,
        &mut drawer,
        &mut toast,
        Some("c1"),
        &ClusterBridgeEvent::ResourceApplied {
            cluster_id: "c1".to_string(),
            request_id: 99,
            kind: "Certificate".to_string(),
            namespace: Some("default".to_string()),
            name: "tls".to_string(),
            raw_json,
            yaml,
            message: "updated".to_string(),
        },
    );
    assert_eq!(edit_tabs[&target].session.status, EditTabStatus::Ready);

    // Save failure fallback
    edit_tabs
        .get_mut(&target)
        .expect("entry")
        .session
        .save_request_id = Some(100);
    edit_tabs.get_mut(&target).expect("entry").session.status = EditTabStatus::Saving;
    let _ = apply_edit_bridge_event(
        &mut tabs,
        &mut edit_tabs,
        &mut resources,
        &mut drawer,
        &mut toast,
        Some("c1"),
        &ClusterBridgeEvent::ResourceApplyFailed {
            cluster_id: "c1".to_string(),
            request_id: 100,
            kind: "Certificate".to_string(),
            namespace: Some("default".to_string()),
            name: "tls".to_string(),
            message: "conflict".to_string(),
            is_conflict: true,
        },
    );
    assert!(edit_tabs[&target].session.inline_error.is_some());

    // Load failure fallback
    edit_tabs.insert(target.clone(), EditTabEntry::new(target.clone(), 43));
    let _ = apply_edit_bridge_event(
        &mut tabs,
        &mut edit_tabs,
        &mut resources,
        &mut drawer,
        &mut toast,
        Some("c1"),
        &ClusterBridgeEvent::ResourceForEditLoadFailed {
            cluster_id: "c1".to_string(),
            request_id: 43,
            kind: "Certificate".to_string(),
            namespace: Some("default".to_string()),
            name: "tls".to_string(),
            message: "not found".to_string(),
        },
    );
    assert!(matches!(
        edit_tabs[&target].session.status,
        EditTabStatus::LoadError(_)
    ));
}

#[test]
fn test_cluster_switch_clears_port_forward_and_workload_modals_and_bulk_delete_closes_drawer() {
    use crate::components::port_forward_modal::PortForwardModalState;
    use crate::components::resource_drawer::{ResourceDrawerTabId, ResourceDrawerTarget};
    use crate::shell::coordinator::apply_port_forward_event;
    use crate::state::PortForwardsState;
    use orbit_core::kubernetes::manager::ClusterSwitchOutcome;
    use orbit_core::kubernetes::models::UserProfileInfo;

    let mut pf = PortForwardsState::default();
    let mut pf_modal = Some(PortForwardModalState::new_create(
        "ctx-a",
        "Cluster A",
        vec!["default".to_string()],
        Vec::new(),
        Vec::new(),
    ));
    let mut toast = ActionToastState::default();
    let _ = apply_port_forward_event(
        &mut pf,
        &mut pf_modal,
        &mut toast,
        &ClusterBridgeEvent::ClusterConnected {
            generation: 0,
            outcome: ClusterSwitchOutcome {
                context_name: "ctx-b".to_string(),
                healthy: true,
                k8s_version: None,
                error_message: None,
            },
            clusters: Vec::new(),
            profile: UserProfileInfo {
                active_context: Some("ctx-b".to_string()),
                user_name: Some("admin".to_string()),
                auth_type: "Certificate".to_string(),
                cluster_name: Some("cluster-b".to_string()),
                server_url: Some("https://127.0.0.1:6443".to_string()),
                kubeconfig_paths: Vec::new(),
                k8s_version: None,
            },
            reused_connection: false,
            evicted_cluster_id: None,
        },
    );
    assert!(pf_modal.is_none());

    let mut modal = WorkloadActionModalState::default();
    modal.open_scale("ctx-a", "Deployment", "default", "web", 2);
    let mut resources = WorkspaceResourcesState::default();
    let mut drawer = ResourceDrawerState::default();
    let _ = apply_workload_action_event(
        Some("ctx-a"),
        &mut modal,
        &mut toast,
        &mut drawer,
        &mut resources,
        &ClusterBridgeEvent::ClusterAdded {
            added_contexts: vec!["ctx-b".to_string()],
            clusters: Vec::new(),
            switch_outcome: Some(ClusterSwitchOutcome {
                context_name: "ctx-b".to_string(),
                healthy: true,
                k8s_version: None,
                error_message: None,
            }),
            profile: None,
        },
    );
    assert!(!modal.is_open());

    let _ = drawer.open_or_switch(
        Some("ctx-b"),
        ResourceDrawerTarget::Deployment {
            name: "web".to_string(),
            namespace: "default".to_string(),
        },
        ResourceDrawerTabId::Overview,
    );
    let target = BulkActionTarget {
        namespace: Some("default".to_string()),
        name: "web".to_string(),
        kind: None,
    };
    let _ = apply_workload_action_event(
        Some("ctx-b"),
        &mut modal,
        &mut toast,
        &mut drawer,
        &mut resources,
        &ClusterBridgeEvent::BulkWorkloadActionCompleted {
            cluster_id: "ctx-b".to_string(),
            kind: "Deployment".to_string(),
            action: BulkWorkloadActionKind::Delete,
            targets: vec![target],
            failed_targets: Vec::new(),
            succeeded: 1,
            failed: 0,
            first_error: None,
        },
    );
    assert!(!drawer.is_open);
}

#[test]
fn test_apply_workload_action_event_handles_cordon_and_uncordon_success_and_refreshes_nodes() {
    let mut modal = WorkloadActionModalState::default();
    let mut toast = ActionToastState::default();
    let mut drawer = ResourceDrawerState::default();
    let mut resources = WorkspaceResourcesState::default();
    resources.nodes.reset_for_cluster("ctx-a");
    resources.nodes.begin_refresh();
    resources.nodes.apply_loaded("ctx-a", 1, Vec::new());

    modal.open_confirm(
        "ctx-a",
        WorkloadActionKind::CordonNode,
        "Node",
        "",
        "worker-1",
    );
    modal.set_submitting(true);

    let (toast_id, toast_kind, refresh_cmds) = apply_workload_action_event(
        Some("ctx-a"),
        &mut modal,
        &mut toast,
        &mut drawer,
        &mut resources,
        &ClusterBridgeEvent::WorkloadActionSucceeded {
            cluster_id: "ctx-a".to_string(),
            action: WorkloadActionKind::CordonNode,
            kind: "Node".to_string(),
            namespace: String::new(),
            name: "worker-1".to_string(),
            message: "Cordoned Node 'worker-1' (unschedulable).".to_string(),
        },
    )
    .expect("cordon event should be handled");

    assert!(!modal.is_open());
    assert_eq!(toast_kind, ActionToastKind::Success);
    assert!(
        toast
            .current()
            .is_some_and(|t| t.id == toast_id && t.title == "Cordoned Node")
    );
    assert!(
        refresh_cmds
            .iter()
            .any(|cmd| matches!(cmd, ClusterBridgeCommand::LoadNodes { .. })),
        "expected LoadNodes refresh command after cordon"
    );

    resources.nodes.apply_loaded("ctx-a", 1, Vec::new());
    modal.open_confirm(
        "ctx-a",
        WorkloadActionKind::UncordonNode,
        "Node",
        "",
        "worker-1",
    );
    modal.set_submitting(true);

    let (_, toast_kind, refresh_cmds) = apply_workload_action_event(
        Some("ctx-a"),
        &mut modal,
        &mut toast,
        &mut drawer,
        &mut resources,
        &ClusterBridgeEvent::WorkloadActionSucceeded {
            cluster_id: "ctx-a".to_string(),
            action: WorkloadActionKind::UncordonNode,
            kind: "Node".to_string(),
            namespace: String::new(),
            name: "worker-1".to_string(),
            message: "Uncordoned Node 'worker-1' (schedulable).".to_string(),
        },
    )
    .expect("uncordon event should be handled");

    assert!(!modal.is_open());
    assert_eq!(toast_kind, ActionToastKind::Success);
    assert!(
        toast
            .current()
            .is_some_and(|t| t.title == "Uncordoned Node")
    );
    assert!(
        refresh_cmds
            .iter()
            .any(|cmd| matches!(cmd, ClusterBridgeCommand::LoadNodes { .. })),
        "expected LoadNodes refresh command after uncordon"
    );
}
