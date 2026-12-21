pub(crate) mod logic;
pub(crate) mod panel;
pub(crate) mod workspace;

#[cfg(test)]
pub(crate) use logic::log_event_affects_visible_tabs;
pub(crate) use logic::{
    PaneCloseScope, PaneId, PendingSplitTarget, SplitAxis, SplitDirection, SplitNode, SplitTree,
    watch_update_affects_visible_views,
};
pub(crate) use panel::{
    DockTabContextMenuCallbacks, WorkspaceDockPanel, build_dock_tab_context_menu_entries,
};
pub(crate) use workspace::{ClusterDockWorkspace, PanePickerRenderContext, SplitOutcome};

#[cfg(test)]
#[path = "../../tests/dock.rs"]
mod tests;
