use gpui::{TestAppContext, WindowOptions, px};

use super::*;

#[test]
fn test_tooltip_builder_defaults_shortcut_monospace_and_truncated() {
    let default_tip = Tooltip::new("Scale Deployment");
    assert_eq!(default_tip.text.as_ref(), "Scale Deployment");
    assert_eq!(default_tip.shortcut, None);
    assert!(!default_tip.monospace);
    assert_eq!(default_tip.max_width, px(360.0));

    let configured = Tooltip::new("Command Palette")
        .shortcut("⌘K")
        .monospace(true)
        .max_width(px(480.0));
    assert_eq!(configured.text.as_ref(), "Command Palette");
    assert_eq!(configured.shortcut.as_deref(), Some("⌘K"));
    assert!(configured.monospace);
    assert_eq!(configured.max_width, px(480.0));

    let full_ref =
        "registry.k8s.io/ingress-nginx/controller:v1.15.1@sha256:d94ceea78b0123456789abcdef";
    let truncated = Tooltip::truncated(full_ref);
    assert_eq!(truncated.text.as_ref(), full_ref);
    assert_eq!(truncated.max_width, px(480.0));
}

#[gpui::test]
fn test_tooltip_renders_with_shortcut_and_long_text(cx: &mut TestAppContext) {
    use gpui::test::TestWindowExt as _;

    struct TooltipHarness {
        tip: gpui::Entity<Tooltip>,
        plain: gpui::Entity<Tooltip>,
    }

    impl gpui::Render for TooltipHarness {
        fn render(
            &mut self,
            _window: &mut gpui::Window,
            _cx: &mut gpui::Context<Self>,
        ) -> impl gpui::IntoElement {
            gpui::div()
                .flex()
                .flex_col()
                .gap_2()
                .child(self.tip.clone())
                .child(self.plain.clone())
        }
    }

    let opened = cx.update(|cx| {
        gpui::init(cx);
        crate::init(cx);
        gpui::open_window(WindowOptions::default(), cx, |_window, cx| {
            let tip = cx.new(|_| {
                Tooltip::truncated("very-long-truncated-resource-name-0123456789")
                    .shortcut("Ctrl+C")
            });
            let plain = cx.new(|_| Tooltip::new("Toggle theme"));
            cx.new(|_| TooltipHarness { tip, plain })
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
