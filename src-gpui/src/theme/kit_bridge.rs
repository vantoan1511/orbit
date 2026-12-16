use gpui::component::theme::{Theme as KitTheme, ThemeColor, ThemeMode as KitMode};
use gpui::{App, BorrowAppContext, Hsla};

use crate::theme::OrbitTheme;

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
        cx.update_global::<KitTheme, _>(|kit, _| {
            project_orbit_colors(orbit, &mut kit.colors);
        });
    }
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

    let success = Hsla::from(orbit.semantic.success.solid);
    let warning = Hsla::from(orbit.semantic.warning.solid);
    let danger = Hsla::from(orbit.semantic.danger.solid);
    let info = Hsla::from(orbit.semantic.info.solid);

    colors.background = bg_app;
    colors.foreground = text_primary;
    colors.muted = bg_panel;
    colors.muted_foreground = text_muted;
    colors.border = border_default;
    colors.input = border_strong;
    colors.ring = accent;
    colors.selection = selection;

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

    colors.table = bg_app;
    colors.table_head = bg_panel;
    colors.table_head_foreground = text_secondary;
    colors.table_hover = bg_hover;
    colors.table_active = bg_active;
    colors.table_active_border = accent;
    colors.table_even = bg_panel;
    colors.table_row_border = border_subtle;

    colors.tab = bg_panel;
    colors.tab_bar = bg_sidebar;
    colors.tab_active = bg_app;
    colors.tab_active_foreground = text_primary;
    colors.tab_foreground = text_secondary;

    colors.title_bar = bg_sidebar;
    colors.title_bar_border = border_default;
    colors.status_bar = bg_sidebar;
    colors.status_bar_border = border_default;

    colors.success = success;
    colors.warning = warning;
    colors.danger = danger;
    colors.info = info;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemePreset;
    use gpui::TestAppContext;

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
            }
        });
    }
}
