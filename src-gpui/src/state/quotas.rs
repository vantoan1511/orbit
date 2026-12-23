use crate::components::data_table::DataTableState;
use orbit_core::kubernetes::models::PolicyInfo;
use orbit_core::kubernetes::watchers::WatchUpdate;

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResourceQuotasLoadStatus {
    #[default]
    Idle,
    Loading,
    Loaded,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResourceQuotaKindFilter {
    #[default]
    All,
    ResourceQuota,
    LimitRange,
}

impl ResourceQuotaKindFilter {
    pub const ALL_OPTIONS: [Self; 3] = [Self::All, Self::ResourceQuota, Self::LimitRange];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::ResourceQuota => "ResourceQuota",
            Self::LimitRange => "LimitRange",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ResourceQuotasState {
    pub cluster_id: Option<String>,
    pub generation: u64,
    pub watch_generation: u64,
    pub data_revision: u64,
    pub status: ResourceQuotasLoadStatus,
    pub policies: Vec<PolicyInfo>,
    pub key_index: KeyIndex,
    pub row_cache: FilteredRowsCache<PolicyInfo>,
    pub kind_filter: ResourceQuotaKindFilter,
    pub error_message: Option<String>,
    pub table: DataTableState,
}

impl Default for ResourceQuotasState {
    fn default() -> Self {
        Self::new()
    }
}

impl ResourceQuotasState {
    pub fn new() -> Self {
        Self {
            cluster_id: None,
            generation: 0,
            watch_generation: 0,
            data_revision: 0,
            status: ResourceQuotasLoadStatus::Idle,
            policies: Vec::new(),
            key_index: KeyIndex::default(),
            row_cache: FilteredRowsCache::default(),
            kind_filter: ResourceQuotaKindFilter::All,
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
            .hydrate_from_preferences("resource_quotas", cluster_id, prefs, columns);
    }

    pub fn set_kind_filter(&mut self, filter: ResourceQuotaKindFilter) {
        self.kind_filter = filter;
    }

    pub fn begin_load_for_cluster(&mut self, cluster_id: &str) -> ClusterBridgeCommand {
        let switching_cluster = self.cluster_id.as_deref() != Some(cluster_id);
        self.generation += 1;
        self.cluster_id = Some(cluster_id.to_string());
        self.status = ResourceQuotasLoadStatus::Loading;
        self.error_message = None;
        if switching_cluster {
            self.policies.clear();
            self.key_index.clear();
            self.row_cache.clear();
            self.data_revision = self.data_revision.wrapping_add(1);
            self.kind_filter = ResourceQuotaKindFilter::All;
            self.table.selected_row_key = None;
            self.table.clear_checked_rows();
            self.table.clear_all_pending_rows();
        }
        self.table.loading = self.policies.is_empty();
        self.table.refreshing = !self.policies.is_empty();
        ClusterBridgeCommand::LoadResourceQuotas {
            cluster_id: cluster_id.to_string(),
            generation: self.generation,
        }
    }

    pub fn begin_refresh(&mut self) -> Option<ClusterBridgeCommand> {
        let cluster_id = self.cluster_id.clone()?;
        self.generation += 1;
        self.status = ResourceQuotasLoadStatus::Loading;
        self.error_message = None;
        self.table.loading = self.policies.is_empty();
        self.table.refreshing = !self.policies.is_empty();
        Some(ClusterBridgeCommand::LoadResourceQuotas {
            cluster_id,
            generation: self.generation,
        })
    }

    pub fn reset_for_cluster(&mut self, cluster_id: &str) {
        self.generation += 1;
        self.cluster_id = Some(cluster_id.to_string());
        self.status = ResourceQuotasLoadStatus::Idle;
        self.policies.clear();
        self.key_index.clear();
        self.row_cache.clear();
        self.data_revision = self.data_revision.wrapping_add(1);
        self.kind_filter = ResourceQuotaKindFilter::All;
        self.error_message = None;
        self.table.selected_row_key = None;
        self.table.clear_checked_rows();
        self.table.clear_all_pending_rows();
        self.table.loading = false;
        self.table.refreshing = false;
    }

    pub fn reset_for_disconnected(&mut self) {
        self.generation += 1;
        self.watch_generation = self.watch_generation.wrapping_add(1);
        self.cluster_id = None;
        self.status = ResourceQuotasLoadStatus::Idle;
        self.policies.clear();
        self.key_index.clear();
        self.row_cache.clear();
        self.data_revision = self.data_revision.wrapping_add(1);
        self.kind_filter = ResourceQuotaKindFilter::All;
        self.error_message = None;
        self.table.selected_row_key = None;
        self.table.clear_checked_rows();
        self.table.clear_all_pending_rows();
        self.table.loading = false;
        self.table.refreshing = false;
    }

    fn policy_table_row_key(policy: &PolicyInfo) -> String {
        format!("{}/{}/{}", policy.kind, policy.namespace, policy.name)
    }

    pub fn apply_loaded(
        &mut self,
        cluster_id: &str,
        generation: u64,
        policies: Vec<PolicyInfo>,
    ) -> bool {
        if self.cluster_id.as_deref() == Some(cluster_id) && self.generation == generation {
            self.status = ResourceQuotasLoadStatus::Loaded;
            self.policies = policies;
            self.key_index.rebuild(&self.policies);
            self.table
                .reconcile_checked_rows(self.policies.iter().map(Self::policy_table_row_key));
            self.row_cache.clear();
            self.data_revision = self.data_revision.wrapping_add(1);
            self.error_message = None;
            self.table.loading = false;
            self.table.refreshing = false;
            true
        } else {
            false
        }
    }

    pub fn apply_watch_update_prefixed(
        &mut self,
        cluster_id: &str,
        watch_generation: u64,
        prefix: &str,
        update: WatchUpdate<PolicyInfo>,
    ) -> bool {
        if self.cluster_id.as_deref() != Some(cluster_id)
            || self.watch_generation != watch_generation
        {
            return false;
        }
        let mutated = apply_indexed_watch_update_prefixed(
            &mut self.policies,
            &mut self.key_index,
            &mut self.data_revision,
            prefix,
            update,
        );
        if mutated {
            self.table
                .reconcile_checked_rows(self.policies.iter().map(Self::policy_table_row_key));
        }
        self.status = ResourceQuotasLoadStatus::Loaded;
        self.error_message = None;
        self.table.loading = false;
        self.table.refreshing = false;
        mutated
    }

    pub fn apply_failed(&mut self, cluster_id: &str, generation: u64, message: String) -> bool {
        if self.cluster_id.as_deref() == Some(cluster_id) && self.generation == generation {
            self.status = ResourceQuotasLoadStatus::Error;
            self.error_message = Some(message);
            self.table.loading = false;
            self.table.refreshing = false;
            true
        } else {
            false
        }
    }

    pub fn needs_load_for_cluster(&self, cluster_id: &str) -> bool {
        self.cluster_id.as_deref() != Some(cluster_id)
            || self.status == ResourceQuotasLoadStatus::Idle
    }
}
