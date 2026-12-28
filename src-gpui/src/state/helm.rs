use orbit_core::helm::HelmReleaseSummary;

use crate::components::data_table::DataTableState;
use crate::state::ClusterBridgeCommand;
use crate::watch_state::FilteredRowsCache;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HelmReleasesLoadStatus {
    #[default]
    Idle,
    Loading,
    Loaded,
    Forbidden,
    Error,
}

#[derive(Debug, Clone)]
pub struct HelmReleasesState {
    pub cluster_id: Option<String>,
    pub generation: u64,
    pub data_revision: u64,
    pub status: HelmReleasesLoadStatus,
    pub releases: Vec<HelmReleaseSummary>,
    pub loaded_namespaces: Option<Vec<String>>,
    pub row_cache: FilteredRowsCache<HelmReleaseSummary>,
    pub error_message: Option<String>,
    pub table: DataTableState,
}

impl Default for HelmReleasesState {
    fn default() -> Self {
        Self::new()
    }
}

impl HelmReleasesState {
    pub fn new() -> Self {
        Self {
            cluster_id: None,
            generation: 0,
            data_revision: 0,
            status: HelmReleasesLoadStatus::Idle,
            releases: Vec::new(),
            loaded_namespaces: None,
            row_cache: FilteredRowsCache::default(),
            error_message: None,
            table: DataTableState::new().with_pagination(),
        }
    }

    pub fn hydrate_table_preferences(
        &mut self,
        cluster_id: Option<&str>,
        prefs: &orbit_core::config::PersistedTablePreferences,
        columns: &[crate::components::TableColumn],
    ) {
        self.table
            .hydrate_from_preferences("helm_releases", cluster_id, prefs, columns);
    }

    pub fn reset_for_disconnected(&mut self) {
        self.cluster_id = None;
        self.generation = self.generation.wrapping_add(1);
        self.status = HelmReleasesLoadStatus::Idle;
        self.releases.clear();
        self.loaded_namespaces = None;
        self.row_cache.clear();
        self.data_revision = self.data_revision.wrapping_add(1);
        self.error_message = None;
        self.table.selected_row_key = None;
        self.table.pagination.first = 0;
        self.table.clear_checked_rows();
        self.table.clear_all_pending_rows();
    }

    pub fn needs_load_for_cluster(&self, cluster_id: &str) -> bool {
        self.cluster_id.as_deref() != Some(cluster_id)
            || matches!(self.status, HelmReleasesLoadStatus::Idle)
    }

    /// Returns true if switching the active namespace selection requires a fresh API fetch:
    /// - After a cluster-wide `Forbidden`, `Error`, or `Idle` state, selecting a specific
    ///   namespace (or retrying) should trigger a fresh scoped load.
    /// - If the previous load was scoped to specific namespace(s), changing to a different
    ///   namespace set (or back to `All Namespaces`) requires re-fetching.
    pub fn needs_reload_for_namespaces(&self, next_namespaces: Option<&[String]>) -> bool {
        if matches!(
            self.status,
            HelmReleasesLoadStatus::Forbidden
                | HelmReleasesLoadStatus::Error
                | HelmReleasesLoadStatus::Idle
        ) {
            return true;
        }
        let normalized_next = next_namespaces.and_then(|list| normalize_namespaces(list.to_vec()));
        match (&self.loaded_namespaces, normalized_next) {
            (None, _) => false,
            (Some(loaded), Some(next)) => loaded != &next,
            (Some(_), None) => true,
        }
    }

    pub fn begin_load_for_cluster(
        &mut self,
        cluster_id: &str,
        namespaces: Option<Vec<String>>,
    ) -> ClusterBridgeCommand {
        let cluster_changed = self.cluster_id.as_deref() != Some(cluster_id);
        let normalized_ns = namespaces.and_then(normalize_namespaces);

        self.cluster_id = Some(cluster_id.to_string());
        self.generation = self.generation.wrapping_add(1);
        self.status = HelmReleasesLoadStatus::Loading;
        self.loaded_namespaces = normalized_ns.clone();
        self.error_message = None;
        if cluster_changed {
            self.releases.clear();
            self.row_cache.clear();
            self.data_revision = self.data_revision.wrapping_add(1);
            self.table.selected_row_key = None;
            self.table.pagination.first = 0;
            self.table.clear_checked_rows();
            self.table.clear_all_pending_rows();
        }
        ClusterBridgeCommand::LoadHelmReleases {
            cluster_id: cluster_id.to_string(),
            generation: self.generation,
            namespaces: normalized_ns,
        }
    }

    pub fn apply_loaded(
        &mut self,
        cluster_id: &str,
        generation: u64,
        releases: Vec<HelmReleaseSummary>,
    ) -> bool {
        if self.cluster_id.as_deref() != Some(cluster_id) || self.generation != generation {
            return false;
        }
        self.status = HelmReleasesLoadStatus::Loaded;
        self.releases = releases;
        self.row_cache.clear();
        self.data_revision = self.data_revision.wrapping_add(1);
        self.error_message = None;
        true
    }

    pub fn apply_failed(
        &mut self,
        cluster_id: &str,
        generation: u64,
        forbidden: bool,
        message: String,
    ) -> bool {
        if self.cluster_id.as_deref() != Some(cluster_id) || self.generation != generation {
            return false;
        }
        self.status = if forbidden {
            HelmReleasesLoadStatus::Forbidden
        } else {
            HelmReleasesLoadStatus::Error
        };
        self.error_message = Some(message);
        true
    }

    pub fn badge_count(&self) -> Option<usize> {
        if matches!(self.status, HelmReleasesLoadStatus::Loaded) {
            Some(self.releases.len())
        } else {
            None
        }
    }
}

fn normalize_namespaces(mut list: Vec<String>) -> Option<Vec<String>> {
    list.retain(|ns| !ns.trim().is_empty());
    if list.is_empty() {
        None
    } else {
        list.sort();
        list.dedup();
        Some(list)
    }
}

#[cfg(test)]
#[path = "../tests/helm.rs"]
mod tests;
