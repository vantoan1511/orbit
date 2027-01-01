use orbit_core::kubernetes::models::ContainerImageInfo;

use super::*;
use crate::components::{
    ActionToastKind, ActionToastState, ResourceDrawerState, WorkloadActionModalState,
};
use crate::state::{
    BulkActionTarget, BulkWorkloadActionKind, ClusterBridgeEvent, WorkloadActionKind,
    WorkspaceResourcesState,
};
use crate::theme::ThemeMode;

fn sample_key() -> OptimisticResourceKey {
    OptimisticResourceKey::new("ctx-1", "Deployment", "default", "api")
}

fn sample_container(name: &str, image: &str) -> ContainerImageInfo {
    ContainerImageInfo {
        name: name.to_string(),
        image: image.to_string(),
    }
}

#[test]
fn test_optimistic_scale_confirm_clears_pending_state() {
    let mut state = OptimisticMutationsState::default();
    let key = sample_key();

    state.begin_scale(key.clone(), 2);
    assert_eq!(
        state
            .pending_for(&key, PendingMutationKind::Scale)
            .map(|entry| entry.kind),
        Some(PendingMutationKind::Scale)
    );

    let confirmed = state.confirm(&key, PendingMutationKind::Scale);
    assert!(confirmed.is_some());
    assert!(
        state
            .pending_for(&key, PendingMutationKind::Scale)
            .is_none()
    );
    assert!(state.is_empty());
}

#[test]
fn test_optimistic_scale_rollback_returns_original_confirmed_desired() {
    let mut state = OptimisticMutationsState::default();
    let key = sample_key();

    state.begin_scale(key.clone(), 2);
    let rolled_back = state.rollback(&key, PendingMutationKind::Scale);

    assert_eq!(
        rolled_back,
        Some(OptimisticMutationEntry {
            kind: PendingMutationKind::Scale,
            snapshot: OptimisticSnapshot::Scale {
                previous_desired: 2
            },
        })
    );
    assert!(
        state
            .pending_for(&key, PendingMutationKind::Scale)
            .is_none()
    );
}

#[test]
fn test_repeated_begin_scale_preserves_first_confirmed_baseline() {
    let mut state = OptimisticMutationsState::default();
    let key = sample_key();

    state.begin_scale(key.clone(), 2);
    state.begin_scale(key.clone(), 4);
    state.begin_scale(key.clone(), 6);

    // Intermediate settlements keep pending active and preserve baseline 2
    assert_eq!(state.confirm(&key, PendingMutationKind::Scale), None);
    assert!(
        state
            .pending_for(&key, PendingMutationKind::Scale)
            .is_some()
    );
    assert_eq!(state.rollback(&key, PendingMutationKind::Scale), None);
    assert!(
        state
            .pending_for(&key, PendingMutationKind::Scale)
            .is_some()
    );

    // Final settlement restores the original confirmed baseline 2
    let rolled_back = state.rollback(&key, PendingMutationKind::Scale);
    assert_eq!(
        rolled_back,
        Some(OptimisticMutationEntry {
            kind: PendingMutationKind::Scale,
            snapshot: OptimisticSnapshot::Scale {
                previous_desired: 2
            },
        })
    );
    assert!(
        state
            .pending_for(&key, PendingMutationKind::Scale)
            .is_none()
    );
}

#[test]
fn test_optimistic_update_image_rollback_returns_original_images_and_containers() {
    let mut state = OptimisticMutationsState::default();
    let key = sample_key();
    let images = vec!["nginx:1.25".to_string()];
    let containers = vec![sample_container("web", "nginx:1.25")];

    state.begin_update_image(key.clone(), images.clone(), containers.clone());
    let rolled_back = state.rollback(&key, PendingMutationKind::UpdateImage);

    assert_eq!(
        rolled_back,
        Some(OptimisticMutationEntry {
            kind: PendingMutationKind::UpdateImage,
            snapshot: OptimisticSnapshot::UpdateImage {
                previous_images: images,
                previous_containers: containers,
            },
        })
    );
}

#[test]
fn test_concurrent_mixed_mutations_isolate_snapshots_and_selective_rollback() {
    let mut state = OptimisticMutationsState::default();
    let key = sample_key();
    let images = vec!["nginx:1.25".to_string()];
    let containers = vec![sample_container("web", "nginx:1.25")];

    state.begin_scale(key.clone(), 2);
    state.begin_update_image(key.clone(), images.clone(), containers.clone());
    assert!(
        state
            .pending_for(&key, PendingMutationKind::Scale)
            .is_some()
    );
    assert!(
        state
            .pending_for(&key, PendingMutationKind::UpdateImage)
            .is_some()
    );
    assert_eq!(
        state.pending_kind_for(&key),
        Some(PendingMutationKind::UpdateImage)
    );

    // Confirm Scale, then roll back UpdateImage -> must return UpdateImage snapshot, not Scale
    assert!(state.confirm(&key, PendingMutationKind::Scale).is_some());
    assert_eq!(
        state.rollback(&key, PendingMutationKind::UpdateImage),
        Some(OptimisticMutationEntry {
            kind: PendingMutationKind::UpdateImage,
            snapshot: OptimisticSnapshot::UpdateImage {
                previous_images: images.clone(),
                previous_containers: containers.clone(),
            },
        })
    );
    assert!(state.is_empty());

    // Reverse order: rollback Scale first while UpdateImage stays pending
    state.begin_scale(key.clone(), 2);
    state.begin_update_image(key.clone(), images, containers);
    assert_eq!(
        state.rollback(&key, PendingMutationKind::Scale),
        Some(OptimisticMutationEntry {
            kind: PendingMutationKind::Scale,
            snapshot: OptimisticSnapshot::Scale {
                previous_desired: 2
            },
        })
    );
    assert_eq!(
        state.pending_kind_for(&key),
        Some(PendingMutationKind::UpdateImage)
    );
    assert!(
        state
            .confirm(&key, PendingMutationKind::UpdateImage)
            .is_some()
    );
    assert!(state.is_empty());
}

#[test]
fn test_status_action_concurrent_with_scale_preserves_scale_snapshot_and_delete_dim_priority() {
    let mut state = OptimisticMutationsState::default();
    let key = sample_key();

    state.begin_status_action(key.clone(), PendingMutationKind::Restart);
    state.begin_scale(key.clone(), 2);
    assert!(state.confirm(&key, PendingMutationKind::Restart).is_some());
    assert_eq!(
        state.rollback(&key, PendingMutationKind::Scale),
        Some(OptimisticMutationEntry {
            kind: PendingMutationKind::Scale,
            snapshot: OptimisticSnapshot::Scale {
                previous_desired: 2
            },
        })
    );
    assert!(state.is_empty());

    // Delete takes visual dimming precedence even when a newer Scale starts afterwards
    state.begin_scale(key.clone(), 2);
    state.begin_status_action(key.clone(), PendingMutationKind::Delete);
    assert_eq!(
        state.pending_kind_for(&key),
        Some(PendingMutationKind::Delete)
    );
    state.begin_scale(key.clone(), 5);
    assert_eq!(
        state.pending_kind_for(&key),
        Some(PendingMutationKind::Delete)
    );
    assert_eq!(
        state.rollback(&key, PendingMutationKind::Delete),
        Some(OptimisticMutationEntry {
            kind: PendingMutationKind::Delete,
            snapshot: OptimisticSnapshot::StatusOnly,
        })
    );
    assert_eq!(
        state.pending_kind_for(&key),
        Some(PendingMutationKind::Scale)
    );
}

#[test]
fn test_pending_mutation_kind_action_mappings() {
    assert_eq!(
        PendingMutationKind::from_workload_action(WorkloadActionKind::Scale),
        Some(PendingMutationKind::Scale)
    );
    assert_eq!(
        PendingMutationKind::from_workload_action(WorkloadActionKind::UpdateImage),
        Some(PendingMutationKind::UpdateImage)
    );
    assert_eq!(
        PendingMutationKind::from_workload_action(WorkloadActionKind::Restart),
        Some(PendingMutationKind::Restart)
    );
    assert_eq!(
        PendingMutationKind::from_workload_action(WorkloadActionKind::RestartPod),
        Some(PendingMutationKind::Restart)
    );
    assert_eq!(
        PendingMutationKind::from_workload_action(WorkloadActionKind::TriggerCronJob),
        Some(PendingMutationKind::TriggerCronJob)
    );
    assert_eq!(
        PendingMutationKind::from_workload_action(WorkloadActionKind::Delete),
        Some(PendingMutationKind::Delete)
    );
    for non_optimistic in [
        WorkloadActionKind::PauseRollout,
        WorkloadActionKind::ResumeRollout,
        WorkloadActionKind::Rollback,
        WorkloadActionKind::CordonNode,
        WorkloadActionKind::UncordonNode,
    ] {
        assert_eq!(
            PendingMutationKind::from_workload_action(non_optimistic),
            None
        );
    }

    assert_eq!(
        PendingMutationKind::from_bulk_action(BulkWorkloadActionKind::Scale { replicas: 4 }),
        PendingMutationKind::Scale
    );
    assert_eq!(
        PendingMutationKind::from_bulk_action(BulkWorkloadActionKind::Redeploy),
        PendingMutationKind::Restart
    );
    assert_eq!(
        PendingMutationKind::from_bulk_action(BulkWorkloadActionKind::RestartPod),
        PendingMutationKind::Restart
    );
    assert_eq!(
        PendingMutationKind::from_bulk_action(BulkWorkloadActionKind::Delete),
        PendingMutationKind::Delete
    );
}

#[test]
fn test_optimistic_settings_state_preserves_first_confirmed_values_across_rapid_toggles() {
    let mut settings = OptimisticSettingsState::default();

    settings.begin_theme_preset(ThemePreset::Midnight);
    settings.begin_theme_preset(ThemePreset::Dracula);
    assert!(settings.is_pending(SettingsSaveTarget::ThemePreset));
    // First toggle settling keeps pending active and preserves baseline Midnight
    settings.confirm(SettingsSaveTarget::ThemePreset);
    assert!(settings.is_pending(SettingsSaveTarget::ThemePreset));
    assert_eq!(settings.rollback_theme_preset(), Some(ThemePreset::Midnight));
    assert!(!settings.is_pending(SettingsSaveTarget::ThemePreset));

    settings.begin_theme_preset(ThemePreset::Nord);
    settings.confirm(SettingsSaveTarget::ThemePreset);
    assert!(!settings.is_pending(SettingsSaveTarget::ThemePreset));
    assert_eq!(settings.rollback_theme_preset(), None);

    settings.begin_auto_check_updates(false);
    settings.begin_auto_check_updates(true);
    assert!(settings.is_pending(SettingsSaveTarget::AutoCheckUpdates));
    // First toggle failing while newer is pending keeps pending active
    assert_eq!(settings.rollback_auto_check_updates(), None);
    assert!(settings.is_pending(SettingsSaveTarget::AutoCheckUpdates));
    assert_eq!(settings.rollback_auto_check_updates(), Some(false));
    assert!(!settings.is_pending(SettingsSaveTarget::AutoCheckUpdates));

    settings.begin_auto_check_updates(true);
    settings.confirm(SettingsSaveTarget::AutoCheckUpdates);
    assert!(!settings.is_pending(SettingsSaveTarget::AutoCheckUpdates));
    assert_eq!(settings.rollback_auto_check_updates(), None);

    settings.begin_target(SettingsSaveTarget::TableConfig);
    assert!(settings.is_pending(SettingsSaveTarget::TableConfig));
    settings.clear();
    assert!(!settings.is_pending(SettingsSaveTarget::TableConfig));
}

fn sample_deployment(namespace: &str, name: &str, desired: i32) -> orbit_core::kubernetes::models::DeploymentInfo {
    orbit_core::kubernetes::models::DeploymentInfo {
        kind: "Deployment".to_string(),
        name: name.to_string(),
        namespace: namespace.to_string(),
        status: "Healthy".to_string(),
        conditions: None,
        replicas: orbit_core::kubernetes::models::Replicas {
            desired,
            current: desired,
        },
        available: desired,
        up_to_date: desired,
        age: "5m".to_string(),
        images: vec!["nginx:1.25".to_string()],
        containers: vec![sample_container("web", "nginx:1.25")],
        strategy: Some("RollingUpdate".to_string()),
        min_ready_seconds: 0,
        revision_history: None,
        labels: std::collections::BTreeMap::new(),
        annotations: std::collections::BTreeMap::new(),
        ports: Vec::new(),
        paused: false,
    }
}

fn sample_statefulset(namespace: &str, name: &str, desired: i32) -> orbit_core::kubernetes::models::StatefulSetInfo {
    orbit_core::kubernetes::models::StatefulSetInfo {
        kind: "StatefulSet".to_string(),
        name: name.to_string(),
        namespace: namespace.to_string(),
        status: "Healthy".to_string(),
        replicas: orbit_core::kubernetes::models::Replicas {
            desired,
            current: desired,
        },
        age: "5m".to_string(),
        images: vec!["postgres:16".to_string()],
        containers: vec![sample_container("db", "postgres:16")],
        labels: std::collections::BTreeMap::new(),
        annotations: std::collections::BTreeMap::new(),
    }
}

fn sample_replicaset(namespace: &str, name: &str, desired: i32) -> orbit_core::kubernetes::models::ReplicaSetInfo {
    orbit_core::kubernetes::models::ReplicaSetInfo {
        kind: "ReplicaSet".to_string(),
        name: name.to_string(),
        namespace: namespace.to_string(),
        status: "Healthy".to_string(),
        replicas: orbit_core::kubernetes::models::Replicas {
            desired,
            current: desired,
        },
        age: "5m".to_string(),
        images: vec!["busybox:1.36".to_string()],
        containers: vec![sample_container("worker", "busybox:1.36")],
        labels: std::collections::BTreeMap::new(),
        annotations: std::collections::BTreeMap::new(),
    }
}

fn sample_daemonset(namespace: &str, name: &str) -> orbit_core::kubernetes::models::DaemonSetInfo {
    orbit_core::kubernetes::models::DaemonSetInfo {
        kind: "DaemonSet".to_string(),
        name: name.to_string(),
        namespace: namespace.to_string(),
        status: "Healthy".to_string(),
        replicas: orbit_core::kubernetes::models::DaemonSetReplicas {
            desired: 3,
            current: 3,
            ready: 3,
            available: 3,
            up_to_date: 3,
        },
        age: "5m".to_string(),
        images: vec!["fluentd:v1.16".to_string()],
        containers: vec![sample_container("agent", "fluentd:v1.16")],
        labels: std::collections::BTreeMap::new(),
        annotations: std::collections::BTreeMap::new(),
    }
}

#[test]
fn test_workspace_resources_optimistic_scale_and_coordinator_rollback() {
    use crate::shell::coordinator::apply_workload_action_event;

    let mut resources = WorkspaceResourcesState::default();
    let _ = resources.deployments.begin_load_for_cluster("ctx-1");
    let _ = resources.deployments.apply_loaded(
        "ctx-1",
        resources.deployments.generation,
        vec![sample_deployment("default", "api", 2)],
    );
    let _ = resources.statefulsets.begin_load_for_cluster("ctx-1");
    let _ = resources.statefulsets.apply_loaded(
        "ctx-1",
        resources.statefulsets.generation,
        vec![sample_statefulset("default", "pg", 1)],
    );
    let _ = resources.replicasets.begin_load_for_cluster("ctx-1");
    let _ = resources.replicasets.apply_loaded(
        "ctx-1",
        resources.replicasets.generation,
        vec![sample_replicaset("default", "rs-1", 3)],
    );

    let prev_rev = resources.deployments.data_revision;
    resources.apply_optimistic_scale("ctx-1", "Deployment", "default", "api", 5);
    assert_eq!(resources.deployments.deployments[0].replicas.desired, 5);
    assert!(resources.deployments.data_revision > prev_rev);
    assert_eq!(
        resources.deployments.table.pending_row_action("default/api"),
        Some(PendingMutationKind::Scale)
    );

    resources.apply_optimistic_scale("ctx-1", "StatefulSet", "default", "pg", 3);
    assert_eq!(resources.statefulsets.statefulsets[0].replicas.desired, 3);
    resources.apply_optimistic_scale("ctx-1", "ReplicaSet", "default", "rs-1", 6);
    assert_eq!(resources.replicasets.replicasets[0].replicas.desired, 6);

    let mut modal = WorkloadActionModalState::default();
    let mut toast = ActionToastState::default();
    let mut drawer = ResourceDrawerState::default();

    let outcome = apply_workload_action_event(
        Some("ctx-1"),
        &mut modal,
        &mut toast,
        &mut drawer,
        &mut resources,
        &ClusterBridgeEvent::WorkloadActionFailed {
            cluster_id: "ctx-1".to_string(),
            action: WorkloadActionKind::Scale,
            kind: "Deployment".to_string(),
            namespace: "default".to_string(),
            name: "api".to_string(),
            message: "forbidden".to_string(),
        },
    );
    let (_, toast_kind, _) = outcome.expect("expected failure outcome");
    assert_eq!(toast_kind, ActionToastKind::Error);
    assert_eq!(resources.deployments.deployments[0].replicas.desired, 2);
    assert_eq!(
        resources.deployments.table.pending_row_action("default/api"),
        None
    );
    assert_eq!(toast.drain_pending().len(), 1);
}

#[test]
fn test_workspace_resources_optimistic_image_update_and_rollback() {
    use crate::shell::coordinator::apply_workload_action_event;

    let mut resources = WorkspaceResourcesState::default();
    let _ = resources.deployments.begin_load_for_cluster("ctx-1");
    let _ = resources.deployments.apply_loaded(
        "ctx-1",
        resources.deployments.generation,
        vec![sample_deployment("default", "api", 2)],
    );
    let _ = resources.statefulsets.begin_load_for_cluster("ctx-1");
    let _ = resources.statefulsets.apply_loaded(
        "ctx-1",
        resources.statefulsets.generation,
        vec![sample_statefulset("default", "pg", 1)],
    );
    let _ = resources.daemonsets.begin_load_for_cluster("ctx-1");
    let _ = resources.daemonsets.apply_loaded(
        "ctx-1",
        resources.daemonsets.generation,
        vec![sample_daemonset("kube-system", "logs")],
    );

    resources.apply_optimistic_image_update(
        "ctx-1",
        "Deployment",
        "default",
        "api",
        "web",
        "nginx:1.27",
    );
    assert_eq!(
        resources.deployments.deployments[0].images,
        vec!["nginx:1.27".to_string()]
    );
    assert_eq!(
        resources.deployments.deployments[0].containers[0].image,
        "nginx:1.27"
    );
    assert_eq!(
        resources.deployments.table.pending_row_action("default/api"),
        Some(PendingMutationKind::UpdateImage)
    );

    resources.apply_optimistic_image_update(
        "ctx-1",
        "StatefulSet",
        "default",
        "pg",
        "db",
        "postgres:17",
    );
    assert_eq!(
        resources.statefulsets.statefulsets[0].images,
        vec!["postgres:17".to_string()]
    );

    resources.apply_optimistic_image_update(
        "ctx-1",
        "DaemonSet",
        "kube-system",
        "logs",
        "agent",
        "fluentd:v1.17",
    );
    assert_eq!(
        resources.daemonsets.daemonsets[0].images,
        vec!["fluentd:v1.17".to_string()]
    );

    let mut modal = WorkloadActionModalState::default();
    let mut toast = ActionToastState::default();
    let mut drawer = ResourceDrawerState::default();

    let _ = apply_workload_action_event(
        Some("ctx-1"),
        &mut modal,
        &mut toast,
        &mut drawer,
        &mut resources,
        &ClusterBridgeEvent::WorkloadActionFailed {
            cluster_id: "ctx-1".to_string(),
            action: WorkloadActionKind::UpdateImage,
            kind: "Deployment".to_string(),
            namespace: "default".to_string(),
            name: "api".to_string(),
            message: "invalid image".to_string(),
        },
    );
    assert_eq!(
        resources.deployments.deployments[0].images,
        vec!["nginx:1.25".to_string()]
    );
    assert_eq!(
        resources.deployments.deployments[0].containers[0].image,
        "nginx:1.25"
    );
    assert_eq!(
        resources.deployments.table.pending_row_action("default/api"),
        None
    );
    assert_eq!(toast.drain_pending().len(), 1);
}

#[test]
fn test_workspace_resources_status_actions_bulk_partial_failure_and_disconnect_reset() {
    use crate::shell::coordinator::apply_workload_action_event;

    let mut resources = WorkspaceResourcesState::default();
    let _ = resources.deployments.begin_load_for_cluster("ctx-1");
    let _ = resources.deployments.apply_loaded(
        "ctx-1",
        resources.deployments.generation,
        vec![
            sample_deployment("default", "web", 2),
            sample_deployment("default", "api", 3),
        ],
    );

    let mut modal = WorkloadActionModalState::default();
    let mut toast = ActionToastState::default();
    let mut drawer = ResourceDrawerState::default();

    // Status actions mark pending and settle on success/failure
    resources.apply_optimistic_status_action(
        "ctx-1",
        "CronJob",
        "default",
        "nightly",
        PendingMutationKind::TriggerCronJob,
    );
    assert_eq!(
        resources.cronjobs.table.pending_row_action("default/nightly"),
        Some(PendingMutationKind::TriggerCronJob)
    );
    let _ = apply_workload_action_event(
        Some("ctx-1"),
        &mut modal,
        &mut toast,
        &mut drawer,
        &mut resources,
        &ClusterBridgeEvent::WorkloadActionSucceeded {
            cluster_id: "ctx-1".to_string(),
            action: WorkloadActionKind::TriggerCronJob,
            kind: "CronJob".to_string(),
            namespace: "default".to_string(),
            name: "nightly".to_string(),
            message: "Triggered".to_string(),
        },
    );
    assert_eq!(
        resources.cronjobs.table.pending_row_action("default/nightly"),
        None
    );

    // Bulk partial failure confirms succeeded row and rolls back failed row
    resources.apply_optimistic_scale("ctx-1", "Deployment", "default", "web", 5);
    resources.apply_optimistic_scale("ctx-1", "Deployment", "default", "api", 5);
    let web_target = BulkActionTarget {
        kind: None,
        namespace: Some("default".to_string()),
        name: "web".to_string(),
    };
    let api_target = BulkActionTarget {
        kind: None,
        namespace: Some("default".to_string()),
        name: "api".to_string(),
    };
    let _ = apply_workload_action_event(
        Some("ctx-1"),
        &mut modal,
        &mut toast,
        &mut drawer,
        &mut resources,
        &ClusterBridgeEvent::BulkWorkloadActionCompleted {
            cluster_id: "ctx-1".to_string(),
            kind: "Deployment".to_string(),
            action: BulkWorkloadActionKind::Scale { replicas: 5 },
            targets: vec![web_target, api_target.clone()],
            failed_targets: vec![api_target],
            succeeded: 1,
            failed: 1,
            first_error: Some("quota exceeded".to_string()),
        },
    );
    assert_eq!(resources.deployments.deployments[0].replicas.desired, 5);
    assert_eq!(resources.deployments.deployments[1].replicas.desired, 3);
    assert_eq!(
        resources.deployments.table.pending_row_action("default/web"),
        None
    );
    assert_eq!(
        resources.deployments.table.pending_row_action("default/api"),
        None
    );

    // Disconnect clears all optimistic state & table pending rows
    resources.apply_optimistic_status_action(
        "ctx-1",
        "Deployment",
        "default",
        "web",
        PendingMutationKind::Delete,
    );
    assert!(!resources.optimistic.is_empty());
    resources.reset_all_for_disconnect();
    assert!(resources.optimistic.is_empty());
    assert_eq!(
        resources.deployments.table.pending_row_action("default/web"),
        None
    );
}

#[test]
fn test_frame_zero_synchronous_navigation_selection_filter_sort_and_drawer_updates() {
    use crate::components::{ResourceDrawerTabId, ResourceDrawerTarget};
    use crate::navigation::{SidebarLayoutState, WorkspaceTab, WorkspaceView};
    use crate::shell::coordinator::select_workspace_view_with_tabs;
    use crate::state::{ClusterConnectionState, ClusterSwitcherState, WorkspaceTabsState};

    let switcher = ClusterSwitcherState {
        active_cluster_id: Some("ctx-1".to_string()),
        connection_state: ClusterConnectionState::Connected {
            cluster_id: "ctx-1".to_string(),
            display_name: "dev".to_string(),
            k8s_version: None,
        },
        ..Default::default()
    };
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();
    resources.namespaces.cluster_id = Some("ctx-1".to_string());
    let mut tabs = WorkspaceTabsState::default();
    tabs.activate_cluster("ctx-1");
    let mut drawer = ResourceDrawerState::default();

    let cmds = select_workspace_view_with_tabs(
        &switcher,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        WorkspaceView::Deployments,
    );
    assert!(!cmds.is_empty());
    assert_eq!(sidebar.active_view, WorkspaceView::Deployments);
    assert_eq!(
        tabs.active_tab(),
        Some(WorkspaceTab::View(WorkspaceView::Deployments))
    );

    tabs.open_tab(WorkspaceView::Pods);
    tabs.set_active_tab(WorkspaceView::Deployments);
    assert_eq!(
        tabs.active_tab(),
        Some(WorkspaceTab::View(WorkspaceView::Deployments))
    );

    let updated_ns = resources
        .namespaces
        .toggle_namespace_for_view(WorkspaceView::Deployments, "payments");
    assert_eq!(updated_ns, Some(vec!["payments".to_string()]));
    assert_eq!(
        resources
            .namespaces
            .view_filter(WorkspaceView::Deployments)
            .selected,
        &["payments".to_string()]
    );

    resources.deployments.table.toggle_sort("name");
    assert!(resources.deployments.table.sort.is_some());
    resources.deployments.table.set_search_query("api");
    assert_eq!(resources.deployments.table.filters.search_query, "api");

    let _ = drawer.open_or_switch(
        Some("ctx-1"),
        ResourceDrawerTarget::Deployment {
            name: "api".to_string(),
            namespace: "default".to_string(),
        },
        ResourceDrawerTabId::Overview,
    );
    assert!(drawer.is_open);
    assert_eq!(
        drawer.target,
        Some(ResourceDrawerTarget::Deployment {
            name: "api".to_string(),
            namespace: "default".to_string(),
        })
    );
}

#[gpui::test]
fn test_gpui_settings_rollback_on_save_failed_restores_mode_experience_and_shows_toast(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::{AppContext as _, WindowAppearance};
    use crate::test_harness::TestWindowExt as _;
    use orbit_core::config::OrbitConfig;

    use crate::theme::{AccentColor, OrbitTheme, SemanticColorsPreference, UiStyle};

    let theme = OrbitTheme::resolve(
        ThemeMode::Dark,
        UiStyle::Flat,
        AccentColor::Blue,
        SemanticColorsPreference::default(),
        WindowAppearance::Dark,
    );
    let (command_tx, _command_rx) = tokio::sync::mpsc::unbounded_channel();

    let opened = cx.update(|cx| {
        orbit_ui::init(cx);
        crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
        cx.set_global(theme.clone());
        crate::test_harness::open_test_window(gpui::WindowOptions::default(), cx, move |window, cx| {
            let config = OrbitConfig::default();
            cx.new(|cx| crate::OrbitShell::new_inner(&config, command_tx, None, window, cx))
        })
    });
    let Ok((window, shell_view)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            shell_view.update(cx, |shell, cx| {
                let initial_auto_updates = shell.settings.auto_check_updates;
                shell.set_auto_check_updates(!initial_auto_updates, cx);
                assert_eq!(shell.settings.auto_check_updates, !initial_auto_updates);
                assert!(
                    shell
                        .optimistic_settings
                        .is_pending(SettingsSaveTarget::AutoCheckUpdates)
                );

                shell.apply_settings_bridge_event(
                    &ClusterBridgeEvent::SettingsSaveFailed {
                        target: SettingsSaveTarget::AutoCheckUpdates,
                        message: "read-only config".to_string(),
                    },
                    cx,
                );
                assert_eq!(shell.settings.auto_check_updates, initial_auto_updates);
                assert!(
                    !shell
                        .optimistic_settings
                        .is_pending(SettingsSaveTarget::AutoCheckUpdates)
                );
                assert_eq!(shell.settings_error.as_deref(), Some("read-only config"));
                assert_eq!(shell.action_toast.drain_pending().len(), 1);

                shell.select_theme_preset(ThemePreset::Dracula, window, cx);
                assert_eq!(OrbitTheme::get(cx).preset, ThemePreset::Dracula);
                assert!(
                    shell
                        .optimistic_settings
                        .is_pending(SettingsSaveTarget::ThemePreset)
                );

                shell.apply_settings_bridge_event(
                    &ClusterBridgeEvent::SettingsSaveFailed {
                        target: SettingsSaveTarget::ThemePreset,
                        message: "disk full".to_string(),
                    },
                    cx,
                );
                assert_eq!(shell.pending_theme_rollback, Some(ThemePreset::Midnight));
                assert_eq!(shell.action_toast.drain_pending().len(), 1);
            });
            window.render_frame(cx);
            assert_eq!(OrbitTheme::get(cx).preset, ThemePreset::Midnight);
            assert_eq!(shell_view.read(cx).pending_theme_rollback, None);
        });
    });
}

#[gpui::test]
fn test_gpui_submit_workload_action_modal_and_trigger_cronjob_apply_optimistically(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::{AppContext as _, WindowAppearance};
    use orbit_core::config::OrbitConfig;

    use crate::components::WorkloadActionDialogState;
    use crate::theme::{AccentColor, OrbitTheme, SemanticColorsPreference, UiStyle};

    let theme = OrbitTheme::resolve(
        ThemeMode::Dark,
        UiStyle::Flat,
        AccentColor::Blue,
        SemanticColorsPreference::default(),
        WindowAppearance::Dark,
    );
    let (command_tx, _command_rx) = tokio::sync::mpsc::unbounded_channel();

    let opened = cx.update(|cx| {
        orbit_ui::init(cx);
        crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
        cx.set_global(theme.clone());
        crate::test_harness::open_test_window(gpui::WindowOptions::default(), cx, move |window, cx| {
            let config = OrbitConfig::default();
            cx.new(|cx| crate::OrbitShell::new_inner(&config, command_tx, None, window, cx))
        })
    });
    let Ok((window, shell_view)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            shell_view.update(cx, |shell, cx| {
                shell.state.active_cluster_id = Some("ctx-1".to_string());
                let _ = shell.resources.deployments.begin_load_for_cluster("ctx-1");
                let _ = shell.resources.deployments.apply_loaded(
                    "ctx-1",
                    shell.resources.deployments.generation,
                    vec![sample_deployment("default", "api", 2)],
                );

                shell.open_scale_modal("Deployment", "default", "api", 2, window, cx);
                assert!(shell.workload_action_modal.is_open());
                if let WorkloadActionDialogState::Scale(scale) =
                    &mut shell.workload_action_modal.dialog
                {
                    scale.set_input_value("5");
                }
                shell.submit_workload_action_modal(cx);

                assert!(!shell.workload_action_modal.is_open());
                assert_eq!(shell.resources.deployments.deployments[0].replicas.desired, 5);
                assert_eq!(
                    shell
                        .resources
                        .deployments
                        .table
                        .pending_row_action("default/api"),
                    Some(PendingMutationKind::Scale)
                );

                shell.trigger_cronjob_now("default", "nightly", cx);
                assert_eq!(
                    shell
                        .resources
                        .cronjobs
                        .table
                        .pending_row_action("default/nightly"),
                    Some(PendingMutationKind::TriggerCronJob)
                );
            });
        });
    });
}

#[test]
fn test_settling_background_mutation_does_not_close_or_corrupt_unrelated_modal() {
    use crate::shell::coordinator::apply_workload_action_event;

    let mut resources = WorkspaceResourcesState::default();
    let _ = resources.deployments.begin_load_for_cluster("ctx-1");
    resources.apply_optimistic_scale("ctx-1", "Deployment", "default", "web", 4);

    // User opens a new modal for a different Deployment while `web` is still in flight
    let mut modal = WorkloadActionModalState::default();
    modal.open_scale("ctx-1", "Deployment", "default", "api", 2);
    let mut toast = ActionToastState::default();
    let mut drawer = ResourceDrawerState::default();

    let _ = apply_workload_action_event(
        Some("ctx-1"),
        &mut modal,
        &mut toast,
        &mut drawer,
        &mut resources,
        &ClusterBridgeEvent::WorkloadActionFailed {
            cluster_id: "ctx-1".to_string(),
            action: WorkloadActionKind::Scale,
            kind: "Deployment".to_string(),
            namespace: "default".to_string(),
            name: "web".to_string(),
            message: "forbidden".to_string(),
        },
    );

    assert!(modal.is_open(), "unrelated open modal must remain open");
    if let crate::components::WorkloadActionDialogState::Scale(scale) = &modal.dialog {
        assert_eq!(scale.error, None);
    } else {
        panic!("expected unrelated Scale modal to remain intact");
    }
    assert_eq!(
        resources.deployments.table.pending_row_action("default/web"),
        None
    );

    // Switching clusters via begin_load_for_cluster clears pending rows & optimistic map
    resources.apply_optimistic_status_action(
        "ctx-1",
        "Deployment",
        "default",
        "api",
        PendingMutationKind::Delete,
    );
    let _ = resources.deployments.begin_load_for_cluster("ctx-2");
    assert_eq!(
        resources.deployments.table.pending_row_action("default/api"),
        None
    );
    let _ = resources.begin_watch_session();
    assert!(resources.optimistic.is_empty());
}

#[test]
fn test_optimistic_settings_tracks_and_rolls_back_all_targets() {
    use orbit_core::config::{NotificationPreferences, ProxySettings};
    use std::collections::HashMap;

    let mut state = OptimisticSettingsState::default();

    // Rapid double edit on MaxLogFiles preserves first confirmed snapshot (10)
    state.begin_max_log_files(10);
    state.begin_max_log_files(20);
    assert!(state.is_pending(SettingsSaveTarget::MaxLogFiles));
    assert_eq!(state.rollback_max_log_files(), None);
    assert!(state.is_pending(SettingsSaveTarget::MaxLogFiles));
    assert_eq!(state.rollback_max_log_files(), Some(10));
    assert!(!state.is_pending(SettingsSaveTarget::MaxLogFiles));

    // All other targets track & roll back cleanly
    state.begin_custom_kubeconfig_paths(vec!["/a.yaml".to_string()]);
    assert_eq!(
        state.rollback_custom_kubeconfig_paths(),
        Some(vec!["/a.yaml".to_string()])
    );

    state.begin_auto_check_updates(true);
    assert_eq!(state.rollback_auto_check_updates(), Some(true));

    state.begin_launch_on_startup(false);
    assert_eq!(state.rollback_launch_on_startup(), Some(false));

    state.begin_close_to_tray(true);
    assert_eq!(state.rollback_close_to_tray(), Some(true));

    state.begin_default_terminal_shell("pwsh.exe".to_string());
    assert_eq!(
        state.rollback_default_terminal_shell(),
        Some("pwsh.exe".to_string())
    );

    let prev_notif = NotificationPreferences::default();
    state.begin_notification_preferences(prev_notif.clone());
    assert_eq!(state.rollback_notification_preferences(), Some(prev_notif));

    let prev_proxy = ProxySettings::default();
    state.begin_proxy_settings(prev_proxy.clone());
    assert_eq!(state.rollback_proxy_settings(), Some(prev_proxy));

    let mut prev_shortcuts = HashMap::new();
    prev_shortcuts.insert("open_settings".to_string(), "ctrl-,".to_string());
    state.begin_keyboard_shortcuts(prev_shortcuts.clone());
    assert_eq!(state.rollback_keyboard_shortcuts(), Some(prev_shortcuts));

    assert!(!state.has_any_pending());
}

#[test]
fn test_optimistic_settings_mono_font_family_coalescing_and_rollback() {
    let mut state = OptimisticSettingsState::default();

    state.begin_mono_font_family("".to_string());
    state.begin_mono_font_family("JetBrains Mono".to_string());
    assert!(state.is_pending(SettingsSaveTarget::MonoFontFamily));

    // First settlement decrements in-flight count without rolling back yet
    assert_eq!(state.rollback_mono_font_family(), None);
    assert!(state.is_pending(SettingsSaveTarget::MonoFontFamily));

    // Final settlement restores the initial confirmed value
    assert_eq!(state.rollback_mono_font_family(), Some(String::new()));
    assert!(!state.is_pending(SettingsSaveTarget::MonoFontFamily));
}

#[test]
fn test_concurrent_scale_and_image_update_selective_rollback_via_coordinator() {
    use crate::shell::coordinator::apply_workload_action_event;

    let mut resources = WorkspaceResourcesState::default();
    let _ = resources.deployments.begin_load_for_cluster("ctx-1");
    let _ = resources.deployments.apply_loaded(
        "ctx-1",
        resources.deployments.generation,
        vec![sample_deployment("default", "api", 2)],
    );
    let mut modal = WorkloadActionModalState::default();
    let mut toast = ActionToastState::default();
    let mut drawer = ResourceDrawerState::default();

    resources.apply_optimistic_scale("ctx-1", "Deployment", "default", "api", 5);
    resources.apply_optimistic_image_update(
        "ctx-1",
        "Deployment",
        "default",
        "api",
        "web",
        "nginx:1.27",
    );

    let _ = apply_workload_action_event(
        Some("ctx-1"),
        &mut modal,
        &mut toast,
        &mut drawer,
        &mut resources,
        &ClusterBridgeEvent::WorkloadActionSucceeded {
            cluster_id: "ctx-1".to_string(),
            action: WorkloadActionKind::Scale,
            kind: "Deployment".to_string(),
            namespace: "default".to_string(),
            name: "api".to_string(),
            message: "scaled".to_string(),
        },
    );
    assert_eq!(resources.deployments.deployments[0].replicas.desired, 5);
    assert_eq!(
        resources.deployments.deployments[0].images,
        vec!["nginx:1.27".to_string()]
    );
    assert_eq!(
        resources.deployments.table.pending_row_action("default/api"),
        Some(PendingMutationKind::UpdateImage)
    );

    let _ = apply_workload_action_event(
        Some("ctx-1"),
        &mut modal,
        &mut toast,
        &mut drawer,
        &mut resources,
        &ClusterBridgeEvent::WorkloadActionFailed {
            cluster_id: "ctx-1".to_string(),
            action: WorkloadActionKind::UpdateImage,
            kind: "Deployment".to_string(),
            namespace: "default".to_string(),
            name: "api".to_string(),
            message: "invalid image".to_string(),
        },
    );
    assert_eq!(resources.deployments.deployments[0].replicas.desired, 5);
    assert_eq!(
        resources.deployments.deployments[0].images,
        vec!["nginx:1.25".to_string()]
    );
    assert_eq!(
        resources.deployments.deployments[0].containers[0].image,
        "nginx:1.25"
    );
    assert_eq!(
        resources.deployments.table.pending_row_action("default/api"),
        None
    );
    assert!(resources.optimistic.is_empty());
}

#[test]
fn test_concurrent_scale_failure_does_not_corrupt_inflight_image_update_or_pending_indicator() {
    use crate::shell::coordinator::apply_workload_action_event;

    let mut resources = WorkspaceResourcesState::default();
    let _ = resources.deployments.begin_load_for_cluster("ctx-1");
    let _ = resources.deployments.apply_loaded(
        "ctx-1",
        resources.deployments.generation,
        vec![sample_deployment("default", "api", 2)],
    );
    let mut modal = WorkloadActionModalState::default();
    let mut toast = ActionToastState::default();
    let mut drawer = ResourceDrawerState::default();

    resources.apply_optimistic_scale("ctx-1", "Deployment", "default", "api", 5);
    resources.apply_optimistic_image_update(
        "ctx-1",
        "Deployment",
        "default",
        "api",
        "web",
        "nginx:1.27",
    );

    let _ = apply_workload_action_event(
        Some("ctx-1"),
        &mut modal,
        &mut toast,
        &mut drawer,
        &mut resources,
        &ClusterBridgeEvent::WorkloadActionFailed {
            cluster_id: "ctx-1".to_string(),
            action: WorkloadActionKind::Scale,
            kind: "Deployment".to_string(),
            namespace: "default".to_string(),
            name: "api".to_string(),
            message: "forbidden".to_string(),
        },
    );
    assert_eq!(resources.deployments.deployments[0].replicas.desired, 2);
    assert_eq!(
        resources.deployments.deployments[0].images,
        vec!["nginx:1.27".to_string()]
    );
    assert_eq!(
        resources.deployments.table.pending_row_action("default/api"),
        Some(PendingMutationKind::UpdateImage)
    );

    let _ = apply_workload_action_event(
        Some("ctx-1"),
        &mut modal,
        &mut toast,
        &mut drawer,
        &mut resources,
        &ClusterBridgeEvent::WorkloadActionSucceeded {
            cluster_id: "ctx-1".to_string(),
            action: WorkloadActionKind::UpdateImage,
            kind: "Deployment".to_string(),
            namespace: "default".to_string(),
            name: "api".to_string(),
            message: "updated".to_string(),
        },
    );
    assert_eq!(resources.deployments.deployments[0].replicas.desired, 2);
    assert_eq!(
        resources.deployments.deployments[0].images,
        vec!["nginx:1.27".to_string()]
    );
    assert_eq!(
        resources.deployments.table.pending_row_action("default/api"),
        None
    );
    assert!(resources.optimistic.is_empty());
}

#[test]
fn test_concurrent_delete_and_scale_pending_row_transitions_and_non_optimistic_action_isolation() {
    use crate::shell::coordinator::apply_workload_action_event;

    let mut resources = WorkspaceResourcesState::default();
    let _ = resources.deployments.begin_load_for_cluster("ctx-1");
    let _ = resources.deployments.apply_loaded(
        "ctx-1",
        resources.deployments.generation,
        vec![sample_deployment("default", "api", 2)],
    );
    let mut modal = WorkloadActionModalState::default();
    let mut toast = ActionToastState::default();
    let mut drawer = ResourceDrawerState::default();

    resources.apply_optimistic_scale("ctx-1", "Deployment", "default", "api", 5);
    resources.apply_optimistic_status_action(
        "ctx-1",
        "Deployment",
        "default",
        "api",
        PendingMutationKind::Delete,
    );
    assert_eq!(
        resources.deployments.table.pending_row_action("default/api"),
        Some(PendingMutationKind::Delete)
    );

    let _ = apply_workload_action_event(
        Some("ctx-1"),
        &mut modal,
        &mut toast,
        &mut drawer,
        &mut resources,
        &ClusterBridgeEvent::WorkloadActionFailed {
            cluster_id: "ctx-1".to_string(),
            action: WorkloadActionKind::Rollback,
            kind: "Deployment".to_string(),
            namespace: "default".to_string(),
            name: "api".to_string(),
            message: "no revision".to_string(),
        },
    );
    assert_eq!(resources.deployments.deployments[0].replicas.desired, 5);
    assert_eq!(
        resources.deployments.table.pending_row_action("default/api"),
        Some(PendingMutationKind::Delete)
    );

    let _ = apply_workload_action_event(
        Some("ctx-1"),
        &mut modal,
        &mut toast,
        &mut drawer,
        &mut resources,
        &ClusterBridgeEvent::WorkloadActionFailed {
            cluster_id: "ctx-1".to_string(),
            action: WorkloadActionKind::Delete,
            kind: "Deployment".to_string(),
            namespace: "default".to_string(),
            name: "api".to_string(),
            message: "forbidden".to_string(),
        },
    );
    assert_eq!(resources.deployments.deployments[0].replicas.desired, 5);
    assert_eq!(
        resources.deployments.table.pending_row_action("default/api"),
        Some(PendingMutationKind::Scale)
    );

    let _ = apply_workload_action_event(
        Some("ctx-1"),
        &mut modal,
        &mut toast,
        &mut drawer,
        &mut resources,
        &ClusterBridgeEvent::WorkloadActionFailed {
            cluster_id: "ctx-1".to_string(),
            action: WorkloadActionKind::Scale,
            kind: "Deployment".to_string(),
            namespace: "default".to_string(),
            name: "api".to_string(),
            message: "forbidden".to_string(),
        },
    );
    assert_eq!(resources.deployments.deployments[0].replicas.desired, 2);
    assert_eq!(
        resources.deployments.table.pending_row_action("default/api"),
        None
    );
    assert!(resources.optimistic.is_empty());
}

#[test]
fn test_bulk_scale_failure_does_not_clobber_concurrent_inline_image_update() {
    use crate::shell::coordinator::apply_workload_action_event;

    let mut resources = WorkspaceResourcesState::default();
    let _ = resources.deployments.begin_load_for_cluster("ctx-1");
    let _ = resources.deployments.apply_loaded(
        "ctx-1",
        resources.deployments.generation,
        vec![sample_deployment("default", "api", 2)],
    );
    let mut modal = WorkloadActionModalState::default();
    let mut toast = ActionToastState::default();
    let mut drawer = ResourceDrawerState::default();

    resources.apply_optimistic_image_update(
        "ctx-1",
        "Deployment",
        "default",
        "api",
        "web",
        "nginx:1.27",
    );
    resources.apply_optimistic_scale("ctx-1", "Deployment", "default", "api", 5);

    let api_target = BulkActionTarget {
        kind: None,
        namespace: Some("default".to_string()),
        name: "api".to_string(),
    };
    let _ = apply_workload_action_event(
        Some("ctx-1"),
        &mut modal,
        &mut toast,
        &mut drawer,
        &mut resources,
        &ClusterBridgeEvent::BulkWorkloadActionCompleted {
            cluster_id: "ctx-1".to_string(),
            kind: "Deployment".to_string(),
            action: BulkWorkloadActionKind::Scale { replicas: 5 },
            targets: vec![api_target.clone()],
            failed_targets: vec![api_target],
            succeeded: 0,
            failed: 1,
            first_error: Some("quota exceeded".to_string()),
        },
    );
    assert_eq!(resources.deployments.deployments[0].replicas.desired, 2);
    assert_eq!(
        resources.deployments.deployments[0].images,
        vec!["nginx:1.27".to_string()]
    );
    assert_eq!(
        resources.deployments.table.pending_row_action("default/api"),
        Some(PendingMutationKind::UpdateImage)
    );

    let _ = apply_workload_action_event(
        Some("ctx-1"),
        &mut modal,
        &mut toast,
        &mut drawer,
        &mut resources,
        &ClusterBridgeEvent::WorkloadActionFailed {
            cluster_id: "ctx-1".to_string(),
            action: WorkloadActionKind::UpdateImage,
            kind: "Deployment".to_string(),
            namespace: "default".to_string(),
            name: "api".to_string(),
            message: "invalid image".to_string(),
        },
    );
    assert_eq!(
        resources.deployments.deployments[0].images,
        vec!["nginx:1.25".to_string()]
    );
    assert_eq!(resources.deployments.deployments[0].replicas.desired, 2);
    assert_eq!(
        resources.deployments.table.pending_row_action("default/api"),
        None
    );
    assert!(resources.optimistic.is_empty());
}
