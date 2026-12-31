use gpui::{App, Rgba, WindowAppearance};
use orbit_ui::{
    AccentTokens as UiAccentTokens, BorderTokens as UiBorderTokens, GlassBackgroundMode,
    OrbitTheme as UiTheme, SemanticShade as UiSemanticShade, SemanticTokens as UiSemanticTokens,
    SurfaceTokens as UiSurfaceTokens, TextTokens as UiTextTokens, ThemeMode as UiThemeMode,
    resolve_glass_tokens,
};

use crate::theme::{OrbitTheme, SemanticShade, ThemeMode};

/// Maps Orbit's theme polarity preference to `orbit_ui::ThemeMode`.
pub const fn ui_theme_mode_for_orbit(mode: ThemeMode) -> UiThemeMode {
    match mode {
        ThemeMode::Dark => UiThemeMode::Dark,
        ThemeMode::Light => UiThemeMode::Light,
        ThemeMode::System => UiThemeMode::System,
    }
}

/// Resolves the OS window backdrop mode to apply for `mode`.
///
/// When `Wallpaper` mode has a decoded desktop-anchored [`orbit_ui::WallpaperBackdrop`] image,
/// the native OS window switches to `Solid` (`Opaque`) so the in-app blurred wallpaper renders at
/// full vibrancy without Windows DWM Mica dimming it. When no wallpaper image is available,
/// `Wallpaper` falls back to native `MicaAltBackdrop`.
pub const fn effective_window_backdrop_mode(
    mode: GlassBackgroundMode,
    has_wallpaper_backdrop: bool,
) -> GlassBackgroundMode {
    match (mode, has_wallpaper_backdrop) {
        (GlassBackgroundMode::Wallpaper, true) => GlassBackgroundMode::Solid,
        (other, _) => other,
    }
}

const fn project_semantic_shade(shade: SemanticShade, is_dark: bool) -> UiSemanticShade {
    UiSemanticShade {
        solid: shade.solid,
        soft: shade.soft,
        border: Rgba {
            a: if is_dark { 0.28 } else { 0.24 },
            ..shade.solid
        },
    }
}

/// Projects Orbit's active [`OrbitTheme`] tokens, typography, and [`orbit_ui::GlassConfig`] onto
/// an [`orbit_ui::OrbitTheme`].
pub fn project_orbit_theme(orbit: &OrbitTheme) -> UiTheme {
    let resolved_appearance = if orbit.is_dark {
        WindowAppearance::Dark
    } else {
        WindowAppearance::Light
    };
    let mut ui = UiTheme::resolve(ui_theme_mode_for_orbit(orbit.mode), resolved_appearance);
    ui.is_dark = orbit.is_dark;
    ui.surface = UiSurfaceTokens {
        bg_app: orbit.surface.bg_app,
        bg_panel: orbit.surface.bg_panel,
        bg_sidebar: orbit.surface.bg_sidebar,
        bg_card: orbit.surface.bg_card,
        bg_elevated: orbit.surface.control_bg,
        bg_hover: orbit.surface.bg_hover,
        bg_active: orbit.surface.bg_active,
        bg_input: orbit.surface.input_bg,
        bg_overlay: orbit.surface.overlay_bg,
        bg_mask: orbit.surface.mask_bg,
    };
    ui.border = UiBorderTokens {
        default: orbit.border.default,
        strong: orbit.border.strong,
        subtle: orbit.border.subtle,
        input: orbit.border.input,
        card: orbit.border.card,
    };
    ui.text = UiTextTokens {
        primary: orbit.text.primary,
        secondary: orbit.text.secondary,
        muted: orbit.text.muted,
        disabled: orbit.text.disabled,
        on_accent: orbit.text.on_accent,
    };
    ui.accent = UiAccentTokens {
        accent: orbit.accent.accent,
        hover: orbit.accent.hover,
        active: orbit.accent.active,
        soft: orbit.accent.soft,
        selection: orbit.accent.selection,
    };
    ui.semantic = UiSemanticTokens {
        neutral: ui.semantic.neutral,
        success: project_semantic_shade(orbit.semantic.success, orbit.is_dark),
        warning: project_semantic_shade(orbit.semantic.warning, orbit.is_dark),
        danger: project_semantic_shade(orbit.semantic.danger, orbit.is_dark),
        info: project_semantic_shade(orbit.semantic.info, orbit.is_dark),
    };
    ui.glass = resolve_glass_tokens(orbit.is_dark);
    ui.glass_config = orbit.glass_config.sanitized();
    ui.motion = orbit.motion;
    ui.typography.ui_family = orbit.typography.ui_family.clone();
    ui.typography.mono_family = orbit.typography.mono_family.clone();
    ui
}

/// Synchronizes `orbit_ui`'s global theme state with Orbit's active [`OrbitTheme`].
pub fn sync_ui_theme(orbit: &OrbitTheme, cx: &mut App) {
    orbit_ui::set_theme(project_orbit_theme(orbit), cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{AccentColor, SemanticColorsPreference, ThemePreset, UiStyle};
    use gpui::TestAppContext;
    use orbit_ui::{GlassBorderStyle, GlassConfig};

    #[test]
    fn test_ui_theme_mode_for_orbit_maps_all_modes() {
        assert_eq!(ui_theme_mode_for_orbit(ThemeMode::Dark), UiThemeMode::Dark);
        assert_eq!(
            ui_theme_mode_for_orbit(ThemeMode::Light),
            UiThemeMode::Light
        );
        assert_eq!(
            ui_theme_mode_for_orbit(ThemeMode::System),
            UiThemeMode::System
        );
    }

    #[test]
    fn test_effective_window_backdrop_mode_handles_wallpaper_fallback() {
        assert_eq!(
            effective_window_backdrop_mode(GlassBackgroundMode::Live, false),
            GlassBackgroundMode::Live
        );
        assert_eq!(
            effective_window_backdrop_mode(GlassBackgroundMode::Live, true),
            GlassBackgroundMode::Live
        );
        assert_eq!(
            effective_window_backdrop_mode(GlassBackgroundMode::Solid, false),
            GlassBackgroundMode::Solid
        );
        assert_eq!(
            effective_window_backdrop_mode(GlassBackgroundMode::Solid, true),
            GlassBackgroundMode::Solid
        );
        assert_eq!(
            effective_window_backdrop_mode(GlassBackgroundMode::Wallpaper, false),
            GlassBackgroundMode::Wallpaper
        );
        assert_eq!(
            effective_window_backdrop_mode(GlassBackgroundMode::Wallpaper, true),
            GlassBackgroundMode::Solid
        );
    }

    #[gpui::test]
    fn test_sync_ui_theme_projects_all_presets_typography_and_glass_config(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| {
            gpui::init(cx);
            orbit_ui::init(cx);

            let custom_glass = GlassConfig {
                tint: 0.42,
                shadows: 0.65,
                round_corners: 0.70,
                border: GlassBorderStyle::Clearer,
            };

            for preset in ThemePreset::ALL {
                let orbit = OrbitTheme::from_preset(preset)
                    .with_mono_font_family(Some("JetBrains Mono"))
                    .with_glass_config(custom_glass);
                sync_ui_theme(&orbit, cx);

                let ui = UiTheme::get(cx);
                assert_eq!(ui.is_dark, orbit.is_dark);
                assert_eq!(ui.mode, ui_theme_mode_for_orbit(orbit.mode));
                assert_eq!(ui.surface.bg_app, orbit.surface.bg_app);
                assert_eq!(ui.surface.bg_sidebar, orbit.surface.bg_sidebar);
                assert_eq!(ui.surface.bg_card, orbit.surface.bg_card);
                assert_eq!(ui.surface.bg_elevated, orbit.surface.control_bg);
                assert_eq!(ui.border.default, orbit.border.default);
                assert_eq!(ui.text.primary, orbit.text.primary);
                assert_eq!(ui.text.on_accent, orbit.text.on_accent);
                assert_eq!(ui.accent.accent, orbit.accent.accent);
                assert_eq!(ui.semantic.success.solid, orbit.semantic.success.solid);
                assert_eq!(ui.semantic.warning.solid, orbit.semantic.warning.solid);
                assert_eq!(ui.semantic.danger.solid, orbit.semantic.danger.solid);
                assert_eq!(ui.semantic.info.solid, orbit.semantic.info.solid);
                assert_eq!(ui.typography.ui_family, orbit.typography.ui_family);
                assert_eq!(ui.typography.mono_family.as_ref(), "JetBrains Mono");
                assert_eq!(ui.glass_config, custom_glass);
            }
        });
    }

    #[test]
    fn test_project_orbit_theme_sanitizes_extreme_glass_config_values() {
        let mut orbit = OrbitTheme::resolve(
            ThemeMode::Dark,
            UiStyle::Glass,
            AccentColor::Violet,
            SemanticColorsPreference::default(),
            WindowAppearance::Dark,
        );
        orbit.glass_config = GlassConfig {
            tint: f32::NAN,
            shadows: 4.5,
            round_corners: -2.0,
            border: GlassBorderStyle::Off,
        };

        let ui = project_orbit_theme(&orbit);
        assert_eq!(ui.glass_config.tint, GlassConfig::default().tint);
        assert_eq!(ui.glass_config.shadows, 1.0);
        assert_eq!(ui.glass_config.round_corners, 0.0);
        assert_eq!(ui.glass_config.border, GlassBorderStyle::Off);
    }
}
