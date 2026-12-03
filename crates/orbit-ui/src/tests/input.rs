use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::{Entity, TestAppContext, WindowOptions};

use super::*;
use crate::theme::OrbitTheme;

#[test]
fn test_resolve_input_style_unfocused_focused_and_disabled() {
    for theme in [OrbitTheme::dark(), OrbitTheme::light()] {
        let unfocused = resolve_input_style(false, false, &theme);
        assert_eq!(unfocused.bg, theme.surface.bg_input);
        assert_eq!(unfocused.border_color, theme.border.input);
        assert_eq!(unfocused.border_width, theme.border_width.hairline);
        assert_eq!(unfocused.text_color, theme.text.primary);

        let focused = resolve_input_style(true, false, &theme);
        assert_eq!(focused.bg, theme.surface.bg_input);
        assert_eq!(focused.border_color, theme.accent.accent);
        assert_eq!(focused.border_width, theme.border_width.focus);
        assert_eq!(focused.text_color, theme.text.primary);

        let disabled_unfocused = resolve_input_style(false, true, &theme);
        let disabled_focused = resolve_input_style(true, true, &theme);
        assert_eq!(disabled_unfocused, disabled_focused);
        assert_eq!(disabled_unfocused.bg, theme.surface.bg_panel);
        assert_eq!(disabled_unfocused.text_color, theme.text.disabled);
        assert_eq!(disabled_unfocused.border_color, theme.border.subtle);
        assert_eq!(disabled_unfocused.border_width, theme.border_width.hairline);
    }
}

#[gpui::test]
fn test_input_typing_focus_and_clear_lifecycle(cx: &mut TestAppContext) {
    use gpui::test::TestWindowExt as _;

    struct InputHarness {
        state: Entity<InputState>,
        clear_count: Arc<AtomicUsize>,
    }

    impl gpui::Render for InputHarness {
        fn render(
            &mut self,
            _window: &mut gpui::Window,
            _cx: &mut gpui::Context<Self>,
        ) -> impl gpui::IntoElement {
            let clear_count = Arc::clone(&self.clear_count);
            gpui::div().size_full().child(
                Input::new("pods-filter", &self.state)
                    .size(InputSize::Sm)
                    .clearable(true)
                    .prefix_text("ns:")
                    .on_clear(move |_window, _cx| {
                        clear_count.fetch_add(1, Ordering::SeqCst);
                    }),
            )
        }
    }

    let clear_count = Arc::new(AtomicUsize::new(0));
    let opened = cx.update(|cx| {
        gpui::init(cx);
        crate::init(cx);
        let clear_count = Arc::clone(&clear_count);
        gpui::open_window(WindowOptions::default(), cx, |window, cx| {
            let state = create_input_state("Filter pods...", window, cx);
            cx.new(|_| InputHarness { state, clear_count })
        })
    });
    let Ok((window, view)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            let state = view.read(cx).state.clone();
            focus_input(&state, window, cx);
            window.render_frame(cx);
            assert!(input_focus_handle(&state, cx).is_focused(window));

            window.input("nginx", cx);
            assert_eq!(state.read(cx).value().as_ref(), "nginx");

            clear_input(&state, window, cx);
            assert_eq!(state.read(cx).value().as_ref(), "");

            // Also verify clicking the rendered clear button resets the input and calls on_clear.
            window.input("coredns", cx);
            window.render_frame(cx);
            assert_eq!(state.read(cx).value().as_ref(), "coredns");
            window.click((gpui::ElementId::from("pods-filter"), "clear"), cx);
            assert_eq!(state.read(cx).value().as_ref(), "");
            assert_eq!(clear_count.load(Ordering::SeqCst), 1);
        });
    });
}

#[gpui::test]
fn test_search_input_defaults_clearable_and_renders_with_shortcut(cx: &mut TestAppContext) {
    use gpui::test::TestWindowExt as _;

    struct SearchHarness {
        state: Entity<InputState>,
    }

    impl gpui::Render for SearchHarness {
        fn render(
            &mut self,
            _window: &mut gpui::Window,
            _cx: &mut gpui::Context<Self>,
        ) -> impl gpui::IntoElement {
            let search = SearchInput::new("search", &self.state).shortcut_hint("/");
            assert!(search.is_clearable());
            assert_eq!(search.shortcut(), Some("/"));
            gpui::div().size_full().child(search)
        }
    }

    let opened = cx.update(|cx| {
        gpui::init(cx);
        crate::init(cx);
        gpui::open_window(WindowOptions::default(), cx, |window, cx| {
            let state = create_input_state("Search resources...", window, cx);
            cx.new(|_| SearchHarness { state })
        })
    });
    let Ok((window, view)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            // Empty state
            window.render_frame(cx);

            // Non-empty state
            let state = view.read(cx).state.clone();
            focus_input(&state, window, cx);
            window.input("ingress", cx);
            window.render_frame(cx);
            assert_eq!(state.read(cx).value().as_ref(), "ingress");
        });
    });
}
