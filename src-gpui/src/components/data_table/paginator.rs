use gpui::component::{Disableable as _, Sizable as _, pagination::Pagination};
use gpui::{
    AnyElement, FontWeight, InteractiveElement, IntoElement, SharedString, Styled, div,
    prelude::*, px,
};
use orbit_core::config::ALLOWED_TABLE_PAGE_SIZES;
use orbit_ui::{Button, ButtonSize, ButtonVariant};

use super::*;
use crate::theme::{OrbitTheme, apply_text_step};

pub(crate) fn first_offset_for_page(page_1_based: usize, page_size: usize) -> usize {
    page_1_based.saturating_sub(1) * page_size.max(1)
}

pub fn render_table_paginator(
    table_id: &str,
    slice: &PageSlice,
    page_size: usize,
    theme: &OrbitTheme,
    on_page_change: Option<PageChangeCallback>,
) -> AnyElement {
    let report = apply_text_step(div(), theme.typography.size_xs)
        .font(theme.typography.mono_font(FontWeight::NORMAL))
        .text_color(theme.text.secondary)
        .child(format_paginator_report(slice));

    let size_pills =
        render_paginator_size_pills(table_id, page_size, theme, on_page_change.clone());
    let nav_controls =
        render_paginator_nav_controls(table_id, slice, page_size, theme, on_page_change);

    div()
        .id(SharedString::from(format!("{table_id}-paginator")))
        .h(px(TABLE_PAGINATOR_HEIGHT))
        .px(px(RESOURCE_VIEW_HORIZONTAL_PADDING))
        .flex_shrink_0()
        .w_full()
        .bg(theme.surface.bg_panel)
        .border_t_1()
        .border_color(theme.border.default)
        .flex()
        .items_center()
        .justify_between()
        .child(report)
        .child(
            div()
                .flex()
                .items_center()
                .gap_4()
                .child(size_pills)
                .child(nav_controls),
        )
        .into_any_element()
}

pub(super) fn render_paginator_size_pills(
    table_id: &str,
    page_size: usize,
    theme: &OrbitTheme,
    on_page_change: Option<PageChangeCallback>,
) -> AnyElement {
    let effective_size = page_size.max(1);
    div()
        .flex()
        .items_center()
        .gap_1()
        .child(
            apply_text_step(div(), theme.typography.size_xs)
                .text_color(theme.text.muted)
                .mr_1()
                .child("Rows:"),
        )
        .child(
            div()
                .id(SharedString::from(format!("{table_id}-pg-size-group")))
                .flex()
                .items_center()
                .gap_1()
                .children(ALLOWED_TABLE_PAGE_SIZES.iter().map(|&sz| {
                    let active = sz == effective_size;
                    let cb = on_page_change.clone();
                    let mut btn = Button::new(
                        SharedString::from(format!("{table_id}-pg-size-{sz}")),
                        sz.to_string(),
                    )
                    .variant(ButtonVariant::Outline)
                    .size(ButtonSize::Xs)
                    .selected(active);
                    if let Some(cb) = cb {
                        btn = btn.on_click(move |_, window, cx| cb(0, sz, window, cx));
                    }
                    btn
                })),
        )
        .into_any_element()
}

pub(super) fn render_paginator_nav_controls(
    table_id: &str,
    slice: &PageSlice,
    page_size: usize,
    _theme: &OrbitTheme,
    on_page_change: Option<PageChangeCallback>,
) -> AnyElement {
    let effective_size = page_size.max(1);
    let mut pagination = Pagination::new(SharedString::from(format!("{table_id}-pg-nav")))
        .xsmall()
        .current_page(slice.page + 1)
        .total_pages(slice.total_pages.max(1))
        .disabled(slice.total_records == 0);

    if let Some(cb) = on_page_change {
        pagination = pagination.on_click(move |&page_1_based, window, cx| {
            let first = first_offset_for_page(page_1_based, effective_size);
            cb(first, effective_size, window, cx);
        });
    }

    pagination.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_first_offset_for_page_maps_one_based_to_zero_based() {
        assert_eq!(first_offset_for_page(1, 25), 0);
        assert_eq!(first_offset_for_page(3, 25), 50);
        assert_eq!(first_offset_for_page(0, 25), 0);
        assert_eq!(first_offset_for_page(2, 0), 1);
    }
}
