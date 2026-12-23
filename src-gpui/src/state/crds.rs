use std::collections::BTreeMap;

use orbit_core::kubernetes::crds::{CrdInfo, DynamicResourceItem, DynamicResourceSpec};

use crate::components::data_table::DataTableState;
use crate::state::ClusterBridgeCommand;
use crate::watch_state::FilteredRowsCache;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CrdsLoadStatus {
    #[default]
    Idle,
    Loading,
    Loaded,
    Forbidden,
    Error,
}

#[derive(Debug, Clone)]
pub struct CrdsState {
    pub cluster_id: Option<String>,
    pub generation: u64,
    pub data_revision: u64,
    pub status: CrdsLoadStatus,
    pub crds: Vec<CrdInfo>,
    pub row_cache: FilteredRowsCache<CrdInfo>,
    pub error_message: Option<String>,
    pub sidebar_filter: String,
    pub table: DataTableState,
}

impl Default for CrdsState {
    fn default() -> Self {
        Self::new()
    }
}

impl CrdsState {
    pub fn new() -> Self {
        Self {
            cluster_id: None,
            generation: 0,
            data_revision: 0,
            status: CrdsLoadStatus::Idle,
            crds: Vec::new(),
            row_cache: FilteredRowsCache::default(),
            error_message: None,
            sidebar_filter: String::new(),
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
            .hydrate_from_preferences("crds", cluster_id, prefs, columns);
    }

    pub fn reset_for_disconnected(&mut self) {
        self.cluster_id = None;
        self.generation = self.generation.wrapping_add(1);
        self.status = CrdsLoadStatus::Idle;
        self.crds.clear();
        self.row_cache.clear();
        self.data_revision = self.data_revision.wrapping_add(1);
        self.error_message = None;
        self.sidebar_filter.clear();
        self.table.selected_row_key = None;
        self.table.pagination.first = 0;
        self.table.clear_checked_rows();
        self.table.clear_all_pending_rows();
    }

    pub fn needs_load_for_cluster(&self, cluster_id: &str) -> bool {
        self.cluster_id.as_deref() != Some(cluster_id)
            || matches!(self.status, CrdsLoadStatus::Idle)
    }

    pub fn begin_load_for_cluster(
        &mut self,
        cluster_id: &str,
        force_refresh: bool,
    ) -> ClusterBridgeCommand {
        let cluster_changed = self.cluster_id.as_deref() != Some(cluster_id);
        self.cluster_id = Some(cluster_id.to_string());
        self.generation = self.generation.wrapping_add(1);
        self.status = CrdsLoadStatus::Loading;
        self.error_message = None;
        if cluster_changed {
            self.crds.clear();
            self.row_cache.clear();
            self.data_revision = self.data_revision.wrapping_add(1);
            self.sidebar_filter.clear();
            self.table.selected_row_key = None;
            self.table.pagination.first = 0;
            self.table.clear_checked_rows();
            self.table.clear_all_pending_rows();
        }
        ClusterBridgeCommand::LoadCrds {
            cluster_id: cluster_id.to_string(),
            generation: self.generation,
            force_refresh,
        }
    }

    pub fn apply_loaded(&mut self, cluster_id: &str, generation: u64, crds: Vec<CrdInfo>) -> bool {
        if self.cluster_id.as_deref() != Some(cluster_id) || self.generation != generation {
            return false;
        }
        self.status = CrdsLoadStatus::Loaded;
        self.crds = crds;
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
            CrdsLoadStatus::Forbidden
        } else {
            CrdsLoadStatus::Error
        };
        self.error_message = Some(message);
        true
    }

    pub fn find_by_name(&self, name: &str) -> Option<&CrdInfo> {
        self.crds.iter().find(|c| c.name == name)
    }

    pub fn find_by_spec(&self, spec: &DynamicResourceSpec) -> Option<&CrdInfo> {
        self.crds
            .iter()
            .find(|c| c.name == spec.crd_name || (c.group == spec.group && c.plural == spec.plural))
    }

    /// Groups discovered CRDs alphabetically by API group, filtering by `sidebar_filter`
    /// across group, kind, plural, singular, and short names.
    pub fn grouped_crds(&self) -> Vec<(String, Vec<&CrdInfo>)> {
        let query = self.sidebar_filter.trim().to_ascii_lowercase();
        let mut grouped: BTreeMap<String, Vec<&CrdInfo>> = BTreeMap::new();

        for crd in &self.crds {
            if !query.is_empty() && !crd_matches_query(crd, &query) {
                continue;
            }
            let group_key = if crd.group.is_empty() {
                "core".to_string()
            } else {
                crd.group.clone()
            };
            grouped.entry(group_key).or_default().push(crd);
        }

        for items in grouped.values_mut() {
            items.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.name.cmp(&b.name)));
        }

        grouped.into_iter().collect()
    }
}

pub fn crd_matches_query(crd: &CrdInfo, query_lower: &str) -> bool {
    crd.name.to_ascii_lowercase().contains(query_lower)
        || crd.group.to_ascii_lowercase().contains(query_lower)
        || crd.kind.to_ascii_lowercase().contains(query_lower)
        || crd.plural.to_ascii_lowercase().contains(query_lower)
        || crd.singular.to_ascii_lowercase().contains(query_lower)
        || crd
            .short_names
            .iter()
            .any(|s| s.to_ascii_lowercase().contains(query_lower))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DynamicResourcesLoadStatus {
    #[default]
    Idle,
    Loading,
    Loaded,
    Forbidden,
    Error,
}

#[derive(Debug, Clone, Default)]
pub struct DynamicResourcesState {
    pub cluster_id: Option<String>,
    pub active_spec: Option<DynamicResourceSpec>,
    pub generation: u64,
    pub data_revision: u64,
    pub status: DynamicResourcesLoadStatus,
    pub items: Vec<DynamicResourceItem>,
    pub row_cache: FilteredRowsCache<DynamicResourceItem>,
    pub error_message: Option<String>,
    pub table: DataTableState,
}

impl DynamicResourcesState {
    pub fn reset_for_disconnected(&mut self) {
        self.cluster_id = None;
        self.active_spec = None;
        self.generation = self.generation.wrapping_add(1);
        self.status = DynamicResourcesLoadStatus::Idle;
        self.items.clear();
        self.row_cache.clear();
        self.data_revision = self.data_revision.wrapping_add(1);
        self.error_message = None;
        self.reset_table_state();
    }

    fn reset_table_state(&mut self) {
        self.table.sort = None;
        self.table.selected_row_key = None;
        self.table.pagination.first = 0;
        self.table.clear_checked_rows();
        self.table.clear_all_pending_rows();
    }

    pub fn needs_load_for_spec(&self, cluster_id: &str, spec: &DynamicResourceSpec) -> bool {
        self.cluster_id.as_deref() != Some(cluster_id)
            || self.active_spec.as_ref() != Some(spec)
            || matches!(self.status, DynamicResourcesLoadStatus::Idle)
    }

    pub fn begin_load_for_spec(
        &mut self,
        cluster_id: &str,
        spec: DynamicResourceSpec,
    ) -> ClusterBridgeCommand {
        let context_changed = self.cluster_id.as_deref() != Some(cluster_id)
            || self.active_spec.as_ref() != Some(&spec);
        self.cluster_id = Some(cluster_id.to_string());
        self.active_spec = Some(spec.clone());
        self.generation = self.generation.wrapping_add(1);
        self.status = DynamicResourcesLoadStatus::Loading;
        self.error_message = None;
        if context_changed {
            self.items.clear();
            self.row_cache.clear();
            self.data_revision = self.data_revision.wrapping_add(1);
            self.reset_table_state();
        }
        ClusterBridgeCommand::LoadDynamicResources {
            cluster_id: cluster_id.to_string(),
            generation: self.generation,
            spec,
        }
    }

    pub fn apply_loaded(
        &mut self,
        cluster_id: &str,
        generation: u64,
        spec: &DynamicResourceSpec,
        items: Vec<DynamicResourceItem>,
    ) -> bool {
        if self.cluster_id.as_deref() != Some(cluster_id)
            || self.generation != generation
            || self.active_spec.as_ref() != Some(spec)
        {
            return false;
        }
        self.status = DynamicResourcesLoadStatus::Loaded;
        self.items = items;
        self.row_cache.clear();
        self.data_revision = self.data_revision.wrapping_add(1);
        self.error_message = None;
        true
    }

    pub fn apply_failed(
        &mut self,
        cluster_id: &str,
        generation: u64,
        spec: &DynamicResourceSpec,
        forbidden: bool,
        message: String,
    ) -> bool {
        if self.cluster_id.as_deref() != Some(cluster_id)
            || self.generation != generation
            || self.active_spec.as_ref() != Some(spec)
        {
            return false;
        }
        self.status = if forbidden {
            DynamicResourcesLoadStatus::Forbidden
        } else {
            DynamicResourcesLoadStatus::Error
        };
        self.error_message = Some(message);
        true
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use orbit_core::kubernetes::crds::CrdScope;

    use super::*;
    use crate::components::data_table::{SortDirection, SortState};

    fn make_crd(group: &str, kind: &str, plural: &str, short_names: &[&str]) -> CrdInfo {
        CrdInfo {
            name: format!("{plural}.{group}"),
            group: group.to_string(),
            kind: kind.to_string(),
            plural: plural.to_string(),
            singular: kind.to_ascii_lowercase(),
            short_names: short_names.iter().map(|s| s.to_string()).collect(),
            scope: CrdScope::Namespaced,
            preferred_version: "v1".to_string(),
            versions: Vec::new(),
            age: "1d".to_string(),
            created_at: None,
            labels: BTreeMap::new(),
            annotations: BTreeMap::new(),
        }
    }

    #[test]
    fn grouped_crds_sorts_alphabetically_and_filters_by_short_name() {
        let mut state = CrdsState::default();
        let cmd = state.begin_load_for_cluster("ctx-1", false);
        let ClusterBridgeCommand::LoadCrds { generation, .. } = cmd else {
            panic!("expected LoadCrds");
        };
        assert!(state.apply_loaded(
            "ctx-1",
            generation,
            vec![
                make_crd("traefik.io", "IngressRoute", "ingressroutes", &["ir"]),
                make_crd("cert-manager.io", "Issuer", "issuers", &[]),
                make_crd("cert-manager.io", "Certificate", "certificates", &["cert"]),
            ],
        ));

        let groups = state.grouped_crds();
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].0, "cert-manager.io");
        assert_eq!(groups[0].1[0].kind, "Certificate");
        assert_eq!(groups[0].1[1].kind, "Issuer");
        assert_eq!(groups[1].0, "traefik.io");

        state.sidebar_filter = "ir".to_string();
        let filtered = state.grouped_crds();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].1.len(), 1);
        assert_eq!(filtered[0].1[0].kind, "IngressRoute");
    }

    #[test]
    fn crds_state_rejects_stale_generation_and_handles_forbidden() {
        let mut state = CrdsState::default();
        let _ = state.begin_load_for_cluster("ctx-1", false);
        let cmd = state.begin_load_for_cluster("ctx-1", true);
        let ClusterBridgeCommand::LoadCrds { generation, .. } = cmd else {
            panic!("expected LoadCrds");
        };

        assert!(!state.apply_loaded("ctx-1", generation - 1, Vec::new()));
        assert!(state.apply_failed("ctx-1", generation, true, "forbidden".to_string()));
        assert_eq!(state.status, CrdsLoadStatus::Forbidden);
    }

    #[test]
    fn dynamic_resources_resets_table_state_when_switching_crd_spec() {
        let mut state = DynamicResourcesState::default();
        let spec_a = make_crd("cert-manager.io", "Certificate", "certificates", &[]).to_dynamic_spec();
        let spec_b = make_crd("traefik.io", "IngressRoute", "ingressroutes", &[]).to_dynamic_spec();

        let _ = state.begin_load_for_spec("ctx-1", spec_a);
        state.table.sort = Some(SortState {
            column_id: "name".into(),
            direction: SortDirection::Desc,
        });
        state.table.selected_row_key = Some("default/tls".to_string());
        state.table.pagination.first = 25;

        let _ = state.begin_load_for_spec("ctx-1", spec_b);
        assert!(state.table.sort.is_none());
        assert!(state.table.selected_row_key.is_none());
        assert_eq!(state.table.pagination.first, 0);
        assert!(state.items.is_empty());
    }
}
