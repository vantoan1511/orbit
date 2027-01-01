use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyWindowHandle, Context, DismissEvent, FocusHandle, InteractiveElement, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement, Pixels, Point, Render, ScrollEvent,
    ScrollHandle, ScrollSource, StatefulInteractiveElement, Styled, Window, div, point, px, size,
};

use super::*;
use crate::theme::OrbitTheme;

struct ContextMenuHarness {
    menu_state: ContextMenuState,
    focus_handle: FocusHandle,
    scroll_handle: ScrollHandle,
    hover_count: Rc<Cell<u32>>,
    mouse_move_count: Rc<Cell<u32>>,
    left_click_count: Rc<Cell<u32>>,
    right_click_count: Rc<Cell<u32>>,
}

impl ContextMenuHarness {
    fn new(cx: &mut Context<Self>) -> Self {
        Self {
            menu_state: ContextMenuState::new(),
            focus_handle: cx.focus_handle(),
            scroll_handle: ScrollHandle::new(),
            hover_count: Rc::new(Cell::new(0)),
            mouse_move_count: Rc::new(Cell::new(0)),
            left_click_count: Rc::new(Cell::new(0)),
            right_click_count: Rc::new(Cell::new(0)),
        }
    }

    fn open_menu(
        &mut self,
        anchor: Point<Pixels>,
        entries: Vec<ContextMenuEntry>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let previous_focus = window
            .focused(cx)
            .or_else(|| Some(self.focus_handle.clone()));
        let menu = build_popup_menu(&entries, previous_focus.clone(), window, cx);
        let menu_focus = menu.focus_handle(cx);
        let subscription = cx.subscribe(&menu, |harness, _, _: &DismissEvent, cx| {
            harness.menu_state.close();
            cx.notify();
        });
        menu_focus.focus(window, cx);
        self.menu_state
            .open_with_menu(anchor, menu, previous_focus, subscription);
        cx.notify();
    }
}

impl Render for ContextMenuHarness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        let harness_entity = cx.entity().clone();
        let overlay = render_context_menu_overlay(&self.menu_state, viewport, move |window, cx| {
            harness_entity.update(cx, |harness, cx| {
                harness.menu_state.close_and_restore_focus(window, cx);
                cx.notify();
            });
        });

        let hover_count = Rc::clone(&self.hover_count);
        let mouse_move_count = Rc::clone(&self.mouse_move_count);
        let left_click_count = Rc::clone(&self.left_click_count);
        let right_click_count = Rc::clone(&self.right_click_count);

        let mut rows = div().flex().flex_col().w_full();
        for idx in 0..40usize {
            let hover_count = Rc::clone(&hover_count);
            let mouse_move_count = Rc::clone(&mouse_move_count);
            let left_click_count = Rc::clone(&left_click_count);
            let right_click_count = Rc::clone(&right_click_count);

            let row = div()
                .id(("bg-row", idx))
                .w_full()
                .h(px(36.0))
                .on_hover(move |hovered, _, _| {
                    if *hovered {
                        hover_count.set(hover_count.get() + 1);
                    }
                })
                .on_mouse_move(move |_, _, _| {
                    mouse_move_count.set(mouse_move_count.get() + 1);
                })
                .on_mouse_down(MouseButton::Left, move |_, _, _| {
                    left_click_count.set(left_click_count.get() + 1);
                })
                .on_mouse_down(MouseButton::Right, move |_, _, _| {
                    right_click_count.set(right_click_count.get() + 1);
                })
                .child(format!("Row {idx}"));

            rows = rows.child(row);
        }

        div()
            .id("context-menu-harness-root")
            .track_focus(&self.focus_handle)
            .relative()
            .size_full()
            .child(
                div()
                    .id("bg-scroll-container")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll_handle)
                    .child(rows),
            )
            .when_some(overlay, |el, overlay| el.child(overlay))
    }
}

fn open_harness_window(
    cx: &mut gpui::TestAppContext,
) -> (AnyWindowHandle, gpui::Entity<ContextMenuHarness>) {
    let config = orbit_core::config::OrbitConfig::default();
    let theme = OrbitTheme::from_config(&config, gpui::WindowAppearance::Dark);
    let options = gpui::WindowOptions {
        window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(
            point(px(0.0), px(0.0)),
            size(px(800.0), px(600.0)),
        ))),
        ..Default::default()
    };

    let opened = cx.update(|cx| {
        orbit_ui::init(cx);
        crate::test_harness::open_test_window(options, cx, move |window, cx| {
            crate::apply_theme(theme.clone(), window, cx);
            crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
            cx.new(ContextMenuHarness::new)
        })
    });
    opened.expect("failed to open ContextMenuHarness window")
}

#[gpui::test]
fn test_context_menu_popup_keyboard_navigation_and_escape_dismiss(cx: &mut gpui::TestAppContext) {
    let (window, view) = open_harness_window(cx);
    let activated = Rc::new(Cell::new(0u32));
    let activated_first = Rc::clone(&activated);
    let activated_last = Rc::clone(&activated);

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                view.update(cx, |harness, cx| {
                    harness.focus_handle.focus(window, cx);
                    harness.open_menu(
                        point(px(100.0), px(100.0)),
                        vec![
                            ContextMenuEntry::Item(
                                ContextMenuItem::new("first", "First")
                                    .on_select(move |_, _| activated_first.set(1)),
                            ),
                            ContextMenuEntry::Separator,
                            ContextMenuEntry::Item(
                                ContextMenuItem::new("disabled", "Disabled").disabled(true),
                            ),
                            ContextMenuEntry::Item(
                                ContextMenuItem::new("last", "Last")
                                    .on_select(move |_, _| activated_last.set(4)),
                            ),
                        ],
                        window,
                        cx,
                    );
                });
            })
            .expect("window update");
    });

    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                window.dispatch_keystroke(gpui::Keystroke::parse("down").expect("keystroke"), cx);
                window.dispatch_keystroke(gpui::Keystroke::parse("down").expect("keystroke"), cx);
                window.dispatch_keystroke(gpui::Keystroke::parse("down").expect("keystroke"), cx);
                window.dispatch_keystroke(gpui::Keystroke::parse("up").expect("keystroke"), cx);
                window.dispatch_keystroke(gpui::Keystroke::parse("enter").expect("keystroke"), cx);
            })
            .expect("window update");
    });

    cx.run_until_parked();

    assert_eq!(activated.get(), 4);
    cx.update(|cx| {
        assert!(!view.read(cx).menu_state.is_open);
    });

    // Re-open and verify Escape dismisses and restores focus to harness.
    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                view.update(cx, |harness, cx| {
                    harness.focus_handle.focus(window, cx);
                    harness.open_menu(
                        point(px(100.0), px(100.0)),
                        vec![ContextMenuEntry::Item(ContextMenuItem::new("a", "A"))],
                        window,
                        cx,
                    );
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                window.dispatch_keystroke(gpui::Keystroke::parse("escape").expect("keystroke"), cx);
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        let (is_open, focus_handle) = {
            let harness = view.read(cx);
            (harness.menu_state.is_open, harness.focus_handle.clone())
        };
        assert!(!is_open);
        window
            .update(cx, |_, window, cx| {
                assert!(focus_handle.is_focused(window));
                let _ = cx;
            })
            .expect("window update");
    });
}

#[gpui::test]
fn test_context_menu_overlay_blocks_background_hover_and_scroll_wheel(
    cx: &mut gpui::TestAppContext,
) {
    let (window, view) = open_harness_window(cx);

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                view.update(cx, |harness, cx| {
                    harness.open_menu(
                        point(px(50.0), px(50.0)),
                        vec![ContextMenuEntry::Item(ContextMenuItem::new(
                            "a", "Action A",
                        ))],
                        window,
                        cx,
                    );
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();
    cx.update(|cx| {
        let harness = view.read(cx);
        harness.hover_count.set(0);
        harness.mouse_move_count.set(0);
    });

    let bg_point = point(px(500.0), px(200.0));
    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                let move_res = window.dispatch_event(
                    gpui::PlatformInput::MouseMove(MouseMoveEvent {
                        position: bg_point,
                        pressed_button: None,
                        modifiers: gpui::Modifiers::default(),
                    }),
                    cx,
                );
                assert!(!move_res.propagate);

                let scroll_res = window.dispatch_event(
                    gpui::PlatformInput::Scroll(ScrollEvent {
                        position: bg_point,
                        delta: gpui::ScrollDelta::Pixels(point(px(0.0), px(-120.0))),
                        modifiers: gpui::Modifiers::default(),
                        touch_phase: gpui::TouchPhase::Moved,
                        source: ScrollSource::default(),
                    }),
                    cx,
                );
                assert!(!scroll_res.propagate);
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        let harness = view.read(cx);
        assert_eq!(harness.hover_count.get(), 0);
        assert_eq!(harness.mouse_move_count.get(), 0);
        assert_eq!(harness.scroll_handle.offset(), point(px(0.0), px(0.0)));
    });
}

#[gpui::test]
fn test_context_menu_overlay_consumes_left_and_right_outside_clicks_without_activating_background(
    cx: &mut gpui::TestAppContext,
) {
    let (window, view) = open_harness_window(cx);

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                view.update(cx, |harness, cx| {
                    harness.open_menu(
                        point(px(50.0), px(50.0)),
                        vec![ContextMenuEntry::Item(
                            ContextMenuItem::new("disabled", "Disabled").disabled(true),
                        )],
                        window,
                        cx,
                    );
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    let outside_point = point(px(500.0), px(20.0));
    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                let down = window.dispatch_event(
                    gpui::PlatformInput::MouseDown(MouseDownEvent {
                        position: outside_point,
                        button: MouseButton::Left,
                        modifiers: gpui::Modifiers::default(),
                        click_count: 1,
                        first_mouse: false,
                    }),
                    cx,
                );
                assert!(!down.propagate);
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        let harness = view.read(cx);
        assert!(!harness.menu_state.is_open);
        assert_eq!(harness.left_click_count.get(), 0);
    });

    // Re-open and right-click outside menu.
    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                view.update(cx, |harness, cx| {
                    harness.open_menu(
                        point(px(50.0), px(50.0)),
                        vec![ContextMenuEntry::Item(
                            ContextMenuItem::new("disabled", "Disabled").disabled(true),
                        )],
                        window,
                        cx,
                    );
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                let down = window.dispatch_event(
                    gpui::PlatformInput::MouseDown(MouseDownEvent {
                        position: outside_point,
                        button: MouseButton::Right,
                        modifiers: gpui::Modifiers::default(),
                        click_count: 1,
                        first_mouse: false,
                    }),
                    cx,
                );
                assert!(!down.propagate);
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        let harness = view.read(cx);
        assert!(!harness.menu_state.is_open);
        assert_eq!(harness.right_click_count.get(), 0);
    });
}

#[gpui::test]
fn test_context_menu_dismiss_restores_background_hover_click_and_scroll(
    cx: &mut gpui::TestAppContext,
) {
    let (window, view) = open_harness_window(cx);

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                view.update(cx, |harness, cx| {
                    harness.open_menu(
                        point(px(50.0), px(50.0)),
                        vec![ContextMenuEntry::Item(ContextMenuItem::new(
                            "a", "Action A",
                        ))],
                        window,
                        cx,
                    );
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                window.dispatch_keystroke(gpui::Keystroke::parse("escape").expect("keystroke"), cx);
            })
            .expect("window update");
    });
    cx.run_until_parked();
    cx.update(|cx| {
        let harness = view.read(cx);
        harness.hover_count.set(0);
        harness.mouse_move_count.set(0);
    });

    let bg_point = point(px(500.0), px(200.0));
    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                window.dispatch_event(
                    gpui::PlatformInput::MouseMove(MouseMoveEvent {
                        position: bg_point,
                        pressed_button: None,
                        modifiers: gpui::Modifiers::default(),
                    }),
                    cx,
                );
                window.dispatch_event(
                    gpui::PlatformInput::MouseDown(MouseDownEvent {
                        position: bg_point,
                        button: MouseButton::Left,
                        modifiers: gpui::Modifiers::default(),
                        click_count: 1,
                        first_mouse: false,
                    }),
                    cx,
                );
                window.dispatch_event(
                    gpui::PlatformInput::Scroll(ScrollEvent {
                        position: bg_point,
                        delta: gpui::ScrollDelta::Pixels(point(px(0.0), px(-120.0))),
                        modifiers: gpui::Modifiers::default(),
                        touch_phase: gpui::TouchPhase::Moved,
                        source: ScrollSource::default(),
                    }),
                    cx,
                );
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        let harness = view.read(cx);
        assert!(!harness.menu_state.is_open);
        assert!(harness.mouse_move_count.get() > 0);
        assert_eq!(harness.left_click_count.get(), 1);
        assert_ne!(harness.scroll_handle.offset(), point(px(0.0), px(0.0)));
    });
}

#[gpui::test]
fn test_copy_image_context_menu_entry_invokes_callback_when_enabled_and_skips_when_disabled(
    cx: &mut gpui::TestAppContext,
) {
    let (window, view) = open_harness_window(cx);
    let copy_count = Rc::new(Cell::new(0u32));
    let copy_count_enabled = Rc::clone(&copy_count);

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                view.update(cx, |harness, cx| {
                    harness.focus_handle.focus(window, cx);
                    harness.open_menu(
                        point(px(100.0), px(100.0)),
                        vec![crate::views::copy_image_context_menu_entry(
                            &["nginx:1.25".to_string()],
                            move |_, _| copy_count_enabled.set(copy_count_enabled.get() + 1),
                        )],
                        window,
                        cx,
                    );
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                window.dispatch_keystroke(gpui::Keystroke::parse("down").expect("keystroke"), cx);
                window.dispatch_keystroke(gpui::Keystroke::parse("enter").expect("keystroke"), cx);
            })
            .expect("window update");
    });
    cx.run_until_parked();

    assert_eq!(copy_count.get(), 1);
    cx.update(|cx| {
        assert!(!view.read(cx).menu_state.is_open);
    });

    let disabled_copy_count = Rc::new(Cell::new(0u32));
    let disabled_copy_cb = Rc::clone(&disabled_copy_count);
    let fallback_count = Rc::new(Cell::new(0u32));
    let fallback_cb = Rc::clone(&fallback_count);

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                view.update(cx, |harness, cx| {
                    harness.focus_handle.focus(window, cx);
                    harness.open_menu(
                        point(px(100.0), px(100.0)),
                        vec![
                            crate::views::copy_image_context_menu_entry(&[], move |_, _| {
                                disabled_copy_cb.set(disabled_copy_cb.get() + 1);
                            }),
                            ContextMenuEntry::Item(
                                ContextMenuItem::new("fallback", "Fallback")
                                    .on_select(move |_, _| {
                                        fallback_cb.set(fallback_cb.get() + 1);
                                    }),
                            ),
                        ],
                        window,
                        cx,
                    );
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                window.dispatch_keystroke(gpui::Keystroke::parse("down").expect("keystroke"), cx);
                window.dispatch_keystroke(gpui::Keystroke::parse("enter").expect("keystroke"), cx);
            })
            .expect("window update");
    });
    cx.run_until_parked();

    assert_eq!(disabled_copy_count.get(), 0);
    assert_eq!(fallback_count.get(), 1);
}
