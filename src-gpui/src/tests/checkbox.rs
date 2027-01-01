use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::*;

use super::*;

#[test]
fn test_checkbox_props_defaults() {
    let props = CheckboxProps::new("cb-1");
    assert!(!props.checked);
    assert!(!props.indeterminate);
    assert!(!props.disabled);
    assert!(props.small);
    assert!(props.label.is_none());
    assert!(props.accessibility_label.is_none());
    assert!(props.tooltip.is_none());
    assert!(props.on_change.is_none());
}

#[test]
fn test_checkbox_props_builders() {
    let called = Rc::new(Cell::new(false));
    let called_clone = Rc::clone(&called);
    let props = CheckboxProps::new("cb-custom")
        .checked(true)
        .indeterminate(true)
        .disabled(true)
        .small(false)
        .label("Select")
        .accessibility_label("Select row")
        .tooltip("Toggle")
        .on_change(move |_checked, _window, _cx| {
            called_clone.set(true);
        });

    assert!(props.checked);
    assert!(props.indeterminate);
    assert!(props.disabled);
    assert!(!props.small);
    assert_eq!(props.label.as_deref(), Some("Select"));
    assert_eq!(props.accessibility_label.as_deref(), Some("Select row"));
    assert_eq!(props.tooltip.as_deref(), Some("Toggle"));
    assert!(props.on_change.is_some());
}

#[gpui::test]
fn test_render_checkbox_handles_all_states(cx: &mut gpui::TestAppContext) {
    use crate::test_harness::TestWindowExt as _;

    struct CheckboxHarness;

    impl gpui::Render for CheckboxHarness {
        fn render(
            &mut self,
            _window: &mut Window,
            _cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            gpui::div()
                .flex()
                .gap_2()
                .child(render_checkbox(
                    CheckboxProps::new("cb-unchecked").accessibility_label("Unchecked"),
                ))
                .child(render_checkbox(
                    CheckboxProps::new("cb-checked")
                        .checked(true)
                        .label("Checked"),
                ))
                .child(render_checkbox(
                    CheckboxProps::new("cb-indeterminate")
                        .indeterminate(true)
                        .tooltip("Partial selection"),
                ))
                .child(render_checkbox(
                    CheckboxProps::new("cb-disabled")
                        .checked(true)
                        .disabled(true)
                        .small(false),
                ))
        }
    }

    let opened = cx.update(|cx| {
        orbit_ui::init(cx);
        let theme = crate::theme::OrbitTheme::resolve(
            crate::theme::ThemeMode::Dark,
            crate::theme::UiStyle::Flat,
            crate::theme::AccentColor::Blue,
            crate::theme::SemanticColorsPreference::default(),
            gpui::WindowAppearance::Dark,
        );
        crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
        crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
        crate::test_harness::open_test_window(gpui::WindowOptions::default(), cx, |_window, cx| {
            cx.new(|_| CheckboxHarness)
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
