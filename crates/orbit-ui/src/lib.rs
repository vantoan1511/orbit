pub mod theme;

pub use theme::{
    AccentTokens, BorderTokens, BorderWidthTokens, OrbitTheme, RadiusTokens, SemanticShade,
    SemanticTokens, SpacingTokens, SurfaceTokens, TextTokens, ThemeMode, TypographyScaleStep,
    TypographyTokens, apply_text_step, rgb_hex, rgba_hex, rgba_u8, tabular_features,
};

/// Registers the default `OrbitTheme` global on `cx` if not already set.
pub fn init(cx: &mut gpui::App) {
    if !cx.has_global::<OrbitTheme>() {
        cx.set_global(OrbitTheme::default());
    }
}

/// Replaces the active `OrbitTheme` global on `cx`.
pub fn set_theme(theme: OrbitTheme, cx: &mut gpui::App) {
    cx.set_global(theme);
}

#[cfg(test)]
#[path = "tests/cargo_isolation.rs"]
mod cargo_isolation_tests;
