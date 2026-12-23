use gpui::component::{
    Disableable as _, Selectable as _, Sizable as _,
    button::{Button, ButtonGroup, ButtonVariants as _},
    input::InputState,
    popover::Popover,
};
use gpui::{
    Anchor, AnyElement, ElementId, Entity, FontWeight, InteractiveElement, IntoElement,
    MouseButton, SharedString, StatefulInteractiveElement, Styled, div, prelude::*, px,
};
use lucide_icons::Icon;

use super::*;
use crate::components::checkbox::{CheckboxProps, render_checkbox};
use crate::components::text_input::{TextInputProps, render_text_input};
use crate::components::tooltip::TextTooltip;
use crate::icons::render_icon;
use crate::theme::{OrbitTheme, apply_text_step};

pub fn should_show_bulk_actions_toolbar(state: &DataTableState, has_bulk_config: bool) -> bool {
    state.selection_enabled && state.checked_row_count() > 0 && has_bulk_config
}

pub fn render_bulk_actions_toolbar(
    table_id: &str,
    checked_count: usize,
    config: BulkActionsBarConfig,
    theme: &OrbitTheme,
) -> AnyElement {
    let on_clear = config.on_clear_selection;
    let clear_hover_bg = theme.surface.control_hover;

    let left_group = div()
        .flex()
        .items_center()
        .gap_2()
        .child(
            apply_text_step(div(), theme.typography.size_xs)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text.primary)
                .child(SharedString::from(format!("{checked_count} selected"))),
        )
        .child(
            div()
                .id(SharedString::from(format!(
                    "{table_id}-bulk-clear-selection"
                )))
                .h(px(TOOLBAR_CONTROL_HEIGHT))
                .px_2()
                .rounded(theme.style.radius_control)
                .border_1()
                .border_color(theme.border.default)
                .bg(theme.surface.bg_panel)
                .flex()
                .items_center()
                .gap_1()
                .cursor_pointer()
                .hover(move |s| s.bg(clear_hover_bg))
                .tooltip(|_window, cx| cx.new(|_| TextTooltip::new("Clear selection")).into())
                .on_click(move |_, window, cx| on_clear(window, cx))
                .child(render_icon(Icon::X, px(12.0), theme.text.secondary))
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text.secondary)
                        .child("Clear"),
                ),
        );

    let mut right_group = div().flex().items_center().flex_wrap().gap_2();
    for action in config.actions {
        let on_click = action.on_click;
        let (bg, border, text_color, hover_bg) = match action.severity {
            BulkActionSeverity::Secondary => (
                theme.surface.bg_panel,
                theme.border.default,
                theme.text.primary,
                theme.surface.control_hover,
            ),
            BulkActionSeverity::Danger => (
                theme.semantic.danger.soft,
                theme.semantic.danger.solid,
                theme.semantic.danger.solid,
                theme.semantic.danger.solid.opacity(0.22),
            ),
        };
        right_group = right_group.child(
            div()
                .id(SharedString::from(format!("{table_id}-bulk-{}", action.id)))
                .h(px(TOOLBAR_CONTROL_HEIGHT))
                .px_2p5()
                .rounded(theme.style.radius_control)
                .border_1()
                .border_color(border)
                .bg(bg)
                .flex()
                .items_center()
                .gap_1p5()
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .on_click(move |_, window, cx| on_click(window, cx))
                .child(render_icon(action.icon, px(12.0), text_color))
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(text_color)
                        .child(action.label),
                ),
        );
    }

    div()
        .id(SharedString::from(format!("{table_id}-bulk-toolbar")))
        .px(px(RESOURCE_VIEW_HORIZONTAL_PADDING))
        .py(px(TOOLBAR_VERTICAL_PADDING))
        .bg(theme.surface.bg_hover)
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .flex_wrap()
        .child(left_group)
        .child(right_group)
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
pub fn render_table_toolbar(
    table_id: &str,
    search_placeholder: &str,
    filter_groups: &[TableFilterChipGroup],
    columns: &[TableColumn],
    state: &DataTableState,
    theme: &OrbitTheme,
    callbacks: TableToolbarCallbacks,
    column_config: ColumnConfigCallbacks,
) -> AnyElement {
    let defaults: Vec<(&str, &str)> = filter_groups
        .iter()
        .map(|g| (g.key, g.default_value))
        .collect();
    let has_active_filters = state.has_active_filters(&defaults);

    let search_box = render_toolbar_search_box(
        table_id,
        search_placeholder,
        callbacks.search_input.as_ref(),
        state,
        theme,
        callbacks.on_focus_search.clone(),
        callbacks.on_clear_search.clone(),
    );

    let mut left_group = div()
        .flex()
        .items_center()
        .flex_wrap()
        .gap_2()
        .child(search_box);

    for group in filter_groups {
        left_group = left_group.child(render_toolbar_filter_group(
            table_id,
            group,
            state,
            theme,
            callbacks.on_extra_filter.clone(),
        ));
    }

    if has_active_filters {
        let on_clear_filters = callbacks.on_clear_filters.clone();
        left_group = left_group.child(
            Button::new(SharedString::from(format!("{table_id}-clear-filters")))
                .outline()
                .small()
                .on_click(move |_, window, cx| on_clear_filters(window, cx))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(render_icon(Icon::FilterX, px(12.0), theme.text.secondary))
                        .child("Clear Filters"),
                ),
        );
    }

    let cols_btn =
        render_columns_popover_button(table_id, columns, state, theme, column_config);

    div()
        .id(SharedString::from(format!("{table_id}-toolbar")))
        .px(px(RESOURCE_VIEW_HORIZONTAL_PADDING))
        .py(px(TOOLBAR_VERTICAL_PADDING))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .flex_wrap()
        .child(left_group)
        .child(cols_btn)
        .into_any_element()
}

pub(super) fn render_toolbar_search_box(
    table_id: &str,
    search_placeholder: &str,
    search_input: Option<&Entity<InputState>>,
    state: &DataTableState,
    theme: &OrbitTheme,
    on_focus_search: TableBoolCallback,
    on_clear_search: TableActionCallback,
) -> AnyElement {
    if let Some(input) = search_input {
        return div()
            .id(SharedString::from(format!("{table_id}-search-box")))
            .w(px(TOOLBAR_SEARCH_WIDTH))
            .relative()
            .flex()
            .items_center()
            .child(
                div().w_full().min_w(px(0.0)).child(render_text_input(
                    TextInputProps::new(format!("{table_id}-search-input"), input)
                        .prefix_icon(Icon::Search)
                        .cleanable(true),
                    theme,
                )),
            )
            .when(
                !state.filters.search_focused && state.filters.search_query.is_empty(),
                |el| {
                    el.child(
                        apply_text_step(div(), theme.typography.size_3xs)
                            .absolute()
                            .right_2()
                            .px_1()
                            .rounded(theme.style.radius_control)
                            .bg(theme.surface.control_bg)
                            .border_1()
                            .border_color(theme.border.default)
                            .font(theme.typography.mono_font(FontWeight::MEDIUM))
                            .text_color(theme.text.muted)
                            .child("/"),
                    )
                },
            )
            .into_any_element();
    }

    div()
        .id(SharedString::from(format!("{table_id}-search-input")))
        .h(px(TOOLBAR_CONTROL_HEIGHT))
        .w(px(TOOLBAR_SEARCH_WIDTH))
        .px_2()
        .rounded(theme.style.radius_control)
        .bg(theme.surface.input_bg)
        .border_1()
        .border_color(if state.filters.search_focused {
            theme.accent.accent
        } else {
            theme.border.input
        })
        .flex()
        .items_center()
        .gap_1p5()
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
            on_focus_search(true, window, cx);
        })
        .child(render_icon(Icon::Search, px(12.0), theme.text.muted))
        .child(
            apply_text_step(div(), theme.typography.size_xs)
                .flex_1()
                .min_w(px(0.0))
                .truncate()
                .text_color(if state.filters.search_query.is_empty() {
                    theme.text.muted
                } else {
                    theme.text.primary
                })
                .child(if state.filters.search_query.is_empty() {
                    SharedString::from(search_placeholder.to_string())
                } else {
                    SharedString::from(state.filters.search_query.clone())
                }),
        )
        .when(
            !state.filters.search_focused && state.filters.search_query.is_empty(),
            |el| {
                el.child(
                    apply_text_step(div(), theme.typography.size_3xs)
                        .px_1()
                        .rounded(theme.style.radius_control)
                        .bg(theme.surface.control_bg)
                        .border_1()
                        .border_color(theme.border.default)
                        .font(theme.typography.mono_font(FontWeight::MEDIUM))
                        .text_color(theme.text.muted)
                        .child("/"),
                )
            },
        )
        .when(!state.filters.search_query.is_empty(), |el| {
            let hover_bg = theme.surface.bg_hover;
            el.child(
                div()
                    .id(SharedString::from(format!("{table_id}-search-clear")))
                    .w(px(16.0))
                    .h(px(16.0))
                    .rounded(theme.style.radius_control)
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover_bg))
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                        on_clear_search(window, cx);
                    })
                    .child(render_icon(Icon::X, px(11.0), theme.text.muted)),
            )
        })
        .into_any_element()
}

pub(super) fn render_toolbar_filter_group(
    table_id: &str,
    group: &TableFilterChipGroup,
    state: &DataTableState,
    _theme: &OrbitTheme,
    on_extra_filter: TableExtraFilterCallback,
) -> AnyElement {
    let active_val = state
        .filters
        .extra_filters
        .get(group.key)
        .map(String::as_str)
        .unwrap_or(group.default_value);
    let group_key = group.key;

    ButtonGroup::new(SharedString::from(format!(
        "{table_id}-filter-group-{group_key}"
    )))
    .xsmall()
    .outline()
    .children(group.options.iter().map(|opt| {
        let is_active = active_val.eq_ignore_ascii_case(opt.value);
        let opt_val = opt.value.to_string();
        let on_extra = on_extra_filter.clone();
        Button::new(SharedString::from(format!(
            "{table_id}-filter-{group_key}-{}",
            opt.value
        )))
        .label(opt.label)
        .selected(is_active)
        .on_click(move |_, window, cx| {
            on_extra(group_key.to_string(), opt_val.clone(), window, cx);
        })
    }))
    .into_any_element()
}

#[derive(Debug, Clone)]
pub(crate) struct ColumnPopoverItem {
    pub id: SharedString,
    pub header: SharedString,
    pub locked: bool,
    pub is_visible: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct ColumnPopoverSnapshot {
    pub items: Vec<ColumnPopoverItem>,
    pub all_unlocked_visible: bool,
    pub visible_count: usize,
    pub total_count: usize,
    pub has_custom: bool,
}

impl ColumnPopoverSnapshot {
    pub(crate) fn from_state(columns: &[TableColumn], state: &DataTableState) -> Self {
        let mut items = Vec::with_capacity(columns.len());
        let mut all_unlocked_visible = true;
        let mut visible_count = 0usize;

        for col in columns {
            let is_visible = col.locked || !state.hidden_columns.contains(col.id.as_ref());
            if !col.locked && !is_visible {
                all_unlocked_visible = false;
            }
            if is_visible {
                visible_count += 1;
            }
            items.push(ColumnPopoverItem {
                id: col.id.clone(),
                header: col.header.clone(),
                locked: col.locked,
                is_visible,
            });
        }

        Self {
            items,
            all_unlocked_visible,
            visible_count,
            total_count: columns.len(),
            has_custom: state.has_custom_columns(columns),
        }
    }
}

pub fn render_columns_popover_button(
    table_id: &str,
    columns: &[TableColumn],
    state: &DataTableState,
    theme: &OrbitTheme,
    callbacks: ColumnConfigCallbacks,
) -> AnyElement {
    let cols_open = state.config_popover_open;
    let snapshot = ColumnPopoverSnapshot::from_state(columns, state);
    let table_id_owned = table_id.to_string();
    let theme_for_content = theme.clone();

    let trigger = Button::new(SharedString::from(format!("{table_id}-columns-btn")))
        .outline()
        .small()
        .selected(cols_open)
        .dropdown_caret(true)
        .tooltip("Configure columns")
        .child(
            div()
                .flex()
                .items_center()
                .gap_1p5()
                .child(render_icon(
                    Icon::SlidersHorizontal,
                    px(13.0),
                    if cols_open {
                        theme.accent.accent
                    } else {
                        theme.text.secondary
                    },
                ))
                .child("Columns"),
        );

    let on_open_change = callbacks.on_open_change;
    let on_toggle_all = callbacks.on_toggle_all;
    let on_toggle_column = callbacks.on_toggle_column;
    let on_reset_defaults = callbacks.on_reset_defaults;

    let popover = Popover::new(SharedString::from(format!("{table_id}-col-popover")))
        .anchor(Anchor::TopRight)
        .p_2()
        .open(cols_open)
        .trigger(trigger)
        .on_open_change(move |open, window, cx| {
            on_open_change(*open, window, cx);
        })
        .content(move |_, _, _| {
            let table_id = table_id_owned.as_str();
            let theme = &theme_for_content;
            let all_unlocked_visible = snapshot.all_unlocked_visible;
            let hover_bg = theme.surface.bg_hover;
            let on_toggle_all = on_toggle_all.clone();
            let on_reset = on_reset_defaults.clone();

            let mut list = div()
                .id(SharedString::from(format!("{table_id}-col-list")))
                .max_h(px(COLUMN_POPOVER_MAX_HEIGHT))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap_0p5()
                .py_1()
                .border_t_1()
                .border_b_1()
                .border_color(theme.border.subtle);

            for (idx, item) in snapshot.items.iter().enumerate() {
                let col_id = item.id.to_string();
                let locked = item.locked;
                let is_visible = item.is_visible;
                let on_toggle_col = on_toggle_column.clone();
                let row_hover = theme.surface.bg_hover;

                list = list.child(
                    div()
                        .id(ElementId::NamedInteger(
                            SharedString::from(format!("{table_id}-col-opt")),
                            idx as u64,
                        ))
                        .h(px(26.0))
                        .px_2()
                        .rounded(theme.style.radius_control)
                        .flex()
                        .items_center()
                        .justify_between()
                        .when(!locked, |el| {
                            el.cursor_pointer().hover(move |s| s.bg(row_hover))
                        })
                        .when(!locked, |el| {
                            el.on_click(move |_, window, cx| {
                                on_toggle_col(col_id.clone(), locked, window, cx);
                            })
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(render_checkbox(
                                    CheckboxProps::new(ElementId::NamedInteger(
                                        SharedString::from(format!("{table_id}-col-opt-cb")),
                                        idx as u64,
                                    ))
                                    .checked(is_visible)
                                    .disabled(locked),
                                ))
                                .child(
                                    apply_text_step(div(), theme.typography.size_xs)
                                        .text_color(if locked {
                                            theme.text.muted
                                        } else {
                                            theme.text.primary
                                        })
                                        .child(item.header.clone()),
                                ),
                        )
                        .when(locked, |el| {
                            el.child(render_icon(Icon::Lock, px(11.0), theme.text.muted))
                        }),
                );
            }

            div()
                .w(px(COLUMN_POPOVER_WIDTH))
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .id(SharedString::from(format!("{table_id}-col-all")))
                        .h(px(28.0))
                        .px_2()
                        .rounded(theme.style.radius_control)
                        .flex()
                        .items_center()
                        .justify_between()
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover_bg))
                        .on_click(move |_, window, cx| {
                            on_toggle_all(!all_unlocked_visible, window, cx);
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(render_checkbox(
                                    CheckboxProps::new(SharedString::from(format!(
                                        "{table_id}-col-all-cb"
                                    )))
                                    .checked(all_unlocked_visible),
                                ))
                                .child(
                                    apply_text_step(div(), theme.typography.size_xs)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text.primary)
                                        .child("All Columns"),
                                ),
                        )
                        .child(
                            apply_text_step(div(), theme.typography.size_xs)
                                .text_color(theme.text.muted)
                                .child(format!(
                                    "{}/{}",
                                    snapshot.visible_count, snapshot.total_count
                                )),
                        ),
                )
                .child(list)
                .child(
                    Button::new(SharedString::from(format!("{table_id}-col-reset")))
                        .ghost()
                        .xsmall()
                        .disabled(!snapshot.has_custom)
                        .on_click(move |_, window, cx| on_reset(window, cx))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .child(render_icon(
                                    Icon::RotateCcw,
                                    px(12.0),
                                    if snapshot.has_custom {
                                        theme.text.secondary
                                    } else {
                                        theme.text.disabled
                                    },
                                ))
                                .child("Reset to Defaults"),
                        ),
                )
        });

    div()
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        })
        .child(popover)
        .into_any_element()
}
