use gpui::{FontFeatures, FontWeight, px};

use super::{TypographyScaleStep, TypographyTokens, tabular_features};

#[test]
fn test_typography_scale_and_fallback_stacks() {
    let t = TypographyTokens::default();
    assert_eq!(
        t.size_3xs,
        TypographyScaleStep {
            font_size: px(10.0),
            line_height: px(12.0),
        }
    );
    assert_eq!(
        t.size_2xs,
        TypographyScaleStep {
            font_size: px(11.0),
            line_height: px(14.0),
        }
    );
    assert_eq!(
        t.size_xs,
        TypographyScaleStep {
            font_size: px(12.0),
            line_height: px(16.0),
        }
    );
    assert_eq!(
        t.size_sm,
        TypographyScaleStep {
            font_size: px(13.0),
            line_height: px(18.0),
        }
    );
    assert_eq!(
        t.size_base,
        TypographyScaleStep {
            font_size: px(14.0),
            line_height: px(20.0),
        }
    );
    assert_eq!(
        t.size_lg,
        TypographyScaleStep {
            font_size: px(16.0),
            line_height: px(24.0),
        }
    );
    assert_eq!(
        t.size_xl,
        TypographyScaleStep {
            font_size: px(18.0),
            line_height: px(24.0),
        }
    );

    assert_eq!(t.control_height_sm, px(32.0));
    assert_eq!(t.control_height_md, px(36.0));
    assert_eq!(t.control_padding_x_sm, px(10.0));
    assert_eq!(t.control_padding_x_md, px(12.0));

    let ui = t.ui_font(FontWeight::MEDIUM);
    assert_eq!(ui.family.as_ref(), "Inter");
    let ui_fallbacks = ui
        .fallbacks
        .as_ref()
        .map(|f| f.fallback_list())
        .unwrap_or_default();
    assert!(ui_fallbacks.iter().any(|f| f == "Manrope"));
    assert!(ui_fallbacks.iter().any(|f| f == ".SystemUIFont"));

    let mono = t.mono_font(FontWeight::NORMAL);
    assert_eq!(mono.family.as_ref(), "Geist Mono");
    let mono_fallbacks = mono
        .fallbacks
        .as_ref()
        .map(|f| f.fallback_list())
        .unwrap_or_default();
    assert!(mono_fallbacks.iter().any(|f| f == "JetBrains Mono"));
    assert!(mono_fallbacks.iter().any(|f| f == "Consolas"));
}

#[test]
fn test_tabular_numerals_enabled_on_tabular_ui_and_mono_fonts() {
    let t = TypographyTokens::default();
    let expected = vec![("tnum".to_string(), 1)];

    assert_eq!(tabular_features().tag_value_list(), expected.as_slice());

    let ui = t.ui_font(FontWeight::NORMAL);
    assert_eq!(ui.features, FontFeatures::default());

    let tabular_ui = t.tabular_ui_font(FontWeight::SEMIBOLD);
    assert_eq!(tabular_ui.features.tag_value_list(), expected.as_slice());

    let mono = t.mono_font(FontWeight::NORMAL);
    assert_eq!(mono.features.tag_value_list(), expected.as_slice());
}
