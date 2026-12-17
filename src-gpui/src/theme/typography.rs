use std::sync::Arc;

use gpui::{Font, FontFallbacks, FontFeatures, FontStyle, FontWeight, Pixels, SharedString, Styled, px};

use super::fonts::{DEFAULT_MONO_FONT_FAMILY, DEFAULT_UI_FONT_FAMILY};

const DEFAULT_MONO_FALLBACKS: &[&str] = &[
    "JetBrains Mono",
    "Cascadia Code",
    "Fira Code",
    "Consolas",
];

/// Returns OpenType font features enabling tabular numerals (`tnum = 1`).
pub fn tabular_features() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".to_string(), 1)]))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TypographyScaleStep {
    pub font_size: Pixels,
    pub line_height: Pixels,
}

#[derive(Debug, Clone)]
pub struct TypographyTokens {
    pub ui_family: SharedString,
    pub ui_fallbacks: FontFallbacks,
    pub mono_family: SharedString,
    pub mono_fallbacks: FontFallbacks,
    pub size_3xs: TypographyScaleStep,
    pub size_2xs: TypographyScaleStep,
    pub size_xs: TypographyScaleStep,
    pub size_sm: TypographyScaleStep,
    pub size_base: TypographyScaleStep,
    pub size_lg: TypographyScaleStep,
    pub size_xl: TypographyScaleStep,
    pub control_height_sm: Pixels,
    pub control_height_md: Pixels,
    pub control_padding_x_sm: Pixels,
    pub control_padding_x_md: Pixels,
}

impl Default for TypographyTokens {
    fn default() -> Self {
        Self {
            ui_family: SharedString::from(DEFAULT_UI_FONT_FAMILY),
            ui_fallbacks: FontFallbacks::from_fonts(vec![
                "Manrope".to_string(),
                ".SystemUIFont".to_string(),
            ]),
            mono_family: SharedString::from(DEFAULT_MONO_FONT_FAMILY),
            mono_fallbacks: FontFallbacks::from_fonts(
                DEFAULT_MONO_FALLBACKS
                    .iter()
                    .map(|f| (*f).to_string())
                    .collect(),
            ),
            size_3xs: TypographyScaleStep {
                font_size: px(10.0),
                line_height: px(12.0),
            },
            size_2xs: TypographyScaleStep {
                font_size: px(11.0),
                line_height: px(14.0),
            },
            size_xs: TypographyScaleStep {
                font_size: px(12.0),
                line_height: px(16.0),
            },
            size_sm: TypographyScaleStep {
                font_size: px(13.0),
                line_height: px(18.0),
            },
            size_base: TypographyScaleStep {
                font_size: px(14.0),
                line_height: px(20.0),
            },
            size_lg: TypographyScaleStep {
                font_size: px(16.0),
                line_height: px(24.0),
            },
            size_xl: TypographyScaleStep {
                font_size: px(18.0),
                line_height: px(24.0),
            },
            control_height_sm: px(32.0),
            control_height_md: px(36.0),
            control_padding_x_sm: px(10.0),
            control_padding_x_md: px(12.0),
        }
    }
}

impl TypographyTokens {
    /// Builds typography tokens with an optional custom monospace font family.
    /// When overridden, the bundled `Geist Mono` is placed first in `mono_fallbacks`
    /// so an uninstalled or misspelled family never degrades to OS defaults.
    pub fn with_mono_family(mono_family: Option<&str>) -> Self {
        let Some(custom) = mono_family.map(str::trim).filter(|s| !s.is_empty()) else {
            return Self::default();
        };
        if custom.eq_ignore_ascii_case(DEFAULT_MONO_FONT_FAMILY) {
            return Self::default();
        }

        let mut fallbacks = Vec::with_capacity(1 + DEFAULT_MONO_FALLBACKS.len());
        fallbacks.push(DEFAULT_MONO_FONT_FAMILY.to_string());
        for &fallback in DEFAULT_MONO_FALLBACKS {
            if !fallback.eq_ignore_ascii_case(custom) {
                fallbacks.push(fallback.to_string());
            }
        }

        Self {
            mono_family: SharedString::from(custom.to_string()),
            mono_fallbacks: FontFallbacks::from_fonts(fallbacks),
            ..Self::default()
        }
    }

    /// Standard UI font for prose, labels, and names (proportional numerals).
    pub fn ui_font(&self, weight: FontWeight) -> Font {
        Font {
            family: self.ui_family.clone(),
            features: FontFeatures::default(),
            fallbacks: Some(self.ui_fallbacks.clone()),
            weight,
            style: FontStyle::Normal,
        }
    }

    /// UI font with OpenType `tnum` enabled for KPI counters and numeric UI summaries.
    pub fn tabular_ui_font(&self, weight: FontWeight) -> Font {
        Font {
            family: self.ui_family.clone(),
            features: tabular_features(),
            fallbacks: Some(self.ui_fallbacks.clone()),
            weight,
            style: FontStyle::Normal,
        }
    }

    /// Monospace font with OpenType `tnum` always enabled for numeric/technical columns and code.
    pub fn mono_font(&self, weight: FontWeight) -> Font {
        Font {
            family: self.mono_family.clone(),
            features: tabular_features(),
            fallbacks: Some(self.mono_fallbacks.clone()),
            weight,
            style: FontStyle::Normal,
        }
    }
}

pub fn apply_text_step<E: Styled>(el: E, step: TypographyScaleStep) -> E {
    el.text_size(step.font_size).line_height(step.line_height)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_typography_scale_and_font_fallback_stacks() {
        let t = TypographyTokens::default();
        assert_eq!(t.size_3xs, TypographyScaleStep { font_size: px(10.0), line_height: px(12.0) });
        assert_eq!(t.size_2xs, TypographyScaleStep { font_size: px(11.0), line_height: px(14.0) });
        assert_eq!(t.size_xs, TypographyScaleStep { font_size: px(12.0), line_height: px(16.0) });
        assert_eq!(t.size_sm, TypographyScaleStep { font_size: px(13.0), line_height: px(18.0) });
        assert_eq!(t.size_base, TypographyScaleStep { font_size: px(14.0), line_height: px(20.0) });
        assert_eq!(t.size_lg, TypographyScaleStep { font_size: px(16.0), line_height: px(24.0) });
        assert_eq!(t.size_xl, TypographyScaleStep { font_size: px(18.0), line_height: px(24.0) });

        assert_eq!(t.control_height_sm, px(32.0));
        assert_eq!(t.control_height_md, px(36.0));
        assert_eq!(t.control_padding_x_sm, px(10.0));
        assert_eq!(t.control_padding_x_md, px(12.0));

        assert_eq!(t.ui_family.as_ref(), "Inter");
        assert_eq!(t.mono_family.as_ref(), "Geist Mono");

        let ui = t.ui_font(FontWeight::MEDIUM);
        assert_eq!(ui.family.as_ref(), "Inter");
        assert_eq!(ui.weight, FontWeight::MEDIUM);
        let ui_fallbacks = ui.fallbacks.as_ref().map(|f| f.fallback_list()).unwrap_or_default();
        assert!(ui_fallbacks.iter().any(|f| f == "Manrope"));
        assert!(ui_fallbacks.iter().any(|f| f == ".SystemUIFont"));

        let mono = t.mono_font(FontWeight::NORMAL);
        assert_eq!(mono.family.as_ref(), "Geist Mono");
        let mono_fallbacks = mono.fallbacks.as_ref().map(|f| f.fallback_list()).unwrap_or_default();
        assert!(mono_fallbacks.iter().any(|f| f == "JetBrains Mono"));
        assert!(mono_fallbacks.iter().any(|f| f == "Consolas"));
    }

    #[test]
    fn test_tabular_features_enabled_on_mono_and_tabular_ui_fonts() {
        let t = TypographyTokens::default();

        let features = tabular_features();
        assert!(
            features
                .tag_value_list()
                .iter()
                .any(|(tag, val)| tag == "tnum" && *val == 1)
        );

        let mono = t.mono_font(FontWeight::NORMAL);
        assert_eq!(mono.family.as_ref(), "Geist Mono");
        let mono_fallbacks = mono.fallbacks.as_ref().map(|f| f.fallback_list()).unwrap_or_default();
        assert!(mono_fallbacks.iter().any(|f| f == "JetBrains Mono"));
        assert!(
            mono.features
                .tag_value_list()
                .iter()
                .any(|(tag, val)| tag == "tnum" && *val == 1)
        );

        let tab_ui = t.tabular_ui_font(FontWeight::SEMIBOLD);
        assert_eq!(tab_ui.family.as_ref(), "Inter");
        assert_eq!(tab_ui.weight, FontWeight::SEMIBOLD);
        let tab_ui_fallbacks = tab_ui.fallbacks.as_ref().map(|f| f.fallback_list()).unwrap_or_default();
        assert!(tab_ui_fallbacks.iter().any(|f| f == "Manrope"));
        assert!(
            tab_ui
                .features
                .tag_value_list()
                .iter()
                .any(|(tag, val)| tag == "tnum" && *val == 1)
        );

        let ui = t.ui_font(FontWeight::MEDIUM);
        assert!(ui.features.tag_value_list().is_empty());
    }

    #[test]
    fn test_typography_with_mono_family_override_and_fallback() {
        let custom = TypographyTokens::with_mono_family(Some("  JetBrains Mono  "));
        assert_eq!(custom.mono_family.as_ref(), "JetBrains Mono");
        let font = custom.mono_font(FontWeight::NORMAL);
        assert_eq!(font.family.as_ref(), "JetBrains Mono");
        let fallbacks = font
            .fallbacks
            .as_ref()
            .map(|f| f.fallback_list())
            .unwrap_or_default();
        assert_eq!(fallbacks.first().map(String::as_str), Some(DEFAULT_MONO_FONT_FAMILY));
        assert!(!fallbacks.iter().any(|f| f == "JetBrains Mono"));
        assert!(
            font.features
                .tag_value_list()
                .iter()
                .any(|(tag, val)| tag == "tnum" && *val == 1)
        );

        let default_empty = TypographyTokens::with_mono_family(Some("   "));
        assert_eq!(default_empty.mono_family.as_ref(), DEFAULT_MONO_FONT_FAMILY);

        let default_same = TypographyTokens::with_mono_family(Some(DEFAULT_MONO_FONT_FAMILY));
        assert_eq!(default_same.mono_family.as_ref(), DEFAULT_MONO_FONT_FAMILY);
    }
}
