use std::collections::HashMap;

use gpui::component::Placement;
use gpui::component::dock::{NodeId, PaneRef, PaneTree, PanelId};

use crate::components::ResourceDrawerTarget;
use crate::navigation::{WorkspaceTab, WorkspaceView};
#[cfg(test)]
use crate::shell::coordinator::LogBridgeApplyOutcome;
use crate::shell::coordinator::drawer_target_matches_watch_kind;
use crate::state::WatchResourceKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitDirection {
    Right,
    Down,
}

impl SplitDirection {
    pub const fn to_placement(self) -> Placement {
        match self {
            Self::Right => Placement::Right,
            Self::Down => Placement::Bottom,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingSplitTarget {
    pub anchor_node: NodeId,
    pub direction: SplitDirection,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneCloseScope {
    Others,
    Right,
    All,
}

pub fn first_tab_group(tree: &PaneTree) -> Option<NodeId> {
    let mut first = None;
    tree.root().walk(&mut |node| {
        if first.is_none() && matches!(node.kind(), PaneRef::Tabs { .. }) {
            first = Some(node.id());
        }
    });
    first
}

pub fn reconcile_focused_group(tree: &PaneTree, current: Option<NodeId>) -> Option<NodeId> {
    if let Some(node_id) = current
        && let Some(node) = tree.find_node(node_id)
        && matches!(node.kind(), PaneRef::Tabs { panels, .. } if !panels.is_empty())
    {
        return Some(node_id);
    }
    first_tab_group(tree)
}

pub fn collect_visible_tabs(
    tree: &PaneTree,
    panel_tabs: &HashMap<PanelId, WorkspaceTab>,
) -> Vec<WorkspaceTab> {
    let mut visible = Vec::new();
    tree.root().walk(&mut |node| {
        if let PaneRef::Tabs { panels, active_ix } = node.kind()
            && let Some(panel_id) = panels.get(active_ix).or_else(|| panels.first())
            && let Some(tab) = panel_tabs.get(panel_id)
        {
            visible.push(tab.clone());
        }
    });
    visible
}

pub fn collect_visible_views(
    tree: &PaneTree,
    panel_tabs: &HashMap<PanelId, WorkspaceTab>,
) -> Vec<WorkspaceView> {
    let mut views = Vec::new();
    for tab in collect_visible_tabs(tree, panel_tabs) {
        if let WorkspaceTab::View(view) = tab
            && !views.contains(&view)
        {
            views.push(view);
        }
    }
    views
}

pub fn collect_all_tabs_in_tree_order(
    tree: &PaneTree,
    panel_tabs: &HashMap<PanelId, WorkspaceTab>,
) -> Vec<WorkspaceTab> {
    tree.panels()
        .filter_map(|panel_id| panel_tabs.get(&panel_id).cloned())
        .collect()
}

pub fn can_move_tab_into_new_split(tree: &PaneTree, group_node: NodeId) -> bool {
    matches!(
        tree.find_node(group_node).map(|node| node.kind()),
        Some(PaneRef::Tabs { panels, .. }) if panels.len() >= 2
    )
}

pub fn resolve_pane_close_action_targets(
    tree: &PaneTree,
    group_node: NodeId,
    target_tab: &WorkspaceTab,
    panel_tabs: &HashMap<PanelId, WorkspaceTab>,
    scope: PaneCloseScope,
) -> Vec<WorkspaceTab> {
    let Some(node) = tree.find_node(group_node) else {
        return Vec::new();
    };
    let PaneRef::Tabs { panels, .. } = node.kind() else {
        return Vec::new();
    };
    let group_tabs: Vec<WorkspaceTab> = panels
        .iter()
        .filter_map(|panel_id| panel_tabs.get(panel_id).cloned())
        .collect();

    match scope {
        PaneCloseScope::Others => group_tabs
            .into_iter()
            .filter(|tab| tab != target_tab)
            .collect(),
        PaneCloseScope::Right => {
            let Some(idx) = group_tabs.iter().position(|tab| tab == target_tab) else {
                return Vec::new();
            };
            group_tabs.into_iter().skip(idx + 1).collect()
        }
        PaneCloseScope::All => group_tabs,
    }
}

#[cfg(test)]
pub fn log_event_affects_visible_tabs(
    visible_tabs: &[WorkspaceTab],
    outcome: &LogBridgeApplyOutcome,
) -> bool {
    let Some(ref target) = outcome.updated_target else {
        return false;
    };
    visible_tabs
        .iter()
        .any(|tab| matches!(tab, WorkspaceTab::Logs(active) if active == target))
}

pub fn watch_update_affects_visible_views(
    visible_views: &[WorkspaceView],
    updated_kind: WatchResourceKind,
    drawer_target: Option<&ResourceDrawerTarget>,
) -> bool {
    updated_kind == WatchResourceKind::Namespaces
        || visible_views.contains(&updated_kind.workspace_view())
        || drawer_target.is_some_and(|target| drawer_target_matches_watch_kind(target, updated_kind))
}
