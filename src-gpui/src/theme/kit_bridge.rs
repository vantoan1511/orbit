use gpui::component::theme::{Theme as KitTheme, ThemeColor, ThemeMode as KitMode};
use gpui::{App, Hsla, Rgba};

use crate::theme::{OrbitTheme, rgb_hex};

/// Maps Orbit's resolved dark polarity to gpui-kit's stock light/dark theme mode.
pub const fn kit_mode_for_orbit(is_dark: bool) -> KitMode {
    if is_dark {
        KitMode::Dark
    } else {
        KitMode::Light
    }
}

/// Switches gpui-kit polarity when needed and projects Orbit's active preset tokens onto `KitTheme`.
pub fn sync_kit_theme(orbit: &OrbitTheme, cx: &mut App) {
    let target_mode = kit_mode_for_orbit(orbit.is_dark);

    let needs_mode_switch = cx
        .try_global::<KitTheme>()
        .is_none_or(|kit| kit.mode != target_mode);

    if needs_mode_switch {
        KitTheme::change(target_mode, None, cx);
    }

    if cx.has_global::<KitTheme>() {
        // Must go through `KitTheme::update` so `kit.tokens` (used by gpui-component
        // widget backgrounds) and `gpui_base::Theme` are reconciled with `kit.colors`.
        KitTheme::update(cx, |kit| {
            kit.font_family = orbit.typography.ui_family.clone();
            kit.mono_font_family = orbit.typography.mono_family.clone();
            project_orbit_colors(orbit, &mut kit.colors);
            // Explicitly override tokens so gpui-component's default folder-tab
            // gradient or tint does not linger when a color field is unchanged.
            kit.tokens.tab_active = Hsla::from(orbit.surface.bg_app).into();
            kit.tokens.tab_bar = Hsla::from(orbit.surface.bg_sidebar).into();
        });
    }

    crate::theme::ui_bridge::sync_ui_theme(orbit, cx);
}

fn project_orbit_colors(orbit: &OrbitTheme, colors: &mut ThemeColor) {
    let bg_app = Hsla::from(orbit.surface.bg_app);
    let bg_sidebar = Hsla::from(orbit.surface.bg_sidebar);
    let bg_panel = Hsla::from(orbit.surface.bg_panel);
    let bg_card = Hsla::from(orbit.surface.bg_card);
    let bg_hover = Hsla::from(orbit.surface.bg_hover);
    let bg_active = Hsla::from(orbit.surface.bg_active);
    let control_bg = Hsla::from(orbit.surface.control_bg);
    let control_hover = Hsla::from(orbit.surface.control_hover);
    let overlay_bg = Hsla::from(orbit.surface.overlay_bg);
    let selection = Hsla::from(orbit.surface.selection);

    let border_default = Hsla::from(orbit.border.default);
    let border_strong = Hsla::from(orbit.border.strong);
    let border_subtle = Hsla::from(orbit.border.subtle);

    let text_primary = Hsla::from(orbit.text.primary);
    let text_secondary = Hsla::from(orbit.text.secondary);
    let text_muted = Hsla::from(orbit.text.muted);
    let text_on_accent = Hsla::from(orbit.text.on_accent);

    let accent = Hsla::from(orbit.accent.accent);
    let accent_hover = Hsla::from(orbit.accent.hover);
    let accent_active = Hsla::from(orbit.accent.active);

    let dark_ink = if orbit.is_dark {
        orbit.text.on_accent
    } else {
        orbit.text.primary
    };

    let (success, success_hover, success_active, success_fg) =
        semantic_role_colors(orbit.semantic.success.solid, dark_ink, orbit.is_dark);
    let (warning, warning_hover, warning_active, warning_fg) =
        semantic_role_colors(orbit.semantic.warning.solid, dark_ink, orbit.is_dark);
    let (danger, danger_hover, danger_active, danger_fg) =
        semantic_role_colors(orbit.semantic.danger.solid, dark_ink, orbit.is_dark);
    let (info, info_hover, info_active, info_fg) =
        semantic_role_colors(orbit.semantic.info.solid, dark_ink, orbit.is_dark);

    colors.background = bg_app;
    colors.foreground = text_primary;
    colors.muted = bg_panel;
    colors.muted_foreground = text_muted;
    colors.border = border_default;
    colors.window_border = border_default;
    colors.input = border_strong;
    colors.ring = accent;
    colors.caret = accent;
    colors.drag_border = accent;
    colors.drop_target = selection;
    colors.selection = selection;
    colors.accordion = bg_panel;
    colors.skeleton = bg_panel;
    colors.description_list_label = bg_panel;
    colors.description_list_label_foreground = text_secondary;
    colors.link = accent;
    colors.link_hover = accent_hover;
    colors.link_active = accent_active;
    colors.progress_bar = accent;
    colors.slider_bar = accent;
    colors.slider_thumb = text_on_accent;
    colors.switch = control_bg;
    colors.switch_thumb = text_primary;

    colors.primary = accent;
    colors.primary_hover = accent_hover;
    colors.primary_active = accent_active;
    colors.primary_foreground = text_on_accent;

    colors.secondary = control_bg;
    colors.secondary_hover = control_hover;
    colors.secondary_active = bg_active;
    colors.secondary_foreground = text_primary;

    colors.button = control_bg;
    colors.button_hover = control_hover;
    colors.button_active = bg_active;
    colors.button_foreground = text_primary;
    colors.button_primary = accent;
    colors.button_primary_hover = accent_hover;
    colors.button_primary_active = accent_active;
    colors.button_primary_foreground = text_on_accent;
    colors.button_secondary = control_bg;
    colors.button_secondary_hover = control_hover;
    colors.button_secondary_active = bg_active;
    colors.button_secondary_foreground = text_primary;

    colors.accent = bg_hover;
    colors.accent_foreground = text_primary;

    colors.sidebar = bg_sidebar;
    colors.sidebar_foreground = text_secondary;
    colors.sidebar_border = border_default;
    colors.sidebar_accent = bg_active;
    colors.sidebar_accent_foreground = text_primary;
    colors.sidebar_primary = accent;
    colors.sidebar_primary_foreground = text_on_accent;

    colors.popover = overlay_bg;
    colors.popover_foreground = text_primary;
    colors.group_box = bg_card;
    colors.group_box_foreground = text_primary;

    colors.list = bg_app;
    colors.list_active = bg_active;
    colors.list_active_border = accent;
    colors.list_hover = bg_hover;
    colors.list_head = bg_panel;
    colors.list_even = bg_panel;
    colors.list_highlight_foreground = accent;

    colors.table = bg_app;
    colors.table_head = bg_panel;
    colors.table_head_foreground = text_secondary;
    colors.table_foot = bg_panel;
    colors.table_foot_foreground = text_secondary;
    colors.table_hover = bg_hover;
    colors.table_active = bg_active;
    colors.table_active_border = accent;
    colors.table_even = bg_panel;
    colors.table_row_border = border_subtle;

    colors.tab = bg_panel;
    colors.tab_bar = bg_sidebar;
    colors.tab_bar_segmented = bg_panel;
    colors.tab_active = bg_app;
    colors.tab_active_foreground = text_primary;
    colors.tab_foreground = text_secondary;

    colors.title_bar = bg_sidebar;
    colors.title_bar_border = border_default;
    colors.status_bar = bg_sidebar;
    colors.status_bar_border = border_default;

    colors.success = success;
    colors.success_hover = success_hover;
    colors.success_active = success_active;
    colors.success_foreground = success_fg;
    colors.button_success = success;
    colors.button_success_hover = success_hover;
    colors.button_success_active = success_active;
    colors.button_success_foreground = success_fg;

    colors.warning = warning;
    colors.warning_hover = warning_hover;
    colors.warning_active = warning_active;
    colors.warning_foreground = warning_fg;
    colors.button_warning = warning;
    colors.button_warning_hover = warning_hover;
    colors.button_warning_active = warning_active;
    colors.button_warning_foreground = warning_fg;

    colors.danger = danger;
    colors.danger_hover = danger_hover;
    colors.danger_active = danger_active;
    colors.danger_foreground = danger_fg;
    colors.button_danger = danger;
    colors.button_danger_hover = danger_hover;
    colors.button_danger_active = danger_active;
    colors.button_danger_foreground = danger_fg;

    colors.info = info;
    colors.info_hover = info_hover;
    colors.info_active = info_active;
    colors.info_foreground = info_fg;
    colors.button_info = info;
    colors.button_info_hover = info_hover;
    colors.button_info_active = info_active;
    colors.button_info_foreground = info_fg;
}

fn srgb_to_linear(channel: f32) -> f32 {
    if channel <= 0.04045 {
        channel / 12.92
    } else {
        ((channel + 0.055) / 1.055).powf(2.4)
    }
}

fn relative_luminance(color: Rgba) -> f32 {
    0.2126 * srgb_to_linear(color.r)
        + 0.7152 * srgb_to_linear(color.g)
        + 0.0722 * srgb_to_linear(color.b)
}

fn contrast_ratio(a: Rgba, b: Rgba) -> f32 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (lighter, darker) = if la >= lb { (la, lb) } else { (lb, la) };
    (lighter + 0.05) / (darker + 0.05)
}

fn contrasting_foreground(bg: Rgba, dark_ink: Rgba) -> Hsla {
    let white = rgb_hex(0xffffff);
    if contrast_ratio(bg, dark_ink) >= contrast_ratio(bg, white) {
        Hsla::from(dark_ink)
    } else {
        Hsla::from(white)
    }
}

fn semantic_interaction_shades(base: Hsla, is_dark: bool) -> (Hsla, Hsla) {
    let (hover_delta, active_delta) = if is_dark {
        (0.06, -0.06)
    } else {
        (-0.06, -0.12)
    };
    let mut hover = base;
    hover.l = (base.l + hover_delta).clamp(0.05, 0.95);
    let mut active = base;
    active.l = (base.l + active_delta).clamp(0.05, 0.95);
    (hover, active)
}

fn semantic_role_colors(solid: Rgba, dark_ink: Rgba, is_dark: bool) -> (Hsla, Hsla, Hsla, Hsla) {
    let base = Hsla::from(solid);
    let (hover, active) = semantic_interaction_shades(base, is_dark);
    let fg = contrasting_foreground(solid, dark_ink);
    (base, hover, active, fg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemePreset;
    use gpui::{TestAppContext, hsla};

    #[test]
    fn test_kit_mode_for_orbit_maps_polarity() {
        assert_eq!(kit_mode_for_orbit(false), KitMode::Light);
        assert_eq!(kit_mode_for_orbit(true), KitMode::Dark);
    }

    #[gpui::test]
    fn test_sync_kit_theme_projects_preset_colors_and_polarity(cx: &mut TestAppContext) {
        let presets = [
            ThemePreset::Midnight,
            ThemePreset::Dracula,
            ThemePreset::Nord,
            ThemePreset::Light,
        ];

        cx.update(|cx| {
            gpui::init(cx);

            for preset in presets {
                let orbit = OrbitTheme::from_preset(preset);
                sync_kit_theme(&orbit, cx);

                let kit = KitTheme::global(cx);
                assert_eq!(kit.mode, kit_mode_for_orbit(orbit.is_dark));
                assert_eq!(kit.background, Hsla::from(orbit.surface.bg_app));
                assert_eq!(kit.sidebar, Hsla::from(orbit.surface.bg_sidebar));
                assert_eq!(kit.foreground, Hsla::from(orbit.text.primary));
                assert_eq!(kit.primary, Hsla::from(orbit.accent.accent));
                assert_eq!(kit.border, Hsla::from(orbit.border.default));
                assert_eq!(kit.success, Hsla::from(orbit.semantic.success.solid));
                assert_eq!(kit.warning, Hsla::from(orbit.semantic.warning.solid));
                assert_eq!(kit.danger, Hsla::from(orbit.semantic.danger.solid));

                // gpui-component widgets paint backgrounds from `kit.tokens.*`,
                // which only stays in sync when mutations go through `KitTheme::update`.
                assert_eq!(kit.tokens.background.color, Hsla::from(orbit.surface.bg_app));
                assert_eq!(kit.tokens.sidebar.color, Hsla::from(orbit.surface.bg_sidebar));
                assert_eq!(kit.tokens.table.color, Hsla::from(orbit.surface.bg_app));
                assert_eq!(kit.tokens.table_head.color, Hsla::from(orbit.surface.bg_panel));
                assert_eq!(kit.tokens.tab_bar.color, Hsla::from(orbit.surface.bg_sidebar));
                assert_eq!(kit.tokens.tab_active.color, Hsla::from(orbit.surface.bg_app));
                assert_eq!(kit.tokens.status_bar.color, Hsla::from(orbit.surface.bg_sidebar));
                assert_eq!(kit.tokens.group_box.color, Hsla::from(orbit.surface.bg_card));
                assert_eq!(kit.tokens.popover.color, Hsla::from(orbit.surface.overlay_bg));
                assert_eq!(kit.tokens.button_primary.color, Hsla::from(orbit.accent.accent));
            }
        });
    }

    #[gpui::test]
    fn test_sync_kit_theme_projects_typography_fonts(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui::init(cx);

            let default_orbit = OrbitTheme::from_preset(ThemePreset::Midnight);
            sync_kit_theme(&default_orbit, cx);
            let kit = KitTheme::global(cx);
            assert_eq!(kit.font_family.as_ref(), "Inter");
            assert_eq!(kit.mono_font_family.as_ref(), "Geist Mono");

            let custom_orbit = default_orbit.with_mono_font_family(Some("JetBrains Mono"));
            sync_kit_theme(&custom_orbit, cx);
            let kit = KitTheme::global(cx);
            assert_eq!(kit.font_family.as_ref(), "Inter");
            assert_eq!(kit.mono_font_family.as_ref(), "JetBrains Mono");
        });
    }

    #[test]
    fn test_contrasting_foreground_picks_readable_ink_for_bright_and_dark_fills() {
        let bright_cases = [
            ("dracula danger", rgb_hex(0xff5555), rgb_hex(0x21222c)),
            ("dracula warning", rgb_hex(0xf1fa8c), rgb_hex(0x21222c)),
            ("midnight danger", rgb_hex(0xff6b6b), rgb_hex(0x0b0d0f)),
        ];
        for (label, bg, dark_ink) in bright_cases {
            let fg = contrasting_foreground(bg, dark_ink);
            let fg_rgba: Rgba = fg.into();
            assert_eq!(fg, Hsla::from(dark_ink), "{label} should choose dark ink");
            assert!(
                contrast_ratio(bg, fg_rgba) >= 4.0,
                "{label} contrast too low: {}",
                contrast_ratio(bg, fg_rgba)
            );
        }

        let deep_cases = [
            ("light danger", rgb_hex(0xd64545), rgb_hex(0x1f2328)),
            ("solarized danger", rgb_hex(0xdc322f), rgb_hex(0x002b36)),
            ("nord danger", rgb_hex(0xbf616a), rgb_hex(0x2e3440)),
        ];
        let white = Hsla::from(rgb_hex(0xffffff));
        for (label, bg, dark_ink) in deep_cases {
            let fg = contrasting_foreground(bg, dark_ink);
            let fg_rgba: Rgba = fg.into();
            assert_eq!(fg, white, "{label} should choose white ink");
            assert!(
                contrast_ratio(bg, fg_rgba) >= 4.0,
                "{label} contrast too low: {}",
                contrast_ratio(bg, fg_rgba)
            );
        }
    }

    #[test]
    fn test_semantic_interaction_shades_differ_from_base_and_stay_clamped() {
        let normal = Hsla::from(rgb_hex(0xd64545));
        for is_dark in [true, false] {
            let (hover, active) = semantic_interaction_shades(normal, is_dark);
            assert_ne!(hover, normal);
            assert_ne!(active, normal);
            assert_ne!(hover, active);
            assert!((0.05..=0.95).contains(&hover.l));
            assert!((0.05..=0.95).contains(&active.l));

            for extreme in [hsla(0.0, 0.7, 0.02, 1.0), hsla(0.0, 0.7, 0.98, 1.0)] {
                let (ext_hover, ext_active) = semantic_interaction_shades(extreme, is_dark);
                assert!((0.05..=0.95).contains(&ext_hover.l));
                assert!((0.05..=0.95).contains(&ext_active.l));
            }
        }
    }

    #[gpui::test]
    fn test_sync_kit_theme_projects_high_contrast_semantic_foregrounds_for_all_presets(
        cx: &mut TestAppContext,
    ) {
        let mut themes: Vec<OrbitTheme> = ThemePreset::ALL
            .into_iter()
            .map(OrbitTheme::from_preset)
            .collect();
        themes.push(OrbitTheme::from_config(
            &{
                let mut cfg = orbit_core::config::OrbitConfig::default();
                cfg.values.insert(
                    "semanticColors".to_string(),
                    serde_json::json!({ "preset": "high-contrast" }),
                );
                cfg
            },
            gpui::WindowAppearance::Dark,
        ));

        cx.update(|cx| {
            gpui::init(cx);

            for orbit in themes {
                sync_kit_theme(&orbit, cx);
                let kit = KitTheme::global(cx);
                let preset_id = orbit.preset.id();

                let roles = [
                    (
                        "success",
                        orbit.semantic.success.solid,
                        kit.success,
                        kit.success_hover,
                        kit.success_active,
                        kit.success_foreground,
                        kit.button_success_foreground,
                        kit.tokens.button_success_foreground.color,
                    ),
                    (
                        "warning",
                        orbit.semantic.warning.solid,
                        kit.warning,
                        kit.warning_hover,
                        kit.warning_active,
                        kit.warning_foreground,
                        kit.button_warning_foreground,
                        kit.tokens.button_warning_foreground.color,
                    ),
                    (
                        "danger",
                        orbit.semantic.danger.solid,
                        kit.danger,
                        kit.danger_hover,
                        kit.danger_active,
                        kit.danger_foreground,
                        kit.button_danger_foreground,
                        kit.tokens.button_danger_foreground.color,
                    ),
                    (
                        "info",
                        orbit.semantic.info.solid,
                        kit.info,
                        kit.info_hover,
                        kit.info_active,
                        kit.info_foreground,
                        kit.button_info_foreground,
                        kit.tokens.button_info_foreground.color,
                    ),
                ];

                for (name, solid, base, hover, active, fg, btn_fg, token_btn_fg) in roles {
                    assert_eq!(fg, btn_fg, "{preset_id}/{name} foreground mismatch");
                    assert_eq!(
                        token_btn_fg, btn_fg,
                        "{preset_id}/{name} token foreground mismatch"
                    );
                    assert_ne!(hover, base, "{preset_id}/{name} hover equals base");
                    assert_ne!(active, base, "{preset_id}/{name} active equals base");
                    let ratio = contrast_ratio(solid, fg.into());
                    assert!(
                        ratio >= 4.0,
                        "{preset_id}/{name} contrast too low: {ratio:.2}"
                    );
                }
            }
        });
    }
}
