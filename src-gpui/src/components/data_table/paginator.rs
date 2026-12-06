
use gpui::{
    AnyElement, FontWeight, InteractiveElement,
    IntoElement, SharedString,
    StatefulInteractiveElement, Styled, div,
    prelude::*, px,
};
use lucide_icons::Icon;
use orbit_core::config::ALLOWED_TABLE_PAGE_SIZES;

use crate::components::tooltip::TextTooltip;
use crate::icons::render_icon;
use crate::theme::{OrbitTheme, apply_text_step};
use super::*;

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
        .children(ALLOWED_TABLE_PAGE_SIZES.iter().map(|&sz| {
            let active = sz == effective_size;
            let cb = on_page_change.clone();
            let hover_bg = theme.surface.control_hover;
            div()
                .id(SharedString::from(format!("{table_id}-pg-size-{sz}")))
                .h(px(22.0))
                .px_1p5()
                .rounded(theme.style.radius_control)
                .flex()
                .items_center()
                .cursor_pointer()
                .when(active, |el| {
                    el.bg(theme.accent.soft).text_color(theme.accent.accent)
                })
                .when(!active, |el| {
                    el.text_color(theme.text.secondary)
                        .hover(move |s| s.bg(hover_bg))
                })
                .when_some(cb, |el, cb| {
                    el.on_click(move |_, window, cx| cb(0, sz, window, cx))
                })
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .font(theme.typography.mono_font(if active {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        }))
                        .child(sz.to_string()),
                )
        }))
        .into_any_element()
}

pub(super) fn render_paginator_nav_controls(
    table_id: &str,
    slice: &PageSlice,
    page_size: usize,
    theme: &OrbitTheme,
    on_page_change: Option<PageChangeCallback>,
) -> AnyElement {
    let at_first = slice.page == 0;
    let at_last = slice.total_records == 0 || slice.page + 1 >= slice.total_pages;
    let effective_size = page_size.max(1);
    let last_first = slice.total_pages.saturating_sub(1) * effective_size;

    let nav_btn = |id_suffix: &str,
                   icon: Icon,
                   tooltip_label: &'static str,
                   disabled: bool,
                   target_first: usize| {
        let cb = on_page_change.clone();
        let hover_bg = theme.surface.control_hover;
        div()
            .id(SharedString::from(format!("{table_id}-pg-{id_suffix}")))
            .w(px(24.0))
            .h(px(24.0))
            .rounded(theme.style.radius_control)
            .flex()
            .items_center()
            .justify_center()
            .tooltip(move |_, cx| cx.new(|_| TextTooltip::new(tooltip_label)).into())
            .when(!disabled, |el| {
                el.cursor_pointer().hover(move |s| s.bg(hover_bg))
            })
            .when(!disabled, |el| {
                el.when_some(cb, |el, cb| {
                    el.on_click(move |_, window, cx| cb(target_first, effective_size, window, cx))
                })
            })
            .child(render_icon(
                icon,
                px(13.0),
                if disabled {
                    theme.text.disabled
                } else {
                    theme.text.secondary
                },
            ))
    };

    div()
        .flex()
        .items_center()
        .gap_1()
        .child(nav_btn(
            "first",
            Icon::ChevronsLeft,
            "First page",
            at_first,
            0,
        ))
        .child(nav_btn(
            "prev",
            Icon::ChevronLeft,
            "Previous page",
            at_first,
            slice.clamped_first.saturating_sub(effective_size),
        ))
        .child(
            apply_text_step(div(), theme.typography.size_xs)
                .font(theme.typography.mono_font(FontWeight::MEDIUM))
                .text_color(theme.text.primary)
                .px_2()
                .child(format!("{} / {}", slice.page + 1, slice.total_pages)),
        )
        .child(nav_btn(
            "next",
            Icon::ChevronRight,
            "Next page",
            at_last,
            (slice.clamped_first + effective_size).min(last_first),
        ))
        .child(nav_btn(
            "last",
            Icon::ChevronsRight,
            "Last page",
            at_last,
            last_first,
        ))
        .into_any_element()
}
