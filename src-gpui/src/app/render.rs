use gpui::{
    ClipboardItem, Context, FontWeight, KeyDownEvent, MouseButton, MouseMoveEvent, Window, div,
    prelude::*, px,
};

use super::*;
use crate::components::{
    TabPickerCallbacks, TitlebarSlots, clear_text_input, render_context_menu_overlay,
    render_custom_titlebar, render_tab_resource_picker_overlay, resolve_window_chrome_style,
};
use crate::navigation::{WorkspaceTab, WorkspaceView};
use crate::shell::coordinator::*;
use crate::shell::dialog::ActiveShellDialog;
use crate::theme::OrbitTheme;

impl Render for OrbitShell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_window_dialog(window, cx);
        self.sync_window_notifications(window, cx);
        let theme = OrbitTheme::get(cx).clone();
        let viewport = window.viewport_size();
        let dismiss_entity = cx.entity().clone();
        let context_menu_overlay =
            render_context_menu_overlay(&self.context_menu, viewport, move |window, cx| {
                dismiss_entity.update(cx, |shell, cx| {
                    shell.dismiss_context_menu_and_restore_focus(window, cx);
                    cx.notify();
                });
            });

        let is_window_active = window.is_window_active();
        let is_maximized = window.is_maximized();
        let decorations = window.window_decorations();
        let chrome = resolve_window_chrome_style(&theme, is_window_active, is_maximized);

        div()
            .id("orbit-shell-root")
            .track_focus(&self.focus_handle)
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if !this.inline_edit.is_active() {
                    return;
                }
                let key = event.keystroke.key.to_ascii_lowercase();
                let has_modifiers = event.keystroke.modifiers.control
                    || event.keystroke.modifiers.alt
                    || event.keystroke.modifiers.platform;
                if key == "escape" {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.cancel_inline_edit(window, cx);
                } else if !has_modifiers && key == "enter" {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.commit_inline_edit(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &OpenCommandPalette, window, cx| {
                if matches!(
                    this.desired_active_dialog(),
                    None | Some(ActiveShellDialog::CommandPalette)
                ) {
                    this.toggle_command_palette(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _window, cx| {
                if matches!(
                    this.desired_active_dialog(),
                    None | Some(ActiveShellDialog::CommandPalette)
                ) {
                    this.sidebar.toggle_collapse();
                    cx.notify();
                }
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if this.desired_active_dialog().is_some() {
                    return;
                }
                if this.context_menu.is_open {
                    let key = event.keystroke.key.to_ascii_lowercase();
                    if key == "escape" {
                        this.dismiss_context_menu_and_restore_focus(window, cx);
                        cx.notify();
                    }
                    return;
                }
                if this.is_settings_dropdown_visible() {
                    let key = event.keystroke.key.to_ascii_lowercase();
                    match this.settings_dropdown.handle_key(&key) {
                        views::settings::SettingsDropdownKeyAction::Navigated
                        | views::settings::SettingsDropdownKeyAction::Closed => {
                            cx.notify();
                            return;
                        }
                        views::settings::SettingsDropdownKeyAction::SelectThemeMode(mode) => {
                            this.select_theme_mode(mode, window, cx);
                            return;
                        }
                        views::settings::SettingsDropdownKeyAction::Ignored => {}
                    }
                }
                if this.tabs.picker_open {
                    return;
                }
                if this.sidebar.active_view == WorkspaceView::PortForward
                    && this.resources.port_forwards.search_focused
                    && !(event.keystroke.modifiers.control
                        || event.keystroke.modifiers.alt
                        || event.keystroke.modifiers.platform)
                    && this.resources.port_forwards.handle_search_key(
                        &event.keystroke.key.to_ascii_lowercase(),
                        event.keystroke.key_char.as_deref(),
                    )
                {
                    cx.notify();
                    return;
                }
                if this.inline_edit.is_active() {
                    if event.keystroke.key.eq_ignore_ascii_case("escape") {
                        this.cancel_inline_edit(window, cx);
                    }
                    return;
                }
                if this.handle_exemplar_table_key(event, cx) {
                    return;
                }
                if dismiss_cluster_dropdown_on_escape(&event.keystroke.key, &mut this.state) {
                    cx.notify();
                    return;
                }
                if event.keystroke.key.eq_ignore_ascii_case("escape")
                    && this.active_shell_drawer.close()
                {
                    cx.notify();
                    return;
                }
                if event.keystroke.key.eq_ignore_ascii_case("escape") && this.drawer.is_open {
                    this.dismiss_resource_drawer(cx);
                    return;
                }
                if event.keystroke.key.eq_ignore_ascii_case("escape")
                    && this.tabs.clear_drag_state()
                {
                    cx.notify();
                    return;
                }
                if let Some(WorkspaceTab::Edit(target)) = this.tabs.active_tab() {
                    let key = event.keystroke.key.to_ascii_lowercase();
                    let has_ctrl_or_cmd =
                        event.keystroke.modifiers.control || event.keystroke.modifiers.platform;
                    if has_ctrl_or_cmd && key == "s" {
                        this.submit_edit_tab_save(&target, cx);
                        return;
                    }
                    if has_ctrl_or_cmd && key == "w" {
                        this.close_tab(WorkspaceTab::Edit(target), cx);
                        return;
                    }
                    if this
                        .edit_tabs
                        .get(&target)
                        .and_then(|entry| entry.entities.as_ref())
                        .is_some_and(|ent| ent.is_any_input_focused(window, cx))
                    {
                        return;
                    }
                }
                if let Some(WorkspaceTab::Logs(target)) = this.tabs.active_tab() {
                    let key = event.keystroke.key.to_ascii_lowercase();
                    let has_ctrl_or_cmd =
                        event.keystroke.modifiers.control || event.keystroke.modifiers.platform;
                    if has_ctrl_or_cmd && key == "w" {
                        this.close_tab(WorkspaceTab::Logs(target), cx);
                        return;
                    }
                    if has_ctrl_or_cmd && key == "f" {
                        if let Some(log_state) = this.log_tabs.get_mut(&target) {
                            log_state.search_focused = true;
                        }
                        this.log_search_focus.focus(window, cx);
                        cx.notify();
                        return;
                    }
                    let search_focused =
                        this.log_tabs.get(&target).is_some_and(|s| s.search_focused);
                    if let Some(shortcut) = views::logs::resolve_logs_selection_shortcut(
                        &key,
                        has_ctrl_or_cmd,
                        search_focused,
                    ) {
                        match shortcut {
                            views::logs::LogsKeyShortcut::SelectAll => {
                                if let Some(log_state) = this.log_tabs.get_mut(&target) {
                                    log_state.select_all();
                                }
                                cx.notify();
                            }
                            views::logs::LogsKeyShortcut::CopyLogs => {
                                this.copy_logs_for_tab(&target, cx);
                            }
                            views::logs::LogsKeyShortcut::CopySearchQuery => {
                                if let Some(q) = this
                                    .log_tabs
                                    .get(&target)
                                    .map(|s| s.search_query.clone())
                                    .filter(|q| !q.is_empty())
                                {
                                    cx.write_to_clipboard(ClipboardItem::new_string(q));
                                }
                            }
                            views::logs::LogsKeyShortcut::IgnoreForSearch => {}
                        }
                        return;
                    }
                    if let Some(log_state) = this.log_tabs.get_mut(&target)
                        && log_state.search_focused
                        && !has_ctrl_or_cmd
                        && !event.keystroke.modifiers.alt
                    {
                        match key.as_str() {
                            "escape" => {
                                log_state.search_focused = false;
                                this.focus_handle.focus(window, cx);
                                cx.notify();
                                return;
                            }
                            "enter" => {
                                if event.keystroke.modifiers.shift {
                                    log_state.prev_match();
                                } else {
                                    log_state.next_match();
                                }
                                cx.notify();
                                return;
                            }
                            "backspace" => {
                                let mut q = log_state.search_query.clone();
                                q.pop();
                                log_state.set_search_query(q);
                                cx.notify();
                                return;
                            }
                            _ => {
                                if let Some(ch) = event.keystroke.key_char.as_deref()
                                    && !ch.chars().any(char::is_control)
                                {
                                    let mut q = log_state.search_query.clone();
                                    q.push_str(ch);
                                    log_state.set_search_query(q);
                                    cx.notify();
                                    return;
                                }
                            }
                        }
                    }
                }
                let prev_view = this.sidebar.active_view;
                let (tab_handled, tab_cmds) = handle_tab_shortcut_with_state(
                    &this.state,
                    &mut this.sidebar,
                    &mut this.resources,
                    &mut this.tabs,
                    &event.keystroke.key,
                    KeyShortcutModifiers {
                        ctrl: event.keystroke.modifiers.control,
                        shift: event.keystroke.modifiers.shift,
                        platform: event.keystroke.modifiers.platform,
                    },
                );
                if tab_handled {
                    if this.sidebar.active_view != prev_view {
                        this.drawer.reset_for_context_change();
                    }
                    for cmd in tab_cmds {
                        this.dispatch_command(cmd);
                    }
                    cx.notify();
                    return;
                }
                let text_input_focused = this.is_text_input_focused();
                if let Some(shortcut) = resolve_global_workspace_shortcut(
                    &event.keystroke.key,
                    event.keystroke.key_char.as_deref(),
                    event.keystroke.modifiers.control,
                    event.keystroke.modifiers.platform,
                    event.keystroke.modifiers.alt,
                    text_input_focused,
                ) {
                    match shortcut {
                        // Ctrl/Cmd+K and Ctrl/Cmd+B are dispatched via GPUI cx.bind_keys + .on_action
                        GlobalWorkspaceShortcut::ToggleCommandPalette
                        | GlobalWorkspaceShortcut::ToggleSidebar => {}
                        GlobalWorkspaceShortcut::FocusSearch => {
                            this.focus_active_view_search(window, cx);
                            return;
                        }
                        GlobalWorkspaceShortcut::RefreshWorkspace => {
                            if !this.is_active_view_loading() {
                                this.refresh_workspace(cx);
                            }
                            return;
                        }
                    }
                }
                if !(text_input_focused
                    || event.keystroke.modifiers.control
                    || event.keystroke.modifiers.alt
                    || event.keystroke.modifiers.platform)
                {
                    match event.keystroke.key.to_ascii_lowercase().as_str() {
                        "up" => {
                            this.move_active_table_selection(-1, cx);
                        }
                        "down" => {
                            this.move_active_table_selection(1, cx);
                        }
                        "enter" => {
                            this.open_selected_table_row_drawer(cx);
                        }
                        _ => {}
                    }
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _event, _window, cx| {
                    this.dismiss_resource_drawer(cx);
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                if this.sidebar.is_resizing {
                    this.sidebar
                        .update_resize_from_window_x(f32::from(event.position.x));
                    cx.notify();
                }
                if this.drawer.is_resizing {
                    this.drawer.update_resize_from_window_x(
                        f32::from(window.viewport_size().width),
                        f32::from(event.position.x),
                    );
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _event, _window, cx| {
                    let mut changed = false;
                    for log_state in this.log_tabs.values_mut() {
                        if log_state.is_dragging_selection {
                            log_state.is_dragging_selection = false;
                            changed = true;
                        }
                    }
                    if this.sidebar.is_resizing {
                        this.sidebar.end_resize();
                        changed = true;
                    }
                    if this.drawer.is_resizing {
                        this.drawer.stop_resize();
                        changed = true;
                    }
                    if this.tabs.clear_drag_state() {
                        changed = true;
                    }
                    if changed {
                        cx.notify();
                    }
                }),
            )
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .font(theme.typography.ui_font(FontWeight::NORMAL))
            .bg(theme.surface.bg_app)
            .text_color(theme.text.primary)
            .when_some(chrome.outer_border_color, |el, c| {
                el.border_1().border_color(c)
            })
            .child(render_custom_titlebar(
                TitlebarSlots {
                    left_controls: Some(self.render_titlebar_left_controls(cx)),
                    right_controls: Some(self.render_titlebar_right_controls(cx)),
                },
                is_window_active,
                is_maximized,
                decorations,
                &theme,
                window,
                cx,
            ))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_hidden()
                    .child(self.render_activity_bar(cx))
                    .when_some(self.render_sidebar_panel(cx), |el, panel| el.child(panel))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .when_some(self.render_error_banner(cx), |el, banner| el.child(banner))
                            .when_some(self.render_tab_bar(cx), |el, tab_bar| el.child(tab_bar))
                            .child(self.render_workspace(f32::from(viewport.width), window, cx)),
                    ),
            )
            .child(self.render_footer(cx))
            .when_some(
                self.render_shell_drawer_overlay(f32::from(viewport.width), cx),
                |el, overlay| el.child(overlay),
            )
            .when(self.state.dropdown_open, |el| {
                el.child(self.render_dropdown_backdrop(
                    "cluster-dropdown-backdrop",
                    |this, _window, _cx| this.state.close_dropdown(),
                    cx,
                ))
            })
            .when(self.resources.namespaces.dropdown_open, |el| {
                el.child(self.render_dropdown_backdrop(
                    "namespace-dropdown-backdrop",
                    |this, window, cx| this.close_namespace_dropdown(window, cx),
                    cx,
                ))
            })
            .when(self.is_settings_dropdown_visible(), |el| {
                el.child(self.render_dropdown_backdrop(
                    "settings-dropdown-backdrop",
                    |this, _window, _cx| this.settings_dropdown.close(),
                    cx,
                ))
            })
            .when(self.tabs.picker_open, |el| {
                let select_entity = cx.entity().clone();
                let move_entity = cx.entity().clone();
                let close_entity = cx.entity().clone();
                el.child(render_tab_resource_picker_overlay(
                    &self.tabs,
                    &theme,
                    &self.picker_search_input,
                    px(Self::tab_picker_top_offset()),
                    TabPickerCallbacks {
                        on_select_view: std::rc::Rc::new(move |view, window, cx| {
                            select_entity.update(cx, |shell, cx| {
                                shell.tabs.close_picker();
                                clear_text_input(&shell.picker_search_input, window, cx);
                                shell.apply_focus_target(
                                    focus_target_for_picker_transition(false),
                                    window,
                                    cx,
                                );
                                shell.select_workspace_view(view, cx);
                            });
                        }),
                        on_move_selection: std::rc::Rc::new(move |delta, _window, cx| {
                            move_entity.update(cx, |shell, cx| {
                                shell.tabs.move_picker_selection(delta);
                                cx.notify();
                            });
                        }),
                        on_close: std::rc::Rc::new(move |window, cx| {
                            close_entity.update(cx, |shell, cx| {
                                shell.tabs.close_picker();
                                clear_text_input(&shell.picker_search_input, window, cx);
                                shell.apply_focus_target(
                                    focus_target_for_picker_transition(false),
                                    window,
                                    cx,
                                );
                                cx.notify();
                            });
                        }),
                    },
                ))
            })
            .when_some(context_menu_overlay, |el, overlay| el.child(overlay))
            .when(
                cfg!(target_os = "linux")
                    && matches!(decorations, gpui::Decorations::Client { .. })
                    && !is_maximized,
                |el| {
                    #[cfg(target_os = "linux")]
                    {
                        use gpui::ResizeEdge;
                        const EDGE: f32 = 5.0;
                        const CORNER: f32 = 10.0;
                        let resize_edge = |id: &'static str, edge: ResizeEdge| {
                            div().id(id).absolute().on_mouse_down(
                                MouseButton::Left,
                                move |_ev, window, _cx| {
                                    window.start_window_resize(edge);
                                },
                            )
                        };
                        el.child(
                            resize_edge("resize-top", ResizeEdge::Top)
                                .top_0()
                                .left(px(CORNER))
                                .right(px(CORNER))
                                .h(px(EDGE))
                                .cursor(CursorStyle::ResizeUpDown),
                        )
                        .child(
                            resize_edge("resize-bottom", ResizeEdge::Bottom)
                                .bottom_0()
                                .left(px(CORNER))
                                .right(px(CORNER))
                                .h(px(EDGE))
                                .cursor(CursorStyle::ResizeUpDown),
                        )
                        .child(
                            resize_edge("resize-left", ResizeEdge::Left)
                                .left_0()
                                .top(px(CORNER))
                                .bottom(px(CORNER))
                                .w(px(EDGE))
                                .cursor(CursorStyle::ResizeLeftRight),
                        )
                        .child(
                            resize_edge("resize-right", ResizeEdge::Right)
                                .right_0()
                                .top(px(CORNER))
                                .bottom(px(CORNER))
                                .w(px(EDGE))
                                .cursor(CursorStyle::ResizeLeftRight),
                        )
                        .child(
                            resize_edge("resize-top-left", ResizeEdge::TopLeft)
                                .top_0()
                                .left_0()
                                .w(px(CORNER))
                                .h(px(CORNER))
                                .cursor(CursorStyle::ResizeUpLeftDownRight),
                        )
                        .child(
                            resize_edge("resize-top-right", ResizeEdge::TopRight)
                                .top_0()
                                .right_0()
                                .w(px(CORNER))
                                .h(px(CORNER))
                                .cursor(CursorStyle::ResizeUpRightDownLeft),
                        )
                        .child(
                            resize_edge("resize-bottom-left", ResizeEdge::BottomLeft)
                                .bottom_0()
                                .left_0()
                                .w(px(CORNER))
                                .h(px(CORNER))
                                .cursor(CursorStyle::ResizeUpRightDownLeft),
                        )
                        .child(
                            resize_edge("resize-bottom-right", ResizeEdge::BottomRight)
                                .bottom_0()
                                .right_0()
                                .w(px(CORNER))
                                .h(px(CORNER))
                                .cursor(CursorStyle::ResizeUpLeftDownRight),
                        )
                    }
                    #[cfg(not(target_os = "linux"))]
                    {
                        el
                    }
                },
            )
    }
}
