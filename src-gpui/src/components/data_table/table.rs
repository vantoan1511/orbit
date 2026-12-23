use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::component::table::{Column as KitColumn, DataTable as KitDataTable, TableState};
use gpui::{AnyElement, App, ClickEvent, Entity, IntoElement, RenderOnce, SharedString, Styled, Window, div, prelude::*, px};

use super::*;
use crate::theme::OrbitTheme;

#[allow(clippy::too_many_arguments)]
pub fn render_enhanced_data_table<K, C>(
    table_id: impl Into<SharedString>,
    search_placeholder: &str,
    filter_groups: &[TableFilterChipGroup],
    columns: &[TableColumn],
    row_count: usize,
    state: &DataTableState,
    theme: &OrbitTheme,
    mut callbacks: DataTableCallbacks<K, C>,
    enhancements: Option<DataTableEnhancementCallbacks>,
) -> AnyElement
where
    K: 'static + Fn(usize) -> String,
    C: 'static + Fn(usize, &TableColumn, &OrbitTheme) -> AnyElement,
{
    let table_id = table_id.into();
    let Some(enh) = enhancements else {
        return render_data_table(table_id, columns, row_count, state, theme, callbacks);
    };

    callbacks = callbacks.on_page_change(move |first, size, window, cx| {
        (enh.on_page_change)(first, size, window, cx);
    });
    let cb_bulk = callbacks.bulk_actions.take();
    let bulk_cfg = enh.bulk_actions.or(cb_bulk);
    let toolbar = if should_show_bulk_actions_toolbar(state, bulk_cfg.is_some())
        && let Some(bulk_cfg) = bulk_cfg
    {
        render_bulk_actions_toolbar(
            table_id.as_ref(),
            state.checked_row_count(),
            bulk_cfg,
            theme,
        )
    } else {
        render_table_toolbar(
            table_id.as_ref(),
            search_placeholder,
            filter_groups,
            state,
            theme,
            enh.toolbar,
        )
    };
    let table = render_data_table(
        table_id.clone(),
        columns,
        row_count,
        state,
        theme,
        callbacks,
    );
    let popover = if state.config_popover_open {
        Some(render_column_config_popover(
            table_id.as_ref(),
            columns,
            state,
            theme,
            enh.column_config,
        ))
    } else {
        None
    };

    div()
        .relative()
        .flex_1()
        .min_h(px(0.0))
        .flex()
        .flex_col()
        .child(toolbar)
        .child(table)
        .when_some(popover, |el, pop| el.child(pop))
        .into_any_element()
}

#[derive(IntoElement)]
struct KitDataTableSync {
    entity: Entity<TableState<OrbitTableDelegate>>,
    table_id: SharedString,
    columns: Vec<TableColumn>,
    kit_columns: Vec<KitColumn>,
    row_count: usize,
    row_offset: usize,
    data_revision: u64,
    loading: bool,
    empty_message: SharedString,
    on_empty_action: Option<EmptyStateAction>,
    row_key: RowKeyFn,
    render_cell: RenderCellFn,
    selected_row_key: Option<String>,
    selection_enabled: bool,
    checked_row_keys: HashSet<String>,
    pending_rows: HashMap<String, crate::state::PendingMutationKind>,
    sort: Option<SortState>,
    theme: OrbitTheme,
    on_sort: Option<SortCallback>,
    on_row_click: Option<RowClickCallback>,
    on_row_context_menu: Option<RowContextMenuCallback>,
    on_row_quick_yaml: Option<RowClickCallback>,
    on_toggle_row_select: Option<RowSelectToggleCallback>,
    on_toggle_select_all: Option<SelectAllToggleCallback>,
}

impl RenderOnce for KitDataTableSync {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let entity = self.entity.clone();
        entity.update(cx, |table, cx| {
            let columns_changed = table.delegate().kit_columns.len() != self.kit_columns.len()
                || table
                    .delegate()
                    .kit_columns
                    .iter()
                    .enumerate()
                    .zip(self.kit_columns.iter())
                    .any(|((ix, prev), next)| {
                        if prev.key != next.key
                            || prev.min_width != next.min_width
                            || prev.max_width != next.max_width
                            || prev.sort != next.sort
                            || prev.fixed != next.fixed
                            || prev.selectable != next.selectable
                            || prev.resizable != next.resizable
                        {
                            return true;
                        }
                        if prev.width != next.width {
                            let live_width = table.col_width(ix).unwrap_or(prev.width);
                            return (f32::from(live_width) - f32::from(next.width)).abs() > 0.5;
                        }
                        false
                    });

            let bridged_sort = self.on_sort.clone().map(|legacy_cb| -> KitSortCallback {
                Rc::new(move |col_id, _dir, window, cx| {
                    let event = ClickEvent::Keyboard(gpui::KeyboardClickEvent::default());
                    (legacy_cb)(col_id, &event, window, cx);
                })
            });

            let delegate = table.delegate_mut();
            let selection_inputs_changed = delegate.row_count != self.row_count
                || delegate.row_offset != self.row_offset
                || delegate.data_revision != self.data_revision
                || delegate.sort != self.sort
                || delegate.checked_row_keys != self.checked_row_keys;
            let state_changed = selection_inputs_changed
                || delegate.selected_row_key != self.selected_row_key
                || delegate.selection_enabled != self.selection_enabled
                || delegate.pending_rows != self.pending_rows
                || delegate.loading != self.loading
                || delegate.empty_message != self.empty_message
                || delegate.on_empty_action.as_ref().map(|a| &a.label)
                    != self.on_empty_action.as_ref().map(|a| &a.label);
            delegate.table_id = self.table_id;
            delegate.kit_columns = self.kit_columns;
            delegate.columns = self.columns;
            delegate.row_count = self.row_count;
            delegate.row_offset = self.row_offset;
            delegate.data_revision = self.data_revision;
            delegate.loading = self.loading;
            delegate.empty_message = self.empty_message;
            delegate.on_empty_action = self.on_empty_action;
            delegate.row_key = self.row_key;
            delegate.render_cell = self.render_cell;
            delegate.selected_row_key = self.selected_row_key;
            delegate.sort = self.sort;
            delegate.theme = self.theme;
            delegate.selection_enabled = self.selection_enabled;
            delegate.checked_row_keys = self.checked_row_keys;
            delegate.on_toggle_row_select = self.on_toggle_row_select;
            delegate.on_toggle_select_all = self.on_toggle_select_all;
            if selection_inputs_changed {
                delegate.recompute_header_selection_state();
            }
            delegate.pending_rows = self.pending_rows;
            delegate.on_sort = bridged_sort;
            delegate.on_row_click = self.on_row_click;
            delegate.on_row_context_menu = self.on_row_context_menu;
            delegate.on_row_quick_yaml = self.on_row_quick_yaml;

            if columns_changed {
                table.refresh(cx);
            }
            if columns_changed || state_changed {
                cx.notify();
            }
        });

        div()
            .flex()
            .flex_col()
            .flex_1()
            .w_full()
            .min_h(px(0.0))
            .child(KitDataTable::new(&entity).stripe(false).bordered(true))
    }
}

pub fn render_data_table<K, C>(
    table_id: impl Into<SharedString>,
    columns: &[TableColumn],
    row_count: usize,
    state: &DataTableState,
    theme: &OrbitTheme,
    mut callbacks: DataTableCallbacks<K, C>,
) -> AnyElement
where
    K: 'static + Fn(usize) -> String,
    C: 'static + Fn(usize, &TableColumn, &OrbitTheme) -> AnyElement,
{
    let table_id_str = table_id.into();
    let bulk_cfg = callbacks.bulk_actions.take();
    let bulk_toolbar = if should_show_bulk_actions_toolbar(state, bulk_cfg.is_some()) {
        bulk_cfg.map(|cfg| {
            render_bulk_actions_toolbar(
                table_id_str.as_ref(),
                state.checked_row_count(),
                cfg,
                theme,
            )
        })
    } else {
        None
    };
    let page_slice = if state.pagination.enabled {
        Some(paginate_rows_range(
            row_count,
            state.pagination.first,
            state.pagination.page_size,
            state.pagination.mode,
        ))
    } else {
        None
    };

    let (render_count, row_offset) = match &page_slice {
        Some(slice) => {
            let offset = match state.pagination.mode {
                PaginationMode::Client => slice.range.start,
                PaginationMode::Lazy { .. } => 0,
            };
            (slice.range.len(), offset)
        }
        None => (row_count, 0),
    };

    let body_mode = state.body_mode(render_count);
    let uses_kit_table = state.kit_table.is_some();
    let fallback_cols = if uses_kit_table {
        Vec::new()
    } else {
        state.resolved_fallback_columns(columns)
    };
    let row_key_fn: RowKeyFn = Rc::new(callbacks.row_key);
    let header = if uses_kit_table {
        None
    } else {
        let (header_sel_state, header_sel_disabled) = if state.selection_enabled && render_count > 0
        {
            if state.checked_row_keys.is_empty() {
                (SelectionHeaderState::Unchecked, false)
            } else {
                let mut selected_visible = 0usize;
                for local_ix in 0..render_count {
                    let key = (row_key_fn)(row_offset + local_ix);
                    if state.checked_row_keys.contains(&key) {
                        selected_visible += 1;
                    }
                }
                (
                    resolve_selection_header_state(render_count, selected_visible),
                    false,
                )
            }
        } else {
            (SelectionHeaderState::Unchecked, true)
        };
        Some(render_table_header_with_selection(
            table_id_str.as_ref(),
            &fallback_cols,
            state,
            theme,
            callbacks.on_sort.clone(),
            header_sel_state,
            header_sel_disabled,
            callbacks.on_toggle_select_all.clone(),
        ))
    };

    let body = if let Some(kit_table) = state.kit_table.clone() {
        let visible_cols = state.resolved_visible_columns(columns);
        let kit_columns = build_kit_columns(&visible_cols, state);
        KitDataTableSync {
            entity: kit_table,
            table_id: table_id_str.clone(),
            columns: visible_cols,
            kit_columns,
            row_count: if body_mode == TableBodyMode::Empty {
                0
            } else {
                render_count
            },
            row_offset,
            data_revision: state.data_revision,
            loading: body_mode == TableBodyMode::LoadingSkeleton,
            empty_message: state.empty_message.clone(),
            on_empty_action: callbacks.on_empty_action.clone(),
            row_key: row_key_fn,
            render_cell: Rc::new(callbacks.render_cell),
            selected_row_key: state.selected_row_key.clone(),
            selection_enabled: state.selection_enabled,
            checked_row_keys: state.checked_row_keys.clone(),
            pending_rows: state.pending_rows.clone(),
            sort: state.sort.clone(),
            theme: theme.clone(),
            on_sort: callbacks.on_sort.clone(),
            on_row_click: callbacks.on_row_click.clone(),
            on_row_context_menu: callbacks.on_row_context_menu.clone(),
            on_row_quick_yaml: callbacks.on_row_quick_yaml.clone(),
            on_toggle_row_select: callbacks.on_toggle_row_select.clone(),
            on_toggle_select_all: callbacks.on_toggle_select_all.clone(),
        }
        .into_any_element()
    } else {
        match body_mode {
            TableBodyMode::LoadingSkeleton => render_loading_skeleton_with_selection(
                table_id_str.as_ref(),
                &fallback_cols,
                DEFAULT_SKELETON_ROWS,
                state.selection_enabled,
                theme,
            ),
            TableBodyMode::Empty | TableBodyMode::Rows | TableBodyMode::RefreshingRows => {
                render_empty_state_with_action(
                    table_id_str.as_ref(),
                    state.empty_message.clone(),
                    callbacks.on_empty_action.as_ref(),
                    theme,
                )
            }
        }
    };

    let surface = resolve_data_table_surface_style(theme);
    let paginator = page_slice.as_ref().map(|slice| {
        render_table_paginator(
            table_id_str.as_ref(),
            slice,
            state.pagination.page_size,
            theme,
            callbacks.on_page_change.clone(),
        )
    });

    let refreshing_bar_id = SharedString::from(format!("{table_id_str}-refreshing-bar"));
    let table_el = div()
        .id(table_id_str)
        .relative()
        .bg(surface.background)
        .border_t_1()
        .border_color(surface.top_hairline)
        .flex()
        .flex_col()
        .flex_1()
        .w_full()
        .min_h(px(0.0))
        .overflow_hidden()
        .when(body_mode == TableBodyMode::RefreshingRows, |el| {
            el.child(
                div()
                    .id(refreshing_bar_id)
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(2.0))
                    .bg(theme.accent.accent),
            )
        })
        .when_some(header, |el, header| el.child(header))
        .child(body)
        .when_some(paginator, |el, paginator| el.child(paginator))
        .into_any_element();

    let inner = if let Some(bulk_toolbar) = bulk_toolbar {
        div()
            .flex_1()
            .w_full()
            .min_h(px(0.0))
            .flex()
            .flex_col()
            .child(bulk_toolbar)
            .child(table_el)
            .into_any_element()
    } else {
        table_el
    };

    let outer_padding = px(TABLE_OUTER_PADDING);
    div()
        .flex_1()
        .w_full()
        .min_h(px(0.0))
        .flex()
        .flex_col()
        .px(outer_padding)
        .pb(outer_padding)
        .child(inner)
        .into_any_element()
}
