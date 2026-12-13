use std::collections::HashMap;
use std::sync::Arc;

use gpui::component::dock::{
    BasePanelView, DockArea, DockEvent, DockLayout, DockPlacement, DockSkin, InsertTarget, NodeId,
    PaneRef, PanelHandle, PanelId, PanelStyle,
};
use gpui::{App, AppContext as _, Context, Entity, Subscription, WeakEntity, Window};

use crate::OrbitShell;
use crate::navigation::{WorkspaceTab, WorkspaceView};
use crate::shell::dock::{
    PaneCloseScope, PendingSplitTarget, SplitDirection, WorkspaceDockPanel,
    can_move_tab_into_new_split, collect_all_tabs_in_tree_order, collect_visible_tabs,
    collect_visible_views, first_tab_group, reconcile_focused_group,
    resolve_pane_close_action_targets,
};
use crate::state::{ResourcesStore, SearchFilterStore};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitOutcome {
    SplitCreated,
    NeedsTabPicker,
    Unavailable,
}

pub struct ClusterDockWorkspace {
    pub dock_area: Entity<DockArea>,
    pub panels: HashMap<WorkspaceTab, Entity<WorkspaceDockPanel>>,
    pub focused_group: Option<NodeId>,
    pub pending_split: Option<PendingSplitTarget>,
    resources_store: Entity<ResourcesStore>,
    search_filter_store: Entity<SearchFilterStore>,
    _dock_subscription: Subscription,
}

impl ClusterDockWorkspace {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        cluster_id: &str,
        initial_tabs: &[WorkspaceTab],
        active_tab: Option<&WorkspaceTab>,
        shell: WeakEntity<OrbitShell>,
        resources_store: Entity<ResourcesStore>,
        search_filter_store: Entity<SearchFilterStore>,
        window: &mut Window,
        cx: &mut Context<OrbitShell>,
    ) -> Self {
        let (dock_area, dock_skin) =
            DockSkin::dock_area(format!("orbit-dock-{cluster_id}"), Some(1), window, cx);
        dock_skin.set_panel_style(PanelStyle::TabBar, cx);
        dock_skin.set_close_button_visible(true, cx);
        dock_skin.set_toggle_button_visible(false, cx);

        let mut panels = HashMap::new();
        let mut tabs_layout = DockLayout::tabs();
        let mut active_ix = 0usize;

        for (ix, tab) in initial_tabs.iter().enumerate() {
            let panel = cx.new(|cx| {
                WorkspaceDockPanel::new(
                    tab.clone(),
                    shell.clone(),
                    resources_store.clone(),
                    search_filter_store.clone(),
                    window,
                    cx,
                )
            });
            let handle: Arc<dyn BasePanelView> = Arc::new(PanelHandle::new(panel.clone()));
            tabs_layout = tabs_layout.panel_view(handle, cx);
            if active_tab.is_some_and(|active| active == tab) {
                active_ix = ix;
            }
            panels.insert(tab.clone(), panel);
        }

        if !initial_tabs.is_empty() {
            tabs_layout = tabs_layout.active_index(active_ix);
            dock_area.update(cx, |area, cx| {
                area.set_center(tabs_layout, window, cx);
            });
        }

        let focused_group = dock_area
            .read(cx)
            .layout(DockPlacement::Center)
            .and_then(first_tab_group);

        let cluster_for_sub = cluster_id.to_string();
        let dock_subscription = cx.subscribe_in(
            &dock_area,
            window,
            move |shell, _area, event: &DockEvent, _window, cx| {
                if matches!(event, DockEvent::LayoutChanged) {
                    shell.on_dock_layout_changed(&cluster_for_sub, cx);
                }
            },
        );

        Self {
            dock_area,
            panels,
            focused_group,
            pending_split: None,
            resources_store,
            search_filter_store,
            _dock_subscription: dock_subscription,
        }
    }

    pub fn panel_group_node(&self, panel_id: PanelId, cx: &App) -> Option<NodeId> {
        self.dock_area
            .read(cx)
            .layout(DockPlacement::Center)
            .and_then(|tree| tree.find_panel_node(panel_id))
    }

    pub fn panel_tabs_map(&self) -> HashMap<PanelId, WorkspaceTab> {
        self.panels
            .iter()
            .map(|(tab, entity)| (PanelId::from(entity.entity_id()), tab.clone()))
            .collect()
    }

    pub fn open_or_focus_tab(
        &mut self,
        tab: &WorkspaceTab,
        shell: WeakEntity<OrbitShell>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(existing) = self.panels.get(tab).cloned() {
            self.pending_split = None;
            let panel_id = PanelId::from(existing.entity_id());
            self.dock_area.update(cx, |area, cx| {
                area.select_panel(panel_id, window, cx);
            });
            self.focused_group = self
                .dock_area
                .read(cx)
                .layout(DockPlacement::Center)
                .and_then(|tree| tree.find_panel_node(panel_id))
                .or(self.focused_group);
            return;
        }

        let resources_store = self.resources_store.clone();
        let search_filter_store = self.search_filter_store.clone();
        let panel = cx.new(|cx| {
            WorkspaceDockPanel::new(
                tab.clone(),
                shell,
                resources_store,
                search_filter_store,
                window,
                cx,
            )
        });
        let panel_id = PanelId::from(panel.entity_id());
        let handle: Arc<dyn BasePanelView> = Arc::new(PanelHandle::new(panel.clone()));
        self.panels.insert(tab.clone(), panel);

        let pending_split = self.pending_split.take();
        let target_group = self.reconciled_focused_group(cx);

        self.dock_area.update(cx, |area, cx| {
            area.add_panel_view(handle, DockPlacement::Center, None, window, cx);
            if let Some(split) = pending_split {
                area.move_panel(
                    panel_id,
                    InsertTarget::Split {
                        node: split.anchor_node,
                        placement: split.direction.to_placement(),
                        size: None,
                    },
                    window,
                    cx,
                );
            } else if let Some(group_node) = target_group
                && area
                    .layout(DockPlacement::Center)
                    .and_then(|tree| tree.find_panel_node(panel_id))
                    != Some(group_node)
            {
                area.move_panel(
                    panel_id,
                    InsertTarget::Tabs {
                        node: group_node,
                        ix: None,
                        activate: true,
                    },
                    window,
                    cx,
                );
            }
        });

        self.focused_group = self
            .dock_area
            .read(cx)
            .layout(DockPlacement::Center)
            .and_then(|tree| tree.find_panel_node(panel_id))
            .or_else(|| self.reconciled_focused_group(cx));
    }

    pub fn focus_tab(&mut self, tab: &WorkspaceTab, window: &mut Window, cx: &mut App) {
        self.pending_split = None;
        let Some(existing) = self.panels.get(tab).cloned() else {
            return;
        };
        let panel_id = PanelId::from(existing.entity_id());
        self.dock_area.update(cx, |area, cx| {
            area.select_panel(panel_id, window, cx);
        });
        if let Some(node) = self
            .dock_area
            .read(cx)
            .layout(DockPlacement::Center)
            .and_then(|tree| tree.find_panel_node(panel_id))
        {
            self.focused_group = Some(node);
        }
    }

    pub fn remove_tabs(&mut self, tabs: &[WorkspaceTab], window: &mut Window, cx: &mut App) {
        for tab in tabs {
            if let Some(panel) = self.panels.remove(tab) {
                self.dock_area.update(cx, |area, cx| {
                    area.remove_panel(panel, window, cx);
                });
            }
        }
        self.focused_group = self.reconciled_focused_group(cx);
    }

    pub fn split_pane(
        &mut self,
        group_node: Option<NodeId>,
        direction: SplitDirection,
        window: &mut Window,
        cx: &mut App,
    ) -> SplitOutcome {
        let Some(target_node) = group_node.or_else(|| self.reconciled_focused_group(cx)) else {
            return SplitOutcome::Unavailable;
        };

        let active_panel_id = {
            let area = self.dock_area.read(cx);
            let Some(tree) = area.layout(DockPlacement::Center) else {
                return SplitOutcome::Unavailable;
            };
            if !can_move_tab_into_new_split(tree, target_node) {
                self.pending_split = Some(PendingSplitTarget {
                    anchor_node: target_node,
                    direction,
                });
                return SplitOutcome::NeedsTabPicker;
            }
            match tree.find_node(target_node).map(|node| node.kind()) {
                Some(PaneRef::Tabs { panels, active_ix }) => {
                    panels.get(active_ix).or_else(|| panels.first()).copied()
                }
                _ => None,
            }
        };

        let Some(panel_id) = active_panel_id else {
            return SplitOutcome::Unavailable;
        };

        self.pending_split = None;
        self.dock_area.update(cx, |area, cx| {
            area.move_panel(
                panel_id,
                InsertTarget::Split {
                    node: target_node,
                    placement: direction.to_placement(),
                    size: None,
                },
                window,
                cx,
            );
        });

        self.focused_group = self
            .dock_area
            .read(cx)
            .layout(DockPlacement::Center)
            .and_then(|tree| tree.find_panel_node(panel_id))
            .or_else(|| self.reconciled_focused_group(cx));

        SplitOutcome::SplitCreated
    }

    pub fn reconcile_after_layout_change(&mut self, cx: &App) -> (Vec<WorkspaceTab>, Option<WorkspaceTab>) {
        let area = self.dock_area.read(cx);
        let Some(tree) = area.layout(DockPlacement::Center) else {
            self.panels.clear();
            self.focused_group = None;
            return (Vec::new(), None);
        };

        self.panels
            .retain(|_, entity| tree.contains_panel(PanelId::from(entity.entity_id())));
        self.focused_group = reconcile_focused_group(tree, self.focused_group);

        let panel_tabs = self.panel_tabs_map();
        let ordered_tabs = collect_all_tabs_in_tree_order(tree, &panel_tabs);
        let active_tab = self
            .focused_group
            .and_then(|node_id| tree.find_node(node_id))
            .and_then(|node| match node.kind() {
                PaneRef::Tabs { panels, active_ix } => panels
                    .get(active_ix)
                    .or_else(|| panels.first())
                    .and_then(|id| panel_tabs.get(id))
                    .cloned(),
                PaneRef::Split { .. } => None,
            })
            .or_else(|| ordered_tabs.first().cloned());

        (ordered_tabs, active_tab)
    }

    pub fn close_targets_for_scope(
        &self,
        group_node: Option<NodeId>,
        target_tab: &WorkspaceTab,
        scope: PaneCloseScope,
        cx: &App,
    ) -> Vec<WorkspaceTab> {
        let area = self.dock_area.read(cx);
        let Some(tree) = area.layout(DockPlacement::Center) else {
            return Vec::new();
        };
        let Some(node) = group_node.or_else(|| reconcile_focused_group(tree, self.focused_group))
        else {
            return Vec::new();
        };
        resolve_pane_close_action_targets(tree, node, target_tab, &self.panel_tabs_map(), scope)
    }

    pub fn visible_tabs(&self, cx: &App) -> Vec<WorkspaceTab> {
        let area = self.dock_area.read(cx);
        let Some(tree) = area.layout(DockPlacement::Center) else {
            return Vec::new();
        };
        collect_visible_tabs(tree, &self.panel_tabs_map())
    }

    pub fn visible_views(&self, cx: &App) -> Vec<WorkspaceView> {
        let area = self.dock_area.read(cx);
        let Some(tree) = area.layout(DockPlacement::Center) else {
            return Vec::new();
        };
        collect_visible_views(tree, &self.panel_tabs_map())
    }

    fn reconciled_focused_group(&self, cx: &App) -> Option<NodeId> {
        self.dock_area
            .read(cx)
            .layout(DockPlacement::Center)
            .and_then(|tree| reconcile_focused_group(tree, self.focused_group))
    }
}
