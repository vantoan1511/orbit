use std::rc::Rc;

use gpui::assets::IconName;
use gpui::component::{
    VirtualListScrollHandle,
    group_box::GroupBoxVariant,
    scroll::Scrollbar,
    setting::{RenderOptions, SettingField, SettingGroup, SettingItem, SettingPage},
    v_virtual_list,
};
use gpui::{
    Anchor, AnyElement, App, Axis, CursorStyle, Entity, FontWeight, MouseButton, ScrollStrategy,
    SharedString, StyleRefinement, Window, div, prelude::*, px, size,
};
use lucide_icons::Icon as LucideIcon;
use orbit_ui::{Button, ButtonSize, ButtonVariant, Popover, PopoverState};

use crate::OrbitShell;
use crate::icons::render_icon;
use crate::theme::{
    DEFAULT_MONO_FONT_FAMILY, OrbitTheme, ThemePreset, ThemePresetPalette, apply_text_step,
    build_mono_font_dropdown_options, resolve_preset_palette,
};

const MONO_FONT_ROW_HEIGHT: f32 = 28.0;
const MONO_FONT_LIST_WIDTH: f32 = 240.0;
const MONO_FONT_LIST_MAX_HEIGHT: f32 = 260.0;

pub(super) fn build_appearance_page(
    shell_entity: Entity<OrbitShell>,
    installed_font_names: &[String],
    current_mono_override: &str,
    mono_font_scroll_handle: &VirtualListScrollHandle,
    window: &Window,
    page_header_style: &StyleRefinement,
) -> SettingPage {
    let window_handle = window.window_handle();
    let shell_for_grid = shell_entity.clone();
    let shell_for_reset = shell_entity.clone();
    let shell_for_mono_picker = shell_entity.clone();
    let shell_for_mono_reset = shell_entity.clone();
    let shell_mono_input_get = shell_entity.clone();
    let shell_mono_input_set = shell_entity;

    let mono_font_options = Rc::new(build_mono_font_dropdown_options(
        installed_font_names,
        current_mono_override,
    ));
    let selected_mono_value = normalized_mono_font_value(current_mono_override);
    let mono_scroll_handle = mono_font_scroll_handle.clone();

    SettingPage::new("Appearance")
        .icon(IconName::Palette)
        .resettable(true)
        .header_style(page_header_style)
        .group(
            SettingGroup::new()
                .title("Theme")
                .description(
                    "Each theme is a full token set, so resource and status colors stay readable in all eight.",
                )
                .variant(GroupBoxVariant::Normal)
                .item(
                    SettingItem::render(move |_, _window, cx| {
                        let active_preset = OrbitTheme::get(cx).preset;
                        render_theme_preset_grid(
                            active_preset,
                            shell_for_grid.clone(),
                            window_handle,
                            cx,
                        )
                    })
                    .keywords([
                        "theme",
                        "appearance",
                        "preset",
                        "violet",
                        "amber",
                        "midnight",
                        "nord",
                        "dracula",
                        "kanagawa",
                        "solarized",
                        "light",
                        "dark",
                    ])
                    .on_reset(
                        |cx: &App| OrbitTheme::get(cx).preset != ThemePreset::Midnight,
                        move |window: &mut Window, cx: &mut App| {
                            shell_for_reset.update(cx, |shell, cx| {
                                shell.select_theme_preset(ThemePreset::Midnight, window, cx);
                            });
                        },
                    ),
                ),
        )
        .group(
            SettingGroup::new()
                .title("Typography")
                .variant(GroupBoxVariant::Normal)
                .item(
                    SettingItem::new(
                        "Monospace Font",
                        SettingField::render(move |options, _window, cx| {
                            render_mono_font_picker(
                                options,
                                shell_for_mono_picker.clone(),
                                mono_font_options.clone(),
                                selected_mono_value.clone(),
                                mono_scroll_handle.clone(),
                                OrbitTheme::get(cx),
                            )
                        })
                        .on_reset(
                            |cx: &App| {
                                OrbitTheme::get(cx).typography.mono_family.as_ref()
                                    != DEFAULT_MONO_FONT_FAMILY
                            },
                            move |_window: &mut Window, cx: &mut App| {
                                shell_for_mono_reset.update(cx, |shell, cx| {
                                    shell.set_mono_font_family(String::new(), cx);
                                });
                            },
                        ),
                    )
                    .description("Pick an installed font for Logs, YAML, and Terminal."),
                )
                .item(
                    SettingItem::new(
                        "Custom Monospace Font Family",
                        SettingField::input(
                            move |cx| {
                                SharedString::from(
                                    shell_mono_input_get
                                        .read(cx)
                                        .settings
                                        .mono_font_family
                                        .clone(),
                                )
                            },
                            move |val: SharedString, cx| {
                                shell_mono_input_set.update(cx, |shell, cx| {
                                    shell.set_mono_font_family(val.to_string(), cx);
                                });
                            },
                        )
                        .default_value(SharedString::from("")),
                    )
                    .layout(Axis::Vertical)
                    .description(
                        "Or enter any exact font family name (leave empty for default).",
                    ),
                ),
        )
}

fn normalized_mono_font_value(raw: &str) -> SharedString {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case(DEFAULT_MONO_FONT_FAMILY) {
        SharedString::from("")
    } else {
        SharedString::from(trimmed.to_string())
    }
}

fn render_mono_font_picker(
    render_options: &RenderOptions,
    shell_entity: Entity<OrbitShell>,
    options: Rc<Vec<(SharedString, SharedString)>>,
    selected_value: SharedString,
    scroll_handle: VirtualListScrollHandle,
    theme: &OrbitTheme,
) -> AnyElement {
    let selected_label = options
        .iter()
        .find(|(value, _)| *value == selected_value)
        .map(|(_, label)| label.clone())
        .unwrap_or_else(|| selected_value.clone());

    let trigger_inner = Button::new("mono-font-dropdown-trigger-inner", selected_label)
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Sm)
        .full_width(render_options.layout() == Axis::Vertical)
        .disabled(render_options.is_disabled())
        .trailing(render_icon(
            LucideIcon::ChevronDown,
            px(12.0),
            theme.text.muted,
        ));

    let trigger = div()
        .id("mono-font-dropdown-trigger")
        .when(render_options.layout() == Axis::Vertical, |el| el.w_full())
        .child(trigger_inner);

    #[cfg(test)]
    let trigger = {
        use gpui::test::TestSupportExt as _;
        trigger.test_support()
    };

    let options_for_open = options.clone();
    let selected_for_open = selected_value;
    let scroll_for_open = scroll_handle.clone();

    Popover::new("mono-font-picker-popover")
        .anchor(Anchor::TopRight)
        .p_1()
        .trigger(trigger)
        .on_open_change(move |open, _window, _cx| {
            if *open
                && let Some(ix) = options_for_open
                    .iter()
                    .position(|(value, _)| *value == selected_for_open)
            {
                scroll_for_open.scroll_to_item(ix, ScrollStrategy::Center);
            }
        })
        .content(move |popover_state, _window, _cx| {
            let list_height = px(
                (options.len() as f32 * MONO_FONT_ROW_HEIGHT).min(MONO_FONT_LIST_MAX_HEIGHT),
            );
            let item_sizes = Rc::new(vec![
                size(px(MONO_FONT_LIST_WIDTH), px(MONO_FONT_ROW_HEIGHT));
                options.len()
            ]);
            let popover_entity = popover_state.clone();
            let options_for_list = options.clone();
            let shell_for_click = shell_entity.clone();
            let scroll_for_list = scroll_handle.clone();

            div()
                .id("mono-font-virtual-list-container")
                .relative()
                .w(px(MONO_FONT_LIST_WIDTH))
                .h(list_height)
                .child(
                    v_virtual_list(
                        shell_entity.clone(),
                        "mono-font-virtual-list",
                        item_sizes,
                        move |shell, visible_range, _window, cx| {
                            let theme = OrbitTheme::get(cx);
                            let active_value =
                                normalized_mono_font_value(&shell.settings.mono_font_family);
                            visible_range
                                .map(|ix| {
                                    let (value, label) = &options_for_list[ix];
                                    render_mono_font_row(
                                        ix,
                                        value.clone(),
                                        label.clone(),
                                        *value == active_value,
                                        shell_for_click.clone(),
                                        popover_entity.clone(),
                                        theme,
                                    )
                                })
                                .collect::<Vec<_>>()
                        },
                    )
                    .track_scroll(&scroll_for_list),
                )
                .child(Scrollbar::vertical(&scroll_for_list))
                .into_any_element()
        })
        .into_any_element()
}

fn render_mono_font_row(
    ix: usize,
    value: SharedString,
    label: SharedString,
    is_selected: bool,
    shell_entity: Entity<OrbitShell>,
    popover_entity: Entity<PopoverState>,
    theme: &OrbitTheme,
) -> AnyElement {
    let hover_bg = theme.surface.bg_hover;
    let selected_bg = theme.accent.selection;

    let row = div()
        .id(("mono-font-option", ix))
        .w_full()
        .h(px(MONO_FONT_ROW_HEIGHT))
        .px_2()
        .rounded(px(4.0))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_2()
        .cursor(CursorStyle::PointingHand)
        .when(is_selected, |el| el.bg(selected_bg))
        .hover(move |s| s.bg(hover_bg))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            shell_entity.update(cx, |shell, cx| {
                shell.set_mono_font_family(value.to_string(), cx);
            });
            popover_entity.update(cx, |state, cx| {
                state.dismiss(window, cx);
            });
        })
        .child(
            apply_text_step(
                div().flex_1().min_w(px(0.0)).truncate(),
                theme.typography.size_sm,
            )
            .font_weight(if is_selected {
                FontWeight::MEDIUM
            } else {
                FontWeight::NORMAL
            })
            .text_color(theme.text.primary)
            .child(label),
        )
        .when(is_selected, |el| {
            el.child(render_icon(LucideIcon::Check, px(12.0), theme.accent.accent))
        });

    #[cfg(test)]
    let row = {
        use gpui::test::TestSupportExt as _;
        row.test_support()
    };

    row.into_any_element()
}

fn render_theme_preset_grid(
    active_preset: ThemePreset,
    shell_entity: Entity<OrbitShell>,
    window_handle: gpui::AnyWindowHandle,
    cx: &App,
) -> AnyElement {
    let row_one = &ThemePreset::ALL[0..4];
    let row_two = &ThemePreset::ALL[4..8];

    div()
        .id("appearance-theme-preset-grid")
        .w_full()
        .flex()
        .flex_col()
        .gap_3()
        .child(render_preset_row(
            row_one,
            active_preset,
            shell_entity.clone(),
            window_handle,
            cx,
        ))
        .child(render_preset_row(
            row_two,
            active_preset,
            shell_entity,
            window_handle,
            cx,
        ))
        .into_any_element()
}

fn render_preset_row(
    presets: &[ThemePreset],
    active_preset: ThemePreset,
    shell_entity: Entity<OrbitShell>,
    window_handle: gpui::AnyWindowHandle,
    cx: &App,
) -> AnyElement {
    let mut row = div().w_full().flex().flex_row().gap_3();
    for &preset in presets {
        row = row.child(render_theme_preset_card(
            preset,
            preset == active_preset,
            shell_entity.clone(),
            window_handle,
            cx,
        ));
    }
    row.into_any_element()
}

fn render_theme_preset_card(
    preset: ThemePreset,
    is_selected: bool,
    shell_entity: Entity<OrbitShell>,
    window_handle: gpui::AnyWindowHandle,
    cx: &App,
) -> AnyElement {
    let palette = resolve_preset_palette(preset);
    let current_theme = OrbitTheme::get(cx);
    let border_color = if is_selected {
        current_theme.accent.accent
    } else {
        palette.border.default
    };

    let card = div()
        .id(SharedString::from(format!(
            "theme-preset-card-{}",
            preset.id()
        )))
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .overflow_hidden()
        .rounded(px(8.0))
        .bg(palette.surface.bg_card)
        .when(is_selected, |el| el.border_2())
        .when(!is_selected, |el| el.border_1())
        .border_color(border_color)
        .cursor(CursorStyle::PointingHand)
        .on_mouse_down(MouseButton::Left, move |_, _window, cx| {
            let shell = shell_entity.clone();
            cx.defer(move |cx| {
                let _ = window_handle.update(cx, |_, window, cx| {
                    shell.update(cx, |shell, cx| {
                        shell.select_theme_preset(preset, window, cx);
                    });
                });
            });
        })
        .child(render_mini_preview(&palette))
        .child(render_card_footer(preset, is_selected, &palette, current_theme));

    #[cfg(test)]
    let card = {
        use gpui::test::TestSupportExt as _;
        card.test_support()
    };

    card.into_any_element()
}

fn render_mini_preview(palette: &ThemePresetPalette) -> AnyElement {
    let sidebar = div()
        .w(px(30.0))
        .h_full()
        .bg(palette.surface.bg_sidebar)
        .border_r_1()
        .border_color(palette.border.subtle)
        .p(px(5.0))
        .flex()
        .flex_col()
        .gap(px(5.0))
        .child(preview_bar(px(16.0), px(3.0), palette.semantic.info.solid))
        .child(preview_bar(px(14.0), px(3.0), palette.semantic.success.solid))
        .child(preview_bar(px(18.0), px(3.0), palette.semantic.warning.solid))
        .child(preview_bar(px(12.0), px(3.0), palette.semantic.danger.solid));

    let top_bar = div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(4.0))
        .child(
            div()
                .flex_1()
                .h(px(10.0))
                .rounded(px(3.0))
                .bg(palette.surface.bg_panel)
                .border_1()
                .border_color(palette.border.subtle),
        )
        .child(
            div()
                .w(px(16.0))
                .h(px(10.0))
                .rounded(px(3.0))
                .bg(palette.accent.accent),
        );

    let rows = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(5.0))
        .child(preview_token_row(
            palette.text.primary,
            palette.text.muted,
            palette.semantic.success.solid,
        ))
        .child(preview_token_row(
            palette.text.secondary,
            palette.text.disabled,
            palette.semantic.warning.solid,
        ))
        .child(preview_token_row(
            palette.text.primary,
            palette.text.muted,
            palette.accent.accent,
        ));

    let main_pane = div()
        .flex_1()
        .h_full()
        .bg(palette.surface.bg_app)
        .p(px(6.0))
        .flex()
        .flex_col()
        .justify_between()
        .child(top_bar)
        .child(rows);

    div()
        .w_full()
        .h(px(68.0))
        .flex()
        .flex_row()
        .overflow_hidden()
        .child(sidebar)
        .child(main_pane)
        .into_any_element()
}

fn preview_bar(width: gpui::Pixels, height: gpui::Pixels, color: gpui::Rgba) -> AnyElement {
    div()
        .w(width)
        .h(height)
        .rounded(px(2.0))
        .bg(color)
        .into_any_element()
}

fn preview_token_row(
    primary: gpui::Rgba,
    secondary: gpui::Rgba,
    status: gpui::Rgba,
) -> AnyElement {
    div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .child(preview_bar(px(6.0), px(4.0), status))
        .child(preview_bar(px(24.0), px(3.0), primary))
        .child(preview_bar(px(14.0), px(3.0), secondary))
        .into_any_element()
}

fn render_card_footer(
    preset: ThemePreset,
    is_selected: bool,
    palette: &ThemePresetPalette,
    current_theme: &OrbitTheme,
) -> AnyElement {
    div()
        .w_full()
        .px(px(8.0))
        .py(px(6.0))
        .bg(palette.surface.bg_panel)
        .border_t_1()
        .border_color(palette.border.subtle)
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .child(
            apply_text_step(div(), current_theme.typography.size_xs)
                .font_weight(if is_selected {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(palette.text.primary)
                .child(preset.label()),
        )
        .when(is_selected, |el| {
            el.child(render_icon(
                LucideIcon::Check,
                px(12.0),
                current_theme.accent.accent,
            ))
        })
        .into_any_element()
}
