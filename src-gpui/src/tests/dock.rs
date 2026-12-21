use std::collections::HashMap;

use gpui::component::Placement;
use gpui::component::dock::{InsertTarget, NodeId, PaneRef, PaneTree, PanelId, RootKind};

use crate::components::ResourceDrawerTarget;
use crate::navigation::{LogsTabTarget, WorkspaceTab, WorkspaceView};
use crate::shell::coordinator::LogBridgeApplyOutcome;
use crate::shell::dock::{
    PaneCloseScope, SplitDirection, can_move_tab_into_new_split, collect_all_tabs_in_tree_order,
    collect_visible_tabs, collect_visible_views, first_tab_group, log_event_affects_visible_tabs,
    reconcile_focused_group, resolve_pane_close_action_targets, watch_update_affects_visible_views,
};
use crate::state::WatchResourceKind;

fn build_single_group_tree(panels: &[PanelId]) -> (PaneTree, NodeId) {
    let mut tree = PaneTree::new(RootKind::Split);
    let root_id = tree.root().id();
    for (idx, panel) in panels.iter().copied().enumerate() {
        if idx == 0 {
            let result = tree.insert_panel(
                panel,
                InsertTarget::Split {
                    node: root_id,
                    placement: Placement::Right,
                    size: None,
                },
            );
            assert!(result.changed());
        } else {
            let group_id = first_tab_group(&tree).expect("first tab group must exist");
            let result = tree.insert_panel(
                panel,
                InsertTarget::Tabs {
                    node: group_id,
                    ix: None,
                    activate: true,
                },
            );
            assert!(result.changed());
        }
    }
    let group_id = first_tab_group(&tree).expect("group should exist");
    (tree, group_id)
}

#[test]
fn test_split_right_and_down_on_pane_tree_moves_active_tab_and_preserves_siblings() {
    let p_pods = PanelId::from_u64(1);
    let p_deploys = PanelId::from_u64(2);
    let p_services = PanelId::from_u64(3);
    let (mut tree, group_id) = build_single_group_tree(&[p_pods, p_deploys, p_services]);

    let panel_tabs = HashMap::from([
        (p_pods, WorkspaceTab::View(WorkspaceView::Pods)),
        (p_deploys, WorkspaceTab::View(WorkspaceView::Deployments)),
        (p_services, WorkspaceTab::View(WorkspaceView::Services)),
    ]);

    // Move Services into a right split.
    let split_right = tree.move_panel(
        p_services,
        InsertTarget::Split {
            node: group_id,
            placement: SplitDirection::Right.to_placement(),
            size: None,
        },
    );
    assert!(split_right.changed());
    let right_group = tree
        .find_panel_node(p_services)
        .expect("services should live in new split");
    assert_ne!(right_group, group_id);

    // Move Deployments into a bottom split under the right group.
    let split_down = tree.move_panel(
        p_deploys,
        InsertTarget::Split {
            node: right_group,
            placement: SplitDirection::Down.to_placement(),
            size: None,
        },
    );
    assert!(split_down.changed());

    let visible = collect_visible_tabs(&tree, &panel_tabs);
    assert_eq!(visible.len(), 3);
    assert!(visible.contains(&WorkspaceTab::View(WorkspaceView::Pods)));
    assert!(visible.contains(&WorkspaceTab::View(WorkspaceView::Services)));
    assert!(visible.contains(&WorkspaceTab::View(WorkspaceView::Deployments)));
}

#[test]
fn test_closing_last_tab_in_split_pane_auto_collapses_tree_and_reconciles_focused_group() {
    let p_pods = PanelId::from_u64(1);
    let p_events = PanelId::from_u64(2);
    let (mut tree, left_group) = build_single_group_tree(&[p_pods, p_events]);

    tree.move_panel(
        p_events,
        InsertTarget::Split {
            node: left_group,
            placement: Placement::Right,
            size: None,
        },
    );
    let right_group = tree.find_panel_node(p_events).expect("right group");
    assert_eq!(reconcile_focused_group(&tree, Some(right_group)), Some(right_group));

    // Close the sole tab in the right split pane.
    let removed = tree.remove_panel(p_events);
    assert!(removed.changed());
    assert!(tree.find_node(right_group).is_none());

    // Stale focused_group reconciles back to the surviving left group.
    assert_eq!(
        reconcile_focused_group(&tree, Some(right_group)),
        Some(left_group)
    );
}

#[test]
fn test_move_tab_between_panes_updates_visible_tabs_and_preserves_tree_order() {
    let p_pods = PanelId::from_u64(1);
    let p_deploys = PanelId::from_u64(2);
    let p_events = PanelId::from_u64(3);
    let (mut tree, left_group) = build_single_group_tree(&[p_pods, p_deploys, p_events]);

    let panel_tabs = HashMap::from([
        (p_pods, WorkspaceTab::View(WorkspaceView::Pods)),
        (p_deploys, WorkspaceTab::View(WorkspaceView::Deployments)),
        (p_events, WorkspaceTab::View(WorkspaceView::Events)),
    ]);

    tree.move_panel(
        p_events,
        InsertTarget::Split {
            node: left_group,
            placement: Placement::Right,
            size: None,
        },
    );
    let right_group = tree.find_panel_node(p_events).expect("right group");

    // Move Deployments into the right group and activate it.
    tree.move_panel(
        p_deploys,
        InsertTarget::Tabs {
            node: right_group,
            ix: None,
            activate: true,
        },
    );

    assert_eq!(
        collect_visible_tabs(&tree, &panel_tabs),
        vec![
            WorkspaceTab::View(WorkspaceView::Pods),
            WorkspaceTab::View(WorkspaceView::Deployments),
        ]
    );
    assert_eq!(
        collect_all_tabs_in_tree_order(&tree, &panel_tabs),
        vec![
            WorkspaceTab::View(WorkspaceView::Pods),
            WorkspaceTab::View(WorkspaceView::Events),
            WorkspaceTab::View(WorkspaceView::Deployments),
        ]
    );
}

#[test]
fn test_can_move_tab_into_new_split_requires_at_least_two_tabs_in_group() {
    let p_pods = PanelId::from_u64(1);
    let p_deploys = PanelId::from_u64(2);
    let (mut tree, group_id) = build_single_group_tree(&[p_pods]);
    assert!(!can_move_tab_into_new_split(&tree, group_id));

    tree.insert_panel(
        p_deploys,
        InsertTarget::Tabs {
            node: group_id,
            ix: None,
            activate: true,
        },
    );
    assert!(can_move_tab_into_new_split(&tree, group_id));
}

#[test]
fn test_resolve_pane_close_action_targets_others_right_and_all() {
    let p1 = PanelId::from_u64(1);
    let p2 = PanelId::from_u64(2);
    let p3 = PanelId::from_u64(3);
    let p4 = PanelId::from_u64(4);
    let (mut tree, group_id) = build_single_group_tree(&[p1, p2, p3, p4]);

    let t1 = WorkspaceTab::View(WorkspaceView::Pods);
    let t2 = WorkspaceTab::View(WorkspaceView::Deployments);
    let t3 = WorkspaceTab::View(WorkspaceView::Services);
    let t4 = WorkspaceTab::View(WorkspaceView::Events);
    let panel_tabs = HashMap::from([
        (p1, t1.clone()),
        (p2, t2.clone()),
        (p3, t3.clone()),
        (p4, t4.clone()),
    ]);

    // Move p4 to a separate split pane so pane-scoped close targets only group_id.
    tree.move_panel(
        p4,
        InsertTarget::Split {
            node: group_id,
            placement: Placement::Right,
            size: None,
        },
    );
    assert!(matches!(
        tree.find_node(group_id).map(|n| n.kind()),
        Some(PaneRef::Tabs { panels, .. }) if panels.len() == 3
    ));

    assert_eq!(
        resolve_pane_close_action_targets(&tree, group_id, &t2, &panel_tabs, PaneCloseScope::Others),
        vec![t1.clone(), t3.clone()]
    );
    assert_eq!(
        resolve_pane_close_action_targets(&tree, group_id, &t1, &panel_tabs, PaneCloseScope::Right),
        vec![t2.clone(), t3.clone()]
    );
    assert_eq!(
        resolve_pane_close_action_targets(&tree, group_id, &t2, &panel_tabs, PaneCloseScope::All),
        vec![t1, t2, t3]
    );
}

#[test]
fn test_visible_views_and_log_event_routing_cover_all_split_panes() {
    let p_pods = PanelId::from_u64(1);
    let p_logs = PanelId::from_u64(2);
    let (mut tree, left_group) = build_single_group_tree(&[p_pods, p_logs]);
    let log_target = LogsTabTarget {
        kind: "Pod".to_string(),
        namespace: "default".to_string(),
        name: "api-0".to_string(),
    };
    let panel_tabs = HashMap::from([
        (p_pods, WorkspaceTab::View(WorkspaceView::Pods)),
        (p_logs, WorkspaceTab::Logs(log_target.clone())),
    ]);

    tree.move_panel(
        p_logs,
        InsertTarget::Split {
            node: left_group,
            placement: Placement::Right,
            size: None,
        },
    );

    let visible_tabs = collect_visible_tabs(&tree, &panel_tabs);
    let visible_views = collect_visible_views(&tree, &panel_tabs);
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

    // Focused pane is Pods, secondary split pane is ConfigMaps -> affects_active_ui = true.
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

    // When ConfigMaps is not visible in any pane -> affects_active_ui = false.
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
fn test_split_actions_and_panel_name_contract() {
    use crate::shell::dock::WORKSPACE_DOCK_PANEL_NAME;
    use crate::{SplitPaneDown, SplitPaneRight};
    use gpui::Action;

    assert_eq!(WORKSPACE_DOCK_PANEL_NAME, "orbit-workspace-tab");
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

    // Clean subset only closes requested tabs without touching other panes' tabs.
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
    use gpui::component::dock::{BasePanel as _, Panel as _, PanelHandle};
    use orbit_core::config::OrbitConfig;

    let window = cx.add_window(|window, cx| {
        gpui::init(cx);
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

            // Verify WorkspaceDockPanel contract: name, inner_padding == false, PanelHandle wrapping.
            let pods_panel = dock_a
                .panels
                .get(&WorkspaceTab::View(WorkspaceView::Pods))
                .expect("Pods panel should exist")
                .clone();
            assert_eq!(pods_panel.read(cx).panel_name(), "orbit-workspace-tab");
            assert!(!pods_panel.read(cx).inner_padding(cx));
            let _wrapped = PanelHandle::new(pods_panel);

            // Single tab in pane -> split requests tab picker and records pending_split.
            assert_eq!(
                dock_a.split_pane(None, SplitDirection::Right, window, cx),
                SplitOutcome::NeedsTabPicker
            );
            assert!(dock_a.pending_split.is_some());

            // Focusing an already-open tab clears pending_split so later opens don't unexpectedly split.
            dock_a.open_or_focus_tab(
                &WorkspaceTab::View(WorkspaceView::Pods),
                shell_weak.clone(),
                window,
                cx,
            );
            assert!(dock_a.pending_split.is_none());

            // Re-trigger split and open Deployments -> consumes pending_split and creates second pane.
            assert_eq!(
                dock_a.split_pane(None, SplitDirection::Right, window, cx),
                SplitOutcome::NeedsTabPicker
            );
            dock_a.open_or_focus_tab(
                &WorkspaceTab::View(WorkspaceView::Deployments),
                shell_weak.clone(),
                window,
                cx,
            );
            assert!(dock_a.pending_split.is_none());
            assert_eq!(dock_a.visible_views(cx).len(), 2);

            // Separate cluster dock workspace is isolated in memory.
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

            assert_eq!(shell.docks["cluster-a"].visible_views(cx).len(), 2);
            assert_eq!(
                shell.docks["cluster-b"].visible_views(cx),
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
        gpui::init(cx);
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

            shell.split_dock_pane_for_panel(None, SplitDirection::Right, window, cx);
            assert!(shell.tabs.picker_open);
            assert!(shell.docks["cluster-a"].pending_split.is_some());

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
