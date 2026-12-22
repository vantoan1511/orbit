use std::cell::Cell;
use std::rc::Rc;

use gpui::{Bounds, Context, Entity, Pixels, Subscription, WeakEntity, Window, div, prelude::*};

use crate::OrbitShell;
use crate::components::{TerminalPanelCallbacks, render_terminal_panel};
use crate::state::{TerminalEvent, TerminalStore};
use crate::theme::OrbitTheme;

pub struct TerminalPanelView {
    shell: WeakEntity<OrbitShell>,
    terminal_store: Entity<TerminalStore>,
    grid_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    _terminal_sub: Subscription,
}

impl TerminalPanelView {
    pub fn new(
        shell: WeakEntity<OrbitShell>,
        terminal_store: Entity<TerminalStore>,
        cx: &mut Context<Self>,
    ) -> Self {
        let _terminal_sub = cx.subscribe(&terminal_store, |_, _, _event: &TerminalEvent, cx| {
            cx.notify();
        });
        Self {
            shell,
            terminal_store,
            grid_bounds: Rc::new(Cell::new(None)),
            _terminal_sub,
        }
    }
}

impl Render for TerminalPanelView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_open = self.terminal_store.read(cx).state.is_open;
        if !is_open {
            return div().into_any_element();
        }
        let Some(shell_entity) = self.shell.upgrade() else {
            return div().into_any_element();
        };

        let viewport_height = f32::from(window.viewport_size().height);
        let theme = OrbitTheme::get(cx).clone();
        let terminal_focus_handle = shell_entity.read(cx).terminal_focus_handle.clone();
        let is_focused = terminal_focus_handle.is_focused(window);

        let select_e = shell_entity.clone();
        let close_e = shell_entity.clone();
        let new_e = shell_entity.clone();
        let max_e = shell_entity.clone();
        let collapse_e = shell_entity.clone();
        let resize_e = shell_entity.clone();
        let focus_e = shell_entity.clone();
        let scroll_e = shell_entity.clone();
        let copy_e = shell_entity.clone();
        let down_cell_e = shell_entity.clone();
        let move_cell_e = shell_entity.clone();
        let ctx_menu_e = shell_entity.clone();

        let terminal_state = &self.terminal_store.read(cx).state;
        render_terminal_panel(
            terminal_state,
            viewport_height,
            is_focused,
            &terminal_focus_handle,
            Rc::clone(&self.grid_bounds),
            TerminalPanelCallbacks {
                on_select_session: Rc::new(move |id, window, cx| {
                    select_e.update(cx, |shell, cx| {
                        let changed = shell
                            .terminal
                            .update(cx, |store, _| store.state.select_session(&id));
                        if changed {
                            shell.sync_active_terminal_size(window, cx);
                            shell.terminal_focus_handle.focus(window, cx);
                            shell.terminal.update(cx, |store, cx| {
                                store.emit_output_or_resize_changed(cx);
                            });
                        }
                    });
                }),
                on_close_session: Rc::new(move |id, window, cx| {
                    close_e.update(cx, |shell, cx| {
                        shell.close_terminal_session(&id, window, cx);
                    });
                }),
                on_new_local_session: Rc::new(move |window, cx| {
                    new_e.update(cx, |shell, cx| {
                        shell.open_local_terminal(None, window, cx);
                    });
                }),
                on_toggle_maximize: Rc::new(move |window, cx| {
                    max_e.update(cx, |shell, cx| {
                        shell.terminal.update(cx, |store, cx| {
                            store.state.toggle_maximize();
                            store.emit_output_or_resize_changed(cx);
                        });
                        shell.sync_active_terminal_size(window, cx);
                    });
                }),
                on_collapse: Rc::new(move |window, cx| {
                    collapse_e.update(cx, |shell, cx| {
                        shell.terminal.update(cx, |store, cx| {
                            store.state.is_open = false;
                            store.emit_visibility_or_count_changed(cx);
                        });
                        shell.focus_handle.focus(window, cx);
                    });
                }),
                on_start_resize: Rc::new(move |_window, cx| {
                    resize_e.update(cx, |shell, cx| {
                        shell.terminal.update(cx, |store, cx| {
                            store.state.is_resizing = true;
                            store.emit_output_or_resize_changed(cx);
                        });
                    });
                }),
                on_focus_terminal: Rc::new(move |window, cx| {
                    focus_e.update(cx, |shell, cx| {
                        shell.terminal_focus_handle.focus(window, cx);
                        shell.terminal.update(cx, |store, cx| {
                            store.emit_output_or_resize_changed(cx);
                        });
                    });
                }),
                on_scroll_wheel: Rc::new(move |delta, _window, cx| {
                    scroll_e.update(cx, |shell, cx| {
                        shell.terminal.update(cx, |store, cx| {
                            if store.state.scroll_active(delta) {
                                store.emit_output_or_resize_changed(cx);
                            }
                        });
                    });
                }),
                on_copy_output: Rc::new(move |_window, cx| {
                    copy_e.update(cx, |shell, cx| {
                        shell.copy_active_terminal_output(cx);
                    });
                }),
                on_mouse_down_cell: Rc::new(move |pos, window, cx| {
                    down_cell_e.update(cx, |shell, cx| {
                        shell.terminal_focus_handle.focus(window, cx);
                        shell.terminal.update(cx, |store, cx| {
                            if store.state.start_selection_drag(pos) {
                                store.emit_output_or_resize_changed(cx);
                            }
                        });
                    });
                }),
                on_mouse_move_cell: Rc::new(move |pos, _window, cx| {
                    move_cell_e.update(cx, |shell, cx| {
                        shell.terminal.update(cx, |store, cx| {
                            if store.state.update_selection_drag(pos) {
                                store.emit_output_or_resize_changed(cx);
                            }
                        });
                    });
                }),
                on_context_menu: Rc::new(move |anchor, window, cx| {
                    ctx_menu_e.update(cx, |shell, cx| {
                        shell.open_terminal_context_menu(anchor, window, cx);
                    });
                }),
            },
            &theme,
        )
    }
}
