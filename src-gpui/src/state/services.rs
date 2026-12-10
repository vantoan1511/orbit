use std::collections::HashMap;

use crate::components::data_table::DataTableState;
use orbit_core::kubernetes::models::ServiceInfo;
use orbit_core::kubernetes::services::ServiceEndpointsSnapshot;
use orbit_core::kubernetes::watchers::{WatchAction, WatchUpdate};

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ServicesLoadStatus {
    #[default]
    Idle,
    Loading,
    Loaded,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ServiceTypeFilter {
    #[default]
    All,
    ClusterIP,
    NodePort,
    LoadBalancer,
    ExternalName,
}

impl ServiceTypeFilter {
    pub fn all() -> &'static [Self] {
        &[
            Self::All,
            Self::ClusterIP,
            Self::NodePort,
            Self::LoadBalancer,
            Self::ExternalName,
        ]
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::All => "All",
            Self::ClusterIP => "ClusterIP",
            Self::NodePort => "NodePort",
            Self::LoadBalancer => "LoadBalancer",
            Self::ExternalName => "ExternalName",
        }
    }

    pub fn matches(&self, service_type: &str) -> bool {
        match self {
            Self::All => true,
            Self::ClusterIP => service_type == "ClusterIP",
            Self::NodePort => service_type == "NodePort",
            Self::LoadBalancer => service_type == "LoadBalancer",
            Self::ExternalName => service_type == "ExternalName",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ServicesState {
    pub cluster_id: Option<String>,
    pub generation: u64,
    pub watch_generation: u64,
    pub data_revision: u64,
    pub status: ServicesLoadStatus,
    pub services: Vec<ServiceInfo>,
    pub key_index: KeyIndex,
    pub endpoints_by_key: HashMap<String, ServiceEndpointsSnapshot>,
    pub row_cache: FilteredRowsCache<ServiceInfo>,
    pub type_filter: ServiceTypeFilter,
    pub error_message: Option<String>,
    pub table: DataTableState,
}

impl Default for ServicesState {
    fn default() -> Self {
        Self::new()
    }
}

impl ServicesState {
    pub fn new() -> Self {
        Self {
            cluster_id: None,
            generation: 0,
            watch_generation: 0,
            data_revision: 0,
            status: ServicesLoadStatus::Idle,
            services: Vec::new(),
            key_index: KeyIndex::default(),
            endpoints_by_key: HashMap::new(),
            row_cache: FilteredRowsCache::default(),
            type_filter: ServiceTypeFilter::All,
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
            .hydrate_from_preferences("services", cluster_id, prefs, columns);
    }
    pub fn begin_load_for_cluster(&mut self, cluster_id: &str) -> ClusterBridgeCommand {
        let switching_cluster = self.cluster_id.as_deref() != Some(cluster_id);
        self.generation += 1;
        self.cluster_id = Some(cluster_id.to_string());
        self.status = ServicesLoadStatus::Loading;
        self.error_message = None;
        if switching_cluster {
            self.services.clear();
            self.key_index.clear();
            self.endpoints_by_key.clear();
            self.row_cache.clear();
            self.data_revision = self.data_revision.wrapping_add(1);
            self.type_filter = ServiceTypeFilter::All;
            self.table.selected_row_key = None;
            self.table.clear_checked_rows();
            self.table.clear_all_pending_rows();
        }
        self.table.loading = self.services.is_empty();
        self.table.refreshing = !self.services.is_empty();
        ClusterBridgeCommand::LoadServices {
            cluster_id: cluster_id.to_string(),
            generation: self.generation,
        }
    }

    pub fn begin_refresh(&mut self) -> Option<ClusterBridgeCommand> {
        let cluster_id = self.cluster_id.clone()?;
        self.generation += 1;
        self.status = ServicesLoadStatus::Loading;
        self.error_message = None;
        self.table.loading = self.services.is_empty();
        self.table.refreshing = !self.services.is_empty();
        Some(ClusterBridgeCommand::LoadServices {
            cluster_id,
            generation: self.generation,
        })
    }

    pub fn reset_for_cluster(&mut self, cluster_id: &str) {
        self.generation += 1;
        self.cluster_id = Some(cluster_id.to_string());
        self.status = ServicesLoadStatus::Idle;
        self.services.clear();
        self.key_index.clear();
        self.endpoints_by_key.clear();
        self.row_cache.clear();
        self.data_revision = self.data_revision.wrapping_add(1);
        self.type_filter = ServiceTypeFilter::All;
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
        self.status = ServicesLoadStatus::Idle;
        self.services.clear();
        self.key_index.clear();
        self.endpoints_by_key.clear();
        self.row_cache.clear();
        self.data_revision = self.data_revision.wrapping_add(1);
        self.type_filter = ServiceTypeFilter::All;
        self.error_message = None;
        self.table.selected_row_key = None;
        self.table.clear_checked_rows();
        self.table.clear_all_pending_rows();
        self.table.loading = false;
        self.table.refreshing = false;
    }

    pub fn apply_loaded(
        &mut self,
        cluster_id: &str,
        generation: u64,
        services: Vec<ServiceInfo>,
    ) -> bool {
        if self.cluster_id.as_deref() == Some(cluster_id) && self.generation == generation {
            self.status = ServicesLoadStatus::Loaded;
            self.services = services;
            self.key_index.rebuild(&self.services);
            self.table
                .reconcile_checked_rows(self.services.iter().map(IndexedResourceKey::indexed_key));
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

    pub fn apply_watch_update(
        &mut self,
        cluster_id: &str,
        watch_generation: u64,
        update: WatchUpdate<ServiceInfo>,
    ) -> bool {
        if self.cluster_id.as_deref() != Some(cluster_id)
            || self.watch_generation != watch_generation
        {
            return false;
        }
        let mutated = apply_indexed_watch_update(
            &mut self.services,
            &mut self.key_index,
            &mut self.data_revision,
            update,
            |existing, incoming| {
                if incoming.endpoints == "-" && incoming.endpoints_list.is_empty() {
                    incoming.endpoints = existing.endpoints.clone();
                    incoming.endpoints_list = existing.endpoints_list.clone();
                }
            },
        );
        if !self.endpoints_by_key.is_empty() {
            for (idx, svc) in self.services.iter_mut().enumerate() {
                if svc.endpoints == "-"
                    && svc.endpoints_list.is_empty()
                    && let Some(key) = self.key_index.key_at(idx)
                    && let Some(snap) = self.endpoints_by_key.get(key)
                {
                    svc.endpoints = snap.endpoints.clone();
                    svc.endpoints_list = snap.endpoints_list.clone();
                }
            }
        }
        if mutated {
            self.table
                .reconcile_checked_rows(self.services.iter().map(IndexedResourceKey::indexed_key));
        }
        self.status = ServicesLoadStatus::Loaded;
        self.error_message = None;
        self.table.loading = false;
        self.table.refreshing = false;
        mutated
    }

    pub fn apply_endpoints_watch_update(
        &mut self,
        cluster_id: &str,
        watch_generation: u64,
        update: WatchUpdate<ServiceEndpointsSnapshot>,
    ) -> bool {
        if self.cluster_id.as_deref() != Some(cluster_id)
            || self.watch_generation != watch_generation
        {
            return false;
        }
        let mut mutated = false;
        match update {
            WatchUpdate::Reset(entries) => {
                self.endpoints_by_key = entries.into_iter().collect();
                for (idx, svc) in self.services.iter_mut().enumerate() {
                    let key = self.key_index.key_at(idx).unwrap_or_default();
                    if let Some(snap) = self.endpoints_by_key.get(key) {
                        if svc.endpoints != snap.endpoints
                            || svc.endpoints_list != snap.endpoints_list
                        {
                            svc.endpoints = snap.endpoints.clone();
                            svc.endpoints_list = snap.endpoints_list.clone();
                            mutated = true;
                        }
                    } else if svc.endpoints != "-" || !svc.endpoints_list.is_empty() {
                        svc.endpoints = "-".to_string();
                        svc.endpoints_list.clear();
                        mutated = true;
                    }
                }
            }
            WatchUpdate::Delta(deltas) => {
                for delta in deltas {
                    match delta.action {
                        WatchAction::Applied => {
                            self.endpoints_by_key
                                .insert(delta.key.clone(), delta.item.clone());
                            if let Some(idx) = self.key_index.get(&delta.key) {
                                let svc = &mut self.services[idx];
                                if svc.endpoints != delta.item.endpoints
                                    || svc.endpoints_list != delta.item.endpoints_list
                                {
                                    svc.endpoints = delta.item.endpoints;
                                    svc.endpoints_list = delta.item.endpoints_list;
                                    mutated = true;
                                }
                            }
                        }
                        WatchAction::Deleted => {
                            self.endpoints_by_key.remove(&delta.key);
                            if let Some(idx) = self.key_index.get(&delta.key) {
                                let svc = &mut self.services[idx];
                                if svc.endpoints != "-" || !svc.endpoints_list.is_empty() {
                                    svc.endpoints = "-".to_string();
                                    svc.endpoints_list.clear();
                                    mutated = true;
                                }
                            }
                        }
                    }
                }
            }
        }
        if mutated {
            self.data_revision = self.data_revision.wrapping_add(1);
        }
        mutated
    }

    pub fn apply_failed(&mut self, cluster_id: &str, generation: u64, message: String) -> bool {
        if self.cluster_id.as_deref() == Some(cluster_id) && self.generation == generation {
            self.status = ServicesLoadStatus::Error;
            self.error_message = Some(message);
            self.table.loading = false;
            self.table.refreshing = false;
            true
        } else {
            false
        }
    }

    pub fn needs_load_for_cluster(&self, cluster_id: &str) -> bool {
        self.cluster_id.as_deref() != Some(cluster_id) || self.status == ServicesLoadStatus::Idle
    }
}
