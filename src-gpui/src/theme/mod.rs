pub mod fonts;
pub mod palettes;
pub mod presets;
pub mod titlebar;
pub mod tokens;
pub mod typography;
pub mod ui_bridge;

pub use fonts::{
    DEFAULT_MONO_FONT_FAMILY, DEFAULT_UI_FONT_FAMILY, build_mono_font_dropdown_options,
    bundled_font_assets, register_bundled_fonts,
};

pub use palettes::{
    AccentTokens, BorderTokens, K8sResourceColors, NavSelectionTokens, SemanticShade,
    SemanticTokens, StyleBundle, StyleTokens, SurfaceTokens, TextTokens, ThemePresetPalette,
    resolve_preset_palette,
};
pub use titlebar::{
    TitlebarDwmConfig, resolve_titlebar_dwm_config, sync_native_titlebar_appearance,
};
pub use tokens::{
    AccentColor, K8sResourceKind, SemanticColorsPreference, SemanticPreset, SemanticRole,
    ThemeMode, ThemePreset, UiStyle, rgb_hex, rgba_hex, rgba_u8,
};
pub use typography::{TypographyScaleStep, TypographyTokens, apply_text_step, tabular_features};

use gpui::{App, Global, Rgba, Styled, WindowAppearance};
use orbit_core::config::{GlassPreferences, MotionPreferences, OrbitConfig};
use orbit_ui::{
    GlassBackgroundMode, GlassBorderStyle, GlassConfig, MotionConfig, MotionPreference,
    MotionSpeed, SpringCharacter,
};

/// Canonical Smooth Glass optics defaults (`Live`, 50% tint, 50% directional layered shadows,
/// 50% round corners, rimless `Off` border).
pub const fn default_smooth_glass_config() -> GlassConfig {
    GlassConfig {
        tint: 0.50,
        shadows: 0.50,
        round_corners: 0.50,
        border: GlassBorderStyle::Off,
    }
}

fn default_glass_for_ui_style(ui_style: UiStyle) -> (GlassBackgroundMode, GlassConfig) {
    if ui_style.is_translucent() {
        (GlassBackgroundMode::Live, default_smooth_glass_config())
    } else {
        (GlassBackgroundMode::Solid, GlassConfig::flat())
    }
}

pub fn glass_background_from_str(raw: &str) -> GlassBackgroundMode {
    match raw.trim().to_ascii_lowercase().as_str() {
        "live" => GlassBackgroundMode::Live,
        "wallpaper" => GlassBackgroundMode::Wallpaper,
        _ => GlassBackgroundMode::Solid,
    }
}

pub fn glass_border_from_str(raw: &str) -> GlassBorderStyle {
    match raw.trim().to_ascii_lowercase().as_str() {
        "off" => GlassBorderStyle::Off,
        "clearer" => GlassBorderStyle::Clearer,
        _ => GlassBorderStyle::Normal,
    }
}

pub fn motion_config_from_preferences(prefs: &MotionPreferences) -> MotionConfig {
    let animations = match prefs.animations.trim().to_ascii_lowercase().as_str() {
        "on" => MotionPreference::On,
        "off" => MotionPreference::Off,
        _ => MotionPreference::System,
    };
    let character = match prefs.character.trim().to_ascii_lowercase().as_str() {
        "calm" => SpringCharacter::Calm,
        _ => SpringCharacter::Springy,
    };
    let speed = match prefs.speed.trim().to_ascii_lowercase().as_str() {
        "relaxed" => MotionSpeed::Relaxed,
        "snappy" => MotionSpeed::Snappy,
        _ => MotionSpeed::Normal,
    };
    MotionConfig {
        animations,
        character,
        speed,
    }
}

fn parse_accent_hex_u32(raw: &str) -> Option<u32> {
    let hex = raw.trim().strip_prefix('#').unwrap_or(raw.trim());
    if hex.len() != 6 {
        return None;
    }
    u32::from_str_radix(hex, 16).ok()
}

fn apply_accent_hex_override(accent: &mut AccentTokens, raw: &str, is_dark: bool) {
    if let Some(hex) = parse_accent_hex_u32(raw) {
        let resolved = orbit_ui::resolve_accent_tokens_from_hex(hex, is_dark);
        accent.accent = resolved.accent;
        accent.hover = resolved.hover;
        accent.active = resolved.active;
        accent.soft = resolved.soft;
        accent.selection = resolved.selection;
    }
}

/// Scales overly bright RGB inks down proportionally so status text and selected accent pills
/// stay legible against luminous Light Glass surfaces while preserving hue and leaving dark
/// inks (such as colorblind teal/forest presets) untouched.
fn clamp_light_glass_ink(color: Rgba, max_luma: f32) -> Rgba {
    let luma = 0.299 * color.r + 0.587 * color.g + 0.114 * color.b;
    if luma <= max_luma || luma <= f32::EPSILON {
        return color;
    }
    let scale = (max_luma / luma).clamp(0.0, 1.0);
    Rgba {
        r: (color.r * scale).clamp(0.0, 1.0),
        g: (color.g * scale).clamp(0.0, 1.0),
        b: (color.b * scale).clamp(0.0, 1.0),
        a: color.a,
    }
}

#[derive(Debug, Clone)]
pub struct OrbitTheme {
    pub preset: ThemePreset,
    pub mode: ThemeMode,
    pub is_dark: bool,
    pub accent_id: AccentColor,
    pub semantic_pref: SemanticColorsPreference,
    pub surface: SurfaceTokens,
    pub border: BorderTokens,
    pub text: TextTokens,
    pub accent: AccentTokens,
    pub semantic: SemanticTokens,
    pub k8s: K8sResourceColors,
    pub style: StyleTokens,
    pub typography: TypographyTokens,
    pub glass_background: GlassBackgroundMode,
    pub glass_config: GlassConfig,
    pub glass_accent_hex: Option<String>,
    pub motion: MotionConfig,
}

impl Global for OrbitTheme {}

impl OrbitTheme {
    pub fn resolve(
        mode: ThemeMode,
        ui_style: UiStyle,
        accent_id: AccentColor,
        semantic_pref: SemanticColorsPreference,
        window_appearance: WindowAppearance,
    ) -> Self {
        let is_dark = mode.resolve_is_dark(window_appearance);
        let preset = if is_dark {
            ThemePreset::Midnight
        } else {
            ThemePreset::Light
        };
        let accent = palettes::resolve_accent_tokens(accent_id, is_dark);
        let bundle = palettes::resolve_style_bundle(ui_style, is_dark, &accent);
        let semantic = palettes::resolve_semantic_tokens(&semantic_pref, is_dark);
        let k8s = palettes::resolve_k8s_colors(is_dark);
        let (glass_background, glass_config) = default_glass_for_ui_style(ui_style);

        Self {
            preset,
            mode,
            is_dark,
            accent_id,
            semantic_pref,
            surface: bundle.surface,
            border: bundle.border,
            text: bundle.text,
            accent,
            semantic,
            k8s,
            style: bundle.style,
            typography: TypographyTokens::default(),
            glass_background,
            glass_config,
            glass_accent_hex: None,
            motion: MotionConfig::default(),
        }
    }

    pub fn from_preset(preset: ThemePreset) -> Self {
        Self::from_preset_with_semantic(preset, SemanticColorsPreference::default(), false)
    }

    fn from_preset_with_semantic(
        preset: ThemePreset,
        semantic_pref: SemanticColorsPreference,
        use_semantic_override: bool,
    ) -> Self {
        let is_dark = preset.is_dark();
        let palette = palettes::resolve_preset_palette(preset);
        let bundle = palettes::resolve_style_bundle(UiStyle::Flat, is_dark, &palette.accent);
        let semantic = if use_semantic_override {
            palettes::resolve_semantic_tokens(&semantic_pref, is_dark)
        } else {
            palette.semantic
        };
        let k8s = palettes::resolve_k8s_colors(is_dark);

        let mut theme = Self {
            preset,
            mode: preset.theme_mode(),
            is_dark,
            accent_id: AccentColor::Blue,
            semantic_pref,
            surface: palette.surface,
            border: palette.border,
            text: palette.text,
            accent: palette.accent,
            semantic,
            k8s,
            style: bundle.style,
            typography: TypographyTokens::default(),
            glass_background: GlassBackgroundMode::Live,
            glass_config: default_smooth_glass_config(),
            glass_accent_hex: None,
            motion: MotionConfig::default(),
        };
        theme.apply_glass_surface_optics();
        theme
    }

    fn apply_glass_surface_optics(&mut self) {
        let palette = palettes::resolve_preset_palette(self.preset);
        let cfg = self.glass_config.sanitized();
        let is_translucent = self.glass_background != GlassBackgroundMode::Solid;

        self.surface = palette.surface;
        if !self.is_dark {
            self.accent = palettes::resolve_accent_tokens(self.accent_id, false);
            if let Some(hex) = &self.glass_accent_hex {
                apply_accent_hex_override(&mut self.accent, hex, false);
            }
            self.semantic = palettes::resolve_semantic_tokens(&self.semantic_pref, false);
        }
        self.surface.selection = self.accent.selection;
        self.border = palette.border;
        self.text = palette.text;
        self.style.is_translucent = is_translucent;
        self.style.window_background = self.glass_background.window_background_appearance();
        self.style.radius_card = gpui::px(orbit_ui::lerp(4.0, 20.0, cfg.round_corners));
        self.style.radius_control = gpui::px(orbit_ui::lerp(2.0, 14.0, cfg.round_corners));

        if !is_translucent {
            return;
        }

        let t = cfg.tint;
        let with_a = |c: Rgba, a: f32| Rgba { a, ..c };
        let mix_rgb = |a: Rgba, b: Rgba, w: f32| Rgba {
            r: orbit_ui::lerp(a.r, b.r, w).clamp(0.0, 1.0),
            g: orbit_ui::lerp(a.g, b.g, w).clamp(0.0, 1.0),
            b: orbit_ui::lerp(a.b, b.b, w).clamp(0.0, 1.0),
            a: a.a,
        };
        // Boost text legibility over translucent glass, strongest when tint < 50% so bright
        // desktop wallpapers behind the window never wash out labels or subtitles.
        let clarity = 1.0 - (t * 0.6).clamp(0.0, 0.6);

        if self.is_dark {
            self.surface.bg_app = with_a(self.surface.bg_app, 0.0);
            self.surface.bg_sidebar = with_a(self.surface.bg_sidebar, orbit_ui::lerp(0.26, 0.64, t));
            self.surface.bg_panel = with_a(self.surface.bg_panel, orbit_ui::lerp(0.34, 0.74, t));
            self.surface.bg_card = with_a(self.surface.bg_card, orbit_ui::lerp(0.42, 0.80, t));
            self.surface.bg_hover = with_a(self.surface.bg_hover, orbit_ui::lerp(0.48, 0.82, t));
            self.surface.bg_active = with_a(self.surface.bg_active, orbit_ui::lerp(0.54, 0.86, t));
            self.surface.control_bg = with_a(self.surface.control_bg, orbit_ui::lerp(0.48, 0.82, t));
            self.surface.control_hover =
                with_a(self.surface.control_hover, orbit_ui::lerp(0.56, 0.86, t));
            self.surface.input_bg = with_a(self.surface.input_bg, orbit_ui::lerp(0.48, 0.82, t));
            let overlay_a = orbit_ui::lerp(0.91, 0.98, t);
            self.surface.overlay_bg = with_a(self.surface.overlay_bg, overlay_a);
            self.surface.dialog_bg = with_a(self.surface.dialog_bg, overlay_a);
            self.surface.mask_bg = rgba_u8(6, 9, 16, 0.62);

            self.text.primary = mix_rgb(self.text.primary, rgb_hex(0xf8fafc), 0.45 * clarity);
            self.text.secondary = mix_rgb(self.text.secondary, rgb_hex(0xe2e8f0), 0.55 * clarity);
            self.text.muted = mix_rgb(self.text.muted, rgb_hex(0xcbd5e1), 0.58 * clarity);
            self.text.disabled = mix_rgb(self.text.disabled, rgb_hex(0x94a3b8), 0.35 * clarity);
        } else {
            // In Light Glass, keep the tone step between recessed chrome (`bg_sidebar`) and
            // active workspace (`bg_app`) gentle (~20-26 lum, matching Smooth's airy sidebar
            // vs pane balance) so the sidebar never looks heavy or dark gray while active
            // folder tabs still lift cleanly above inactive chrome over any wallpaper.
            self.surface.bg_app = with_a(rgb_hex(0xffffff), orbit_ui::lerp(0.32, 0.56, t));
            self.surface.bg_sidebar = rgba_u8(15, 23, 42, orbit_ui::lerp(0.035, 0.055, t));
            self.surface.bg_panel = with_a(rgb_hex(0xffffff), orbit_ui::lerp(0.32, 0.56, t));
            self.surface.bg_card = with_a(rgb_hex(0xffffff), orbit_ui::lerp(0.68, 0.90, t));
            self.surface.bg_hover = rgba_u8(15, 23, 42, orbit_ui::lerp(0.05, 0.085, t));
            self.surface.bg_active = with_a(rgb_hex(0xffffff), orbit_ui::lerp(0.76, 0.94, t));
            self.surface.control_bg = with_a(rgb_hex(0xffffff), orbit_ui::lerp(0.64, 0.88, t));
            self.surface.control_hover = with_a(rgb_hex(0xffffff), orbit_ui::lerp(0.80, 0.96, t));
            self.surface.input_bg = with_a(rgb_hex(0xffffff), orbit_ui::lerp(0.68, 0.90, t));
            let overlay_a = orbit_ui::lerp(0.93, 0.99, t);
            self.surface.overlay_bg = with_a(self.surface.overlay_bg, overlay_a);
            self.surface.dialog_bg = with_a(self.surface.dialog_bg, overlay_a);
            self.surface.mask_bg = rgba_u8(15, 23, 42, 0.36);

            self.text.primary = mix_rgb(self.text.primary, rgb_hex(0x090d16), 0.72);
            self.text.secondary = mix_rgb(self.text.secondary, rgb_hex(0x1e293b), 0.68);
            self.text.muted = mix_rgb(self.text.muted, rgb_hex(0x334155), 0.62);
            self.text.disabled = mix_rgb(self.text.disabled, rgb_hex(0x64748b), 0.45);

            self.semantic.success.solid = clamp_light_glass_ink(self.semantic.success.solid, 0.42);
            self.semantic.warning.solid = clamp_light_glass_ink(self.semantic.warning.solid, 0.42);
            self.semantic.danger.solid = clamp_light_glass_ink(self.semantic.danger.solid, 0.42);
            self.semantic.info.solid = clamp_light_glass_ink(self.semantic.info.solid, 0.42);

            let readable_accent = clamp_light_glass_ink(self.accent.accent, 0.44);
            self.accent.accent = readable_accent;
            self.accent.soft = with_a(readable_accent, 0.18);
        }

        // `Border::Off` keeps glass cards rimless (`border.card == 0.0`) while preserving
        // whisper-subtle structural hairlines for table rows, headers, inputs, and tab seams.
        let rim_rgb = if self.is_dark { 0xffffff } else { 0x0f172a };
        let (subtle_a, default_a, card_a, strong_a, input_a) = match (cfg.border, self.is_dark) {
            (GlassBorderStyle::Off, true) => (0.045, 0.075, 0.0, 0.12, 0.08),
            (GlassBorderStyle::Off, false) => (0.06, 0.10, 0.0, 0.14, 0.10),
            (GlassBorderStyle::Normal, true) => (0.065, 0.10, 0.09, 0.16, 0.11),
            (GlassBorderStyle::Normal, false) => (0.08, 0.13, 0.10, 0.18, 0.13),
            (GlassBorderStyle::Clearer, true) => (0.11, 0.17, 0.17, 0.25, 0.18),
            (GlassBorderStyle::Clearer, false) => (0.13, 0.21, 0.18, 0.28, 0.21),
        };
        self.border.subtle = rgba_hex(rim_rgb, subtle_a);
        self.border.default = rgba_hex(rim_rgb, default_a);
        self.border.card = rgba_hex(rim_rgb, card_a);
        self.border.strong = rgba_hex(rim_rgb, strong_a);
        self.border.input = rgba_hex(rim_rgb, input_a);
    }

    fn preserve_user_overrides(&self, mut updated: Self) -> Self {
        updated.typography = self.typography.clone();
        updated.glass_background = self.glass_background;
        updated.glass_config = self.glass_config;
        updated.glass_accent_hex = self.glass_accent_hex.clone();
        if let Some(hex) = &self.glass_accent_hex {
            apply_accent_hex_override(&mut updated.accent, hex, updated.is_dark);
        }
        updated.motion = self.motion;
        updated.apply_glass_surface_optics();
        updated
    }

    pub fn with_preset(&self, preset: ThemePreset) -> Self {
        let use_semantic_override = self.semantic_pref != SemanticColorsPreference::default();
        let updated = Self::from_preset_with_semantic(
            preset,
            self.semantic_pref.clone(),
            use_semantic_override,
        );
        self.preserve_user_overrides(updated)
    }

    pub fn from_config(config: &OrbitConfig, window_appearance: WindowAppearance) -> Self {
        let preset = ThemePreset::from_config_values(
            config.theme_preset().as_deref(),
            &config.theme_mode(),
            window_appearance,
        );
        let semantic_pref = SemanticColorsPreference::from_json(&config.semantic_colors());
        let use_semantic_override = semantic_pref != SemanticColorsPreference::default();

        let mut theme =
            Self::from_preset_with_semantic(preset, semantic_pref, use_semantic_override);
        theme.typography = TypographyTokens::with_mono_family(config.mono_font_family().as_deref());
        let glass_prefs = config.glass_preferences_typed();
        let motion_prefs = config.motion_preferences_typed();
        theme = theme.with_glass_preferences(&glass_prefs);
        theme = theme.with_motion_preferences(&motion_prefs);
        theme
    }

    /// Resolves the window-level frosted backdrop veil for translucent glass modes.
    ///
    /// Light mode maintains a higher white frost floor than dark mode so dark ink text
    /// and semantic status indicators stay legible over dark desktop wallpapers.
    pub fn resolve_window_backdrop_tint(&self, ui_theme: &orbit_ui::OrbitTheme) -> Option<Rgba> {
        if self.glass_background == GlassBackgroundMode::Solid {
            return None;
        }
        if !self.is_dark {
            let t = self.glass_config.sanitized().tint;
            let base = rgb_hex(0xf2f5fb);
            let accent_mix = 0.04 * t;
            let alpha = match self.glass_background {
                GlassBackgroundMode::Live => orbit_ui::lerp(0.76, 0.92, t),
                GlassBackgroundMode::Wallpaper => orbit_ui::lerp(0.68, 0.88, t),
                GlassBackgroundMode::Solid => 1.0,
            };
            return Some(Rgba {
                r: orbit_ui::lerp(base.r, ui_theme.accent.accent.r, accent_mix).clamp(0.0, 1.0),
                g: orbit_ui::lerp(base.g, ui_theme.accent.accent.g, accent_mix).clamp(0.0, 1.0),
                b: orbit_ui::lerp(base.b, ui_theme.accent.accent.b, accent_mix).clamp(0.0, 1.0),
                a: alpha,
            });
        }
        let tint = orbit_ui::resolve_glass_window_tint(ui_theme, self.glass_background);
        (tint.a > 0.001).then_some(tint)
    }

    pub fn with_glass_preferences(&self, prefs: &GlassPreferences) -> Self {
        let sanitized = prefs.sanitized();
        let mode = glass_background_from_str(&sanitized.background);
        let config = GlassConfig {
            tint: sanitized.tint,
            shadows: sanitized.shadows,
            round_corners: sanitized.round_corners,
            border: glass_border_from_str(&sanitized.border),
        }
        .sanitized();

        let mut updated = self.clone();
        updated.glass_background = mode;
        updated.glass_config = config;
        updated.glass_accent_hex = sanitized.accent_hex.clone();

        // Rebase accent from the active preset palette first so clearing `accent_hex` restores preset accent.
        let base_palette = palettes::resolve_preset_palette(updated.preset);
        updated.accent = base_palette.accent;
        if let Some(hex) = &sanitized.accent_hex {
            apply_accent_hex_override(&mut updated.accent, hex, updated.is_dark);
        }
        updated.apply_glass_surface_optics();
        updated
    }

    pub fn with_motion_preferences(&self, prefs: &MotionPreferences) -> Self {
        let mut updated = self.clone();
        updated.motion = motion_config_from_preferences(prefs);
        updated
    }

    pub fn with_mono_font_family(&self, mono_family: Option<&str>) -> Self {
        let mut updated = self.clone();
        updated.typography = TypographyTokens::with_mono_family(mono_family);
        updated
    }

    pub fn with_glass_background(&self, mode: GlassBackgroundMode) -> Self {
        let mut updated = self.clone();
        updated.glass_background = mode;
        updated.apply_glass_surface_optics();
        updated
    }

    pub fn with_glass_config(&self, config: GlassConfig) -> Self {
        let mut updated = self.clone();
        updated.glass_config = config.sanitized();
        updated.apply_glass_surface_optics();
        updated
    }

    pub fn get(cx: &App) -> &Self {
        cx.global::<Self>()
    }

    pub fn with_mode(&self, mode: ThemeMode, window_appearance: WindowAppearance) -> Self {
        let updated = Self::resolve(
            mode,
            self.style.ui_style,
            self.accent_id,
            self.semantic_pref.clone(),
            window_appearance,
        );
        self.preserve_user_overrides(updated)
    }

    pub fn with_accent_color(
        &self,
        accent_id: AccentColor,
        window_appearance: WindowAppearance,
    ) -> Self {
        let updated = Self::resolve(
            self.mode,
            self.style.ui_style,
            accent_id,
            self.semantic_pref.clone(),
            window_appearance,
        );
        self.preserve_user_overrides(updated)
    }

    pub fn with_appearance(
        &self,
        mode: ThemeMode,
        ui_style: UiStyle,
        accent_id: AccentColor,
        window_appearance: WindowAppearance,
    ) -> Self {
        let mut updated = Self::resolve(
            mode,
            ui_style,
            accent_id,
            self.semantic_pref.clone(),
            window_appearance,
        );
        updated.typography = self.typography.clone();
        updated
    }

    pub fn with_window_appearance(&self, window_appearance: WindowAppearance) -> Self {
        let updated = Self::resolve(
            self.mode,
            self.style.ui_style,
            self.accent_id,
            self.semantic_pref.clone(),
            window_appearance,
        );
        self.preserve_user_overrides(updated)
    }

    pub fn k8s_color(&self, kind: K8sResourceKind) -> Rgba {
        self.k8s.get(kind)
    }

    pub fn nav_selection(&self) -> NavSelectionTokens {
        NavSelectionTokens {
            active_bg: self.surface.bg_active,
            active_fg: self.text.primary,
            inactive_fg: self.text.muted,
            indicator: self.text.primary,
        }
    }

    pub fn style_card<E: Styled>(&self, el: E) -> E {
        let mut styled = el
            .bg(self.surface.bg_card)
            .border_1()
            .border_color(self.border.card)
            .rounded(self.style.radius_card);
        if !self.style.card_shadows.is_empty() {
            styled = styled.shadow(self.style.card_shadows.clone());
        }
        styled
    }

    pub fn style_overlay<E: Styled>(&self, el: E) -> E {
        let mut styled = el
            .bg(self.surface.overlay_bg)
            .border_1()
            .border_color(self.border.strong)
            .rounded(self.style.radius_card);
        if !self.style.overlay_shadows.is_empty() {
            styled = styled.shadow(self.style.overlay_shadows.clone());
        }
        styled
    }

    pub fn style_control<E: Styled>(&self, el: E) -> E {
        let mut styled = el
            .bg(self.surface.control_bg)
            .border_1()
            .border_color(self.border.default)
            .rounded(self.style.radius_control);
        if !self.style.control_shadows.is_empty() {
            styled = styled.shadow(self.style.control_shadows.clone());
        }
        styled
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::WindowBackgroundAppearance;

    #[test]
    fn test_orbit_theme_from_config_ignores_legacy_style_and_accent_keys() {
        let mut config = OrbitConfig::default();
        config
            .values
            .insert("themeMode".to_string(), serde_json::json!("system"));
        config
            .values
            .insert("uiStyle".to_string(), serde_json::json!("liquidglass"));
        config
            .values
            .insert("accentColor".to_string(), serde_json::json!("emerald"));
        config.values.insert(
            "semanticColors".to_string(),
            serde_json::json!({ "preset": "colorblind" }),
        );

        let dark_theme = OrbitTheme::from_config(&config, WindowAppearance::Dark);
        assert!(dark_theme.is_dark);
        assert_eq!(dark_theme.preset, ThemePreset::Midnight);
        assert_eq!(dark_theme.mode, ThemeMode::Dark);
        assert_eq!(dark_theme.style.ui_style, UiStyle::Flat);
        assert_eq!(dark_theme.glass_background, GlassBackgroundMode::Live);
        assert_eq!(dark_theme.glass_config, default_smooth_glass_config());
        assert_eq!(
            dark_theme.style.window_background,
            WindowBackgroundAppearance::Blurred
        );
        assert_eq!(dark_theme.surface.bg_app.a, 0.0);
        assert!(dark_theme.surface.overlay_bg.a >= 0.91 && dark_theme.surface.overlay_bg.a < 0.99);
        assert_eq!(dark_theme.accent_id, AccentColor::Blue);
        assert_eq!(dark_theme.semantic.success.solid, rgb_hex(0x14b8a6));

        let light_theme = OrbitTheme::from_config(&config, WindowAppearance::Light);
        assert!(!light_theme.is_dark);
        assert_eq!(light_theme.preset, ThemePreset::Light);
        assert_eq!(light_theme.style.ui_style, UiStyle::Flat);
        assert_eq!(light_theme.glass_background, GlassBackgroundMode::Live);
        assert_eq!(
            light_theme.style.window_background,
            WindowBackgroundAppearance::Blurred
        );
        assert!(light_theme.surface.overlay_bg.a >= 0.93 && light_theme.surface.overlay_bg.a < 0.99);
        assert_eq!(light_theme.accent_id, AccentColor::Blue);
        assert_eq!(light_theme.semantic.success.solid, rgb_hex(0x0f766e));

        // Translucent low-tint glass boosts muted/secondary text legibility vs solid mode.
        let low_tint_dark = dark_theme.with_glass_config(GlassConfig {
            tint: 0.15,
            ..default_smooth_glass_config()
        });
        let solid_dark = dark_theme.with_glass_background(GlassBackgroundMode::Solid);
        assert!(low_tint_dark.text.muted.r > solid_dark.text.muted.r);
        assert!(low_tint_dark.text.secondary.r > solid_dark.text.secondary.r);
    }

    #[test]
    fn test_all_eight_presets_have_distinct_palettes_and_readable_contrast() {
        let mut seen = Vec::new();
        for preset in ThemePreset::ALL {
            let theme = OrbitTheme::from_preset(preset);
            assert_eq!(theme.preset, preset);
            assert_eq!(theme.is_dark, preset.is_dark());
            assert_ne!(
                theme.text.primary, theme.surface.bg_app,
                "preset {} must have readable text contrast",
                preset.id()
            );
            let luminance_diff = ((theme.text.primary.r - theme.surface.bg_app.r).abs()
                + (theme.text.primary.g - theme.surface.bg_app.g).abs()
                + (theme.text.primary.b - theme.surface.bg_app.b).abs())
                / 3.0;
            assert!(
                luminance_diff > 0.35,
                "preset {} text/bg contrast too low: {luminance_diff}",
                preset.id()
            );

            let key = (
                (theme.surface.bg_app.r * 255.0).round() as u8,
                (theme.surface.bg_app.g * 255.0).round() as u8,
                (theme.surface.bg_app.b * 255.0).round() as u8,
                (theme.accent.accent.r * 255.0).round() as u8,
                (theme.accent.accent.g * 255.0).round() as u8,
                (theme.accent.accent.b * 255.0).round() as u8,
            );
            assert!(
                !seen.contains(&key),
                "preset {} duplicates another preset's bg_app + accent",
                preset.id()
            );
            seen.push(key);
        }
    }

    #[test]
    fn test_orbit_theme_with_accent_and_reset_appearance() {
        let custom_pref = SemanticColorsPreference {
            preset: SemanticPreset::Colorblind,
            ..Default::default()
        };

        let base = OrbitTheme::resolve(
            ThemeMode::Light,
            UiStyle::Glass,
            AccentColor::Blue,
            custom_pref.clone(),
            WindowAppearance::Dark,
        );

        let rose = base.with_accent_color(AccentColor::Rose, WindowAppearance::Dark);
        assert_eq!(rose.mode, ThemeMode::Light);
        assert_eq!(rose.style.ui_style, UiStyle::Glass);
        assert_eq!(rose.accent_id, AccentColor::Rose);
        assert_eq!(rose.semantic_pref, custom_pref);
        assert_ne!(rose.accent.accent, base.accent.accent);

        let reset = rose.with_appearance(
            ThemeMode::Dark,
            UiStyle::Flat,
            AccentColor::Blue,
            WindowAppearance::Dark,
        );
        assert_eq!(reset.mode, ThemeMode::Dark);
        assert!(reset.is_dark);
        assert_eq!(reset.style.ui_style, UiStyle::Flat);
        assert_eq!(reset.accent_id, AccentColor::Blue);
        assert_eq!(reset.semantic_pref, custom_pref);
    }

    #[test]
    fn test_nav_selection_tokens_are_neutral_and_independent_of_accent_color() {
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            for accent in AccentColor::ALL {
                let theme = OrbitTheme::resolve(
                    mode,
                    UiStyle::Flat,
                    accent,
                    SemanticColorsPreference::default(),
                    WindowAppearance::Dark,
                );
                let nav = theme.nav_selection();
                assert_eq!(nav.active_bg, theme.surface.bg_active);
                assert_eq!(nav.active_fg, theme.text.primary);
                assert_eq!(nav.inactive_fg, theme.text.muted);
                assert_eq!(nav.indicator, theme.text.primary);
                assert_ne!(nav.active_bg, theme.accent.soft);
            }
        }
    }

    #[test]
    fn test_orbit_theme_from_config_applies_mono_font_and_preserves_across_preset_switch() {
        let mut config = OrbitConfig::default();
        config.update_mono_font_family("Fira Code");

        let theme = OrbitTheme::from_config(&config, WindowAppearance::Dark);
        assert_eq!(theme.typography.mono_family.as_ref(), "Fira Code");

        let dracula = theme.with_preset(ThemePreset::Dracula);
        assert_eq!(dracula.preset, ThemePreset::Dracula);
        assert_eq!(dracula.typography.mono_family.as_ref(), "Fira Code");

        let light_window = dracula.with_window_appearance(WindowAppearance::Light);
        assert_eq!(light_window.typography.mono_family.as_ref(), "Fira Code");

        let reset_mono = light_window.with_mono_font_family(None);
        assert_eq!(
            reset_mono.typography.mono_family.as_ref(),
            DEFAULT_MONO_FONT_FAMILY
        );
    }

    #[test]
    fn test_orbit_theme_glass_background_and_config_preserved_across_theme_updates() {
        let custom_glass = GlassConfig {
            tint: 0.45,
            shadows: 0.60,
            round_corners: 0.75,
            border: orbit_ui::GlassBorderStyle::Clearer,
        };

        let base = OrbitTheme::from_preset(ThemePreset::Midnight)
            .with_glass_background(GlassBackgroundMode::Wallpaper)
            .with_glass_config(custom_glass);
        assert_eq!(base.glass_background, GlassBackgroundMode::Wallpaper);
        assert_eq!(
            base.style.window_background,
            WindowBackgroundAppearance::MicaAltBackdrop
        );
        assert!(base.style.is_translucent);
        assert_eq!(base.glass_config, custom_glass);

        let nord = base.with_preset(ThemePreset::Nord);
        assert_eq!(nord.preset, ThemePreset::Nord);
        assert_eq!(nord.glass_background, GlassBackgroundMode::Wallpaper);
        assert_eq!(nord.glass_config, custom_glass);

        let live = nord.with_glass_background(GlassBackgroundMode::Live);
        assert_eq!(live.glass_background, GlassBackgroundMode::Live);
        assert_eq!(
            live.style.window_background,
            WindowBackgroundAppearance::Blurred
        );
        let light = live.with_mode(ThemeMode::Light, WindowAppearance::Light);
        assert_eq!(light.glass_background, GlassBackgroundMode::Live);
        assert_eq!(light.glass_config, custom_glass);

        let reset_flat = light.with_appearance(
            ThemeMode::Dark,
            UiStyle::Flat,
            AccentColor::Blue,
            WindowAppearance::Dark,
        );
        assert_eq!(reset_flat.glass_background, GlassBackgroundMode::Solid);
        assert_eq!(reset_flat.glass_config, GlassConfig::flat());
        assert_eq!(
            reset_flat.style.window_background,
            WindowBackgroundAppearance::Opaque
        );
    }

    #[test]
    fn test_light_glass_backdrop_and_recessed_chrome_preserve_contrast_and_tab_hierarchy() {
        let light = OrbitTheme::from_preset(ThemePreset::Light);
        let ui_light = ui_bridge::project_orbit_theme(&light);
        let backdrop = light
            .resolve_window_backdrop_tint(&ui_light)
            .expect("light live glass must paint a frosted white backdrop veil");
        // At default 50% tint, Light Live frost stays airy and bright like Smooth so
        // sidebar and content sit within a gentle ~20-26 lum step rather than clashing.
        assert!(backdrop.a >= 0.80 && backdrop.a <= 0.88);
        assert!(backdrop.r > 0.90 && backdrop.g > 0.90 && backdrop.b > 0.90);

        // Even at 0% tint, Light Live keeps a bright frosted window veil with a subtle
        // `bg_sidebar` cool tint and a gentle `bg_app` white lift for active folder tabs.
        let zero_tint = light.with_glass_config(GlassConfig {
            tint: 0.0,
            ..default_smooth_glass_config()
        });
        let zero_backdrop = zero_tint
            .resolve_window_backdrop_tint(&ui_bridge::project_orbit_theme(&zero_tint))
            .expect("zero-tint light live glass must still frost over dark desktop windows");
        assert!(zero_backdrop.a >= 0.74 && zero_backdrop.a <= 0.80);
        assert!(zero_tint.surface.bg_app.a >= 0.30 && zero_tint.surface.bg_app.a <= 0.40);
        assert!(zero_tint.surface.bg_app.r > 0.95);
        assert!(zero_tint.surface.bg_sidebar.a >= 0.03 && zero_tint.surface.bg_sidebar.a <= 0.06);
        assert!(zero_tint.surface.bg_sidebar.r < 0.20);
        assert!(zero_tint.text.muted.r < 0.35);

        // Rimless `Border::Off` disables card rims while retaining subtle structural hairlines.
        assert_eq!(light.border.card.a, 0.0);
        assert!(light.border.subtle.a > 0.0 && light.border.default.a > light.border.subtle.a);

        // Bright pastel accents (e.g. coral `#f66a70`) are clamped to readable ink luma on
        // Light Glass so selected filter chips remain legible.
        let coral_prefs = GlassPreferences {
            background: "live".to_string(),
            tint: 0.0,
            shadows: 0.5,
            round_corners: 0.5,
            border: "off".to_string(),
            accent_hex: Some("#f66a70".to_string()),
        };
        let coral_light = light.with_glass_preferences(&coral_prefs);
        let accent_luma = 0.299 * coral_light.accent.accent.r
            + 0.587 * coral_light.accent.accent.g
            + 0.114 * coral_light.accent.accent.b;
        assert!(accent_luma <= 0.45, "coral accent luma too bright: {accent_luma}");

        let solid = light.with_glass_background(GlassBackgroundMode::Solid);
        let ui_solid = ui_bridge::project_orbit_theme(&solid);
        assert!(solid.resolve_window_backdrop_tint(&ui_solid).is_none());
    }
}
