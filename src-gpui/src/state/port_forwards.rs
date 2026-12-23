use std::collections::{HashMap, HashSet};

use crate::components::data_table::DataTableState;
use orbit_core::kubernetes::port_forward::PersistedPortForward;

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PortForwardsLoadStatus {
    #[default]
    Idle,
    Loading,
    Loaded,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PortForwardKindFilter {
    #[default]
    All,
    Service,
    Pod,
    Deployment,
    StatefulSet,
    ReplicaSet,
}

impl PortForwardKindFilter {
    pub fn all() -> &'static [Self] {
        &[
            Self::All,
            Self::Service,
            Self::Pod,
            Self::Deployment,
            Self::StatefulSet,
            Self::ReplicaSet,
        ]
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::All => "All Kinds",
            Self::Service => "Service",
            Self::Pod => "Pod",
            Self::Deployment => "Deployment",
            Self::StatefulSet => "StatefulSet",
            Self::ReplicaSet => "ReplicaSet",
        }
    }

    pub fn matches_kind(&self, kind: &str) -> bool {
        match self {
            Self::All => true,
            Self::Service => kind.eq_ignore_ascii_case("Service"),
            Self::Pod => kind.eq_ignore_ascii_case("Pod"),
            Self::Deployment => kind.eq_ignore_ascii_case("Deployment"),
            Self::StatefulSet => kind.eq_ignore_ascii_case("StatefulSet"),
            Self::ReplicaSet => kind.eq_ignore_ascii_case("ReplicaSet"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct PortForwardsState {
    pub cluster_id: Option<String>,
    pub generation: u64,
    pub data_revision: u64,
    pub status: PortForwardsLoadStatus,
    pub port_forwards: Vec<PersistedPortForward>,
    pub row_cache: FilteredRowsCache<PersistedPortForward>,
    pub stopping_ids: HashSet<String>,
    pub selected_ids: HashSet<String>,
    pub kind_filter: PortForwardKindFilter,
    pub search_query: String,
    pub search_focused: bool,
    pub table: DataTableState,
    pub error_message: Option<String>,
    pending_load_generation: Option<u64>,
    pending_load_cleared: bool,
    pending_load_changes: HashMap<String, Option<PersistedPortForward>>,
}

impl Default for PortForwardsState {
    fn default() -> Self {
        Self::new()
    }
}

impl PortForwardsState {
    pub fn new() -> Self {
        Self {
            cluster_id: None,
            generation: 0,
            data_revision: 0,
            status: PortForwardsLoadStatus::Idle,
            port_forwards: Vec::new(),
            row_cache: FilteredRowsCache::default(),
            stopping_ids: HashSet::new(),
            selected_ids: HashSet::new(),
            kind_filter: PortForwardKindFilter::All,
            search_query: String::new(),
            search_focused: false,
            table: DataTableState::new().with_pagination(),
            error_message: None,
            pending_load_generation: None,
            pending_load_cleared: false,
            pending_load_changes: HashMap::new(),
        }
    }

    pub fn hydrate_table_preferences(
        &mut self,
        cluster_id: Option<&str>,
        prefs: &orbit_core::config::PersistedTablePreferences,
        columns: &[crate::components::TableColumn],
    ) {
        self.table
            .hydrate_from_preferences("port_forwards", cluster_id, prefs, columns);
        self.search_query = self.table.filters.search_query.clone();
    }

    pub fn needs_load_for_cluster(&self, cluster_id: &str) -> bool {
        self.cluster_id.as_deref() != Some(cluster_id)
            || self.status == PortForwardsLoadStatus::Idle
    }

    pub fn begin_load_for_cluster(&mut self, cluster_id: &str) -> ClusterBridgeCommand {
        let switching_cluster = self.cluster_id.as_deref() != Some(cluster_id);
        self.generation += 1;
        self.pending_load_generation = Some(self.generation);
        self.pending_load_cleared = false;
        self.pending_load_changes.clear();
        self.cluster_id = Some(cluster_id.to_string());
        self.status = PortForwardsLoadStatus::Loading;
        self.error_message = None;
        if switching_cluster {
            self.port_forwards.clear();
            self.row_cache.clear();
            self.data_revision = self.data_revision.wrapping_add(1);
            self.stopping_ids.clear();
            self.selected_ids.clear();
            self.kind_filter = PortForwardKindFilter::All;
            self.search_query.clear();
            self.search_focused = false;
            self.table.selected_row_key = None;
        }
        self.table.loading = self.port_forwards.is_empty();
        self.table.refreshing = !self.port_forwards.is_empty();
        ClusterBridgeCommand::LoadPortForwards {
            cluster_id: cluster_id.to_string(),
            generation: self.generation,
        }
    }

    pub fn begin_refresh(&mut self) -> Option<ClusterBridgeCommand> {
        let cluster_id = self.cluster_id.clone()?;
        self.generation += 1;
        self.pending_load_generation = Some(self.generation);
        self.pending_load_cleared = false;
        self.pending_load_changes.clear();
        self.status = PortForwardsLoadStatus::Loading;
        self.error_message = None;
        self.table.loading = self.port_forwards.is_empty();
        self.table.refreshing = !self.port_forwards.is_empty();
        Some(ClusterBridgeCommand::LoadPortForwards {
            cluster_id,
            generation: self.generation,
        })
    }

    pub fn reset_for_cluster(&mut self, cluster_id: &str) {
        self.generation += 1;
        self.pending_load_generation = None;
        self.pending_load_cleared = false;
        self.pending_load_changes.clear();
        self.cluster_id = Some(cluster_id.to_string());
        self.status = PortForwardsLoadStatus::Idle;
        self.port_forwards.clear();
        self.row_cache.clear();
        self.data_revision = self.data_revision.wrapping_add(1);
        self.stopping_ids.clear();
        self.selected_ids.clear();
        self.kind_filter = PortForwardKindFilter::All;
        self.search_query.clear();
        self.search_focused = false;
        self.error_message = None;
        self.table.selected_row_key = None;
        self.table.clear_all_pending_rows();
        self.table.loading = false;
        self.table.refreshing = false;
    }

    pub fn reset_for_disconnected(&mut self) {
        self.generation += 1;
        self.pending_load_generation = None;
        self.pending_load_cleared = false;
        self.pending_load_changes.clear();
        self.cluster_id = None;
        self.status = PortForwardsLoadStatus::Idle;
        self.port_forwards.clear();
        self.row_cache.clear();
        self.data_revision = self.data_revision.wrapping_add(1);
        self.stopping_ids.clear();
        self.selected_ids.clear();
        self.kind_filter = PortForwardKindFilter::All;
        self.search_query.clear();
        self.search_focused = false;
        self.error_message = None;
        self.table.selected_row_key = None;
        self.table.clear_all_pending_rows();
        self.table.loading = false;
        self.table.refreshing = false;
    }

    pub fn apply_loaded(
        &mut self,
        cluster_id: &str,
        generation: u64,
        mut port_forwards: Vec<PersistedPortForward>,
    ) -> bool {
        if self.cluster_id.as_deref() == Some(cluster_id) && self.generation == generation {
            self.status = PortForwardsLoadStatus::Loaded;
            if self.pending_load_generation == Some(generation) {
                if self.pending_load_cleared {
                    port_forwards.clear();
                }
                for (id, changed) in std::mem::take(&mut self.pending_load_changes) {
                    port_forwards.retain(|pf| pf.id != id);
                    if let Some(port_forward) = changed {
                        port_forwards.push(port_forward);
                    }
                }
                self.pending_load_generation = None;
                self.pending_load_cleared = false;
            }
            self.port_forwards = port_forwards;
            self.row_cache.clear();
            self.data_revision = self.data_revision.wrapping_add(1);
            let active_ids: HashSet<&str> =
                self.port_forwards.iter().map(|pf| pf.id.as_str()).collect();
            self.stopping_ids
                .retain(|id| active_ids.contains(id.as_str()));
            self.selected_ids
                .retain(|id| active_ids.contains(id.as_str()));
            self.error_message = None;
            self.table.loading = false;
            self.table.refreshing = false;
            true
        } else {
            false
        }
    }

    pub fn apply_started(&mut self, cluster_id: &str, port_forward: PersistedPortForward) -> bool {
        if self.cluster_id.as_deref() != Some(cluster_id) {
            return false;
        }
        if self.pending_load_generation.is_some() {
            self.pending_load_changes
                .insert(port_forward.id.clone(), Some(port_forward.clone()));
        }
        self.stopping_ids.remove(&port_forward.id);
        self.port_forwards.retain(|pf| pf.id != port_forward.id);
        self.port_forwards.push(port_forward);
        self.row_cache.clear();
        self.data_revision = self.data_revision.wrapping_add(1);
        self.status = PortForwardsLoadStatus::Loaded;
        self.error_message = None;
        self.table.loading = false;
        self.table.refreshing = false;
        true
    }

    pub fn apply_stopped(&mut self, cluster_id: &str, id: &str) -> bool {
        if self.cluster_id.as_deref() != Some(cluster_id) {
            return false;
        }
        if self.pending_load_generation.is_some() {
            self.pending_load_changes.insert(id.to_string(), None);
        }
        self.stopping_ids.remove(id);
        self.selected_ids.remove(id);
        self.port_forwards.retain(|pf| pf.id != id);
        self.row_cache.clear();
        self.data_revision = self.data_revision.wrapping_add(1);
        if self.table.selected_row_key.as_deref() == Some(id) {
            self.table.selected_row_key = None;
        }
        true
    }

    pub fn apply_cleared(&mut self, cluster_id: &str) -> bool {
        if self.cluster_id.as_deref() != Some(cluster_id) {
            return false;
        }
        if self.pending_load_generation.is_some() {
            self.pending_load_cleared = true;
            self.pending_load_changes.clear();
        }
        self.stopping_ids.clear();
        self.selected_ids.clear();
        self.port_forwards.clear();
        self.row_cache.clear();
        self.data_revision = self.data_revision.wrapping_add(1);
        self.table.selected_row_key = None;
        self.status = PortForwardsLoadStatus::Loaded;
        self.error_message = None;
        self.table.loading = false;
        self.table.refreshing = false;
        true
    }

    pub fn apply_failed(&mut self, cluster_id: &str, id: Option<&str>, message: String) -> bool {
        if self.cluster_id.as_deref() != Some(cluster_id) {
            return false;
        }
        if let Some(forward_id) = id {
            self.stopping_ids.remove(forward_id);
        }
        self.error_message = Some(message);
        self.table.loading = false;
        self.table.refreshing = false;
        true
    }

    pub fn mark_stopping(&mut self, id: &str) {
        self.stopping_ids.insert(id.to_string());
    }

    pub fn toggle_select(&mut self, id: &str) {
        if !self.selected_ids.remove(id) {
            self.selected_ids.insert(id.to_string());
        }
    }

    pub fn toggle_select_all_visible(&mut self, visible_ids: &[String]) {
        if visible_ids.is_empty() {
            return;
        }
        let all_selected = visible_ids.iter().all(|id| self.selected_ids.contains(id));
        if all_selected {
            for id in visible_ids {
                self.selected_ids.remove(id);
            }
        } else {
            for id in visible_ids {
                self.selected_ids.insert(id.clone());
            }
        }
    }

    pub fn clear_selection(&mut self) {
        self.selected_ids.clear();
    }

    pub fn set_kind_filter(&mut self, filter: PortForwardKindFilter) {
        self.kind_filter = filter;
    }

    pub fn handle_search_key(&mut self, key: &str, key_char: Option<&str>) -> bool {
        if !self.search_focused {
            return false;
        }
        if key == "escape" {
            if self.search_query.is_empty() {
                self.search_focused = false;
            } else {
                self.search_query.clear();
            }
            return true;
        }
        if key == "backspace" {
            self.search_query.pop();
            return true;
        }
        if let Some(ch_str) = key_char {
            let mut chars = ch_str.chars();
            if let (Some(ch), None) = (chars.next(), chars.next())
                && !ch.is_control()
            {
                self.search_query.push(ch);
                return true;
            }
        }
        false
    }

    pub fn has_local_port(&self, local_port: u16) -> bool {
        self.port_forwards
            .iter()
            .any(|pf| pf.local_port == local_port)
    }
}
