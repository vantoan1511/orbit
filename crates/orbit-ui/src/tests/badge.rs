use gpui::{TestAppContext, WindowOptions, px};

use super::*;
use crate::theme::OrbitTheme;

#[test]
fn test_resolve_status_shade_maps_all_semantic_tones_dark_and_light() {
    for theme in [OrbitTheme::dark(), OrbitTheme::light()] {
        assert_eq!(
            resolve_status_shade(StatusTone::Neutral, &theme),
            theme.semantic.neutral
        );
        assert_eq!(
            resolve_status_shade(StatusTone::Success, &theme),
            theme.semantic.success
        );
        assert_eq!(
            resolve_status_shade(StatusTone::Warning, &theme),
            theme.semantic.warning
        );
        assert_eq!(
            resolve_status_shade(StatusTone::Danger, &theme),
            theme.semantic.danger
        );
        assert_eq!(
            resolve_status_shade(StatusTone::Info, &theme),
            theme.semantic.info
        );
    }
}

#[test]
fn test_resolve_badge_style_variants_soft_outline_inline() {
    for theme in [OrbitTheme::dark(), OrbitTheme::light()] {
        for tone in [
            StatusTone::Neutral,
            StatusTone::Success,
            StatusTone::Warning,
            StatusTone::Danger,
            StatusTone::Info,
        ] {
            let shade = resolve_status_shade(tone, &theme);

            let soft = resolve_badge_style(tone, BadgeVariant::Soft, &theme);
            assert_eq!(soft.dot_color, shade.solid);
            assert_eq!(soft.bg_color, Some(shade.soft));
            assert_eq!(soft.border_color, Some(shade.border));

            let outline = resolve_badge_style(tone, BadgeVariant::Outline, &theme);
            assert_eq!(outline.dot_color, shade.solid);
            assert_eq!(outline.bg_color, None);
            assert_eq!(outline.border_color, Some(shade.border));

            let inline = resolve_badge_style(tone, BadgeVariant::Inline, &theme);
            assert_eq!(inline.dot_color, shade.solid);
            assert_eq!(inline.bg_color, None);
            assert_eq!(inline.border_color, None);
        }
    }
}

#[gpui::test]
fn test_badge_and_status_dot_builders_and_render_smoke(cx: &mut TestAppContext) {
    use gpui::test::TestWindowExt as _;

    struct BadgeHarness;

    impl gpui::Render for BadgeHarness {
        fn render(
            &mut self,
            _window: &mut gpui::Window,
            _cx: &mut gpui::Context<Self>,
        ) -> impl gpui::IntoElement {
            gpui::div()
                .flex()
                .items_center()
                .gap_2()
                .child(StatusDot::new(StatusTone::Success))
                .child(
                    StatusDot::new(StatusTone::Warning)
                        .size(px(8.0))
                        .pulse_ring(true),
                )
                .child(
                    Badge::new("Running")
                        .tone(StatusTone::Success)
                        .variant(BadgeVariant::Soft)
                        .with_dot(true),
                )
                .child(
                    Badge::new("42")
                        .tone(StatusTone::Info)
                        .variant(BadgeVariant::Outline)
                        .tabular(true),
                )
                .child(
                    Badge::new("CrashLoopBackOff")
                        .tone(StatusTone::Danger)
                        .variant(BadgeVariant::Inline)
                        .with_dot(true),
                )
        }
    }

    let opened = cx.update(|cx| {
        gpui::init(cx);
        crate::init(cx);
        gpui::open_window(WindowOptions::default(), cx, |_window, cx| {
            cx.new(|_| BadgeHarness)
        })
    });
    let Ok((window, _view)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            window.render_frame(cx);
        });
    });
}
