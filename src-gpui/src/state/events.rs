use crate::components::data_table::DataTableState;
use orbit_core::kubernetes::models::EventInfo;
use orbit_core::kubernetes::watchers::WatchUpdate;

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EventsLoadStatus {
    #[default]
    Idle,
    Loading,
    Loaded,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EventTypeFilter {
    #[default]
    All,
    Normal,
    Warning,
}

impl EventTypeFilter {
    pub fn matches(self, event_type: &str) -> bool {
        match self {
            Self::All => true,
            Self::Normal => event_type.eq_ignore_ascii_case("normal"),
            Self::Warning => event_type.eq_ignore_ascii_case("warning"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct EventsState {
    pub cluster_id: Option<String>,
    pub generation: u64,
    pub watch_generation: u64,
    pub data_revision: u64,
    pub status: EventsLoadStatus,
    pub events: Vec<EventInfo>,
    pub key_index: KeyIndex,
    pub row_cache: FilteredRowsCache<EventInfo>,
    pub formatted_row_cache: FilteredRowsCache<crate::views::events::FormattedEventRow>,
    pub type_filter: EventTypeFilter,
    pub error_message: Option<String>,
    pub table: DataTableState,
}

impl Default for EventsState {
    fn default() -> Self {
        Self::new()
    }
}

impl EventsState {
    pub fn new() -> Self {
        Self {
            cluster_id: None,
            generation: 0,
            watch_generation: 0,
            data_revision: 0,
            status: EventsLoadStatus::Idle,
            events: Vec::new(),
            key_index: KeyIndex::default(),
            row_cache: FilteredRowsCache::default(),
            formatted_row_cache: FilteredRowsCache::default(),
            type_filter: EventTypeFilter::All,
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
            .hydrate_from_preferences("events", cluster_id, prefs, columns);
    }
    pub fn begin_load_for_cluster(&mut self, cluster_id: &str) -> ClusterBridgeCommand {
        let switching_cluster = self.cluster_id.as_deref() != Some(cluster_id);
        self.generation += 1;
        self.cluster_id = Some(cluster_id.to_string());
        self.status = EventsLoadStatus::Loading;
        self.error_message = None;
        if switching_cluster {
            self.events.clear();
            self.key_index.clear();
            self.row_cache.clear();
            self.formatted_row_cache.clear();
            self.data_revision = self.data_revision.wrapping_add(1);
            self.type_filter = EventTypeFilter::All;
            self.table.selected_row_key = None;
            self.table.clear_checked_rows();
            self.table.clear_all_pending_rows();
        }
        self.table.loading = self.events.is_empty();
        self.table.refreshing = !self.events.is_empty();
        ClusterBridgeCommand::LoadEvents {
            cluster_id: cluster_id.to_string(),
            generation: self.generation,
        }
    }

    pub fn begin_refresh(&mut self) -> Option<ClusterBridgeCommand> {
        let cluster_id = self.cluster_id.clone()?;
        self.generation += 1;
        self.status = EventsLoadStatus::Loading;
        self.error_message = None;
        self.table.loading = self.events.is_empty();
        self.table.refreshing = !self.events.is_empty();
        Some(ClusterBridgeCommand::LoadEvents {
            cluster_id,
            generation: self.generation,
        })
    }

    pub fn reset_for_cluster(&mut self, cluster_id: &str) {
        self.generation += 1;
        self.cluster_id = Some(cluster_id.to_string());
        self.status = EventsLoadStatus::Idle;
        self.events.clear();
        self.key_index.clear();
        self.row_cache.clear();
        self.formatted_row_cache.clear();
        self.data_revision = self.data_revision.wrapping_add(1);
        self.type_filter = EventTypeFilter::All;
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
        self.status = EventsLoadStatus::Idle;
        self.events.clear();
        self.key_index.clear();
        self.row_cache.clear();
        self.formatted_row_cache.clear();
        self.data_revision = self.data_revision.wrapping_add(1);
        self.type_filter = EventTypeFilter::All;
        self.error_message = None;
        self.table.selected_row_key = None;
        self.table.clear_checked_rows();
        self.table.clear_all_pending_rows();
        self.table.loading = false;
        self.table.refreshing = false;
    }

    fn event_table_row_key(ev: &EventInfo) -> String {
        if !ev.uid.is_empty() {
            ev.uid.clone()
        } else {
            format!("{}/{}/{}", ev.namespace, ev.reason, ev.object_name)
        }
    }

    fn enforce_retention_cap(&mut self) {
        if self.events.len() <= MAX_RETAINED_EVENTS {
            return;
        }
        let excess = self.events.len() - MAX_RETAINED_EVENTS;
        self.events.drain(0..excess);
        self.key_index.rebuild(&self.events);
    }

    pub fn apply_loaded(
        &mut self,
        cluster_id: &str,
        generation: u64,
        mut events: Vec<EventInfo>,
    ) -> bool {
        if self.cluster_id.as_deref() == Some(cluster_id) && self.generation == generation {
            if events.len() > MAX_RETAINED_EVENTS {
                let excess = events.len() - MAX_RETAINED_EVENTS;
                events.drain(0..excess);
            }
            self.status = EventsLoadStatus::Loaded;
            self.events = events;
            self.key_index.rebuild(&self.events);
            self.table
                .reconcile_checked_rows(self.events.iter().map(Self::event_table_row_key));
            self.row_cache.clear();
            self.formatted_row_cache.clear();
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
        update: WatchUpdate<EventInfo>,
    ) -> bool {
        if self.cluster_id.as_deref() != Some(cluster_id)
            || self.watch_generation != watch_generation
        {
            return false;
        }
        let mutated = apply_indexed_watch_update(
            &mut self.events,
            &mut self.key_index,
            &mut self.data_revision,
            update,
            |_, _| {},
        );
        self.enforce_retention_cap();
        if mutated {
            self.table
                .reconcile_checked_rows(self.events.iter().map(Self::event_table_row_key));
        }
        self.status = EventsLoadStatus::Loaded;
        self.error_message = None;
        self.table.loading = false;
        self.table.refreshing = false;
        mutated
    }

    pub fn apply_failed(&mut self, cluster_id: &str, generation: u64, message: String) -> bool {
        if self.cluster_id.as_deref() == Some(cluster_id) && self.generation == generation {
            self.status = EventsLoadStatus::Error;
            self.error_message = Some(message);
            self.table.loading = false;
            self.table.refreshing = false;
            true
        } else {
            false
        }
    }

    pub fn needs_load_for_cluster(&self, cluster_id: &str) -> bool {
        self.cluster_id.as_deref() != Some(cluster_id) || self.status == EventsLoadStatus::Idle
    }

    pub fn set_type_filter(&mut self, filter: EventTypeFilter) {
        self.type_filter = filter;
    }
}
