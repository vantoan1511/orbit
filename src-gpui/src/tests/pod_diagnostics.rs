use orbit_core::kubernetes::diagnostics::{
    ContainerDiagnostic, DiagnosticSeverity, PodDiagnostics, RelatedResourceRef,
    RelationshipGroup, ResourceContextSnapshot,
};

use super::*;
use crate::components::resource_drawer::{
    MAX_DRAWER_HISTORY, ResourceDrawerState, ResourceDrawerTabId, ResourceDrawerTarget,
    format_back_button_label, resource_drawer_target_for_related_ref,
};
use crate::state::ClusterBridgeCommand;

fn sample_snapshot(kind: &str, ns: &str, name: &str) -> ResourceContextSnapshot {
    ResourceContextSnapshot {
        kind: kind.to_string(),
        namespace: ns.to_string(),
        name: name.to_string(),
        diagnostics: None,
        relationships: Vec::new(),
        truncated_pod_count: 0,
        partial_warnings: Vec::new(),
    }
}

#[test]
fn test_drawer_context_generation_drops_stale_responses() {
    let mut drawer = ResourceDrawerState::default();
    let pod_a = ResourceDrawerTarget::Pod {
        name: "pod-a".to_string(),
        namespace: "prod".to_string(),
    };
    let pod_b = ResourceDrawerTarget::Pod {
        name: "pod-b".to_string(),
        namespace: "prod".to_string(),
    };

    drawer.open_or_switch(Some("c1"), pod_a, ResourceDrawerTabId::Overview);
    let cmd_a = drawer.ensure_context_loaded(Some("c1"));
    let Some(ClusterBridgeCommand::LoadResourceContext {
        generation: gen_a, ..
    }) = cmd_a
    else {
        panic!("expected LoadResourceContext for pod-a");
    };

    drawer.open_or_switch(Some("c1"), pod_b, ResourceDrawerTabId::Overview);
    let cmd_b = drawer.ensure_context_loaded(Some("c1"));
    let Some(ClusterBridgeCommand::LoadResourceContext {
        generation: gen_b, ..
    }) = cmd_b
    else {
        panic!("expected LoadResourceContext for pod-b");
    };
    assert_ne!(gen_a, gen_b);

    let applied_stale = drawer.apply_context_loaded(
        "c1",
        gen_a,
        "Pod",
        "prod",
        "pod-a",
        sample_snapshot("Pod", "prod", "pod-a"),
    );
    assert!(!applied_stale);
    assert_eq!(drawer.context_status, DrawerContextLoadStatus::Loading);

    let applied_fresh = drawer.apply_context_loaded(
        "c1",
        gen_b,
        "Pod",
        "prod",
        "pod-b",
        sample_snapshot("Pod", "prod", "pod-b"),
    );
    assert!(applied_fresh);
    assert_eq!(drawer.context_status, DrawerContextLoadStatus::Loaded);
    assert_eq!(
        drawer.context_snapshot.as_ref().map(|s| s.name.as_str()),
        Some("pod-b")
    );
}

#[test]
fn test_drawer_relationship_history_push_back_and_cap() {
    let mut drawer = ResourceDrawerState::default();
    let pod = ResourceDrawerTarget::Pod {
        name: "pod-1".to_string(),
        namespace: "prod".to_string(),
    };
    let svc = ResourceDrawerTarget::Service {
        name: "api-svc".to_string(),
        namespace: "prod".to_string(),
    };
    let ing = ResourceDrawerTarget::Ingress {
        name: "api-gw".to_string(),
        namespace: "prod".to_string(),
    };

    drawer.open_or_switch(Some("c1"), pod.clone(), ResourceDrawerTabId::Overview);
    drawer.navigate_to_related_target(Some("c1"), svc.clone());
    drawer.navigate_to_related_target(Some("c1"), ing);
    assert_eq!(drawer.history.len(), 2);
    assert!(drawer.navigated_via_relationship);

    let cmds = drawer.navigate_back(Some("c1"));
    assert!(!cmds.is_empty());
    assert_eq!(drawer.target.as_ref(), Some(&svc));
    assert_eq!(drawer.history.len(), 1);

    let cmds = drawer.navigate_back(Some("c1"));
    assert!(!cmds.is_empty());
    assert_eq!(drawer.target.as_ref(), Some(&pod));
    assert!(drawer.history.is_empty());
    assert!(!drawer.navigated_via_relationship);

    assert!(drawer.navigate_back(Some("c1")).is_empty());

    // Cap at MAX_DRAWER_HISTORY.
    for i in 0..(MAX_DRAWER_HISTORY + 5) {
        drawer.navigate_to_related_target(
            Some("c1"),
            ResourceDrawerTarget::ConfigMap {
                name: format!("cm-{i}"),
                namespace: "prod".to_string(),
            },
        );
    }
    assert_eq!(drawer.history.len(), MAX_DRAWER_HISTORY);

    // External open clears history.
    drawer.open_or_switch(Some("c1"), pod, ResourceDrawerTabId::Overview);
    assert!(drawer.history.is_empty());
    assert!(!drawer.navigated_via_relationship);
}

#[test]
fn test_related_resource_ref_maps_all_chain_kinds_and_rejects_empty() {
    let kinds = [
        "Pod",
        "Deployment",
        "ReplicaSet",
        "StatefulSet",
        "DaemonSet",
        "Job",
        "CronJob",
        "Service",
        "Ingress",
        "ConfigMap",
        "Secret",
        "PersistentVolumeClaim",
    ];
    for kind in kinds {
        let rel = RelatedResourceRef {
            kind: kind.to_string(),
            name: "res-1".to_string(),
            namespace: Some("prod".to_string()),
            group: RelationshipGroup::Targets,
            role_hint: None,
            status: None,
        };
        let target = resource_drawer_target_for_related_ref(&rel);
        assert!(target.is_some(), "expected target for kind {kind}");
    }

    let empty_name = RelatedResourceRef {
        kind: "Service".to_string(),
        name: "  ".to_string(),
        namespace: Some("prod".to_string()),
        group: RelationshipGroup::Upstream,
        role_hint: None,
        status: None,
    };
    assert!(resource_drawer_target_for_related_ref(&empty_name).is_none());

    let empty_ns = RelatedResourceRef {
        kind: "ConfigMap".to_string(),
        name: "cfg".to_string(),
        namespace: None,
        group: RelationshipGroup::ConfigAndStorage,
        role_hint: None,
        status: None,
    };
    assert!(resource_drawer_target_for_related_ref(&empty_ns).is_none());
}

#[test]
fn test_bridge_command_load_resource_context_is_read_only() {
    let cmd = ClusterBridgeCommand::LoadResourceContext {
        cluster_id: "c1".to_string(),
        generation: 1,
        kind: "Pod".to_string(),
        namespace: "prod".to_string(),
        name: "api-1".to_string(),
    };
    assert!(cmd.mutation_cluster_id().is_none());
}

#[test]
fn test_should_show_diagnostics_card_only_for_unhealthy_or_restarted() {
    let healthy = PodDiagnostics {
        is_unhealthy_or_restarted: false,
        severity: DiagnosticSeverity::Info,
        headline: "Healthy".to_string(),
        containers: Vec::new(),
        failing_probes: Vec::new(),
        condition_issues: Vec::new(),
        recent_warnings: Vec::new(),
        total_warning_count: 0,
        primary_previous_logs_container: None,
    };
    assert!(!should_show_diagnostics_card(&healthy));

    let unhealthy = PodDiagnostics {
        is_unhealthy_or_restarted: true,
        severity: DiagnosticSeverity::Critical,
        headline: "api: CrashLoopBackOff".to_string(),
        ..healthy
    };
    assert!(should_show_diagnostics_card(&unhealthy));
}

#[test]
fn test_format_container_termination_summary_includes_reason_exit_code_and_age() {
    let c = ContainerDiagnostic {
        name: "api".to_string(),
        is_init: false,
        ready: false,
        started: Some(false),
        restart_count: 5,
        current_state: "CrashLoopBackOff".to_string(),
        waiting_reason: Some("CrashLoopBackOff".to_string()),
        waiting_message: None,
        current_termination_reason: None,
        current_exit_code: None,
        last_termination_reason: Some("OOMKilled".to_string()),
        last_exit_code: Some(137),
        last_signal: Some(9),
        last_termination_message: None,
        last_finished_age: Some("2m".to_string()),
        has_previous_logs: true,
    };
    assert_eq!(
        format_container_termination_summary(&c).as_deref(),
        Some("OOMKilled · Exit 137 · 2m ago")
    );
}

#[test]
fn test_group_relationships_orders_upstream_ownership_targets_config() {
    let mk = |group: RelationshipGroup, kind: &str, name: &str| RelatedResourceRef {
        kind: kind.to_string(),
        name: name.to_string(),
        namespace: Some("prod".to_string()),
        group,
        role_hint: None,
        status: None,
    };
    let rels = vec![
        mk(RelationshipGroup::ConfigAndStorage, "ConfigMap", "app-cfg"),
        mk(RelationshipGroup::Targets, "Pod", "api-1"),
        mk(RelationshipGroup::Ownership, "Deployment", "api"),
        mk(RelationshipGroup::Upstream, "Service", "api-svc"),
    ];
    let grouped = group_relationships(&rels);
    let order: Vec<RelationshipGroup> = grouped.iter().map(|(g, _)| *g).collect();
    assert_eq!(
        order,
        vec![
            RelationshipGroup::Upstream,
            RelationshipGroup::Ownership,
            RelationshipGroup::Targets,
            RelationshipGroup::ConfigAndStorage,
        ]
    );
}

#[test]
fn test_back_button_label_formats_kind_and_name() {
    assert_eq!(
        format_back_button_label("Service", "api-svc"),
        "Back: Service/api-svc"
    );
    let long = format_back_button_label("Pod", "api-server-very-long-deployment-hash-xyz123");
    assert!(long.starts_with("Back: Pod/"));
    assert!(long.ends_with('…'));
}

fn open_test_shell_with_rx(
    cx: &mut gpui::TestAppContext,
) -> (
    gpui::AnyWindowHandle,
    gpui::Entity<crate::OrbitShell>,
    tokio::sync::mpsc::UnboundedReceiver<ClusterBridgeCommand>,
) {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let config = orbit_core::config::OrbitConfig::default();
    let mut shell_entity: Option<gpui::Entity<crate::OrbitShell>> = None;
    let opened = cx.update(|cx| {
        gpui::init(cx);
        orbit_ui::init(cx);
        let theme = crate::theme::OrbitTheme::from_config(&config, gpui::WindowAppearance::Dark);
        cx.set_global(theme.clone());
        crate::theme::kit_bridge::sync_kit_theme(&theme, cx);
        gpui::open_window(gpui::WindowOptions::default(), cx, |window, cx| {
            let shell = cx.new(|cx| crate::OrbitShell::new_inner(&config, tx, None, window, cx));
            shell_entity = Some(shell.clone());
            cx.new(|cx| orbit_ui::OverlayRoot::new(shell, window, cx))
        })
    });
    let Ok((window, _root)) = opened else {
        panic!("failed to open OrbitShell test window");
    };
    let Some(shell) = shell_entity else {
        panic!("expected OrbitShell entity");
    };
    (window, shell, rx)
}

#[gpui::test]
fn test_open_pod_previous_logs_configures_previous_flag_and_container(cx: &mut gpui::TestAppContext) {
    let (_window, shell_entity, mut rx) = open_test_shell_with_rx(cx);

    cx.update(|cx| {
        shell_entity.update(cx, |shell, cx| {
            shell.state.active_cluster_id = Some("c1".to_string());
            shell.open_pod_previous_logs("prod", "api-1", Some("api".to_string()), cx);
        });
    });

    let mut found_previous_stream = false;
    while let Ok(cmd) = rx.try_recv() {
        if let ClusterBridgeCommand::StartLogStream {
            namespace,
            workload_kind,
            workload_name,
            container_filter,
            previous,
            ..
        } = cmd
        {
            assert_eq!(namespace, "prod");
            assert_eq!(workload_kind, "Pod");
            assert_eq!(workload_name, "api-1");
            assert_eq!(container_filter.as_deref(), Some("api"));
            assert!(previous);
            found_previous_stream = true;
        }
    }
    assert!(found_previous_stream, "expected StartLogStream with previous=true");
}

#[gpui::test]
fn test_navigate_to_uncached_related_target_dispatches_loader_and_keeps_drawer_open(
    cx: &mut gpui::TestAppContext,
) {
    let (_window, shell_entity, mut rx) = open_test_shell_with_rx(cx);

    cx.update(|cx| {
        shell_entity.update(cx, |shell, cx| {
            shell.state.active_cluster_id = Some("c1".to_string());
            shell.open_resource_drawer(
                ResourceDrawerTarget::Pod {
                    name: "api-1".to_string(),
                    namespace: "prod".to_string(),
                },
                ResourceDrawerTabId::Overview,
                cx,
            );
            // Drain initial Pod commands.
            while rx.try_recv().is_ok() {}

            shell.navigate_drawer_to_related_target(
                ResourceDrawerTarget::Service {
                    name: "api-svc".to_string(),
                    namespace: "prod".to_string(),
                },
                cx,
            );
            shell.reconcile_drawer_target_exists();
            assert!(shell.drawer.is_open);
            assert!(shell.drawer.navigated_via_relationship);
            assert_eq!(
                shell.drawer.back_button_label().as_deref(),
                Some("Back: Pod/api-1")
            );
        });
    });

    let mut saw_load_services = false;
    let mut saw_load_context = false;
    let mut saw_load_events = false;
    while let Ok(cmd) = rx.try_recv() {
        match cmd {
            ClusterBridgeCommand::LoadServices { .. } => saw_load_services = true,
            ClusterBridgeCommand::LoadResourceContext { kind, name, .. }
                if kind == "Service" && name == "api-svc" =>
            {
                saw_load_context = true;
            }
            ClusterBridgeCommand::LoadResourceEvents { .. } => saw_load_events = true,
            _ => {}
        }
    }
    assert!(saw_load_services, "expected LoadServices for uncached target");
    assert!(saw_load_context, "expected LoadResourceContext for Service/api-svc");
    assert!(saw_load_events, "expected LoadResourceEvents for Service/api-svc");
}

#[gpui::test]
fn test_dangling_configmap_reference_keeps_drawer_open_with_back_label(
    cx: &mut gpui::TestAppContext,
) {
    let (_window, shell_entity, _rx) = open_test_shell_with_rx(cx);

    cx.update(|cx| {
        shell_entity.update(cx, |shell, cx| {
            shell.state.active_cluster_id = Some("c1".to_string());
            shell.resources.configmaps.status = crate::state::ConfigMapsLoadStatus::Loaded;
            shell.open_resource_drawer(
                ResourceDrawerTarget::Pod {
                    name: "api-1".to_string(),
                    namespace: "prod".to_string(),
                },
                ResourceDrawerTabId::Overview,
                cx,
            );
            shell.navigate_drawer_to_related_target(
                ResourceDrawerTarget::ConfigMap {
                    name: "missing-cfg".to_string(),
                    namespace: "prod".to_string(),
                },
                cx,
            );
            shell.reconcile_drawer_target_exists();
            assert!(shell.drawer.is_open);
            assert_eq!(
                shell.drawer.back_button_label().as_deref(),
                Some("Back: Pod/api-1")
            );
        });
    });
}

#[gpui::test]
fn test_rbac_cross_drawer_navigation_and_cluster_scoped_fallback(cx: &mut gpui::TestAppContext) {
    let (_window, shell_entity, mut rx) = open_test_shell_with_rx(cx);

    cx.update(|cx| {
        shell_entity.update(cx, |shell, cx| {
            shell.state.active_cluster_id = Some("c1".to_string());
            shell.open_resource_drawer(
                ResourceDrawerTarget::RoleBinding {
                    name: "ops-edit".to_string(),
                    namespace: "prod".to_string(),
                },
                ResourceDrawerTabId::Overview,
                cx,
            );
            while rx.try_recv().is_ok() {}

            shell.navigate_drawer_to_related_target(
                ResourceDrawerTarget::ClusterRole {
                    name: "view".to_string(),
                },
                cx,
            );
            shell.reconcile_drawer_target_exists();
            assert!(shell.drawer.is_open);
            assert!(shell.drawer.navigated_via_relationship);
            assert_eq!(
                shell.drawer.back_button_label().as_deref(),
                Some("Back: RoleBinding/ops-edit")
            );

            // Once ClusterRoles finishes loading without the target, the drawer stays open
            // in not-found fallback mode with the Back button intact.
            shell.resources.list_views.cluster_roles.status =
                crate::state::ClusterRolesLoadStatus::Loaded;
            shell.reconcile_drawer_target_exists();
            assert!(shell.drawer.is_open);
            assert_eq!(
                shell.drawer.back_button_label().as_deref(),
                Some("Back: RoleBinding/ops-edit")
            );
        });
    });

    let mut saw_load_cluster_roles = false;
    while let Ok(cmd) = rx.try_recv() {
        if matches!(cmd, ClusterBridgeCommand::LoadClusterRoles { .. }) {
            saw_load_cluster_roles = true;
        }
    }
    assert!(
        saw_load_cluster_roles,
        "expected LoadClusterRoles for uncached ClusterRole target"
    );
}
