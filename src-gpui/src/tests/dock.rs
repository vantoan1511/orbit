use std::collections::HashMap;

use crate::components::ResourceDrawerTarget;
use crate::navigation::{LogsTabTarget, WorkspaceTab, WorkspaceView};
use crate::shell::coordinator::LogBridgeApplyOutcome;
use crate::shell::dock::{
    PaneCloseScope, SplitDirection, SplitTree, log_event_affects_visible_tabs,
    watch_update_affects_visible_views,
};
use crate::state::{TabDropPosition, WatchResourceKind};

#[test]
fn test_split_right_and_down_on_split_tree_moves_active_tab_and_preserves_siblings() {
    let t_pods = WorkspaceTab::View(WorkspaceView::Pods);
    let t_deploys = WorkspaceTab::View(WorkspaceView::Deployments);
    let t_services = WorkspaceTab::View(WorkspaceView::Services);
    let mut tree = SplitTree::from_tabs(
        &[t_pods.clone(), t_deploys.clone(), t_services.clone()],
        Some(&t_services),
    );
    let root_pane = tree.first_pane_id().expect("root pane");

    let right_pane = tree
        .split_pane_moving_active(root_pane, SplitDirection::Right)
        .expect("right split should move active Services tab");
    assert_ne!(right_pane, root_pane);
    assert_eq!(tree.pane_count(), 2);

    // Split root_pane down to move active Deployments tab into a third pane.
    let down_pane = tree
        .split_pane_moving_active(root_pane, SplitDirection::Down)
        .expect("down split should move active Deployments tab");
    assert_ne!(down_pane, root_pane);
    assert_ne!(down_pane, right_pane);
    assert_eq!(tree.pane_count(), 3);

    let visible = tree.visible_tabs();
    assert_eq!(visible.len(), 3);
    assert!(visible.contains(&t_pods));
    assert!(visible.contains(&t_services));
    assert!(visible.contains(&t_deploys));
}

#[test]
fn test_closing_last_tab_in_split_pane_auto_collapses_tree_and_reconciles_focused_pane() {
    let t_pods = WorkspaceTab::View(WorkspaceView::Pods);
    let t_events = WorkspaceTab::View(WorkspaceView::Events);
    let mut tree = SplitTree::from_tabs(&[t_pods.clone(), t_events.clone()], Some(&t_events));
    let left_pane = tree.first_pane_id().expect("left pane");

    let right_pane = tree
        .split_pane_moving_active(left_pane, SplitDirection::Right)
        .expect("right pane");
    assert_eq!(tree.reconcile_focused_pane(Some(right_pane)), Some(right_pane));

    assert!(tree.remove_tab(&t_events));
    assert!(tree.find_pane(right_pane).is_none());
    assert_eq!(tree.pane_count(), 1);
    assert_eq!(tree.reconcile_focused_pane(Some(right_pane)), Some(left_pane));
}

#[test]
fn test_remove_tab_flattens_nested_same_axis_split() {
    use crate::shell::dock::SplitNode;

    let t_a = WorkspaceTab::View(WorkspaceView::Pods);
    let t_b = WorkspaceTab::View(WorkspaceView::Deployments);
    let t_c = WorkspaceTab::View(WorkspaceView::Services);
    let t_d = WorkspaceTab::View(WorkspaceView::Nodes);
    let mut tree = SplitTree::from_tabs(std::slice::from_ref(&t_a), Some(&t_a));
    let pane_a = tree.first_pane_id().expect("pane a");

    // Build H(V(H(A, D), B), C).
    let pane_c = tree.split_pane_with_new_tab(pane_a, SplitDirection::Right, t_c.clone());
    let _pane_b = tree.split_pane_with_new_tab(pane_a, SplitDirection::Down, t_b.clone());
    let pane_d = tree.split_pane_with_new_tab(pane_a, SplitDirection::Right, t_d.clone());

    // Removing B collapses V(H(A, D), B) -> H(A, D), which must flatten into H(A, D, C).
    assert!(tree.remove_tab(&t_b));
    let Some(SplitNode::Split { children, .. }) = tree.root() else {
        panic!("expected root split");
    };
    assert_eq!(children.len(), 3);
    assert_eq!(
        children
            .iter()
            .filter_map(|c| match c {
                SplitNode::Leaf(leaf) => Some(leaf.id),
                SplitNode::Split { .. } => None,
            })
            .collect::<Vec<_>>(),
        vec![pane_a, pane_d, pane_c]
    );
}

#[test]
fn test_split_pane_with_new_tab_creates_sibling_and_falls_back_if_anchor_missing() {
    let t_pods = WorkspaceTab::View(WorkspaceView::Pods);
    let t_deploys = WorkspaceTab::View(WorkspaceView::Deployments);
    let t_events = WorkspaceTab::View(WorkspaceView::Events);
    let mut tree = SplitTree::from_tabs(std::slice::from_ref(&t_pods), Some(&t_pods));
    let left_pane = tree.first_pane_id().expect("left pane");

    let right_pane = tree.split_pane_with_new_tab(left_pane, SplitDirection::Right, t_deploys.clone());
    assert_ne!(right_pane, left_pane);
    assert_eq!(tree.pane_count(), 2);
    assert_eq!(tree.visible_tabs(), vec![t_pods, t_deploys]);

    // Missing anchor falls back cleanly to adding the tab to an existing pane.
    let missing_anchor = crate::shell::dock::PaneId(9999);
    let fallback_pane =
        tree.split_pane_with_new_tab(missing_anchor, SplitDirection::Down, t_events.clone());
    assert!(tree.find_pane(fallback_pane).is_some());
    assert_eq!(tree.pane_count(), 2);
    assert!(tree.all_tabs_in_tree_order().contains(&t_events));
}

#[test]
fn test_reorder_tab_in_pane_updates_pane_order_and_active_index() {
    let t1 = WorkspaceTab::View(WorkspaceView::Pods);
    let t2 = WorkspaceTab::View(WorkspaceView::Deployments);
    let t3 = WorkspaceTab::View(WorkspaceView::Services);
    let mut tree = SplitTree::from_tabs(&[t1.clone(), t2.clone(), t3.clone()], Some(&t1));
    let pane = tree.first_pane_id().expect("pane");

    assert!(tree.reorder_tab_in_pane(pane, 0, 2, TabDropPosition::After));
    let leaf = tree.find_pane(pane).expect("pane leaf");
    assert_eq!(leaf.tabs, vec![t2, t3, t1.clone()]);
    assert_eq!(leaf.active_tab(), Some(&t1));
}

#[test]
fn test_resolve_pane_drop_zone_maps_edges_and_center() {
    use crate::shell::dock::{PaneDropZone, resolve_pane_drop_zone};

    assert_eq!(resolve_pane_drop_zone(10.0, 50.0, 0.0, 0.0, 100.0, 100.0), PaneDropZone::Left);
    assert_eq!(resolve_pane_drop_zone(90.0, 50.0, 0.0, 0.0, 100.0, 100.0), PaneDropZone::Right);
    assert_eq!(resolve_pane_drop_zone(50.0, 10.0, 0.0, 0.0, 100.0, 100.0), PaneDropZone::Top);
    assert_eq!(resolve_pane_drop_zone(50.0, 90.0, 0.0, 0.0, 100.0, 100.0), PaneDropZone::Bottom);
    assert_eq!(resolve_pane_drop_zone(50.0, 50.0, 0.0, 0.0, 100.0, 100.0), PaneDropZone::Center);
}

#[test]
fn test_move_tab_to_pane_zone_splits_all_sides_and_moves_to_center() {
    use crate::shell::dock::{PaneDropZone, SplitNode};

    let t_a = WorkspaceTab::View(WorkspaceView::Pods);
    let t_b = WorkspaceTab::View(WorkspaceView::Deployments);
    let t_c = WorkspaceTab::View(WorkspaceView::Services);
    let mut tree = SplitTree::from_tabs(&[t_a.clone(), t_b.clone(), t_c.clone()], Some(&t_a));
    let pane_a = tree.first_pane_id().expect("pane a");

    // Drag B to Left edge of pane A -> creates pane B to the left of pane A.
    let pane_b = tree
        .move_tab_to_pane_zone(&t_b, pane_a, PaneDropZone::Left)
        .expect("left split");
    assert_eq!(tree.pane_count(), 2);
    assert_eq!(tree.visible_tabs(), vec![t_b.clone(), t_a.clone()]);

    // Drag C to Bottom edge of pane B -> vertical split under B.
    let pane_c = tree
        .move_tab_to_pane_zone(&t_c, pane_b, PaneDropZone::Bottom)
        .expect("bottom split");
    assert_eq!(tree.pane_count(), 3);
    assert!(matches!(tree.root(), Some(SplitNode::Split { .. })));

    // Sole tab cannot be dragged onto its own pane.
    assert!(!tree.can_drop_tab_on_pane(&t_b, pane_b, PaneDropZone::Right));
    assert!(!tree.can_drop_tab_on_pane(&t_b, pane_b, PaneDropZone::Center));

    // Drag C to Center of pane A -> removes pane C (auto-collapse) and appends C to A.
    let dest = tree
        .move_tab_to_pane_zone(&t_c, pane_a, PaneDropZone::Center)
        .expect("center move");
    assert_eq!(dest, pane_a);
    assert!(tree.find_pane(pane_c).is_none());
    assert_eq!(tree.pane_count(), 2);
    assert_eq!(tree.find_pane(pane_a).expect("pane a").tabs, vec![t_a, t_c]);
}

#[test]
fn test_can_split_pane_requires_at_least_two_tabs() {
    let t_pods = WorkspaceTab::View(WorkspaceView::Pods);
    let t_deploys = WorkspaceTab::View(WorkspaceView::Deployments);
    let mut tree = SplitTree::from_tabs(&[t_pods], None);
    let pane = tree.first_pane_id().expect("pane");
    assert!(!tree.can_split_pane(pane));

    tree.add_tab_to_pane(Some(pane), t_deploys);
    assert!(tree.can_split_pane(pane));
}

#[test]
fn test_resolve_pane_close_action_targets_others_right_and_all() {
    let t1 = WorkspaceTab::View(WorkspaceView::Pods);
    let t2 = WorkspaceTab::View(WorkspaceView::Deployments);
    let t3 = WorkspaceTab::View(WorkspaceView::Services);
    let t4 = WorkspaceTab::View(WorkspaceView::Events);
    let mut tree = SplitTree::from_tabs(&[t1.clone(), t2.clone(), t3.clone(), t4.clone()], Some(&t4));
    let pane_a = tree.first_pane_id().expect("pane a");

    // Split t4 into pane_b so pane-scoped close targets only pane_a.
    let _pane_b = tree
        .split_pane_moving_active(pane_a, SplitDirection::Right)
        .expect("pane b");
    assert_eq!(tree.find_pane(pane_a).map(|l| l.tabs.len()), Some(3));

    assert_eq!(
        tree.close_targets_for_scope(pane_a, &t2, PaneCloseScope::Others),
        vec![t1.clone(), t3.clone()]
    );
    assert_eq!(
        tree.close_targets_for_scope(pane_a, &t1, PaneCloseScope::Right),
        vec![t2.clone(), t3.clone()]
    );
    assert_eq!(
        tree.close_targets_for_scope(pane_a, &t2, PaneCloseScope::All),
        vec![t1, t2, t3]
    );
}

#[test]
fn test_visible_views_and_log_event_routing_cover_all_split_panes() {
    let log_target = LogsTabTarget {
        kind: "Pod".to_string(),
        namespace: "default".to_string(),
        name: "api-0".to_string(),
    };
    let t_pods = WorkspaceTab::View(WorkspaceView::Pods);
    let t_logs = WorkspaceTab::Logs(log_target.clone());
    let mut tree = SplitTree::from_tabs(&[t_pods, t_logs], None);
    let left_pane = tree.first_pane_id().expect("left pane");
    tree.select_tab(&WorkspaceTab::Logs(log_target.clone()));
    tree.split_pane_moving_active(left_pane, SplitDirection::Right);

    let visible_tabs = tree.visible_tabs();
    let visible_views = tree.visible_views();
    assert_eq!(visible_views, vec![WorkspaceView::Pods]);

    assert!(watch_update_affects_visible_views(
        &visible_views,
        WatchResourceKind::Pods,
        None,
    ));
    assert!(!watch_update_affects_visible_views(
        &visible_views,
        WatchResourceKind::Deployments,
        None,
    ));
    assert!(watch_update_affects_visible_views(
        &visible_views,
        WatchResourceKind::Deployments,
        Some(&ResourceDrawerTarget::Deployment {
            namespace: "default".to_string(),
            name: "web".to_string(),
        }),
    ));

    let outcome = LogBridgeApplyOutcome {
        updated_target: Some(log_target),
        ..Default::default()
    };
    assert!(log_event_affects_visible_tabs(&visible_tabs, &outcome));

    let other_outcome = LogBridgeApplyOutcome {
        updated_target: Some(LogsTabTarget {
            kind: "Pod".to_string(),
            namespace: "default".to_string(),
            name: "other-0".to_string(),
        }),
        ..Default::default()
    };
    assert!(!log_event_affects_visible_tabs(&visible_tabs, &other_outcome));
}

#[test]
fn test_apply_resource_watch_update_for_views_notifies_non_focused_split_pane() {
    use std::collections::BTreeMap;

    use crate::shell::coordinator::apply_resource_watch_update_for_views;
    use crate::state::{ResourceWatchPayload, WorkspaceResourcesState};
    use orbit_core::config::OrbitConfig;
    use orbit_core::kubernetes::models::ConfigMapInfo;
    use orbit_core::kubernetes::watchers::WatchUpdate;

    let mut resources = WorkspaceResourcesState::from_config(&OrbitConfig::default());
    let cluster_id = "ctx-split";
    let generation = resources.begin_watch_session();
    resources.configmaps.cluster_id = Some(cluster_id.to_string());

    let cm = ConfigMapInfo {
        name: "app-cfg".to_string(),
        namespace: "default".to_string(),
        labels: BTreeMap::new(),
        annotations: 0,
        created: "2026-01-01T00:00:00Z".to_string(),
        age: "1m".to_string(),
        resource_version: "1".to_string(),
        immutable: false,
        keys_count: 1,
        size: "12 B".to_string(),
        mounted_pods: 0,
        used_by: Vec::new(),
        data: BTreeMap::new(),
    };

    let (outcome, _follow_ups) = apply_resource_watch_update_for_views(
        &mut resources,
        cluster_id,
        generation,
        ResourceWatchPayload::ConfigMaps(WatchUpdate::Reset(vec![(
            "default/app-cfg".to_string(),
            cm.clone(),
        )])),
        &[WorkspaceView::Pods, WorkspaceView::ConfigMaps],
        None,
    );
    assert!(outcome.mutated);
    assert!(outcome.affects_active_ui);

    let mut cm_v2 = cm;
    cm_v2.resource_version = "2".to_string();
    let (hidden_outcome, _) = apply_resource_watch_update_for_views(
        &mut resources,
        cluster_id,
        generation,
        ResourceWatchPayload::ConfigMaps(WatchUpdate::Reset(vec![(
            "default/app-cfg".to_string(),
            cm_v2,
        )])),
        &[WorkspaceView::Pods, WorkspaceView::Deployments],
        None,
    );
    assert!(hidden_outcome.mutated);
    assert!(!hidden_outcome.affects_active_ui);
}

#[test]
fn test_split_actions_contract() {
    use crate::{SplitPaneDown, SplitPaneRight};
    use gpui::Action;

    assert_eq!(SplitPaneRight.name(), "orbit_shell::SplitPaneRight");
    assert_eq!(SplitPaneDown.name(), "orbit_shell::SplitPaneDown");
}

#[test]
fn test_pane_close_subset_triggers_dirty_edit_guard() {
    use crate::navigation::EditTabTarget;
    use crate::shell::coordinator::dirty_edit_tabs_for_close_action;
    use crate::state::WorkspaceTabsState;
    use crate::views::edit::{
        EditSessionState, EditTabEntry, EditTabStatus, PendingCloseTabsAction,
    };

    let mut tabs = WorkspaceTabsState::new();
    tabs.activate_cluster("c1");
    let edit_target = EditTabTarget::new_edit("ConfigMap", Some("default".to_string()), "app-cfg");
    tabs.open_tab(WorkspaceView::Pods);
    tabs.open_edit_tab(edit_target.clone());

    let mut session = EditSessionState::new(edit_target.clone(), 1);
    session.status = EditTabStatus::Ready;
    session.initial_yaml = "kind: ConfigMap\nmetadata:\n  name: app-cfg\n".to_string();
    session.yaml_content = "kind: ConfigMap\nmetadata:\n  name: app-cfg-modified\n".to_string();
    let edit_tabs = HashMap::from([(
        edit_target.clone(),
        EditTabEntry {
            session,
            entities: None,
        },
    )]);

    let subset_action = PendingCloseTabsAction::CloseSubset(vec![
        WorkspaceTab::View(WorkspaceView::Pods),
        WorkspaceTab::Edit(edit_target.clone()),
    ]);
    let dirty = dirty_edit_tabs_for_close_action(&tabs, &edit_tabs, &subset_action);
    assert_eq!(dirty, vec![edit_target.clone()]);

    let closed = tabs.close_tabs_subset(&[WorkspaceTab::View(WorkspaceView::Pods)]);
    assert!(closed.edits.is_empty());
    assert!(!tabs.open_tabs().contains(&WorkspaceTab::View(WorkspaceView::Pods)));
    assert!(tabs.open_tabs().contains(&WorkspaceTab::Edit(edit_target)));
}

#[gpui::test]
fn test_cluster_dock_workspace_split_and_per_cluster_isolation(cx: &mut gpui::TestAppContext) {
    use crate::shell::dock::{ClusterDockWorkspace, SplitDirection, SplitOutcome};
    use crate::theme::OrbitTheme;
    use crate::{OrbitShell, apply_theme};
    use orbit_core::config::OrbitConfig;

    let window = cx.add_window(|window, cx| {
        orbit_ui::init(cx);
        let config = OrbitConfig::default();
        let theme = OrbitTheme::from_config(&config, gpui::WindowAppearance::Dark);
        apply_theme(theme, window, cx);
        OrbitShell::new_for_test(&config, window, cx)
    });

    window
        .update(cx, |shell, window, cx| {
            let shell_weak = cx.entity().downgrade();
            let initial_tabs = vec![WorkspaceTab::View(WorkspaceView::Pods)];
            let mut dock_a = ClusterDockWorkspace::new(
                "cluster-a",
                &initial_tabs,
                initial_tabs.first(),
                shell_weak.clone(),
                shell.resources_store.clone(),
                shell.search_filter_store.clone(),
                window,
                cx,
            );

            assert!(
                dock_a
                    .panels
                    .contains_key(&WorkspaceTab::View(WorkspaceView::Pods))
            );

            assert_eq!(
                dock_a.split_pane(None, SplitDirection::Right),
                SplitOutcome::NeedsTabPicker
            );
            assert!(dock_a.pending_split.is_some());

            dock_a.open_or_focus_tab(
                &WorkspaceTab::View(WorkspaceView::Pods),
                shell_weak.clone(),
                window,
                cx,
            );
            assert!(dock_a.pending_split.is_none());

            assert_eq!(
                dock_a.split_pane(None, SplitDirection::Right),
                SplitOutcome::NeedsTabPicker
            );
            dock_a.open_or_focus_tab(
                &WorkspaceTab::View(WorkspaceView::Deployments),
                shell_weak.clone(),
                window,
                cx,
            );
            assert!(dock_a.pending_split.is_none());
            assert_eq!(dock_a.visible_views().len(), 2);

            let dock_b = ClusterDockWorkspace::new(
                "cluster-b",
                &[WorkspaceTab::View(WorkspaceView::Services)],
                Some(&WorkspaceTab::View(WorkspaceView::Services)),
                shell_weak,
                shell.resources_store.clone(),
                shell.search_filter_store.clone(),
                window,
                cx,
            );
            shell.docks.insert("cluster-a".to_string(), dock_a);
            shell.docks.insert("cluster-b".to_string(), dock_b);

            assert_eq!(shell.docks["cluster-a"].visible_views().len(), 2);
            assert_eq!(
                shell.docks["cluster-b"].visible_views(),
                vec![WorkspaceView::Services]
            );
        })
        .expect("window update should succeed");
}

#[gpui::test]
fn test_split_dock_pane_for_single_tab_preserves_pending_split_and_crd_namespace_view(
    cx: &mut gpui::TestAppContext,
) {
    use crate::shell::dock::{ClusterDockWorkspace, SplitDirection};
    use crate::theme::OrbitTheme;
    use crate::{OrbitShell, apply_theme};
    use orbit_core::config::OrbitConfig;
    use orbit_core::kubernetes::crds::{CrdScope, DynamicResourceSpec};

    let window = cx.add_window(|window, cx| {
        orbit_ui::init(cx);
        let config = OrbitConfig::default();
        let theme = OrbitTheme::from_config(&config, gpui::WindowAppearance::Dark);
        apply_theme(theme, window, cx);
        OrbitShell::new_for_test(&config, window, cx)
    });
    window
        .update(cx, |shell, window, cx| {
            shell.state.active_cluster_id = Some("cluster-a".to_string());
            shell.state.connection_state = crate::state::ClusterConnectionState::Connected {
                cluster_id: "cluster-a".to_string(),
                display_name: "cluster-a".to_string(),
                k8s_version: None,
            };
            shell.tabs.activate_cluster("cluster-a");
            shell
                .tabs
                .open_tab(WorkspaceTab::View(WorkspaceView::Overview));
            let shell_weak = cx.entity().downgrade();
            let dock_a = ClusterDockWorkspace::new(
                "cluster-a",
                &[WorkspaceTab::View(WorkspaceView::Overview)],
                Some(&WorkspaceTab::View(WorkspaceView::Overview)),
                shell_weak,
                shell.resources_store.clone(),
                shell.search_filter_store.clone(),
                window,
                cx,
            );
            shell.docks.insert("cluster-a".to_string(), dock_a);

            shell.split_dock_pane(None, SplitDirection::Right, window, cx);
            assert!(shell.tabs.picker_open);
            assert!(shell.docks["cluster-a"].pending_split.is_some());
            assert_eq!(
                shell.docks["cluster-a"].picker_pane,
                shell.docks["cluster-a"].focused_pane
            );

            let namespaced_spec = DynamicResourceSpec {
                crd_name: "widgets.example.com".to_string(),
                group: "example.com".to_string(),
                version: "v1".to_string(),
                kind: "Widget".to_string(),
                plural: "widgets".to_string(),
                scope: CrdScope::Namespaced,
            };
            shell.tabs.open_tab(WorkspaceTab::CustomResource(
                crate::navigation::CustomResourceTabTarget {
                    spec: namespaced_spec,
                },
            ));
            assert_eq!(
                shell.active_namespaced_view(),
                Some(WorkspaceView::CustomResourceDefinitions)
            );

            let cluster_spec = DynamicResourceSpec {
                crd_name: "clusterwidgets.example.com".to_string(),
                group: "example.com".to_string(),
                version: "v1".to_string(),
                kind: "ClusterWidget".to_string(),
                plural: "clusterwidgets".to_string(),
                scope: CrdScope::Cluster,
            };
            shell.tabs.open_tab(WorkspaceTab::CustomResource(
                crate::navigation::CustomResourceTabTarget { spec: cluster_spec },
            ));
            assert_eq!(shell.active_namespaced_view(), None);
        })
        .expect("window update should succeed");
}

#[gpui::test]
fn test_split_dock_pane_render_collapse_and_reorder(cx: &mut gpui::TestAppContext) {
    use crate::shell::dock::SplitDirection;
    use crate::theme::OrbitTheme;
    use crate::{OrbitShell, apply_theme};
    use crate::test_harness::TestWindowExt as _;
    use gpui::{AppContext as _, px};
    use orbit_core::config::OrbitConfig;

    let config = OrbitConfig::default();
    let initial_theme = OrbitTheme::from_config(&config, gpui::WindowAppearance::Dark);
    let options = OrbitShell::window_options_for_theme(
        gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            gpui::size(px(1440.0), px(900.0)),
        ),
        &initial_theme,
    );
    let config_for_window = config.clone();
    let opened = cx.update(|cx| {
        orbit_ui::init(cx);
        crate::test_harness::open_test_window(options, cx, move |window, cx| {
            let resolved_theme = OrbitTheme::from_config(&config_for_window, window.appearance());
            apply_theme(resolved_theme, window, cx);
            cx.new(|cx| OrbitShell::new_for_test(&config_for_window, window, cx))
        })
    });
    let Ok((window, view)) = opened else {
        panic!("failed to open OrbitShell test window");
    };

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            view.update(cx, |shell, cx| {
                shell.state.active_cluster_id = Some("test-split".to_string());
                shell.state.connection_state = crate::state::ClusterConnectionState::Connected {
                    cluster_id: "test-split".to_string(),
                    display_name: "test-split".to_string(),
                    k8s_version: None,
                };
                shell.tabs.activate_cluster("test-split");
                shell.select_workspace_view(WorkspaceView::Pods, cx);
                shell.select_workspace_view(WorkspaceView::Deployments, cx);
                shell.select_workspace_view(WorkspaceView::Services, cx);
            });
            window.render_frame(cx);

            let root_pane = view
                .read(cx)
                .docks
                .get("test-split")
                .and_then(|d| d.tree.first_pane_id())
                .expect("root pane");
            let initial_tabs = view.read(cx).docks["test-split"]
                .tree
                .all_tabs_in_tree_order();
            assert!(initial_tabs.len() >= 3);
            let mut expected = initial_tabs.clone();
            let moved = expected.remove(0);
            expected.insert(2, moved);

            view.update(cx, |shell, cx| {
                shell.reorder_dock_pane_tab(root_pane, 0, 2, TabDropPosition::After, cx);
            });
            assert_eq!(
                view.read(cx).docks["test-split"]
                    .tree
                    .all_tabs_in_tree_order(),
                expected
            );

            view.update(cx, |shell, cx| {
                shell.split_dock_pane(Some(root_pane), SplitDirection::Right, window, cx);
            });
            window.render_frame(cx);
            assert_eq!(view.read(cx).docks["test-split"].tree.pane_count(), 2);

            // Close the sole tab in the split pane -> collapses back to 1 pane.
            view.update(cx, |shell, cx| {
                shell.close_tab(WorkspaceTab::View(WorkspaceView::Services), cx);
            });
            window.render_frame(cx);
            assert_eq!(view.read(cx).docks["test-split"].tree.pane_count(), 1);
        });
    });
}

#[test]
fn test_build_dock_tab_context_menu_entries_enables_disables_by_pane_position() {
    use crate::components::{ContextMenuEntry, ContextMenuItem};
    use crate::shell::dock::{DockTabContextMenuCallbacks, build_dock_tab_context_menu_entries};

    fn find_item<'a>(entries: &'a [ContextMenuEntry], id: &str) -> &'a ContextMenuItem {
        entries
            .iter()
            .find_map(|e| match e {
                ContextMenuEntry::Item(it) if it.id.as_ref() == id => Some(it),
                _ => None,
            })
            .expect("expected context menu item")
    }

    let single = build_dock_tab_context_menu_entries(false, false, DockTabContextMenuCallbacks::noop());
    assert!(!find_item(&single, "split-right").disabled);
    assert!(!find_item(&single, "split-down").disabled);
    assert!(!find_item(&single, "close").disabled);
    assert!(find_item(&single, "close-others").disabled);
    assert!(find_item(&single, "close-right").disabled);
    assert!(!find_item(&single, "close-all").disabled);

    let last_of_many =
        build_dock_tab_context_menu_entries(true, false, DockTabContextMenuCallbacks::noop());
    assert!(!find_item(&last_of_many, "close-others").disabled);
    assert!(find_item(&last_of_many, "close-right").disabled);

    let middle = build_dock_tab_context_menu_entries(true, true, DockTabContextMenuCallbacks::noop());
    assert!(!find_item(&middle, "close-others").disabled);
    assert!(!find_item(&middle, "close-right").disabled);
}
