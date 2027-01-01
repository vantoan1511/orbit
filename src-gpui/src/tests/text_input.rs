use super::*;

#[gpui::test]
fn test_text_input_props_defaults_and_builder_options(cx: &mut gpui::TestAppContext) {
    struct DummyView {
        state: Entity<InputState>,
    }

    impl gpui::Render for DummyView {
        fn render(
            &mut self,
            _window: &mut Window,
            _cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            gpui::div()
        }
    }

    let opened = cx.update(|cx| {
        orbit_ui::init(cx);
        crate::test_harness::open_test_window(gpui::WindowOptions::default(), cx, |window, cx| {
            let state = create_text_input_state("Search...", window, cx);
            cx.new(|_| DummyView { state })
        })
    });
    let Ok((_window, view)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let state = &view.read(cx).state;
        let default_props = TextInputProps::new("default-input", state);
        assert!(default_props.prefix_icon.is_none());
        assert!(!default_props.cleanable);
        assert!(default_props.small);
        assert!(default_props.appearance);
        assert!(default_props.bordered);
        assert!(!default_props.disabled);
        assert!(!default_props.mask_toggle);

        let custom_props = TextInputProps::new("custom-input", state)
            .prefix_icon(Icon::Search)
            .cleanable(true)
            .mask_toggle(true)
            .small(false)
            .appearance(false)
            .bordered(false)
            .disabled(true);
        assert!(matches!(custom_props.prefix_icon, Some(Icon::Search)));
        assert!(custom_props.cleanable);
        assert!(custom_props.mask_toggle);
        assert!(!custom_props.small);
        assert!(!custom_props.appearance);
        assert!(!custom_props.bordered);
        assert!(custom_props.disabled);
    });
}

#[gpui::test]
fn test_text_input_typing_backspace_cursor_clear_and_focus(cx: &mut gpui::TestAppContext) {
    use crate::test_harness::TestWindowExt as _;

    struct InputHarness {
        state: Entity<InputState>,
        theme: OrbitTheme,
    }

    impl gpui::Render for InputHarness {
        fn render(
            &mut self,
            _window: &mut Window,
            _cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            gpui::div().size_full().child(render_text_input(
                TextInputProps::new("harness-input", &self.state)
                    .prefix_icon(Icon::Search)
                    .cleanable(true),
                &self.theme,
            ))
        }
    }

    let opened = cx.update(|cx| {
        orbit_ui::init(cx);
        let theme = OrbitTheme::resolve(
            crate::theme::ThemeMode::Dark,
            crate::theme::UiStyle::Flat,
            crate::theme::AccentColor::Blue,
            crate::theme::SemanticColorsPreference::default(),
            gpui::WindowAppearance::Dark,
        );
        crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
        crate::test_harness::open_test_window(gpui::WindowOptions::default(), cx, |window, cx| {
            let state = create_text_input_state("Search...", window, cx);
            cx.new(|_| InputHarness { state, theme })
        })
    });
    let Ok((window, view)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            let state = view.read(cx).state.clone();
            focus_text_input(&state, window, cx);
            window.render_frame(cx);
            assert!(text_input_focus_handle(&state, cx).is_focused(window));

            window.input("pods", cx);
            assert_eq!(state.read(cx).value().as_ref(), "pods");

            window.key_down("backspace", false, cx);
            assert_eq!(state.read(cx).value().as_ref(), "pod");

            window.key_down("left", false, cx);
            window.input("x", cx);
            assert_eq!(state.read(cx).value().as_ref(), "poxd");

            clear_text_input(&state, window, cx);
            assert_eq!(state.read(cx).value().as_ref(), "");
        });
    });
}

#[gpui::test]
fn test_focus_and_select_all_text_input_sets_value_focuses_and_selects_all(
    cx: &mut gpui::TestAppContext,
) {
    use crate::test_harness::TestWindowExt as _;

    struct InputHarness {
        state: Entity<InputState>,
        theme: OrbitTheme,
    }

    impl gpui::Render for InputHarness {
        fn render(
            &mut self,
            _window: &mut Window,
            _cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            gpui::div().size_full().child(render_text_input(
                TextInputProps::new("select-all-harness-input", &self.state),
                &self.theme,
            ))
        }
    }

    let opened = cx.update(|cx| {
        orbit_ui::init(cx);
        let theme = OrbitTheme::resolve(
            crate::theme::ThemeMode::Dark,
            crate::theme::UiStyle::Flat,
            crate::theme::AccentColor::Blue,
            crate::theme::SemanticColorsPreference::default(),
            gpui::WindowAppearance::Dark,
        );
        crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
        crate::test_harness::open_test_window(gpui::WindowOptions::default(), cx, |window, cx| {
            let state = create_text_input_state("", window, cx);
            cx.new(|_| InputHarness { state, theme })
        })
    });
    let Ok((window, view)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            let state = view.read(cx).state.clone();
            focus_and_select_all_text_input(&state, "nginx:1.27", window, cx);
            window.render_frame(cx);
            assert!(text_input_focus_handle(&state, cx).is_focused(window));
            assert_eq!(state.read(cx).value().as_ref(), "nginx:1.27");

            // Typing immediately after select-all should replace the entire existing value.
            window.input("redis:7", cx);
            assert_eq!(state.read(cx).value().as_ref(), "redis:7");
        });
    });
}
