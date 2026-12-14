use std::collections::{HashMap, HashSet};
use std::ops::Range;

use gpui::component::table::TableState;
use gpui::{Entity, Pixels, SharedString, UniformListScrollHandle, px};
use lucide_icons::Icon;
use orbit_core::config::{
    ALLOWED_TABLE_PAGE_SIZES, DEFAULT_TABLE_PAGE_SIZE, PersistedClusterTableFilters,
    PersistedSortDirection, PersistedTableConfig, PersistedTablePreferences,
};

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaginationMode {
    /// Slices `0..row_count` locally using `first` and `page_size`.
    Client,
    /// Rows passed in are already the current page; `total_records` drives paginator bounds.
    Lazy { total_records: usize },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageSlice {
    pub range: Range<usize>,
    pub clamped_first: usize,
    pub page: usize,
    pub total_pages: usize,
    pub total_records: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TablePaginationState {
    pub enabled: bool,
    pub first: usize,
    pub page_size: usize,
    pub mode: PaginationMode,
}

impl Default for TablePaginationState {
    fn default() -> Self {
        Self {
            enabled: false,
            first: 0,
            page_size: DEFAULT_TABLE_PAGE_SIZE,
            mode: PaginationMode::Client,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableFilterState {
    pub search_query: String,
    pub search_focused: bool,
    pub extra_filters: HashMap<String, String>,
}

pub fn paginate_rows_range(
    row_count: usize,
    first: usize,
    page_size: usize,
    mode: PaginationMode,
) -> PageSlice {
    let effective_size = page_size.max(1);
    let total_records = match mode {
        PaginationMode::Client => row_count,
        PaginationMode::Lazy { total_records } => total_records,
    };

    if total_records == 0 {
        return PageSlice {
            range: 0..0,
            clamped_first: 0,
            page: 0,
            total_pages: 1,
            total_records: 0,
        };
    }

    let total_pages = total_records.div_ceil(effective_size);
    let clamped_page = (first / effective_size).min(total_pages - 1);
    let clamped_first = clamped_page * effective_size;

    let range = match mode {
        PaginationMode::Client => {
            let end = (clamped_first + effective_size).min(row_count);
            clamped_first.min(end)..end
        }
        PaginationMode::Lazy { .. } => 0..row_count.min(effective_size),
    };

    PageSlice {
        range,
        clamped_first,
        page: clamped_page,
        total_pages,
        total_records,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableBodyMode {
    LoadingSkeleton,
    Empty,
    Rows,
    RefreshingRows,
}

#[derive(Debug, Clone)]
pub struct DataTableState {
    pub sort: Option<SortState>,
    pub selected_row_key: Option<String>,
    pub selection_enabled: bool,
    pub checked_row_keys: HashSet<String>,
    pub pending_rows: HashMap<String, crate::state::PendingMutationKind>,
    pub scroll_handle: UniformListScrollHandle,
    pub loading: bool,
    pub refreshing: bool,
    pub empty_message: SharedString,
    pub pagination: TablePaginationState,
    pub filters: TableFilterState,
    pub hidden_columns: HashSet<String>,
    pub config_popover_open: bool,
    pub column_widths: HashMap<String, f32>,
    pub data_revision: u64,
    pub kit_table: Option<Entity<TableState<OrbitTableDelegate>>>,
}

impl Default for DataTableState {
    fn default() -> Self {
        Self::new()
    }
}

impl DataTableState {
    pub fn new() -> Self {
        Self {
            sort: None,
            selected_row_key: None,
            selection_enabled: true,
            checked_row_keys: HashSet::new(),
            pending_rows: HashMap::new(),
            scroll_handle: UniformListScrollHandle::new(),
            loading: false,
            refreshing: false,
            empty_message: SharedString::from(DEFAULT_EMPTY_MESSAGE),
            pagination: TablePaginationState::default(),
            filters: TableFilterState::default(),
            hidden_columns: HashSet::new(),
            config_popover_open: false,
            column_widths: HashMap::new(),
            data_revision: 0,
            kit_table: None,
        }
    }

    pub fn with_selection(mut self, enabled: bool) -> Self {
        self.selection_enabled = enabled;
        self
    }

    pub fn is_row_checked(&self, row_key: &str) -> bool {
        self.checked_row_keys.contains(row_key)
    }

    pub fn toggle_row_checked(&mut self, row_key: impl Into<String>) -> bool {
        let key = row_key.into();
        if self.checked_row_keys.remove(&key) {
            false
        } else {
            self.checked_row_keys.insert(key);
            true
        }
    }

    pub fn set_row_checked(&mut self, row_key: impl Into<String>, checked: bool) {
        let key = row_key.into();
        if checked {
            self.checked_row_keys.insert(key);
        } else {
            self.checked_row_keys.remove(&key);
        }
    }

    pub fn set_all_rows_checked<I, S>(&mut self, row_keys: I, checked: bool)
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        if checked {
            for key in row_keys {
                self.checked_row_keys.insert(key.as_ref().to_string());
            }
        } else {
            for key in row_keys {
                self.checked_row_keys.remove(key.as_ref());
            }
        }
    }

    pub fn clear_checked_rows(&mut self) {
        self.checked_row_keys.clear();
    }

    pub fn set_row_pending(
        &mut self,
        row_key: impl Into<String>,
        kind: crate::state::PendingMutationKind,
    ) {
        self.pending_rows.insert(row_key.into(), kind);
    }

    pub fn clear_row_pending(&mut self, row_key: &str) {
        self.pending_rows.remove(row_key);
    }

    pub fn clear_all_pending_rows(&mut self) {
        self.pending_rows.clear();
    }

    pub fn pending_row_action(&self, row_key: &str) -> Option<crate::state::PendingMutationKind> {
        self.pending_rows.get(row_key).copied()
    }

    /// Retains only checked keys that exist in `valid_row_keys`.
    /// Returns `true` if any stale keys were removed.
    pub fn reconcile_checked_rows<I, S>(&mut self, valid_row_keys: I) -> bool
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        if self.checked_row_keys.is_empty() {
            return false;
        }
        let valid: HashSet<String> = valid_row_keys
            .into_iter()
            .map(|k| k.as_ref().to_string())
            .collect();
        let before = self.checked_row_keys.len();
        self.checked_row_keys.retain(|key| valid.contains(key));
        self.checked_row_keys.len() != before
    }

    pub fn checked_row_count(&self) -> usize {
        self.checked_row_keys.len()
    }

    pub fn selection_header_state<I, S>(&self, visible_row_keys: I) -> SelectionHeaderState
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut total_visible = 0usize;
        let mut selected_visible = 0usize;
        for key in visible_row_keys {
            total_visible += 1;
            if self.checked_row_keys.contains(key.as_ref()) {
                selected_visible += 1;
            }
        }
        resolve_selection_header_state(total_visible, selected_visible)
    }

    pub fn with_empty_message(mut self, message: impl Into<SharedString>) -> Self {
        self.empty_message = message.into();
        self
    }

    pub fn with_pagination(mut self) -> Self {
        self.pagination.enabled = true;
        self.pagination.mode = PaginationMode::Client;
        self
    }

    pub fn with_lazy_pagination(mut self, total_records: usize) -> Self {
        self.pagination.enabled = true;
        self.pagination.mode = PaginationMode::Lazy { total_records };
        self
    }

    pub fn reset_page(&mut self) {
        self.pagination.first = 0;
        self.scroll_handle
            .scroll_to_item(0, gpui::ScrollStrategy::Top);
    }

    pub fn set_search_query(&mut self, query: impl Into<String>) {
        self.filters.search_query = query.into();
        self.reset_page();
    }

    pub fn set_extra_filter(&mut self, key: impl Into<String>, value: impl Into<String>) {
        let key = key.into();
        let value = value.into();
        if value.trim().is_empty() {
            self.filters.extra_filters.remove(&key);
        } else {
            self.filters.extra_filters.insert(key, value);
        }
        self.reset_page();
    }

    pub fn clear_filters(&mut self) {
        self.filters.search_query.clear();
        self.filters.extra_filters.clear();
        self.reset_page();
    }

    pub fn has_active_filters(&self, defaults: &[(&str, &str)]) -> bool {
        if !self.filters.search_query.trim().is_empty() {
            return true;
        }
        for (key, value) in &self.filters.extra_filters {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                continue;
            }
            let is_default = defaults.iter().any(|(def_k, def_v)| {
                *def_k == key.as_str() && def_v.eq_ignore_ascii_case(trimmed)
            });
            if !is_default {
                return true;
            }
        }
        false
    }

    pub fn visible_columns(&self, all_columns: &[TableColumn]) -> Vec<TableColumn> {
        all_columns
            .iter()
            .filter(|col| col.locked || !self.hidden_columns.contains(col.id.as_ref()))
            .cloned()
            .collect()
    }

    pub fn resolved_visible_columns(&self, all_columns: &[TableColumn]) -> Vec<TableColumn> {
        self.visible_columns(all_columns)
            .into_iter()
            .map(|mut col| {
                col.width = self.resolve_column_width(&col);
                col
            })
            .collect()
    }

    pub fn resolved_fallback_columns(&self, all_columns: &[TableColumn]) -> Vec<TableColumn> {
        self.visible_columns(all_columns)
            .into_iter()
            .map(|mut col| {
                col.width = ColumnWidth::Fixed(px(resolve_table_column_px(&col, self)));
                col
            })
            .collect()
    }

    pub fn toggle_column(&mut self, col_id: &str, locked: bool) -> bool {
        if locked {
            return false;
        }
        if !self.hidden_columns.remove(col_id) {
            self.hidden_columns.insert(col_id.to_string());
        }
        true
    }

    pub fn set_all_columns_visible(&mut self, all_columns: &[TableColumn], visible: bool) {
        if visible {
            self.hidden_columns.clear();
        } else {
            self.hidden_columns = all_columns
                .iter()
                .filter(|col| !col.locked)
                .map(|col| col.id.to_string())
                .collect();
        }
    }

    pub fn reset_columns(&mut self, all_columns: &[TableColumn]) {
        self.hidden_columns = all_columns
            .iter()
            .filter(|col| !col.locked && !col.default_visible)
            .map(|col| col.id.to_string())
            .collect();
        self.reset_column_widths();
    }

    pub fn has_custom_columns(&self, all_columns: &[TableColumn]) -> bool {
        let default_hidden: HashSet<&str> = all_columns
            .iter()
            .filter(|col| !col.locked && !col.default_visible)
            .map(|col| col.id.as_ref())
            .collect();
        let current_hidden: HashSet<&str> = all_columns
            .iter()
            .filter(|col| !col.locked && self.hidden_columns.contains(col.id.as_ref()))
            .map(|col| col.id.as_ref())
            .collect();
        current_hidden != default_hidden || !self.column_widths.is_empty()
    }

    pub fn resolve_column_width(&self, col: &TableColumn) -> ColumnWidth {
        if let Some(&width) = self.column_widths.get(col.id.as_ref()) {
            ColumnWidth::Fixed(px(clamp_column_width(width, col.min_resize_width())))
        } else {
            col.width
        }
    }

    pub fn reset_column_width(&mut self, col_id: &str) -> bool {
        self.column_widths.remove(col_id).is_some()
    }

    pub fn reset_column_widths(&mut self) {
        self.column_widths.clear();
    }

    pub fn apply_kit_column_widths(&mut self, columns: &[TableColumn], widths: &[Pixels]) -> bool {
        let data_widths = if self.selection_enabled && widths.len() == columns.len() + 1 {
            &widths[1..]
        } else {
            widths
        };
        let mut changed = false;
        for (col, width) in columns.iter().zip(data_widths.iter()) {
            let clamped = clamp_column_width(f32::from(*width), col.min_resize_width());
            let prev = self.column_widths.get(col.id.as_ref()).copied();
            if prev.is_none_or(|p| (p - clamped).abs() > 0.5) {
                self.column_widths.insert(col.id.to_string(), clamped);
                changed = true;
            }
        }
        changed
    }

    pub fn clamp_column_widths_for_viewport(
        &mut self,
        columns: &[TableColumn],
        container_width: f32,
    ) -> bool {
        let mut changed = false;
        for col in columns {
            let Some(current) = self.column_widths.get_mut(col.id.as_ref()) else {
                continue;
            };
            let min_w = col.min_resize_width();
            let max_w = hydrated_column_max_width(min_w, container_width);
            let clamped = current.clamp(min_w, max_w);
            if (*current - clamped).abs() > 0.01 {
                *current = clamped;
                changed = true;
            }
        }
        changed
    }

    pub fn sync_selected_row(&self, row_keys: &[String]) -> Option<usize> {
        let selected = self.selected_row_key.as_deref()?;
        row_keys.iter().position(|k| k == selected)
    }

    pub fn hydrate_from_preferences(
        &mut self,
        table_id: &str,
        cluster_id: Option<&str>,
        prefs: &PersistedTablePreferences,
        columns: &[TableColumn],
    ) {
        if let Some(table_cfg) = prefs.tables.get(table_id) {
            self.pagination.page_size = table_cfg
                .page_size
                .filter(|sz| ALLOWED_TABLE_PAGE_SIZES.contains(sz))
                .unwrap_or(DEFAULT_TABLE_PAGE_SIZE);

            let locked_ids: HashSet<&str> = columns
                .iter()
                .filter(|c| c.locked)
                .map(|c| c.id.as_ref())
                .collect();
            let valid_ids: HashSet<&str> = columns.iter().map(|c| c.id.as_ref()).collect();

            self.hidden_columns = table_cfg
                .hidden_columns
                .iter()
                .filter(|id| {
                    let s = id.as_str();
                    !locked_ids.contains(s) && (valid_ids.is_empty() || valid_ids.contains(s))
                })
                .cloned()
                .collect();

            self.sort = match (&table_cfg.sort_column, table_cfg.sort_direction) {
                (Some(col), Some(dir))
                    if valid_ids.is_empty() || valid_ids.contains(col.as_str()) =>
                {
                    Some(SortState {
                        column_id: col.clone(),
                        direction: match dir {
                            PersistedSortDirection::Asc => SortDirection::Asc,
                            PersistedSortDirection::Desc => SortDirection::Desc,
                        },
                    })
                }
                _ => None,
            };

            self.column_widths = table_cfg
                .column_widths
                .iter()
                .filter_map(|(col_id, &width)| {
                    let trimmed = col_id.trim();
                    if trimmed.is_empty() || width == 0 {
                        return None;
                    }
                    if !valid_ids.is_empty() && !valid_ids.contains(trimmed) {
                        return None;
                    }
                    let min_width = columns
                        .iter()
                        .find(|c| c.id.as_ref() == trimmed)
                        .map(|c| c.min_resize_width())
                        .unwrap_or(DEFAULT_MIN_COLUMN_WIDTH);
                    Some((
                        trimmed.to_string(),
                        clamp_column_width(width as f32, min_width),
                    ))
                })
                .collect();
        } else {
            self.pagination.page_size = DEFAULT_TABLE_PAGE_SIZE;
            self.reset_columns(columns);
            self.sort = None;
        }

        if let Some(cluster_filters) = cluster_id
            .and_then(|cid| prefs.clusters.get(cid))
            .and_then(|tables| tables.get(table_id))
        {
            self.filters.search_query = cluster_filters.search_query.clone();
            self.filters.extra_filters = cluster_filters.extra_filters.clone();
        } else {
            self.filters.search_query.clear();
            self.filters.extra_filters.clear();
        }

        self.reset_page();
    }

    pub fn to_persisted_config(&self) -> PersistedTableConfig {
        let mut hidden_columns: Vec<String> = self.hidden_columns.iter().cloned().collect();
        hidden_columns.sort();

        let column_widths: HashMap<String, u32> = self
            .column_widths
            .iter()
            .filter_map(|(col_id, &width)| {
                let trimmed = col_id.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    let clamped =
                        clamp_column_width(width, DEFAULT_MIN_COLUMN_WIDTH).round() as u32;
                    Some((trimmed.to_string(), clamped))
                }
            })
            .collect();

        PersistedTableConfig {
            page_size: if self.pagination.enabled {
                Some(self.pagination.page_size)
            } else {
                None
            },
            hidden_columns,
            sort_column: self.sort.as_ref().map(|s| s.column_id.clone()),
            sort_direction: self.sort.as_ref().map(|s| match s.direction {
                SortDirection::Asc => PersistedSortDirection::Asc,
                SortDirection::Desc => PersistedSortDirection::Desc,
            }),
            column_widths,
        }
    }

    pub fn to_persisted_filters(&self) -> PersistedClusterTableFilters {
        PersistedClusterTableFilters {
            search_query: self.filters.search_query.trim().to_string(),
            extra_filters: self.filters.extra_filters.clone(),
        }
    }

    pub fn toggle_sort(&mut self, column_id: &str) {
        self.sort = match &self.sort {
            Some(current) if current.column_id == column_id => match current.direction {
                SortDirection::Asc => Some(SortState {
                    column_id: column_id.to_string(),
                    direction: SortDirection::Desc,
                }),
                SortDirection::Desc => None,
            },
            _ => Some(SortState {
                column_id: column_id.to_string(),
                direction: SortDirection::Asc,
            }),
        };
    }

    pub fn select_row(&mut self, row_key: impl Into<String>) {
        self.selected_row_key = Some(row_key.into());
    }

    pub fn clear_selection(&mut self) {
        self.selected_row_key = None;
    }

    pub fn is_selected(&self, row_key: &str) -> bool {
        self.selected_row_key.as_deref() == Some(row_key)
    }

    pub fn move_selection_by_delta(
        &mut self,
        delta: isize,
        visible_row_keys: &[String],
    ) -> Option<usize> {
        if visible_row_keys.is_empty() {
            return None;
        }
        let current = self
            .selected_row_key
            .as_deref()
            .and_then(|key| visible_row_keys.iter().position(|k| k == key));
        let next_idx = match current {
            Some(idx) if delta >= 0 => (idx + delta as usize).min(visible_row_keys.len() - 1),
            Some(idx) => idx.saturating_sub(delta.unsigned_abs()),
            None if delta >= 0 => 0,
            None => visible_row_keys.len() - 1,
        };
        self.selected_row_key = visible_row_keys.get(next_idx).cloned();
        if self.pagination.enabled {
            let page_size = self.pagination.page_size.max(1);
            let target_first = (next_idx / page_size) * page_size;
            self.pagination.first = target_first;
            let local_idx = next_idx - target_first;
            self.scroll_handle
                .scroll_to_item(local_idx, gpui::ScrollStrategy::Center);
        } else {
            self.scroll_handle
                .scroll_to_item(next_idx, gpui::ScrollStrategy::Center);
        }
        Some(next_idx)
    }

    pub fn body_mode(&self, row_count: usize) -> TableBodyMode {
        if self.loading && row_count == 0 {
            TableBodyMode::LoadingSkeleton
        } else if row_count == 0 {
            TableBodyMode::Empty
        } else if self.refreshing {
            TableBodyMode::RefreshingRows
        } else {
            TableBodyMode::Rows
        }
    }

    pub fn sort_indicator(&self, column_id: &str) -> Option<Icon> {
        match &self.sort {
            Some(active) if active.column_id == column_id => match active.direction {
                SortDirection::Asc => Some(Icon::ArrowUp),
                SortDirection::Desc => Some(Icon::ArrowDown),
            },
            _ => Some(Icon::ArrowUpDown),
        }
    }

    pub fn sort_indicator_for_column(&self, col: &TableColumn) -> Option<Icon> {
        if !col.sortable {
            return None;
        }
        self.sort_indicator(col.id.as_ref())
    }
}
