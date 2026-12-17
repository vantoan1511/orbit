use gpui::assets::IconName;
use gpui::component::{
    Icon, Sizable as _, Size,
    group_box::GroupBoxVariant,
    setting::{SettingField, SettingGroup, SettingItem, SettingPage},
};
use gpui::{
    AnyElement, App, Axis, CursorStyle, Entity, FontWeight, MouseButton, SharedString,
    StyleRefinement, Window, div, prelude::*, px,
};

use crate::OrbitShell;
use crate::theme::{
    DEFAULT_MONO_FONT_FAMILY, OrbitTheme, ThemePreset, ThemePresetPalette, apply_text_step,
    build_mono_font_dropdown_options, resolve_preset_palette,
};

pub(super) fn build_appearance_page(
    shell_entity: Entity<OrbitShell>,
    installed_font_names: &[String],
    current_mono_override: &str,
    window: &Window,
    page_header_style: &StyleRefinement,
) -> SettingPage {
    let window_handle = window.window_handle();
    let shell_for_grid = shell_entity.clone();
    let shell_for_reset = shell_entity.clone();
    let shell_mono_dropdown_get = shell_entity.clone();
    let shell_mono_dropdown_set = shell_entity.clone();
    let shell_mono_input_get = shell_entity.clone();
    let shell_mono_input_set = shell_entity;

    let mono_font_options =
        build_mono_font_dropdown_options(installed_font_names, current_mono_override);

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
                        SettingField::scrollable_dropdown(
                            mono_font_options,
                            move |cx| {
                                let raw = &shell_mono_dropdown_get.read(cx).settings.mono_font_family;
                                let trimmed = raw.trim();
                                if trimmed.is_empty()
                                    || trimmed.eq_ignore_ascii_case(DEFAULT_MONO_FONT_FAMILY)
                                {
                                    SharedString::from("")
                                } else {
                                    SharedString::from(trimmed.to_string())
                                }
                            },
                            move |val: SharedString, cx| {
                                shell_mono_dropdown_set.update(cx, |shell, cx| {
                                    shell.set_mono_font_family(val.to_string(), cx);
                                });
                            },
                        )
                        .default_value(SharedString::from("")),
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
            el.child(
                Icon::new(IconName::Check)
                    .with_size(Size::XSmall)
                    .text_color(current_theme.accent.accent),
            )
        })
        .into_any_element()
}
