use std::collections::{HashMap, HashSet};

use crate::navigation::{
    EditTabTarget, LogsTabTarget, SidebarCategory, WorkspaceTab, WorkspaceView,
};
use gpui::ScrollHandle;
use orbit_core::config::OrbitConfig;

use super::*;

pub const DISCONNECTED_WORKSPACE_CLUSTER_ID: &str = "__orbit_disconnected__";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabDropPosition {
    Before,
    After,
}

pub fn calculate_tab_drop_index(
    from_index: usize,
    hover_index: usize,
    position: TabDropPosition,
) -> usize {
    if from_index == hover_index {
        return from_index;
    }
    if from_index < hover_index {
        match position {
            TabDropPosition::Before => hover_index.saturating_sub(1),
            TabDropPosition::After => hover_index,
        }
    } else {
        match position {
            TabDropPosition::Before => hover_index,
            TabDropPosition::After => hover_index + 1,
        }
    }
}

pub fn resolve_tab_drop_target(
    from_index: usize,
    hover_index: usize,
    position: TabDropPosition,
    tab_count: usize,
) -> Option<(usize, TabDropPosition)> {
    if from_index >= tab_count || hover_index >= tab_count {
        return None;
    }
    let to_index = calculate_tab_drop_index(from_index, hover_index, position);
    if to_index == from_index || to_index >= tab_count {
        return None;
    }
    let (canonical_hover, canonical_pos) = match position {
        TabDropPosition::After if hover_index + 1 < tab_count => {
            (hover_index + 1, TabDropPosition::Before)
        }
        _ => (hover_index, position),
    };
    Some((canonical_hover, canonical_pos))
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClosedWorkspaceTabs {
    pub logs: Vec<LogsTabTarget>,
    pub edits: Vec<EditTabTarget>,
    pub migration_welcome: bool,
    pub whats_new: bool,
}

impl ClosedWorkspaceTabs {
    fn record_ref(&mut self, tab: &WorkspaceTab) {
        match tab {
            WorkspaceTab::Logs(target) => self.logs.push(target.clone()),
            WorkspaceTab::Edit(target) => self.edits.push(target.clone()),
            WorkspaceTab::MigrationWelcome => self.migration_welcome = true,
            WorkspaceTab::WhatsNew(_) => self.whats_new = true,
            WorkspaceTab::View(_) | WorkspaceTab::CustomResource(_) => {}
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ClusterTabsState {
    pub open_tabs: Vec<WorkspaceTab>,
    pub active_tab: Option<WorkspaceTab>,
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerKeyAction {
    Ignored,
    Updated,
    Closed,
    Selected(WorkspaceView),
}

#[derive(Debug, Clone)]
pub struct WorkspaceTabsState {
    by_cluster: HashMap<String, ClusterTabsState>,
    active_cluster_id: Option<String>,
    pub scroll_handle: ScrollHandle,
    pub pending_scroll_to_active: bool,
    pub picker_open: bool,
    pub picker_query: String,
    pub picker_selected_index: usize,
    pub drop_target: Option<(usize, TabDropPosition)>,
    pub dragging_index: Option<usize>,
}

impl Default for WorkspaceTabsState {
    fn default() -> Self {
        Self::new()
    }
}

impl WorkspaceTabsState {
    pub fn new() -> Self {
        Self {
            by_cluster: HashMap::new(),
            active_cluster_id: None,
            scroll_handle: ScrollHandle::new(),
            pending_scroll_to_active: false,
            picker_open: false,
            picker_query: String::new(),
            picker_selected_index: 0,
            drop_target: None,
            dragging_index: None,
        }
    }

    pub fn from_config(config: &OrbitConfig) -> Self {
        let mut state = Self::new();
        for (cluster_id, persisted) in config.workspace_tabs_map() {
            let mut seen = HashSet::new();
            let open_tabs: Vec<WorkspaceTab> = persisted
                .open_tabs
                .iter()
                .filter_map(|id| WorkspaceView::from_id(id))
                .filter(|view| seen.insert(*view))
                .map(WorkspaceTab::View)
                .collect();

            let active_tab = if open_tabs.is_empty() {
                None
            } else {
                persisted
                    .active_tab
                    .as_deref()
                    .and_then(WorkspaceView::from_id)
                    .map(WorkspaceTab::View)
                    .filter(|tab| open_tabs.contains(tab))
                    .or_else(|| open_tabs.first().cloned())
            };

            state.by_cluster.insert(
                cluster_id,
                ClusterTabsState {
                    open_tabs,
                    active_tab,
                },
            );
        }
        state
    }

    pub fn active_cluster_id(&self) -> Option<&str> {
        self.active_cluster_id.as_deref()
    }

    pub fn open_tabs(&self) -> &[WorkspaceTab] {
        self.active_cluster_id
            .as_deref()
            .and_then(|id| self.by_cluster.get(id))
            .map(|c| c.open_tabs.as_slice())
            .unwrap_or(&[])
    }

    pub fn open_views(&self) -> Vec<WorkspaceView> {
        self.open_tabs()
            .iter()
            .filter_map(WorkspaceTab::as_view)
            .collect()
    }

    pub fn active_tab(&self) -> Option<WorkspaceTab> {
        self.active_cluster_id
            .as_deref()
            .and_then(|id| self.by_cluster.get(id))
            .and_then(|c| c.active_tab.clone())
    }

    pub fn active_view(&self) -> Option<WorkspaceView> {
        self.active_tab().and_then(|t| t.as_view())
    }

    pub fn is_bar_visible(&self, has_active_cluster: bool) -> bool {
        has_active_cluster && !self.open_tabs().is_empty()
    }

    pub fn activate_cluster(&mut self, cluster_id: &str) -> Option<WorkspaceView> {
        self.active_cluster_id = Some(cluster_id.to_string());
        self.close_picker();
        self.drop_target = None;
        self.dragging_index = None;
        let entry = self
            .by_cluster
            .entry(cluster_id.to_string())
            .or_insert_with(|| ClusterTabsState {
                open_tabs: vec![WorkspaceTab::View(WorkspaceView::Overview)],
                active_tab: Some(WorkspaceTab::View(WorkspaceView::Overview)),
            });
        self.pending_scroll_to_active = entry.active_tab.is_some();
        entry.active_tab.as_ref().and_then(WorkspaceTab::as_view)
    }

    pub fn activate_disconnected_session(&mut self) {
        self.active_cluster_id = Some(DISCONNECTED_WORKSPACE_CLUSTER_ID.to_string());
        self.close_picker();
        self.drop_target = None;
        self.dragging_index = None;
        self.by_cluster
            .entry(DISCONNECTED_WORKSPACE_CLUSTER_ID.to_string())
            .or_default();
    }

    pub fn clear_active_cluster(&mut self) {
        self.active_cluster_id = None;
        self.close_picker();
        self.drop_target = None;
        self.dragging_index = None;
    }

    pub fn strip_logs_tabs(&mut self) {
        self.strip_ephemeral_tabs();
    }

    pub fn strip_ephemeral_tabs(&mut self) {
        for cluster in self.by_cluster.values_mut() {
            cluster.open_tabs.retain(|t| !t.is_ephemeral());
            if cluster
                .active_tab
                .as_ref()
                .is_some_and(WorkspaceTab::is_ephemeral)
            {
                cluster.active_tab = cluster.open_tabs.first().cloned();
            }
        }
    }

    pub fn strip_ephemeral_tabs_for_cluster(&mut self, cluster_id: &str) {
        if let Some(cluster) = self.by_cluster.get_mut(cluster_id) {
            cluster.open_tabs.retain(|t| !t.is_ephemeral());
            if cluster
                .active_tab
                .as_ref()
                .is_some_and(WorkspaceTab::is_ephemeral)
            {
                cluster.active_tab = cluster.open_tabs.first().cloned();
            }
        }
    }

    fn current_cluster_mut(&mut self) -> Option<&mut ClusterTabsState> {
        let id = self.active_cluster_id.as_ref()?;
        Some(self.by_cluster.entry(id.clone()).or_default())
    }

    pub fn open_tab(&mut self, tab: impl Into<WorkspaceTab>) {
        let tab = tab.into();
        let Some(cluster) = self.current_cluster_mut() else {
            return;
        };
        if !cluster.open_tabs.contains(&tab) {
            cluster.open_tabs.push(tab.clone());
        }
        cluster.active_tab = Some(tab);
        self.pending_scroll_to_active = true;
    }

    pub fn open_logs_tab(&mut self, target: LogsTabTarget) -> bool {
        let tab = WorkspaceTab::Logs(target);
        let Some(cluster) = self.current_cluster_mut() else {
            return false;
        };
        let is_new = !cluster.open_tabs.contains(&tab);
        if is_new {
            cluster.open_tabs.push(tab.clone());
        }
        cluster.active_tab = Some(tab);
        self.pending_scroll_to_active = true;
        is_new
    }

    pub fn open_edit_tab(&mut self, target: EditTabTarget) -> bool {
        let tab = WorkspaceTab::Edit(target);
        let Some(cluster) = self.current_cluster_mut() else {
            return false;
        };
        let is_new = !cluster.open_tabs.contains(&tab);
        if is_new {
            cluster.open_tabs.push(tab.clone());
        }
        cluster.active_tab = Some(tab);
        self.pending_scroll_to_active = true;
        is_new
    }

    pub fn replace_edit_tab(&mut self, from: &EditTabTarget, to: EditTabTarget) {
        let from_tab = WorkspaceTab::Edit(from.clone());
        let to_tab = WorkspaceTab::Edit(to);
        let Some(cluster) = self.current_cluster_mut() else {
            return;
        };
        let to_already_open = cluster.open_tabs.contains(&to_tab);
        if let Some(from_idx) = cluster.open_tabs.iter().position(|t| t == &from_tab) {
            if to_already_open {
                cluster.open_tabs.remove(from_idx);
            } else {
                cluster.open_tabs[from_idx] = to_tab.clone();
            }
        } else if !to_already_open {
            cluster.open_tabs.push(to_tab.clone());
        }
        if cluster.active_tab.as_ref() == Some(&from_tab) {
            cluster.active_tab = Some(to_tab);
            self.pending_scroll_to_active = true;
        }
    }

    pub fn tabs_closed_by_close_others(&self, keep: &WorkspaceTab) -> Vec<EditTabTarget> {
        if !self.open_tabs().contains(keep) {
            return Vec::new();
        }
        self.open_tabs()
            .iter()
            .filter(|t| *t != keep)
            .filter_map(|t| t.as_edit().cloned())
            .collect()
    }

    pub fn tabs_closed_by_close_right(&self, anchor: &WorkspaceTab) -> Vec<EditTabTarget> {
        let tabs = self.open_tabs();
        let Some(idx) = tabs.iter().position(|t| t == anchor) else {
            return Vec::new();
        };
        tabs[(idx + 1)..]
            .iter()
            .filter_map(|t| t.as_edit().cloned())
            .collect()
    }

    pub fn all_open_edit_tabs(&self) -> Vec<EditTabTarget> {
        self.open_tabs()
            .iter()
            .filter_map(|t| t.as_edit().cloned())
            .collect()
    }

    pub fn set_active_tab(&mut self, tab: impl Into<WorkspaceTab>) {
        self.open_tab(tab);
    }

    pub fn activate_next_tab(&mut self) {
        let Some(cluster) = self.current_cluster_mut() else {
            return;
        };
        if cluster.open_tabs.is_empty() {
            return;
        }
        let next_idx = match cluster
            .active_tab
            .as_ref()
            .and_then(|active| cluster.open_tabs.iter().position(|t| t == active))
        {
            Some(idx) => (idx + 1) % cluster.open_tabs.len(),
            None => 0,
        };
        cluster.active_tab = Some(cluster.open_tabs[next_idx].clone());
        self.pending_scroll_to_active = true;
    }

    pub fn activate_prev_tab(&mut self) {
        let Some(cluster) = self.current_cluster_mut() else {
            return;
        };
        if cluster.open_tabs.is_empty() {
            return;
        }
        let prev_idx = match cluster
            .active_tab
            .as_ref()
            .and_then(|active| cluster.open_tabs.iter().position(|t| t == active))
        {
            Some(idx) => {
                if idx == 0 {
                    cluster.open_tabs.len() - 1
                } else {
                    idx - 1
                }
            }
            None => 0,
        };
        cluster.active_tab = Some(cluster.open_tabs[prev_idx].clone());
        self.pending_scroll_to_active = true;
    }

    pub fn close_tab(&mut self, tab: impl Into<WorkspaceTab>) -> ClosedWorkspaceTabs {
        let tab = tab.into();
        let Some(cluster) = self.current_cluster_mut() else {
            return ClosedWorkspaceTabs::default();
        };
        let Some(idx) = cluster.open_tabs.iter().position(|t| *t == tab) else {
            return ClosedWorkspaceTabs::default();
        };
        let removed = cluster.open_tabs.remove(idx);
        if cluster.active_tab.as_ref() == Some(&removed) {
            if cluster.open_tabs.is_empty() {
                cluster.active_tab = None;
            } else if idx < cluster.open_tabs.len() {
                cluster.active_tab = Some(cluster.open_tabs[idx].clone());
            } else {
                cluster.active_tab = Some(cluster.open_tabs[idx - 1].clone());
            }
            self.pending_scroll_to_active = cluster.active_tab.is_some();
        }
        let mut closed = ClosedWorkspaceTabs::default();
        closed.record_ref(&removed);
        closed
    }

    pub fn close_active_tab(&mut self) -> ClosedWorkspaceTabs {
        if let Some(active) = self.active_tab() {
            self.close_tab(active)
        } else {
            ClosedWorkspaceTabs::default()
        }
    }

    pub fn close_other_tabs(&mut self, tab: impl Into<WorkspaceTab>) -> ClosedWorkspaceTabs {
        let tab = tab.into();
        let Some(cluster) = self.current_cluster_mut() else {
            return ClosedWorkspaceTabs::default();
        };
        if !cluster.open_tabs.contains(&tab) {
            return ClosedWorkspaceTabs::default();
        }
        let mut closed = ClosedWorkspaceTabs::default();
        for existing in &cluster.open_tabs {
            if *existing != tab {
                closed.record_ref(existing);
            }
        }
        cluster.open_tabs = vec![tab.clone()];
        cluster.active_tab = Some(tab);
        self.pending_scroll_to_active = true;
        closed
    }

    pub fn close_tabs_to_right(&mut self, tab: impl Into<WorkspaceTab>) -> ClosedWorkspaceTabs {
        let tab = tab.into();
        let Some(cluster) = self.current_cluster_mut() else {
            return ClosedWorkspaceTabs::default();
        };
        let Some(idx) = cluster.open_tabs.iter().position(|t| *t == tab) else {
            return ClosedWorkspaceTabs::default();
        };
        let mut closed = ClosedWorkspaceTabs::default();
        for removed in cluster.open_tabs.drain((idx + 1)..) {
            closed.record_ref(&removed);
        }
        if let Some(active) = &cluster.active_tab
            && !cluster.open_tabs.contains(active)
        {
            cluster.active_tab = Some(tab);
            self.pending_scroll_to_active = true;
        }
        closed
    }

    pub fn close_all_tabs(&mut self) -> ClosedWorkspaceTabs {
        let Some(cluster) = self.current_cluster_mut() else {
            return ClosedWorkspaceTabs::default();
        };
        let mut closed = ClosedWorkspaceTabs::default();
        for removed in cluster.open_tabs.drain(..) {
            closed.record_ref(&removed);
        }
        cluster.active_tab = None;
        closed
    }

    pub fn close_tabs_subset(&mut self, targets: &[WorkspaceTab]) -> ClosedWorkspaceTabs {
        if targets.is_empty() {
            return ClosedWorkspaceTabs::default();
        }
        let Some(cluster) = self.current_cluster_mut() else {
            return ClosedWorkspaceTabs::default();
        };
        let mut closed = ClosedWorkspaceTabs::default();
        cluster.open_tabs.retain(|tab| {
            if targets.contains(tab) {
                closed.record_ref(tab);
                false
            } else {
                true
            }
        });
        if cluster
            .active_tab
            .as_ref()
            .is_some_and(|active| !cluster.open_tabs.contains(active))
        {
            cluster.active_tab = cluster.open_tabs.first().cloned();
        }
        closed
    }

    pub fn sync_order_from_dock(
        &mut self,
        open_tabs: Vec<WorkspaceTab>,
        active_tab: Option<WorkspaceTab>,
    ) -> bool {
        let Some(cluster) = self.current_cluster_mut() else {
            return false;
        };
        let next_active = active_tab
            .filter(|tab| open_tabs.contains(tab))
            .or_else(|| {
                cluster
                    .active_tab
                    .clone()
                    .filter(|tab| open_tabs.contains(tab))
            })
            .or_else(|| open_tabs.first().cloned());
        if cluster.open_tabs == open_tabs && cluster.active_tab == next_active {
            return false;
        }
        cluster.open_tabs = open_tabs;
        cluster.active_tab = next_active;
        true
    }

    pub fn reorder_tab(&mut self, from_index: usize, to_index: usize) {
        let Some(cluster) = self.current_cluster_mut() else {
            return;
        };
        let len = cluster.open_tabs.len();
        if from_index >= len || to_index >= len || from_index == to_index {
            return;
        }
        let moved = cluster.open_tabs.remove(from_index);
        cluster.open_tabs.insert(to_index, moved);
    }

    pub fn update_drop_target(&mut self, hover_index: usize, position: TabDropPosition) -> bool {
        let tab_count = self.open_tabs().len();
        let next = self
            .dragging_index
            .and_then(|from| resolve_tab_drop_target(from, hover_index, position, tab_count));
        if self.drop_target != next {
            self.drop_target = next;
            true
        } else {
            false
        }
    }

    pub fn clear_drop_target(&mut self) -> bool {
        self.drop_target.take().is_some()
    }

    pub fn clear_drag_state(&mut self) -> bool {
        let had_drag = self.dragging_index.take().is_some();
        let had_drop = self.drop_target.take().is_some();
        had_drag || had_drop
    }

    pub fn apply_drop(
        &mut self,
        from_index: usize,
        fallback_hover_index: usize,
        fallback_position: TabDropPosition,
    ) -> bool {
        let (hover_idx, pos) = self
            .drop_target
            .unwrap_or((fallback_hover_index, fallback_position));
        self.clear_drag_state();
        let tab_count = self.open_tabs().len();
        let Some((resolved_hover, resolved_pos)) =
            resolve_tab_drop_target(from_index, hover_idx, pos, tab_count)
        else {
            return false;
        };
        let to_index = calculate_tab_drop_index(from_index, resolved_hover, resolved_pos);
        self.reorder_tab(from_index, to_index);
        true
    }

    pub fn move_tab_left(&mut self, tab: impl Into<WorkspaceTab>) {
        let tab = tab.into();
        let Some(cluster) = self.current_cluster_mut() else {
            return;
        };
        if let Some(idx) = cluster.open_tabs.iter().position(|t| *t == tab)
            && idx > 0
        {
            cluster.open_tabs.swap(idx, idx - 1);
        }
    }

    pub fn move_tab_right(&mut self, tab: impl Into<WorkspaceTab>) {
        let tab = tab.into();
        let Some(cluster) = self.current_cluster_mut() else {
            return;
        };
        if let Some(idx) = cluster.open_tabs.iter().position(|t| *t == tab)
            && idx + 1 < cluster.open_tabs.len()
        {
            cluster.open_tabs.swap(idx, idx + 1);
        }
    }

    pub fn open_picker(&mut self) {
        self.picker_open = true;
        self.picker_query.clear();
        self.picker_selected_index = 0;
    }

    pub fn close_picker(&mut self) {
        self.picker_open = false;
        self.picker_query.clear();
        self.picker_selected_index = 0;
    }

    pub fn clear_picker_query(&mut self) {
        self.picker_query.clear();
        self.picker_selected_index = 0;
    }

    pub fn set_picker_query(&mut self, query: String) {
        self.picker_query = query;
        self.picker_selected_index = 0;
    }

    pub fn move_picker_selection(&mut self, delta: isize) {
        let len = self.filtered_picker_views().len();
        if len == 0 {
            self.picker_selected_index = 0;
            return;
        }
        let current = self.picker_selected_index.min(len - 1) as isize;
        self.picker_selected_index = (current + delta).rem_euclid(len as isize) as usize;
    }

    pub fn confirm_picker_selection(&mut self) -> Option<WorkspaceView> {
        let filtered = self.filtered_picker_views();
        let selected = filtered
            .get(self.picker_selected_index)
            .copied()
            .or_else(|| filtered.first().copied());
        if selected.is_some() {
            self.close_picker();
        }
        selected
    }

    pub fn toggle_picker(&mut self) {
        if self.picker_open {
            self.close_picker();
        } else {
            self.open_picker();
        }
    }

    #[cfg(test)]
    pub fn handle_picker_key(
        &mut self,
        key: &str,
        key_char: Option<&str>,
        has_shortcut_modifier: bool,
    ) -> PickerKeyAction {
        if !self.picker_open {
            return PickerKeyAction::Ignored;
        }
        let normalized_key = key.to_ascii_lowercase();
        if normalized_key == "escape" {
            self.close_picker();
            return PickerKeyAction::Closed;
        }
        if has_shortcut_modifier {
            return PickerKeyAction::Ignored;
        }
        match normalized_key.as_str() {
            "backspace" => {
                self.picker_query.pop();
                self.picker_selected_index = 0;
                PickerKeyAction::Updated
            }
            "down" => {
                self.move_picker_selection(1);
                PickerKeyAction::Updated
            }
            "up" => {
                self.move_picker_selection(-1);
                PickerKeyAction::Updated
            }
            "enter" | "return" => {
                if let Some(view) = self.confirm_picker_selection() {
                    PickerKeyAction::Selected(view)
                } else {
                    PickerKeyAction::Updated
                }
            }
            "space" => {
                self.picker_query.push(' ');
                self.picker_selected_index = 0;
                PickerKeyAction::Updated
            }
            _ => {
                if let Some(ch) = key_char {
                    if !ch.is_empty() && !ch.chars().any(char::is_control) {
                        self.picker_query.push_str(ch);
                        self.picker_selected_index = 0;
                        return PickerKeyAction::Updated;
                    }
                }
                if key.chars().count() == 1 && !key.chars().any(char::is_control) {
                    self.picker_query.push_str(key);
                    self.picker_selected_index = 0;
                    return PickerKeyAction::Updated;
                }
                PickerKeyAction::Ignored
            }
        }
    }

    #[cfg(test)]
    pub fn handle_picker_search_key(&mut self, key: &str, key_char: Option<&str>) -> bool {
        !matches!(
            self.handle_picker_key(key, key_char, false),
            PickerKeyAction::Ignored
        )
    }

    pub fn filtered_picker_views(&self) -> Vec<WorkspaceView> {
        let query = self.picker_query.trim().to_lowercase();
        let mut views = Vec::new();
        for category in SidebarCategory::ALL {
            if category == SidebarCategory::Clusters {
                continue;
            }
            views.extend_from_slice(category.nav_items());
        }

        if query.is_empty() {
            return views;
        }

        views
            .into_iter()
            .filter(|view| {
                view.label().to_lowercase().contains(&query)
                    || view.id().to_lowercase().contains(&query)
                    || view
                        .category()
                        .map(|cat| cat.label().to_lowercase().contains(&query))
                        .unwrap_or(false)
            })
            .collect()
    }

    pub fn persistence_command(&self) -> Option<ClusterBridgeCommand> {
        let cluster_id = self.active_cluster_id.as_ref()?;
        if cluster_id == DISCONNECTED_WORKSPACE_CLUSTER_ID {
            return None;
        }
        let cluster = self.by_cluster.get(cluster_id)?;
        Some(ClusterBridgeCommand::SaveWorkspaceTabs {
            cluster_id: cluster_id.clone(),
            open_tabs: cluster
                .open_tabs
                .iter()
                .filter_map(|t| t.as_view().map(|v| v.id().to_string()))
                .collect(),
            active_tab: cluster
                .active_tab
                .as_ref()
                .and_then(WorkspaceTab::as_view)
                .map(|v| v.id().to_string()),
        })
    }
}
