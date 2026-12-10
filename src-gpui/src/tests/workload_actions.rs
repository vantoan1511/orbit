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
