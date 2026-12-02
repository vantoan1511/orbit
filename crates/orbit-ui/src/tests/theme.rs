use gpui::{TestAppContext, WindowAppearance};

use super::{OrbitTheme, ThemeMode};

#[test]
fn test_theme_mode_resolution_with_window_appearance() {
    assert!(!OrbitTheme::light().is_dark);
    assert!(OrbitTheme::dark().is_dark);

    assert!(OrbitTheme::resolve(ThemeMode::Dark, WindowAppearance::Light).is_dark);
    assert!(!OrbitTheme::resolve(ThemeMode::Light, WindowAppearance::Dark).is_dark);

    assert!(OrbitTheme::resolve(ThemeMode::System, WindowAppearance::Dark).is_dark);
    assert!(OrbitTheme::resolve(ThemeMode::System, WindowAppearance::VibrantDark).is_dark);
    assert!(!OrbitTheme::resolve(ThemeMode::System, WindowAppearance::Light).is_dark);
    assert!(!OrbitTheme::resolve(ThemeMode::System, WindowAppearance::VibrantLight).is_dark);
}

#[test]
fn test_orbit_theme_toggle_polarity_and_with_mode() {
    let dark = OrbitTheme::dark();
    let toggled_light = dark.toggle_polarity();
    assert!(!toggled_light.is_dark);
    assert_eq!(toggled_light.mode, ThemeMode::Light);
    assert_ne!(toggled_light.surface.bg_app, dark.surface.bg_app);
    assert_ne!(toggled_light.border.default, dark.border.default);
    assert_ne!(toggled_light.text.primary, dark.text.primary);
    assert_ne!(toggled_light.accent.accent, dark.accent.accent);
    assert_ne!(toggled_light.semantic.success, dark.semantic.success);

    let toggled_dark = toggled_light.toggle_polarity();
    assert!(toggled_dark.is_dark);
    assert_eq!(toggled_dark.mode, ThemeMode::Dark);
    assert_eq!(toggled_dark.surface.bg_app, dark.surface.bg_app);

    let system_light = dark.with_mode(ThemeMode::System, WindowAppearance::VibrantLight);
    assert!(!system_light.is_dark);
    assert_eq!(system_light.mode, ThemeMode::System);
}

#[gpui::test]
async fn test_orbit_theme_global_init_and_set_theme(cx: &mut TestAppContext) {
    cx.update(|cx| {
        assert!(OrbitTheme::try_get(cx).is_none());

        crate::init(cx);
        let initial = OrbitTheme::try_get(cx);
        assert!(initial.is_some());
        assert!(OrbitTheme::get(cx).is_dark);

        // Calling init again must not overwrite an existing customized theme.
        crate::set_theme(OrbitTheme::light(), cx);
        assert!(!OrbitTheme::get(cx).is_dark);
        crate::init(cx);
        assert!(!OrbitTheme::get(cx).is_dark);
    });
}
