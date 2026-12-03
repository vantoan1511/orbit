use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::{TestAppContext, WindowOptions};

use super::*;
use crate::components::tooltip::Tooltip;
use crate::theme::{OrbitTheme, rgba_u8};

#[test]
fn test_resolve_button_style_all_variants_dark_and_light() {
    for theme in [OrbitTheme::dark(), OrbitTheme::light()] {
        let primary = resolve_button_style(ButtonVariant::Primary, false, false, &theme);
        assert_eq!(primary.bg, theme.accent.accent);
        assert_eq!(primary.hover_bg, theme.accent.hover);
        assert_eq!(primary.active_bg, theme.accent.active);
        assert_eq!(primary.fg, theme.text.on_accent);
        assert_eq!(primary.border, theme.accent.accent);

        let secondary = resolve_button_style(ButtonVariant::Secondary, false, false, &theme);
        assert_eq!(secondary.bg, theme.surface.bg_elevated);
        assert_eq!(secondary.hover_bg, theme.surface.bg_hover);
        assert_eq!(secondary.active_bg, theme.surface.bg_active);
        assert_eq!(secondary.fg, theme.text.primary);
        assert_eq!(secondary.border, theme.border.default);

        let ghost = resolve_button_style(ButtonVariant::Ghost, false, false, &theme);
        assert_eq!(ghost.bg, rgba_u8(0, 0, 0, 0.0));
        assert_eq!(ghost.hover_bg, theme.surface.bg_hover);
        assert_eq!(ghost.active_bg, theme.surface.bg_active);
        assert_eq!(ghost.fg, theme.text.secondary);

        let danger = resolve_button_style(ButtonVariant::Danger, false, false, &theme);
        assert_eq!(danger.bg, theme.semantic.danger.solid);
        assert_eq!(danger.fg, theme.text.on_accent);
        assert_eq!(danger.border, theme.semantic.danger.solid);
        assert_ne!(danger.hover_bg, danger.bg);
    }
}

#[test]
fn test_resolve_button_style_disabled_and_loading_suppress_accent_hover() {
    for theme in [OrbitTheme::dark(), OrbitTheme::light()] {
        for variant in [
            ButtonVariant::Primary,
            ButtonVariant::Secondary,
            ButtonVariant::Ghost,
            ButtonVariant::Danger,
        ] {
            for (disabled, loading) in [(true, false), (false, true), (true, true)] {
                let style = resolve_button_style(variant, disabled, loading, &theme);
                assert_eq!(style.fg, theme.text.disabled);
                assert_eq!(style.hover_bg, style.bg);
                assert_eq!(style.active_bg, style.bg);
                assert_ne!(style.bg, theme.accent.accent);
            }
        }
    }
}

#[gpui::test]
fn test_button_click_invoked_when_enabled_and_blocked_when_disabled_or_loading(
    cx: &mut TestAppContext,
) {
    use gpui::test::TestWindowExt as _;

    struct ButtonHarness {
        enabled_clicks: Arc<AtomicUsize>,
        disabled_clicks: Arc<AtomicUsize>,
        loading_clicks: Arc<AtomicUsize>,
    }

    impl gpui::Render for ButtonHarness {
        fn render(
            &mut self,
            _window: &mut gpui::Window,
            _cx: &mut gpui::Context<Self>,
        ) -> impl gpui::IntoElement {
            let enabled_counter = Arc::clone(&self.enabled_clicks);
            let disabled_counter = Arc::clone(&self.disabled_clicks);
            let loading_counter = Arc::clone(&self.loading_clicks);

            let enabled_btn = Button::new("btn-enabled", "Apply")
                .variant(ButtonVariant::Primary)
                .size(ButtonSize::Md)
                .shortcut_hint("⌘S")
                .tooltip(Tooltip::new("Apply manifest").shortcut("⌘S"))
                .on_click(move |_, _, _| {
                    enabled_counter.fetch_add(1, Ordering::SeqCst);
                });
            assert!(enabled_btn.is_interactive());

            let disabled_btn = Button::new("btn-disabled", "Delete")
                .variant(ButtonVariant::Danger)
                .size(ButtonSize::Sm)
                .disabled(true)
                .on_click(move |_, _, _| {
                    disabled_counter.fetch_add(1, Ordering::SeqCst);
                });
            assert!(!disabled_btn.is_interactive());

            let loading_btn = Button::new("btn-loading", "Syncing")
                .variant(ButtonVariant::Secondary)
                .loading(true)
                .on_click(move |_, _, _| {
                    loading_counter.fetch_add(1, Ordering::SeqCst);
                });
            assert!(!loading_btn.is_interactive());

            let ghost_btn = Button::new("btn-ghost", "Cancel").variant(ButtonVariant::Ghost);

            gpui::div()
                .size_full()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(enabled_btn)
                .child(disabled_btn)
                .child(loading_btn)
                .child(ghost_btn)
        }
    }

    let enabled_clicks = Arc::new(AtomicUsize::new(0));
    let disabled_clicks = Arc::new(AtomicUsize::new(0));
    let loading_clicks = Arc::new(AtomicUsize::new(0));

    let opened = cx.update(|cx| {
        gpui::init(cx);
        crate::init(cx);
        let enabled_clicks = Arc::clone(&enabled_clicks);
        let disabled_clicks = Arc::clone(&disabled_clicks);
        let loading_clicks = Arc::clone(&loading_clicks);
        gpui::open_window(WindowOptions::default(), cx, |_window, cx| {
            cx.new(|_| ButtonHarness {
                enabled_clicks,
                disabled_clicks,
                loading_clicks,
            })
        })
    });
    let Ok((window, _view)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            window.render_frame(cx);
            window.click("btn-enabled", cx);
            window.click("btn-disabled", cx);
            window.click("btn-loading", cx);

            assert_eq!(enabled_clicks.load(Ordering::SeqCst), 1);
            assert_eq!(disabled_clicks.load(Ordering::SeqCst), 0);
            assert_eq!(loading_clicks.load(Ordering::SeqCst), 0);
        });
    });
}
