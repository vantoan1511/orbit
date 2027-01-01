use super::*;

#[test]
fn test_begin_replicas_edit_populates_draft_and_matches_cell() {
    let mut state = InlineEditState::default();
    let draft = state.begin_replicas("Deployment", "default", "web", 3);
    assert_eq!(draft, "3");
    assert!(state.is_active());
    assert!(state.is_editing_cell("Deployment", "default", "web", InlineEditColumn::Replicas));
    assert!(!state.is_editing_cell("Deployment", "default", "web", InlineEditColumn::Images));
    assert!(!state.is_editing_cell("Deployment", "default", "api", InlineEditColumn::Replicas));
    assert_eq!(state.active_error(), None);
}

#[test]
fn test_begin_image_edit_uses_primary_container_for_multi_container_workload() {
    let mut state = InlineEditState::default();
    let containers = vec![
        ContainerImageInfo {
            name: "app".to_string(),
            image: "nginx:1.25".to_string(),
        },
        ContainerImageInfo {
            name: "sidecar".to_string(),
            image: "envoy:1.30".to_string(),
        },
    ];
    let images = vec!["nginx:1.25".to_string(), "envoy:1.30".to_string()];

    let draft = state
        .begin_image("StatefulSet", "prod", "db", &containers, &images)
        .expect("primary container should start inline image edit");
    assert_eq!(draft, "nginx:1.25");
    assert!(state.is_editing_cell("StatefulSet", "prod", "db", InlineEditColumn::Images));

    state.update_draft("nginx:1.27");
    let commit = state
        .validate_and_commit()
        .expect("valid image should commit");
    assert_eq!(
        commit,
        InlineEditCommit::UpdateImage {
            target: InlineEditTarget {
                kind: "StatefulSet".to_string(),
                namespace: "prod".to_string(),
                name: "db".to_string(),
                column: InlineEditColumn::Images,
            },
            container_name: "app".to_string(),
            image: "nginx:1.27".to_string(),
        }
    );
    assert!(!state.is_active());
}

#[test]
fn test_validate_and_commit_replicas_valid_numeric_change() {
    let mut state = InlineEditState::default();
    state.begin_replicas("Deployment", "default", "web", 2);
    state.update_draft(" 5 ");

    let commit = state
        .validate_and_commit()
        .expect("valid replica count should commit");
    assert_eq!(
        commit,
        InlineEditCommit::Scale {
            target: InlineEditTarget {
                kind: "Deployment".to_string(),
                namespace: "default".to_string(),
                name: "web".to_string(),
                column: InlineEditColumn::Replicas,
            },
            replicas: 5,
        }
    );
    assert!(!state.is_active());
}

#[test]
fn test_validate_and_commit_replicas_rejects_negative_non_numeric_empty_and_over_max() {
    let mut state = InlineEditState::default();
    state.begin_replicas("Deployment", "default", "web", 2);

    for invalid in ["", "   ", "-1", "abc", "10001"] {
        state.update_draft(invalid);
        let err = state
            .validate_and_commit()
            .expect_err(&format!("expected '{invalid}' to be rejected"));
        assert!(!err.is_empty());
        assert!(state.is_active());
        assert_eq!(state.active_error(), Some(err.as_str()));
    }
}

#[test]
fn test_validate_and_commit_unchanged_value_returns_no_change() {
    let mut state = InlineEditState::default();
    state.begin_replicas("ReplicaSet", "default", "web-rs", 3);
    state.update_draft("3");
    assert_eq!(
        state.validate_and_commit().expect("unchanged should succeed"),
        InlineEditCommit::NoChange
    );
    assert!(!state.is_active());

    let containers = vec![ContainerImageInfo {
        name: "app".to_string(),
        image: "nginx:1.25".to_string(),
    }];
    state.begin_image("DaemonSet", "kube-system", "fluentd", &containers, &[]);
    state.update_draft("  nginx:1.25  ");
    assert_eq!(
        state.validate_and_commit().expect("unchanged image should succeed"),
        InlineEditCommit::NoChange
    );
    assert!(!state.is_active());
}

#[test]
fn test_validate_and_commit_image_trims_and_rejects_empty_or_whitespace() {
    let mut state = InlineEditState::default();
    let containers = vec![ContainerImageInfo {
        name: "app".to_string(),
        image: "nginx:1.25".to_string(),
    }];
    state.begin_image("Deployment", "default", "web", &containers, &[]);

    for invalid in ["", "   ", "nginx 1.27", "nginx\t1.27"] {
        state.update_draft(invalid);
        let err = state
            .validate_and_commit()
            .expect_err(&format!("expected '{invalid}' to be rejected"));
        assert!(!err.is_empty());
        assert!(state.is_active());
        assert_eq!(state.active_error(), Some(err.as_str()));
    }

    state.update_draft("  ghcr.io/org/web:v2.1.0  ");
    assert_eq!(
        state.validate_and_commit().expect("trimmed image should commit"),
        InlineEditCommit::UpdateImage {
            target: InlineEditTarget {
                kind: "Deployment".to_string(),
                namespace: "default".to_string(),
                name: "web".to_string(),
                column: InlineEditColumn::Images,
            },
            container_name: "app".to_string(),
            image: "ghcr.io/org/web:v2.1.0".to_string(),
        }
    );
}

#[test]
fn test_cancel_clears_active_edit_and_error() {
    let mut state = InlineEditState::default();
    state.begin_replicas("Deployment", "default", "web", 2);
    state.update_draft("invalid");
    assert!(state.validate_and_commit().is_err());
    assert!(state.active_error().is_some());

    state.cancel();
    assert!(!state.is_active());
    assert_eq!(state.active_error(), None);
}

#[test]
fn test_starting_new_edit_replaces_previous_active_edit() {
    let mut state = InlineEditState::default();
    state.begin_replicas("Deployment", "default", "web", 2);
    state.update_draft("bad");
    let _ = state.validate_and_commit();
    assert!(state.active_error().is_some());

    let draft = state.begin_replicas("StatefulSet", "prod", "db", 4);
    assert_eq!(draft, "4");
    assert!(!state.is_editing_cell("Deployment", "default", "web", InlineEditColumn::Replicas));
    assert!(state.is_editing_cell("StatefulSet", "prod", "db", InlineEditColumn::Replicas));
    assert_eq!(state.active_error(), None);
}

#[test]
fn test_format_editable_images_tooltip_single_short_and_multi_or_long_images() {
    let single_short = vec!["nginx:1.25".to_string()];
    let (short_tip, short_has_details) = format_editable_images_tooltip(&single_short);
    assert_eq!(short_tip.as_ref(), "Edit primary container image");
    assert!(!short_has_details);

    let multi_and_long = vec![
        "ghcr.io/org/web:v2.1.0".to_string(),
        "envoy:1.30".to_string(),
    ];
    let (tooltip, has_details) = format_editable_images_tooltip(&multi_and_long);
    assert!(has_details);
    assert!(tooltip.contains("ghcr.io/org/web:v2.1.0"));
    assert!(tooltip.contains("envoy:1.30"));
    assert!(tooltip.contains("Click to edit primary container image"));
}

fn test_theme() -> OrbitTheme {
    OrbitTheme::resolve(
        crate::theme::ThemeMode::Dark,
        crate::theme::UiStyle::Flat,
        crate::theme::AccentColor::Blue,
        crate::theme::SemanticColorsPreference::default(),
        gpui::WindowAppearance::Dark,
    )
}

fn dispatch_left_click(window: &mut Window, cx: &mut App, pos: gpui::Point<gpui::Pixels>) {
    let _ = window.dispatch_event(
        gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
            position: pos,
            button: MouseButton::Left,
            modifiers: gpui::Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        }),
        cx,
    );
    let _ = window.dispatch_event(
        gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
            position: pos,
            button: MouseButton::Left,
            modifiers: gpui::Modifiers::default(),
            click_count: 1,
        }),
        cx,
    );
}

enum InlineCellHarnessMode {
    EditableReplicas,
    EditableImages,
    NonEditableReplicas,
    NonEditableImagesEmptyContainers,
}

struct InlineCellHarness {
    mode: InlineCellHarnessMode,
    theme: OrbitTheme,
    props: InlineEditViewProps,
    row_clicks: Rc<std::cell::Cell<usize>>,
}

impl gpui::Render for InlineCellHarness {
    fn render(&mut self, _window: &mut Window, _cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let row_clicks = self.row_clicks.clone();
        let containers = vec![
            ContainerImageInfo {
                name: "app".to_string(),
                image: "ghcr.io/org/web:v2.1.0".to_string(),
            },
            ContainerImageInfo {
                name: "sidecar".to_string(),
                image: "envoy:1.30".to_string(),
            },
        ];
        let images = vec![
            "ghcr.io/org/web:v2.1.0".to_string(),
            "envoy:1.30".to_string(),
        ];

        let cell = match self.mode {
            InlineCellHarnessMode::EditableReplicas => render_editable_replicas_cell(
                ElementId::Name("test-replicas-cell".into()),
                "Deployment",
                "default",
                "web",
                3,
                3,
                Some(&self.props),
                &self.theme,
            ),
            InlineCellHarnessMode::EditableImages => render_editable_images_cell(
                ElementId::Name("test-images-cell".into()),
                "Deployment",
                "default",
                "web",
                &containers,
                &images,
                Some(&self.props),
                &self.theme,
            ),
            InlineCellHarnessMode::NonEditableReplicas => render_editable_replicas_cell(
                ElementId::Name("test-replicas-readonly".into()),
                "Deployment",
                "default",
                "web",
                3,
                3,
                None,
                &self.theme,
            ),
            InlineCellHarnessMode::NonEditableImagesEmptyContainers => render_editable_images_cell(
                ElementId::Name("test-images-readonly".into()),
                "Deployment",
                "default",
                "web",
                &[],
                &images,
                Some(&self.props),
                &self.theme,
            ),
        };

        div()
            .id("test-parent-row")
            .w(px(240.0))
            .h(px(32.0))
            .flex()
            .items_center()
            .on_click(move |_, _, _| {
                row_clicks.set(row_clicks.get() + 1);
            })
            .child(div().w(px(240.0)).h(px(32.0)).flex().items_center().child(cell))
    }
}

#[allow(clippy::type_complexity)]
fn open_inline_cell_harness(
    cx: &mut gpui::TestAppContext,
    mode: InlineCellHarnessMode,
) -> (
    gpui::AnyWindowHandle,
    Rc<std::cell::Cell<usize>>,
    Rc<std::cell::RefCell<Vec<(String, String, String, i32)>>>,
    Rc<std::cell::RefCell<Vec<(String, String, String, Vec<ContainerImageInfo>, Vec<String>)>>>,
) {
    let row_clicks = Rc::new(std::cell::Cell::new(0));
    let replica_calls = Rc::new(std::cell::RefCell::new(Vec::new()));
    let image_calls = Rc::new(std::cell::RefCell::new(Vec::new()));

    let replica_calls_cb = replica_calls.clone();
    let image_calls_cb = image_calls.clone();
    let row_clicks_view = row_clicks.clone();

    let opened = cx.update(|cx| {
        orbit_ui::init(cx);
        let theme = test_theme();
        crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
        crate::test_harness::open_test_window(gpui::WindowOptions::default(), cx, |window, cx| {
            let input = crate::components::create_text_input_state("", window, cx);
            let props = InlineEditViewProps {
                state: InlineEditState::default(),
                input,
                on_begin_replicas: Rc::new(move |kind, ns, name, desired, _, _| {
                    replica_calls_cb.borrow_mut().push((kind, ns, name, desired));
                }),
                on_begin_image: Rc::new(move |kind, ns, name, containers, images, _, _| {
                    image_calls_cb
                        .borrow_mut()
                        .push((kind, ns, name, containers, images));
                }),
            };
            cx.new(|_| InlineCellHarness {
                mode,
                theme,
                props,
                row_clicks: row_clicks_view,
            })
        })
    });
    let Ok((window, _view)) = opened else {
        panic!("failed to open inline cell test window");
    };

    (window, row_clicks, replica_calls, image_calls)
}

#[gpui::test]
fn test_single_click_replicas_cell_value_triggers_edit_and_stops_row_click(
    cx: &mut gpui::TestAppContext,
) {
    use crate::test_harness::TestWindowExt as _;

    let (window, row_clicks, replica_calls, _) =
        open_inline_cell_harness(cx, InlineCellHarnessMode::EditableReplicas);

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                window.render_frame(cx);
                // Click on the right-aligned value area ("3 / 3"), not the pencil icon edge.
                dispatch_left_click(window, cx, gpui::point(px(225.0), px(16.0)));
            })
            .expect("window update");
    });
    cx.run_until_parked();

    assert_eq!(row_clicks.get(), 0, "row click must not fire on editable replicas cell");
    assert_eq!(
        *replica_calls.borrow(),
        vec![(
            "Deployment".to_string(),
            "default".to_string(),
            "web".to_string(),
            3
        )]
    );
}

#[gpui::test]
fn test_single_click_images_cell_text_triggers_edit_and_stops_row_click(
    cx: &mut gpui::TestAppContext,
) {
    use crate::test_harness::TestWindowExt as _;

    let (window, row_clicks, _, image_calls) =
        open_inline_cell_harness(cx, InlineCellHarnessMode::EditableImages);

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                window.render_frame(cx);
                // Click on the left/center image text area, away from the trailing pencil icon.
                dispatch_left_click(window, cx, gpui::point(px(40.0), px(16.0)));
            })
            .expect("window update");
    });
    cx.run_until_parked();

    assert_eq!(row_clicks.get(), 0, "row click must not fire on editable images cell");
    let calls = image_calls.borrow();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "Deployment");
    assert_eq!(calls[0].1, "default");
    assert_eq!(calls[0].2, "web");
    assert_eq!(calls[0].3.len(), 2);
    assert_eq!(calls[0].3[0].name, "app");
    assert_eq!(calls[0].4, vec!["ghcr.io/org/web:v2.1.0", "envoy:1.30"]);
}

#[gpui::test]
fn test_non_editable_cells_propagate_click_to_parent_row(cx: &mut gpui::TestAppContext) {
    use crate::test_harness::TestWindowExt as _;

    let (rep_window, rep_row_clicks, replica_calls, _) =
        open_inline_cell_harness(cx, InlineCellHarnessMode::NonEditableReplicas);
    cx.update(|cx| {
        rep_window
            .update(cx, |_, window, cx| {
                window.render_frame(cx);
                dispatch_left_click(window, cx, gpui::point(px(225.0), px(16.0)));
            })
            .expect("window update");
    });
    cx.run_until_parked();

    assert_eq!(rep_row_clicks.get(), 1);
    assert!(replica_calls.borrow().is_empty());

    let (img_window, img_row_clicks, _, image_calls) =
        open_inline_cell_harness(cx, InlineCellHarnessMode::NonEditableImagesEmptyContainers);
    cx.update(|cx| {
        img_window
            .update(cx, |_, window, cx| {
                window.render_frame(cx);
                dispatch_left_click(window, cx, gpui::point(px(40.0), px(16.0)));
            })
            .expect("window update");
    });
    cx.run_until_parked();

    assert_eq!(img_row_clicks.get(), 1);
    assert!(image_calls.borrow().is_empty());
}
