use gpui::{AnyElement, FocusHandle, FontWeight, MouseButton, div, prelude::*, px};
use lucide_icons::Icon;

use crate::icons::render_icon;
use crate::theme::{OrbitTheme, apply_text_step};

use super::{
    CommandPaletteActionCallback, CommandPaletteCallbacks, CommandPaletteCategory,
    CommandPaletteCategoryCallback, CommandPaletteItem, CommandPaletteState,
    CommandPaletteVoidCallback,
};

fn render_category_chip(
    id: &'static str,
    label: &'static str,
    target: Option<CommandPaletteCategory>,
    is_active: bool,
    theme: &OrbitTheme,
    on_select: CommandPaletteCategoryCallback,
) -> AnyElement {
    let hover_bg = theme.surface.bg_hover;
    let active_bg = theme.accent.soft;
    apply_text_step(div(), theme.typography.size_3xs)
        .id(id)
        .px_2()
        .py_0p5()
        .rounded(theme.style.radius_control)
        .font_weight(if is_active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .bg(if is_active {
            active_bg
        } else {
            theme.surface.control_bg
        })
        .text_color(if is_active {
            theme.accent.accent
        } else {
            theme.text.secondary
        })
        .border_1()
        .border_color(if is_active {
            theme.accent.accent
        } else {
            theme.border.default
        })
        .cursor_pointer()
        .hover(move |s| s.bg(if is_active { active_bg } else { hover_bg }))
        .on_mouse_down(MouseButton::Left, move |_event, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
            on_select(target, window, cx);
        })
        .child(label)
        .into_any_element()
}

fn render_search_header(
    query: &str,
    theme: &OrbitTheme,
    focus_handle: &FocusHandle,
    is_focused: bool,
    on_clear_query: CommandPaletteVoidCallback,
) -> AnyElement {
    let is_empty_query = query.is_empty();
    let caret = || {
        div()
            .w(px(1.5))
            .h(px(14.0))
            .flex_shrink_0()
            .bg(theme.accent.accent)
    };
    let search_text = if is_empty_query {
        div()
            .flex()
            .items_center()
            .gap_0p5()
            .min_w_0()
            .when(is_focused, |el| el.child(caret()))
            .child(
                apply_text_step(div(), theme.typography.size_sm)
                    .text_color(theme.text.muted)
                    .truncate()
                    .child("Search resources, views, clusters, namespaces, or actions..."),
            )
    } else {
        div()
            .flex()
            .items_center()
            .min_w_0()
            .child(
                apply_text_step(div(), theme.typography.size_sm)
                    .text_color(theme.text.primary)
                    .truncate()
                    .child(query.to_string()),
            )
            .when(is_focused, |el| el.child(caret()))
    };

    let input_focus = focus_handle.clone();
    div()
        .id("command-palette-input")
        .track_focus(focus_handle)
        .px_3p5()
        .py_3()
        .border_b_1()
        .border_color(theme.border.default)
        .flex()
        .items_center()
        .gap_2p5()
        .cursor_text()
        .on_mouse_down(MouseButton::Left, move |_event, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
            input_focus.focus(window, cx);
        })
        .child(render_icon(
            Icon::Search,
            px(15.0),
            if is_focused {
                theme.accent.accent
            } else {
                theme.text.muted
            },
        ))
        .child(div().flex_1().min_w_0().child(search_text))
        .when(!is_empty_query, |el| {
            el.child(
                div()
                    .id("command-palette-clear-btn")
                    .w(px(20.0))
                    .h(px(20.0))
                    .rounded(theme.style.radius_control)
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.surface.bg_hover))
                    .on_mouse_down(MouseButton::Left, move |_event, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                        on_clear_query(window, cx);
                    })
                    .child(render_icon(Icon::X, px(12.0), theme.text.muted)),
            )
        })
        .into_any_element()
}

fn render_category_bar(
    active_filter: Option<CommandPaletteCategory>,
    theme: &OrbitTheme,
    on_select_category: CommandPaletteCategoryCallback,
) -> AnyElement {
    let mut bar = div()
        .id("command-palette-categories")
        .px_3p5()
        .py_1p5()
        .border_b_1()
        .border_color(theme.border.default)
        .flex()
        .items_center()
        .gap_1p5()
        .child(render_category_chip(
            "cmd-cat-all",
            "All",
            None,
            active_filter.is_none(),
            theme,
            on_select_category.clone(),
        ));
    for cat in CommandPaletteCategory::ALL {
        bar = bar.child(render_category_chip(
            cat.id(),
            cat.label(),
            Some(cat),
            active_filter == Some(cat),
            theme,
            on_select_category.clone(),
        ));
    }
    bar.into_any_element()
}

fn render_palette_item_row(
    item: &CommandPaletteItem,
    is_selected: bool,
    theme: &OrbitTheme,
    on_execute: CommandPaletteActionCallback,
) -> AnyElement {
    let action = item.action.clone();
    let hover_bg = theme.surface.bg_hover;
    let icon_color = if is_selected || item.is_active {
        theme.accent.accent
    } else if let Some(kind) = item.resource_kind {
        theme.k8s_color(kind)
    } else {
        theme.text.secondary
    };

    div()
        .id(item.id.clone())
        .px_2p5()
        .py_1p5()
        .rounded(theme.style.radius_control)
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .cursor_pointer()
        .when(is_selected, |el| el.bg(theme.accent.soft))
        .hover(move |s| s.bg(if is_selected { theme.accent.soft } else { hover_bg }))
        .on_mouse_down(MouseButton::Left, move |_event, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
            on_execute(action.clone(), window, cx);
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .min_w_0()
                .child(render_icon(item.icon, px(14.0), icon_color))
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text.primary)
                        .truncate()
                        .child(item.label.clone()),
                )
                .when_some(item.badge.clone(), |el, badge| {
                    el.child(
                        apply_text_step(div(), theme.typography.size_3xs)
                            .px_1p5()
                            .py(px(1.0))
                            .rounded(theme.style.radius_control)
                            .bg(theme.surface.control_bg)
                            .border_1()
                            .border_color(theme.border.default)
                            .text_color(theme.text.muted)
                            .font_weight(FontWeight::MEDIUM)
                            .child(badge),
                    )
                })
                .when(item.is_active, |el| {
                    el.child(
                        apply_text_step(div(), theme.typography.size_3xs)
                            .px_1p5()
                            .py(px(1.0))
                            .rounded(theme.style.radius_control)
                            .bg(theme.accent.soft)
                            .text_color(theme.accent.accent)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Active"),
                    )
                }),
        )
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .text_color(theme.text.muted)
                        .child(item.subtitle.clone()),
                )
                .when_some(item.shortcut, |el, shortcut| {
                    el.child(
                        apply_text_step(div(), theme.typography.size_3xs)
                            .px_1p5()
                            .py(px(1.0))
                            .rounded(theme.style.radius_control)
                            .bg(theme.surface.control_bg)
                            .border_1()
                            .border_color(theme.border.default)
                            .font(theme.typography.mono_font(FontWeight::MEDIUM))
                            .text_color(theme.text.muted)
                            .child(shortcut),
                    )
                }),
        )
        .into_any_element()
}

fn render_palette_footer(result_count: usize, theme: &OrbitTheme) -> AnyElement {
    div()
        .px_3p5()
        .py_2()
        .border_t_1()
        .border_color(theme.border.default)
        .bg(theme.surface.bg_panel)
        .flex()
        .items_center()
        .justify_between()
        .child(
            apply_text_step(div(), theme.typography.size_3xs)
                .text_color(theme.text.muted)
                .child("↑↓ Navigate  ·  Tab Category  ·  ↵ Select  ·  Esc Close"),
        )
        .child(
            apply_text_step(div(), theme.typography.size_3xs)
                .text_color(theme.text.muted)
                .child(format!("{result_count} results")),
        )
        .into_any_element()
}

pub fn render_command_palette_overlay(
    state: &CommandPaletteState,
    filtered_items: &[CommandPaletteItem],
    theme: &OrbitTheme,
    focus_handle: &FocusHandle,
    is_focused: bool,
    callbacks: CommandPaletteCallbacks,
) -> AnyElement {
    let CommandPaletteCallbacks {
        on_execute,
        on_clear_query,
        on_select_category,
    } = callbacks;
    let card_focus = focus_handle.clone();
    let clamped_selected = if filtered_items.is_empty() {
        0
    } else {
        state.selected_index.min(filtered_items.len() - 1)
    };

    let mut list = div()
        .id("command-palette-results")
        .max_h(px(360.0))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap_0p5()
        .p_1p5();

    if filtered_items.is_empty() {
        list = list.child(
            div()
                .px_3()
                .py_8()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .text_color(theme.text.muted)
                        .child("No matching commands or resources."),
                ),
        );
    } else {
        let mut last_category: Option<CommandPaletteCategory> = None;
        for (idx, item) in filtered_items.iter().enumerate() {
            if last_category != Some(item.category) {
                last_category = Some(item.category);
                list = list.child(
                    apply_text_step(div(), theme.typography.size_3xs)
                        .px_2p5()
                        .pt_2()
                        .pb_1()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text.muted)
                        .child(item.category.label().to_ascii_uppercase()),
                );
            }
            list = list.child(render_palette_item_row(
                item,
                idx == clamped_selected,
                theme,
                on_execute.clone(),
            ));
        }
    }

    div()
        .id("command-palette-card")
        .w_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .on_mouse_down(MouseButton::Left, move |_event, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
            card_focus.focus(window, cx);
        })
        .child(render_search_header(
            &state.query,
            theme,
            focus_handle,
            is_focused,
            on_clear_query,
        ))
        .child(render_category_bar(
            state.category_filter,
            theme,
            on_select_category,
        ))
        .child(list)
        .child(render_palette_footer(filtered_items.len(), theme))
        .into_any_element()
}
