pub(crate) mod logic;
pub(crate) mod panel;
pub(crate) mod workspace;

#[cfg(test)]
pub(crate) use logic::log_event_affects_visible_tabs;
pub(crate) use logic::{
    PaneCloseScope, PendingSplitTarget, SplitDirection, can_move_tab_into_new_split,
    collect_all_tabs_in_tree_order, collect_visible_tabs, collect_visible_views, first_tab_group,
    reconcile_focused_group, resolve_pane_close_action_targets, watch_update_affects_visible_views,
};
pub(crate) use panel::{
    DockTabContextMenuCallbacks, WorkspaceDockPanel, build_dock_tab_context_menu_entries,
};
#[cfg(test)]
pub(crate) use panel::WORKSPACE_DOCK_PANEL_NAME;
pub(crate) use workspace::{ClusterDockWorkspace, SplitOutcome};

#[cfg(test)]
#[path = "../../tests/dock.rs"]
mod tests;
