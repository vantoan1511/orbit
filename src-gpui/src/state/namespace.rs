use std::collections::{HashMap, HashSet};

use crate::components::data_table::DataTableState;
use crate::navigation::WorkspaceView;
use orbit_core::config::{OrbitConfig, SelectedNamespacesByViewMap};
use orbit_core::kubernetes::models::NamespaceInfo;
use orbit_core::kubernetes::watchers::WatchUpdate;

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NamespaceLoadStatus {
    #[default]
    Idle,
    Loading,
    Loaded,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ViewNamespaceFilter<'a> {
    pub selected: &'a [String],
    pub selection_revision: u64,
}

impl<'a> ViewNamespaceFilter<'a> {
    pub fn active_selection(&self) -> &'a [String] {
        self.selected
    }

    pub fn is_all_namespaces(&self) -> bool {
        self.selected.is_empty()
    }

    pub fn matches_resource_namespace(&self, resource_namespace: Option<&str>) -> bool {
        if self.selected.is_empty() {
            return true;
        }
        match resource_namespace {
            Some(ns) => self.selected.iter().any(|s| s == ns),
            None => false,
        }
    }

    pub fn summary_label(&self) -> String {
        match self.selected.len() {
            0 => "All Namespaces".to_string(),
            1 => self.selected[0].clone(),
            n => format!("{} +{}", self.selected[0], n - 1),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NamespaceFilterState {
    pub cluster_id: Option<String>,
    pub generation: u64,
    pub watch_generation: u64,
    pub data_revision: u64,
    pub global_selection_revision: u64,
    pub next_selection_revision: u64,
    pub selection_revisions_by_view: HashMap<WorkspaceView, u64>,
    pub status: NamespaceLoadStatus,
    pub namespaces: Vec<NamespaceInfo>,
    pub key_index: KeyIndex,
    pub error_message: Option<String>,
    pub selected_by_view: SelectedNamespacesByViewMap,
    pub open_dropdowns: HashMap<String, String>,
}

impl NamespaceFilterState {
    pub fn from_config(config: &OrbitConfig) -> Self {
        Self {
            selected_by_view: config.selected_namespaces_by_view_map(),
            ..Default::default()
        }
    }

    fn bump_selection_revision_for_view(&mut self, view: WorkspaceView) {
        self.next_selection_revision = self.next_selection_revision.wrapping_add(1).max(1);
        self.selection_revisions_by_view
            .insert(view, self.next_selection_revision);
    }

    fn bump_all_selection_revisions(&mut self) {
        self.global_selection_revision = self.next_selection_revision.wrapping_add(1).max(1);
        self.next_selection_revision = self.global_selection_revision;
        self.selection_revisions_by_view.clear();
    }

    pub fn needs_load_for_cluster(&self, cluster_id: &str) -> bool {
        self.cluster_id.as_deref() != Some(cluster_id) || self.status == NamespaceLoadStatus::Idle
    }

    pub fn begin_load_for_cluster(&mut self, cluster_id: &str) -> ClusterBridgeCommand {
        self.generation += 1;
        self.cluster_id = Some(cluster_id.to_string());
        self.status = NamespaceLoadStatus::Loading;
        self.namespaces.clear();
        self.key_index.clear();
        self.data_revision = self.data_revision.wrapping_add(1);
        self.bump_all_selection_revisions();
        self.error_message = None;
        self.open_dropdowns.clear();
        ClusterBridgeCommand::LoadNamespaces {
            cluster_id: cluster_id.to_string(),
            generation: self.generation,
        }
    }

    pub fn begin_refresh(&mut self) -> Option<ClusterBridgeCommand> {
        let cluster_id = self.cluster_id.clone()?;
        self.generation += 1;
        self.status = NamespaceLoadStatus::Loading;
        self.error_message = None;
        Some(ClusterBridgeCommand::LoadNamespaces {
            cluster_id,
            generation: self.generation,
        })
    }

    pub fn reset_for_disconnected(&mut self) {
        self.generation += 1;
        self.watch_generation = self.watch_generation.wrapping_add(1);
        self.cluster_id = None;
        self.status = NamespaceLoadStatus::Idle;
        self.namespaces.clear();
        self.key_index.clear();
        self.data_revision = self.data_revision.wrapping_add(1);
        self.bump_all_selection_revisions();
        self.error_message = None;
        self.open_dropdowns.clear();
    }

    fn prune_selected_for_cluster(&mut self, cluster_id: &str) -> Vec<(String, Vec<String>)> {
        let valid_names: HashSet<&str> =
            self.namespaces.iter().map(|ns| ns.name.as_str()).collect();
        let Some(views) = self.selected_by_view.get_mut(cluster_id) else {
            return Vec::new();
        };

        let mut pruned_updates = Vec::new();
        let mut empty_views = Vec::new();
        let mut bumped_views = Vec::new();

        for (view_id, current) in views.iter_mut() {
            let filtered: Vec<String> = current
                .iter()
                .filter(|name| valid_names.contains(name.as_str()))
                .cloned()
                .collect();
            if filtered.len() != current.len() {
                if filtered.is_empty() {
                    empty_views.push(view_id.clone());
                } else {
                    *current = filtered.clone();
                }
                pruned_updates.push((view_id.clone(), filtered));
                if let Some(view) = WorkspaceView::from_id(view_id) {
                    bumped_views.push(view);
                }
            }
        }

        for view_id in empty_views {
            views.remove(&view_id);
        }
        if views.is_empty() {
            self.selected_by_view.remove(cluster_id);
        }
        for view in bumped_views {
            self.bump_selection_revision_for_view(view);
        }
        pruned_updates
    }

    pub fn apply_loaded(
        &mut self,
        cluster_id: &str,
        generation: u64,
        namespaces: Vec<NamespaceInfo>,
    ) -> (bool, Vec<(String, Vec<String>)>) {
        if self.cluster_id.as_deref() != Some(cluster_id) || self.generation != generation {
            return (false, Vec::new());
        }
        self.status = NamespaceLoadStatus::Loaded;
        self.error_message = None;
        self.namespaces = namespaces;
        self.key_index.rebuild(&self.namespaces);
        self.data_revision = self.data_revision.wrapping_add(1);
        let pruned_selections = self.prune_selected_for_cluster(cluster_id);
        (true, pruned_selections)
    }

    pub fn apply_watch_update(
        &mut self,
        cluster_id: &str,
        watch_generation: u64,
        update: WatchUpdate<NamespaceInfo>,
    ) -> (bool, Vec<(String, Vec<String>)>) {
        if self.cluster_id.as_deref() != Some(cluster_id)
            || self.watch_generation != watch_generation
        {
            return (false, Vec::new());
        }
        let mutated = apply_indexed_watch_update(
            &mut self.namespaces,
            &mut self.key_index,
            &mut self.data_revision,
            update,
            |_, _| {},
        );
        self.status = NamespaceLoadStatus::Loaded;
        self.error_message = None;
        let pruned = if mutated {
            self.prune_selected_for_cluster(cluster_id)
        } else {
            Vec::new()
        };
        (mutated, pruned)
    }

    pub fn apply_failed(&mut self, cluster_id: &str, generation: u64, message: String) -> bool {
        if self.cluster_id.as_deref() != Some(cluster_id) || self.generation != generation {
            return false;
        }
        self.status = NamespaceLoadStatus::Error;
        self.error_message = Some(message);
        true
    }

    pub fn selection_revision_for_view(&self, view: WorkspaceView) -> u64 {
        if !view.supports_namespace_filter() {
            return 0;
        }
        self.selection_revisions_by_view
            .get(&view)
            .copied()
            .unwrap_or(self.global_selection_revision)
    }

    pub fn view_filter(&self, view: WorkspaceView) -> ViewNamespaceFilter<'_> {
        if !view.supports_namespace_filter() {
            return ViewNamespaceFilter {
                selected: &[],
                selection_revision: 0,
            };
        }
        let selected = self
            .cluster_id
            .as_deref()
            .and_then(|id| self.selected_by_view.get(id))
            .and_then(|views| views.get(view.id()))
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        ViewNamespaceFilter {
            selected,
            selection_revision: self.selection_revision_for_view(view),
        }
    }

    pub fn select_all_namespaces_for_view(&mut self, view: WorkspaceView) -> Option<Vec<String>> {
        if !view.supports_namespace_filter() {
            return None;
        }
        let cluster_id = self.cluster_id.as_deref()?;
        let views = self.selected_by_view.get_mut(cluster_id)?;
        if views.remove(view.id()).is_some() {
            if views.is_empty() {
                self.selected_by_view.remove(cluster_id);
            }
            self.bump_selection_revision_for_view(view);
            Some(Vec::new())
        } else {
            None
        }
    }

    pub fn toggle_namespace_for_view(
        &mut self,
        view: WorkspaceView,
        name: &str,
    ) -> Option<Vec<String>> {
        if !view.supports_namespace_filter() {
            return None;
        }
        let cluster_id = self.cluster_id.clone()?;
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return None;
        }

        let views = self.selected_by_view.entry(cluster_id.clone()).or_default();
        let entry = views.entry(view.id().to_string()).or_default();
        if let Some(pos) = entry.iter().position(|n| n == trimmed) {
            entry.remove(pos);
        } else {
            entry.push(trimmed.to_string());
        }

        let updated = entry.clone();
        if updated.is_empty() {
            views.remove(view.id());
            if views.is_empty() {
                self.selected_by_view.remove(&cluster_id);
            }
        }
        self.bump_selection_revision_for_view(view);
        Some(updated)
    }

    pub fn set_single_namespace_for_view(
        &mut self,
        view: WorkspaceView,
        name: &str,
    ) -> Option<Vec<String>> {
        if !view.supports_namespace_filter() {
            return None;
        }
        let cluster_id = self.cluster_id.clone()?;
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return None;
        }

        let target = vec![trimmed.to_string()];
        let views = self.selected_by_view.entry(cluster_id).or_default();
        if views.get(view.id()) == Some(&target) {
            return None;
        }
        views.insert(view.id().to_string(), target.clone());
        self.bump_selection_revision_for_view(view);
        Some(target)
    }

    pub fn filtered_namespaces_for(&self, tab_id: &str) -> Vec<&NamespaceInfo> {
        let query = self.search_query_for(tab_id).trim().to_lowercase();
        if query.is_empty() {
            self.namespaces.iter().collect()
        } else {
            self.namespaces
                .iter()
                .filter(|ns| ns.name.to_lowercase().contains(&query))
                .collect()
        }
    }

    pub fn is_dropdown_open(&self) -> bool {
        !self.open_dropdowns.is_empty()
    }

    pub fn is_dropdown_open_for(&self, tab_id: &str) -> bool {
        self.open_dropdowns.contains_key(tab_id)
    }

    pub fn open_dropdown_for(&mut self, tab_id: &str) {
        self.open_dropdowns
            .entry(tab_id.to_string())
            .or_default();
    }

    pub fn close_dropdown_for(&mut self, tab_id: &str) {
        self.open_dropdowns.remove(tab_id);
    }

    pub fn close_all_dropdowns(&mut self) {
        self.open_dropdowns.clear();
    }

    pub fn search_query_for(&self, tab_id: &str) -> &str {
        self.open_dropdowns
            .get(tab_id)
            .map(String::as_str)
            .unwrap_or("")
    }

    pub fn set_search_query_for(&mut self, tab_id: &str, query: String) {
        if let Some(entry) = self.open_dropdowns.get_mut(tab_id) {
            *entry = query;
        }
    }

    #[cfg(test)]
    pub fn handle_search_key(&mut self, tab_id: &str, key: &str, key_char: Option<&str>) -> bool {
        if key == "backspace" {
            if let Some(entry) = self.open_dropdowns.get_mut(tab_id) {
                entry.pop();
            }
            return true;
        }
        if key == "escape" {
            self.close_dropdown_for(tab_id);
            return true;
        }
        if let Some(ch) = key_char
            && !ch.chars().any(char::is_control)
        {
            self.open_dropdowns
                .entry(tab_id.to_string())
                .or_default()
                .push_str(ch);
            return true;
        }
        false
    }
}

#[derive(Debug, Clone)]
pub struct NamespacesViewState {
    pub table: DataTableState,
    pub row_cache: FilteredRowsCache<NamespaceInfo>,
}

impl Default for NamespacesViewState {
    fn default() -> Self {
        Self::new()
    }
}

impl NamespacesViewState {
    pub fn new() -> Self {
        Self {
            table: DataTableState::new().with_pagination(),
            row_cache: FilteredRowsCache::default(),
        }
    }

    pub fn hydrate_table_preferences(
        &mut self,
        cluster_id: Option<&str>,
        prefs: &orbit_core::config::PersistedTablePreferences,
        columns: &[crate::components::TableColumn],
    ) {
        self.table
            .hydrate_from_preferences("namespaces", cluster_id, prefs, columns);
    }

    pub fn reset_for_cluster(&mut self) {
        self.table.selected_row_key = None;
        self.table.clear_checked_rows();
        self.table.clear_all_pending_rows();
        self.table.loading = false;
        self.table.refreshing = false;
        self.row_cache.clear();
    }

    pub fn reset_for_disconnected(&mut self) {
        self.table.selected_row_key = None;
        self.table.clear_checked_rows();
        self.table.clear_all_pending_rows();
        self.table.loading = false;
        self.table.refreshing = false;
        self.row_cache.clear();
    }

    pub fn reconcile_checked_rows(&mut self, namespaces: &[NamespaceInfo]) -> bool {
        self.table
            .reconcile_checked_rows(namespaces.iter().map(|ns| ns.name.as_str()))
    }
}
