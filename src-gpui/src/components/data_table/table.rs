use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;

use gpui::component::{
    Sizable as _,
    button::{Button, ButtonVariants as _},
    table::{Column as KitColumn, DataTable as KitDataTable, TableState},
};
use gpui::{
    AnyElement, App, ClickEvent, ElementId, Entity, InteractiveElement, IntoElement, MouseButton,
    RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::*, px,
    uniform_list,
};
use lucide_icons::Icon;

use super::*;
use crate::components::checkbox::CheckboxProps;
use crate::icons::render_icon;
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
    columns: Vec<TableColumn>,
    kit_columns: Vec<KitColumn>,
    row_count: usize,
    row_offset: usize,
    data_revision: u64,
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
                || delegate.pending_rows != self.pending_rows;
            delegate.kit_columns = self.kit_columns;
            delegate.columns = self.columns;
            delegate.row_count = self.row_count;
            delegate.row_offset = self.row_offset;
            delegate.data_revision = self.data_revision;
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
    let uses_kit_table = state.kit_table.is_some()
        && matches!(
            body_mode,
            TableBodyMode::Rows | TableBodyMode::RefreshingRows
        );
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

    let body = match body_mode {
        TableBodyMode::LoadingSkeleton => render_loading_skeleton_with_selection(
            table_id_str.as_ref(),
            &fallback_cols,
            DEFAULT_SKELETON_ROWS,
            state.selection_enabled,
            theme,
        ),
        TableBodyMode::Empty => render_empty_state_with_action(
            table_id_str.as_ref(),
            state.empty_message.clone(),
            callbacks.on_empty_action.as_ref(),
            theme,
        ),
        TableBodyMode::Rows | TableBodyMode::RefreshingRows => {
            if let Some(kit_table) = state.kit_table.clone() {
                let visible_cols = state.resolved_visible_columns(columns);
                let kit_columns = build_kit_columns(&visible_cols, state);
                KitDataTableSync {
                    entity: kit_table,
                    columns: visible_cols,
                    kit_columns,
                    row_count: render_count,
                    row_offset,
                    data_revision: state.data_revision,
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
                let cols: Rc<[TableColumn]> = Rc::from(fallback_cols);
                let render_cell_fn = Rc::new(callbacks.render_cell);
                let on_row_click = callbacks.on_row_click.clone();
                let on_row_context_menu = callbacks.on_row_context_menu.clone();
                let on_row_quick_yaml = callbacks.on_row_quick_yaml.clone();
                let on_toggle_row_select = callbacks.on_toggle_row_select.clone();
                let selection_enabled = state.selection_enabled;
                let checked_row_keys = state.checked_row_keys.clone();
                let pending_rows = state.pending_rows.clone();
                let hover_actions = resolve_row_hover_actions(
                    on_row_quick_yaml.is_some(),
                    on_row_context_menu.is_some(),
                );
                let selected_key = state.selected_row_key.clone();
                let theme_snapshot = theme.clone();
                let list_id = SharedString::from(format!("{table_id_str}-rows"));
                let row_prefix = SharedString::from(format!("{table_id_str}-row"));
                let row_group_prefix = SharedString::from(format!("{table_id_str}-row-grp"));
                let row_select_cb_prefix = SharedString::from(format!("{table_id_str}-row-sel-cb"));
                let row_select_cell_prefix =
                    SharedString::from(format!("{table_id_str}-row-sel-cell"));
                let yaml_btn_prefix = SharedString::from(format!("{table_id_str}-row-yaml"));
                let more_btn_prefix = SharedString::from(format!("{table_id_str}-row-more"));

                uniform_list(
                    ElementId::Name(list_id),
                    render_count,
                    move |range: Range<usize>, _window: &mut Window, _cx: &mut App| {
                        let mut items = Vec::with_capacity(range.len());
                        let surface = resolve_data_table_surface_style(&theme_snapshot);
                        let hover_bg = theme_snapshot.surface.bg_hover;
                        let selected_bg = theme_snapshot.accent.soft;
                        let border_subtle = surface.row_separator;
                        let accent_bar = theme_snapshot.accent.accent;

                        for local_idx in range {
                            let row_idx = row_offset + local_idx;
                            let key = (row_key_fn)(row_idx);
                            let pending_action = if pending_rows.is_empty() {
                                None
                            } else {
                                pending_rows.get(&key).copied()
                            };
                            let dims_row = pending_action.is_some_and(|kind| kind.dims_row());
                            let is_selected = selected_key.as_deref() == Some(key.as_str());
                            let key_shared = SharedString::from(key);
                            let row_group =
                                SharedString::from(format!("{row_group_prefix}-{row_idx}"));

                            let mut row_el = div()
                                .id(ElementId::NamedInteger(row_prefix.clone(), row_idx as u64))
                                .group(row_group.clone())
                                .relative()
                                .h(px(TABLE_ROW_HEIGHT))
                                .w_full()
                                .flex()
                                .items_center()
                                .border_b_1()
                                .border_color(border_subtle)
                                .cursor_pointer()
                                .when(dims_row, |el| el.opacity(0.55))
                                .when(is_selected, |el| el.bg(selected_bg))
                                .hover(move |style| {
                                    style.bg(if is_selected { selected_bg } else { hover_bg })
                                })
                                .when(is_selected, |el| {
                                    el.child(
                                        div()
                                            .absolute()
                                            .left_0()
                                            .top_0()
                                            .bottom_0()
                                            .w(px(2.0))
                                            .bg(accent_bar),
                                    )
                                });

                            if let Some(click_cb) = on_row_click.clone() {
                                let row_key_for_click = key_shared.clone();
                                row_el = row_el
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .on_click(move |event, window, cx| {
                                        if event.click_count() == 2 {
                                            click_cb(
                                                row_idx,
                                                row_key_for_click.clone(),
                                                event,
                                                window,
                                                cx,
                                            );
                                        }
                                    });
                            }

                            if let Some(ctx_cb) = on_row_context_menu.clone() {
                                let row_key_for_ctx = key_shared.clone();
                                row_el = row_el.on_mouse_down(
                                    MouseButton::Right,
                                    move |event, window, cx| {
                                        cx.stop_propagation();
                                        ctx_cb(row_idx, row_key_for_ctx.clone(), event, window, cx);
                                    },
                                );
                            }

                            if selection_enabled {
                                let is_checked = !checked_row_keys.is_empty()
                                    && checked_row_keys.contains(key_shared.as_ref());
                                let mut props = CheckboxProps::new(ElementId::NamedInteger(
                                    row_select_cb_prefix.clone(),
                                    row_idx as u64,
                                ))
                                .checked(is_checked)
                                .accessibility_label(format!("Select row {key_shared}"));
                                if let Some(toggle_cb) = on_toggle_row_select.clone() {
                                    let key_for_sel = key_shared.clone();
                                    props = props.on_change(move |next_checked, window, cx| {
                                        (toggle_cb)(
                                            row_idx,
                                            key_for_sel.clone(),
                                            next_checked,
                                            window,
                                            cx,
                                        );
                                    });
                                }
                                row_el = row_el.child(
                                    div()
                                        .w(px(SELECTION_COLUMN_WIDTH))
                                        .flex_shrink_0()
                                        .h_full()
                                        .child(render_selection_checkbox_cell(
                                            ElementId::NamedInteger(
                                                row_select_cell_prefix.clone(),
                                                row_idx as u64,
                                            ),
                                            props,
                                        )),
                                );
                            }

                            for (col_idx, col) in cols.iter().enumerate() {
                                let raw_content = (render_cell_fn)(row_idx, col, &theme_snapshot);
                                let cell_content = if col_idx == 0 && pending_action.is_some() {
                                    render_pending_cell_content(raw_content, &theme_snapshot)
                                } else {
                                    raw_content
                                };
                                row_el = row_el.child(render_table_cell(
                                    col,
                                    &theme_snapshot,
                                    cell_content,
                                ));
                            }

                            if hover_actions.is_visible() {
                                let pill_bg = theme_snapshot.surface.bg_hover;
                                let pill_border = theme_snapshot.border.default;
                                let icon_color = theme_snapshot.text.secondary;

                                let mut pill = div()
                                    .h(px(24.0))
                                    .px_1()
                                    .gap_1()
                                    .flex()
                                    .items_center()
                                    .rounded(theme_snapshot.style.radius_control)
                                    .bg(pill_bg)
                                    .border_1()
                                    .border_color(pill_border)
                                    .opacity(0.0)
                                    .group_hover(row_group, |s| s.opacity(1.0));

                                if let Some(yaml_cb) = on_row_quick_yaml.clone() {
                                    let row_key_for_yaml = key_shared.clone();
                                    pill = pill.child(
                                        Button::new(ElementId::NamedInteger(
                                            yaml_btn_prefix.clone(),
                                            row_idx as u64,
                                        ))
                                        .ghost()
                                        .xsmall()
                                        .tooltip("View YAML")
                                        .on_click(move |event, window, cx| {
                                            cx.stop_propagation();
                                            yaml_cb(
                                                row_idx,
                                                row_key_for_yaml.clone(),
                                                event,
                                                window,
                                                cx,
                                            );
                                        })
                                        .child(render_icon(
                                            Icon::FileCode,
                                            px(13.0),
                                            icon_color,
                                        )),
                                    );
                                }

                                if let Some(ctx_cb) = on_row_context_menu.clone() {
                                    let row_key_for_more = key_shared.clone();
                                    pill = pill.child(
                                        div()
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                move |event, window, cx| {
                                                    cx.stop_propagation();
                                                    ctx_cb(
                                                        row_idx,
                                                        row_key_for_more.clone(),
                                                        event,
                                                        window,
                                                        cx,
                                                    );
                                                },
                                            )
                                            .child(
                                                Button::new(ElementId::NamedInteger(
                                                    more_btn_prefix.clone(),
                                                    row_idx as u64,
                                                ))
                                                .ghost()
                                                .xsmall()
                                                .tooltip("More actions")
                                                .child(render_icon(
                                                    Icon::Ellipsis,
                                                    px(13.0),
                                                    icon_color,
                                                )),
                                            ),
                                    );
                                }

                                row_el = row_el.child(
                                    div()
                                        .absolute()
                                        .right_2()
                                        .top_0()
                                        .bottom_0()
                                        .flex()
                                        .items_center()
                                        .child(pill),
                                );
                            }

                            items.push(row_el);
                        }
                        items
                    },
                )
                .track_scroll(&state.scroll_handle)
                .flex_1()
                .w_full()
                .min_h(px(0.0))
                .into_any_element()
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
