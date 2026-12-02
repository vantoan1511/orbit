pub mod color;
pub mod spacing;
pub mod typography;

pub use color::{
    AccentTokens, BorderTokens, SemanticShade, SemanticTokens, SurfaceTokens, TextTokens,
    resolve_accent_tokens, resolve_noir_palette, resolve_semantic_tokens, rgb_hex, rgba_hex,
    rgba_u8,
};
pub use spacing::{BorderWidthTokens, RadiusTokens, SpacingTokens};
pub use typography::{TypographyScaleStep, TypographyTokens, apply_text_step, tabular_features};

use gpui::{App, Global, Styled, WindowAppearance};

/// Theme polarity preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
    System,
}

impl ThemeMode {
    /// Resolves whether dark mode is active given the OS window appearance.
    pub fn resolve_is_dark(self, window_appearance: WindowAppearance) -> bool {
        match self {
            Self::Dark => true,
            Self::Light => false,
            Self::System => matches!(
                window_appearance,
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
        }
    }
}

/// Root GPUI theme global holding Orbit's Noir tokens, spacing, radii, and typography.
#[derive(Debug, Clone)]
pub struct OrbitTheme {
    pub mode: ThemeMode,
    pub is_dark: bool,
    pub surface: SurfaceTokens,
    pub border: BorderTokens,
    pub border_width: BorderWidthTokens,
    pub text: TextTokens,
    pub accent: AccentTokens,
    pub semantic: SemanticTokens,
    pub spacing: SpacingTokens,
    pub radius: RadiusTokens,
    pub typography: TypographyTokens,
}

impl Global for OrbitTheme {}

impl Default for OrbitTheme {
    fn default() -> Self {
        Self::dark()
    }
}

impl OrbitTheme {
    /// Constructs the canonical Noir dark theme.
    pub fn dark() -> Self {
        Self::resolve(ThemeMode::Dark, WindowAppearance::Dark)
    }

    /// Constructs the canonical Noir light theme.
    pub fn light() -> Self {
        Self::resolve(ThemeMode::Light, WindowAppearance::Light)
    }

    /// Resolves a complete `OrbitTheme` for `mode` and the current `window_appearance`.
    pub fn resolve(mode: ThemeMode, window_appearance: WindowAppearance) -> Self {
        let is_dark = mode.resolve_is_dark(window_appearance);
        let (surface, border, text) = resolve_noir_palette(is_dark);
        let accent = resolve_accent_tokens(is_dark);
        let semantic = resolve_semantic_tokens(is_dark);

        Self {
            mode,
            is_dark,
            surface,
            border,
            border_width: BorderWidthTokens::default(),
            text,
            accent,
            semantic,
            spacing: SpacingTokens::default(),
            radius: RadiusTokens::default(),
            typography: TypographyTokens::default(),
        }
    }

    /// Returns the registered `OrbitTheme` global from `cx`.
    pub fn get(cx: &App) -> &Self {
        cx.global::<Self>()
    }

    /// Returns the registered `OrbitTheme` global if `orbit_ui::init` has been called.
    pub fn try_get(cx: &App) -> Option<&Self> {
        cx.try_global::<Self>()
    }

    /// Returns a new theme resolved for `mode` and `window_appearance`.
    pub fn with_mode(&self, mode: ThemeMode, window_appearance: WindowAppearance) -> Self {
        Self::resolve(mode, window_appearance)
    }

    /// Returns a theme with the opposite polarity (`Dark` <-> `Light`).
    pub fn toggle_polarity(&self) -> Self {
        if self.is_dark {
            Self::light()
        } else {
            Self::dark()
        }
    }

    /// Applies canonical card surface, 1px hairline border, and card radius.
    pub fn style_card<E: Styled>(&self, el: E) -> E {
        el.bg(self.surface.bg_card)
            .border_1()
            .border_color(self.border.card)
            .rounded(self.radius.card)
    }

    /// Applies canonical control surface, 1px hairline border, and control radius.
    pub fn style_control<E: Styled>(&self, el: E) -> E {
        el.bg(self.surface.bg_elevated)
            .border_1()
            .border_color(self.border.default)
            .rounded(self.radius.control)
    }

    /// Applies canonical overlay surface, strong 1px hairline border, and card radius.
    pub fn style_overlay<E: Styled>(&self, el: E) -> E {
        el.bg(self.surface.bg_overlay)
            .border_1()
            .border_color(self.border.strong)
            .rounded(self.radius.card)
    }
}

#[cfg(test)]
#[path = "../tests/theme.rs"]
mod tests;
