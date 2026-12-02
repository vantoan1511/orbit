use super::{
    resolve_accent_tokens, resolve_noir_palette, resolve_semantic_tokens, rgb_hex, rgba_hex,
    rgba_u8,
};

#[test]
fn test_rgb_and_rgba_hex_helpers() {
    let app = rgb_hex(0x0b0d0f);
    assert!((app.r - (0x0b as f32 / 255.0)).abs() < 1e-5);
    assert!((app.g - (0x0d as f32 / 255.0)).abs() < 1e-5);
    assert!((app.b - (0x0f as f32 / 255.0)).abs() < 1e-5);
    assert!((app.a - 1.0).abs() < 1e-5);

    let soft = rgba_hex(0x6aa8ff, 0.14);
    assert!((soft.r - (0x6a as f32 / 255.0)).abs() < 1e-5);
    assert!((soft.g - (0xa8 as f32 / 255.0)).abs() < 1e-5);
    assert!((soft.b - 1.0).abs() < 1e-5);
    assert!((soft.a - 0.14).abs() < 1e-5);

    let mask = rgba_u8(0, 0, 0, 0.6);
    assert!((mask.r - 0.0).abs() < 1e-5);
    assert!((mask.a - 0.6).abs() < 1e-5);
}

#[test]
fn test_noir_dark_and_light_60_30_10_tiers_are_distinct() {
    let (dark_surface, dark_border, dark_text) = resolve_noir_palette(true);
    let (light_surface, light_border, light_text) = resolve_noir_palette(false);
    let dark_accent = resolve_accent_tokens(true);
    let light_accent = resolve_accent_tokens(false);

    assert_eq!(dark_surface.bg_app, rgb_hex(0x0b0d0f));
    assert_eq!(dark_surface.bg_sidebar, rgb_hex(0x0f1216));
    assert_eq!(dark_surface.bg_panel, rgb_hex(0x111419));
    assert_eq!(dark_surface.bg_card, rgb_hex(0x13171d));
    assert_eq!(dark_surface.bg_hover, rgb_hex(0x1e2228));
    assert_eq!(dark_surface.bg_active, rgb_hex(0x15181c));

    assert_eq!(light_surface.bg_app, rgb_hex(0xffffff));
    assert_eq!(light_surface.bg_sidebar, rgb_hex(0xf3f4f6));
    assert_eq!(light_surface.bg_panel, rgb_hex(0xf8f9fa));
    assert_eq!(light_surface.bg_card, rgb_hex(0xffffff));
    assert_eq!(light_surface.bg_hover, rgb_hex(0xe9ecef));
    assert_eq!(light_surface.bg_active, rgb_hex(0xe2e6ec));

    assert_ne!(dark_surface.bg_app, light_surface.bg_app);
    assert_ne!(dark_surface.bg_panel, dark_surface.bg_card);
    assert_ne!(dark_surface.bg_card, dark_surface.bg_hover);
    assert_ne!(dark_border.default, light_border.default);
    assert_ne!(dark_text.primary, light_text.primary);
    assert_ne!(dark_accent.accent, light_accent.accent);
}

#[test]
fn test_semantic_tokens_cover_all_five_roles_in_light_and_dark() {
    let dark = resolve_semantic_tokens(true);
    let light = resolve_semantic_tokens(false);

    let dark_roles = [
        dark.neutral,
        dark.success,
        dark.warning,
        dark.danger,
        dark.info,
    ];
    let light_roles = [
        light.neutral,
        light.success,
        light.warning,
        light.danger,
        light.info,
    ];

    for (d, l) in dark_roles.iter().zip(light_roles.iter()) {
        assert!((d.solid.a - 1.0).abs() < 1e-5);
        assert!((l.solid.a - 1.0).abs() < 1e-5);
        assert!(d.soft.a < 1.0 && d.soft.a > 0.0);
        assert!(l.soft.a < 1.0 && l.soft.a > 0.0);
        assert!(d.border.a < 1.0 && d.border.a > 0.0);
        assert!(l.border.a < 1.0 && l.border.a > 0.0);
        assert_ne!(d.solid, l.solid);
    }
}
