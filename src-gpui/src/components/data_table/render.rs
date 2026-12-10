use gpui::{
    AnyElement, Div, ElementId, FontWeight, InteractiveElement, IntoElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::*, px,
};
use lucide_icons::Icon;

use super::*;
use crate::components::checkbox::CheckboxProps;
use crate::icons::render_icon;
use crate::theme::{OrbitTheme, apply_text_step};

pub fn render_table_header(
    table_id: &str,
    columns: &[TableColumn],
    state: &DataTableState,
    theme: &OrbitTheme,
    on_sort: Option<SortCallback>,
) -> AnyElement {
    render_table_header_with_selection(
        table_id,
        columns,
        state,
        theme,
        on_sort,
        SelectionHeaderState::Unchecked,
        true,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_table_header_with_selection(
    table_id: &str,
    columns: &[TableColumn],
    state: &DataTableState,
    theme: &OrbitTheme,
    on_sort: Option<SortCallback>,
    selection_header_state: SelectionHeaderState,
    selection_disabled: bool,
    on_toggle_select_all: Option<SelectAllToggleCallback>,
) -> AnyElement {
    let surface = resolve_data_table_surface_style(theme);
    let hover_bg = theme.surface.bg_hover;
    let mut header_row = div()
        .id(SharedString::from(format!("{table_id}-header")))
        .h(px(TABLE_HEADER_HEIGHT))
        .flex_shrink_0()
        .w_full()
        .flex()
        .items_center()
        .bg(surface.header_background)
        .border_b_1()
        .border_color(surface.header_separator);

    if state.selection_enabled {
        let mut props = CheckboxProps::new(SharedString::from(format!("{table_id}-select-all-cb")))
            .checked(selection_header_state == SelectionHeaderState::Checked)
            .indeterminate(selection_header_state == SelectionHeaderState::Indeterminate)
            .disabled(selection_disabled)
            .accessibility_label("Select all rows");
        if let Some(cb) = on_toggle_select_all {
            props = props.on_change(move |next_checked, window, cx| {
                (cb)(next_checked, window, cx);
            });
        }
        header_row = header_row.child(
            div()
                .w(px(SELECTION_COLUMN_WIDTH))
                .flex_shrink_0()
                .h_full()
                .child(render_selection_checkbox_cell(
                    ElementId::Name(SharedString::from(format!("{table_id}-select-all-cell"))),
                    props,
                )),
        );
    }

    for (col_idx, col) in columns.iter().enumerate() {
        let is_active_sort = state
            .sort
            .as_ref()
            .is_some_and(|s| s.column_id == col.id.as_ref());
        let sort_icon = state.sort_indicator_for_column(col);
        let col_id = col.id.clone();
        let sort_cb = on_sort.clone();
        let sortable = col.sortable;

        let mut cell = apply_column_alignment(
            apply_column_width(
                div().id(ElementId::NamedInteger(
                    SharedString::from(format!("{table_id}-hdr-col")),
                    col_idx as u64,
                )),
                col.width,
            ),
            col.align,
        )
        .relative()
        .h_full()
        .px_3()
        .flex()
        .items_center()
        .gap_1()
        .overflow_hidden()
        .when(sortable, |el| {
            el.cursor_pointer().hover(move |style| style.bg(hover_bg))
        });

        if sortable && let Some(cb) = sort_cb {
            cell = cell.on_click(move |event, window, cx| {
                cb(col_id.clone(), event, window, cx);
            });
        }

        let header_style = resolve_table_header_style(is_active_sort, theme);
        let label = apply_text_step(div(), theme.typography.size_xs)
            .font_weight(header_style.font_weight)
            .text_color(header_style.text_color)
            .child(col.header.clone());

        let icon_el = sort_icon.map(|icon| render_icon(icon, px(12.0), header_style.icon_color));

        if table_header_icon_before_label(col.align) {
            if let Some(icon_el) = icon_el {
                cell = cell.child(icon_el);
            }
            cell = cell.child(label);
        } else {
            cell = cell.child(label);
            if let Some(icon_el) = icon_el {
                cell = cell.child(icon_el);
            }
        }

        header_row = header_row.child(cell);
    }

    header_row.into_any_element()
}

pub fn render_table_cell(col: &TableColumn, theme: &OrbitTheme, content: impl IntoElement) -> Div {
    let cell_font = resolve_table_cell_font(col, theme);
    apply_column_alignment(
        apply_column_width(div().min_w(px(0.0)), col.width),
        col.align,
    )
    .h_full()
    .px_3()
    .flex()
    .items_center()
    .overflow_hidden()
    .text_size(theme.typography.size_xs.font_size)
    .line_height(theme.typography.size_xs.line_height)
    .text_color(theme.text.primary)
    .when_some(cell_font, |el, font| el.font(font))
    .child(content)
}

pub(super) fn render_pending_cell_content(content: AnyElement, theme: &OrbitTheme) -> AnyElement {
    use gpui::component::{Sizable as _, Size, spinner::Spinner};

    div()
        .w_full()
        .min_w(px(0.0))
        .flex()
        .items_center()
        .gap_1p5()
        .overflow_hidden()
        .child(div().flex_1().min_w(px(0.0)).overflow_hidden().child(content))
        .child(
            Spinner::new()
                .with_size(Size::XSmall)
                .color(theme.accent.accent.into()),
        )
        .into_any_element()
}

pub fn render_loading_skeleton(
    table_id: &str,
    columns: &[TableColumn],
    skeleton_rows: usize,
    theme: &OrbitTheme,
) -> AnyElement {
    render_loading_skeleton_with_selection(table_id, columns, skeleton_rows, false, theme)
}

pub(super) fn render_loading_skeleton_with_selection(
    table_id: &str,
    columns: &[TableColumn],
    skeleton_rows: usize,
    selection_enabled: bool,
    theme: &OrbitTheme,
) -> AnyElement {
    let row_count = skeleton_rows.max(1);
    let mut container = div()
        .id(SharedString::from(format!("{table_id}-skeleton")))
        .flex()
        .flex_col()
        .flex_1()
        .w_full()
        .overflow_hidden();

    for row_idx in 0..row_count {
        let mut row = div()
            .id(ElementId::NamedInteger(
                SharedString::from(format!("{table_id}-skeleton-row")),
                row_idx as u64,
            ))
            .h(px(TABLE_ROW_HEIGHT))
            .flex_shrink_0()
            .w_full()
            .flex()
            .items_center()
            .border_b_1()
            .border_color(theme.border.subtle);

        if selection_enabled {
            row = row.child(
                div()
                    .w(px(SELECTION_COLUMN_WIDTH))
                    .flex_shrink_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .w(px(14.0))
                            .h(px(14.0))
                            .rounded(theme.style.radius_control)
                            .bg(theme.surface.bg_hover),
                    ),
            );
        }

        for col in columns {
            let bar_width = match col.align {
                ColumnAlign::Right => px(44.0),
                ColumnAlign::Center => px(52.0),
                ColumnAlign::Left => px(96.0),
            };
            let placeholder = div()
                .h(px(10.0))
                .w(bar_width)
                .rounded(theme.style.radius_control)
                .bg(theme.surface.bg_hover);
            row = row.child(render_table_cell(col, theme, placeholder));
        }

        container = container.child(row);
    }

    container.into_any_element()
}

pub fn render_empty_state(
    table_id: &str,
    empty_message: SharedString,
    theme: &OrbitTheme,
) -> AnyElement {
    render_empty_state_with_action(table_id, empty_message, None, theme)
}

pub fn render_empty_state_with_action(
    table_id: &str,
    empty_message: SharedString,
    action: Option<&EmptyStateAction>,
    theme: &OrbitTheme,
) -> AnyElement {
    let hover_bg = theme.surface.control_hover;
    div()
        .id(SharedString::from(format!("{table_id}-empty")))
        .flex_1()
        .w_full()
        .min_h(px(160.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_2p5()
        .p_6()
        .child(render_icon(Icon::Info, px(20.0), theme.text.muted))
        .child(
            apply_text_step(div(), theme.typography.size_xs)
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text.muted)
                .child(empty_message),
        )
        .when_some(action, |el, act| {
            let on_click = act.on_click.clone();
            el.child(
                div()
                    .id(SharedString::from(format!("{table_id}-empty-action")))
                    .h(px(28.0))
                    .px_3()
                    .rounded(theme.style.radius_control)
                    .border_1()
                    .border_color(theme.border.default)
                    .bg(theme.surface.bg_card)
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover_bg))
                    .on_click(move |_, window, cx| on_click(window, cx))
                    .child(render_icon(act.icon, px(13.0), theme.text.secondary))
                    .child(
                        apply_text_step(div(), theme.typography.size_xs)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text.primary)
                            .child(act.label.clone()),
                    ),
            )
        })
        .into_any_element()
}

pub fn format_paginator_report(slice: &PageSlice) -> String {
    if slice.total_records == 0 {
        return "Showing 0 of 0".to_string();
    }
    let start = slice.clamped_first + 1;
    let end = (slice.clamped_first + slice.range.len()).min(slice.total_records);
    format!("Showing {start}\u{2013}{end} of {}", slice.total_records)
}
