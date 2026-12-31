use gpui::{
    ClipboardItem, Context, FontWeight, KeyDownEvent, MouseButton, MouseMoveEvent, Window, div,
    prelude::*, px,
};
use orbit_ui::{CancelOverlay, OverlayLayer, OverlayWindowExt as _};

use super::*;
use crate::components::{
    TitlebarSlots, focus_text_input, render_context_menu_overlay, render_custom_titlebar,
    render_tab_picker_command, resolve_window_chrome_style,
};
use crate::navigation::{WorkspaceTab, WorkspaceView};
use crate::shell::coordinator::*;
use crate::shell::dialog::ActiveShellDialog;
use crate::theme::OrbitTheme;

impl Render for OrbitShell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let render_started = std::time::Instant::now();
        self.root_render_count = self.root_render_count.saturating_add(1);
        if let Some(mut timer) = self.startup_timer.take() {
            timer.mark_first_frame_once();
        }
        if let Some(prev_preset) = self.pending_theme_rollback.take() {
            let updated = OrbitTheme::get(cx).with_preset(prev_preset);
            self.apply_shell_theme(updated, window, cx);
        }
        if let Some(prev_glass) = self.pending_glass_rollback.take() {
            let updated = OrbitTheme::get(cx).with_glass_preferences(&prev_glass);
            self.apply_shell_theme(updated, window, cx);
        }
        self.sync_glass_backdrop(window, cx);
        self.sync_window_dialog(window, cx);
        self.sync_window_sheet(window, cx);
        self.sync_window_notifications(window, cx);
        self.sync_search_inputs_with_active_context(window, cx);
        self.sync_active_terminal_size(window, cx);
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

        let is_solid_backdrop = theme.glass_background == orbit_ui::GlassBackgroundMode::Solid;
        let glass_wallpaper_layer = if theme.glass_background
            == orbit_ui::GlassBackgroundMode::Wallpaper
            && let Some(backdrop) = &self.wallpaper_backdrop
        {
            let image_el = if let Some(rect) =
                orbit_ui::wallpaper_viewport_rect_for_window(window, cx)
            {
                gpui::img(std::sync::Arc::clone(&backdrop.image))
                    .object_fit(gpui::ObjectFit::Cover)
                    .absolute()
                    .left(rect.left)
                    .top(rect.top)
                    .w(rect.width)
                    .h(rect.height)
            } else {
                gpui::img(std::sync::Arc::clone(&backdrop.image))
                    .object_fit(gpui::ObjectFit::Cover)
                    .size_full()
            };
            Some(
                div()
                    .id("orbit-glass-wallpaper-backdrop")
                    .absolute()
                    .inset_0()
                    .overflow_hidden()
                    .child(image_el),
            )
        } else {
            None
        };
        let glass_window_tint = if is_solid_backdrop {
            None
        } else {
            let tint = orbit_ui::resolve_glass_window_tint(
                orbit_ui::OrbitTheme::get(cx),
                theme.glass_background,
            );
            (tint.a > 0.001).then_some(tint)
        };

        let has_active_overlay =
            self.mounted_dialog.is_some() || self.mounted_sheet.is_some();

        let root = div()
            .id("orbit-shell-root")
            .track_focus(&self.focus_handle)
            .when(has_active_overlay, |el| {
                el.key_context("OrbitOverlay")
                    .on_action(|_: &CancelOverlay, window, cx| {
                        window.dismiss_active_overlay(cx);
                    })
            })
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                if this.resources.namespaces.is_dropdown_open() {
                    this.close_all_namespace_dropdowns(window, cx);
                }
            }))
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
            .on_action(cx.listener(|this, _: &ToggleTerminal, window, cx| {
                if this.desired_active_dialog().is_none() {
                    this.toggle_terminal_panel(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SplitPaneRight, window, cx| {
                if this.desired_active_dialog().is_none() && this.is_dock_workspace_active() {
                    this.split_dock_pane(
                        None,
                        crate::shell::dock::SplitDirection::Right,
                        window,
                        cx,
                    );
                }
            }))
            .on_action(cx.listener(|this, _: &SplitPaneDown, window, cx| {
                if this.desired_active_dialog().is_none() && this.is_dock_workspace_active() {
                    this.split_dock_pane(
                        None,
                        crate::shell::dock::SplitDirection::Down,
                        window,
                        cx,
                    );
                }
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
                match this.desired_active_dialog() {
                    None | Some(ActiveShellDialog::CommandPalette) => {
                        this.open_settings_dialog(window, cx);
                    }
                    Some(ActiveShellDialog::Settings) => {
                        this.close_settings_dialog(window, cx);
                    }
                    _ => {}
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
                if this.tabs.picker_open {
                    return;
                }
                if this.handle_terminal_key_down(event, window, cx) {
                    return;
                }
                if this.sidebar.active_view == WorkspaceView::PortForward
                    && this.resources.port_forwards.search_focused
                    && !(event.keystroke.modifiers.control
                        || event.keystroke.modifiers.alt
                        || event.keystroke.modifiers.platform)
                    && event.keystroke.key.eq_ignore_ascii_case("escape")
                {
                    this.resources.port_forwards.search_focused = false;
                    this.focus_handle.focus(window, cx);
                    cx.notify();
                    return;
                }
                if this.inline_edit.is_active() {
                    if event.keystroke.key.eq_ignore_ascii_case("escape") {
                        this.cancel_inline_edit(window, cx);
                    }
                    return;
                }
                if this.handle_exemplar_table_key(event, window, cx) {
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
                        let input = this
                            .active_dock_search_input(cx)
                            .unwrap_or_else(|| this.log_search_input.clone());
                        focus_text_input(&input, window, cx);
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
                        && key == "escape"
                    {
                        log_state.search_focused = false;
                        this.focus_handle.focus(window, cx);
                        cx.notify();
                        return;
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
                    this.pending_dock_focus_tab = this.tabs.active_tab();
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
                let mut changed = false;
                if this.sidebar.is_resizing
                    && this
                        .sidebar
                        .update_resize_from_window_x(f32::from(event.position.x))
                {
                    changed = true;
                }
                if this.drawer.is_resizing
                    && this.drawer.update_resize_from_window_x(
                        f32::from(window.viewport_size().width),
                        f32::from(event.position.x),
                    )
                {
                    this.drawer_store.update(cx, |store, cx| {
                        store.emit_content_changed(cx);
                    });
                }
                if this.terminal.read(cx).state.is_resizing {
                    this.update_terminal_panel_resize(f32::from(event.position.y), window, cx);
                }
                if changed {
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _event, window, cx| {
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
                    if this.terminal.read(cx).state.is_resizing {
                        this.terminal.update(cx, |store, cx| {
                            store.state.is_resizing = false;
                            store.emit_output_or_resize_changed(cx);
                        });
                        this.sync_active_terminal_size(window, cx);
                    }
                    this.terminal.update(cx, |store, cx| {
                        if store.state.end_selection_drag() {
                            store.emit_output_or_resize_changed(cx);
                        }
                    });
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
            .when(is_solid_backdrop, |el| el.bg(theme.surface.bg_app))
            .text_color(theme.text.primary)
            .when_some(glass_wallpaper_layer, |el, layer| el.child(layer))
            .when_some(glass_window_tint, |el, tint| {
                el.child(
                    div()
                        .id("orbit-glass-window-tint")
                        .absolute()
                        .inset_0()
                        .bg(tint),
                )
            })
            .child(render_custom_titlebar(
                TitlebarSlots {
                    left_controls: Some(self.render_titlebar_sidebar_toggle(cx)),
                    center_controls: Some(self.render_titlebar_center_controls(cx)),
                    right_controls: self.render_titlebar_status_controls(cx),
                    on_close: Some({
                        let close_to_tray = std::sync::Arc::clone(&self.close_to_tray_flag);
                        let force_quit = std::sync::Arc::clone(&self.force_quit_flag);
                        let tray_available = self.tray_available;
                        Box::new(move |window, cx| {
                            if crate::tray::handle_window_close_request(
                                &close_to_tray,
                                &force_quit,
                                tray_available,
                                window,
                                cx,
                            ) == crate::tray::WindowCloseAction::ExitApplication
                            {
                                window.remove_window();
                            }
                        })
                    }),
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
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_hidden()
                    .when_some(chrome.outer_border_color, |el, c| {
                        el.border_l_1().border_r_1().border_b_1().border_color(c)
                    })
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_h(px(0.0))
                            .overflow_hidden()
                            .child(self.render_workspace_sidebar(cx))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .overflow_hidden()
                                    .when_some(self.render_workspace_banners(cx), |el, banners| {
                                        el.child(banners)
                                    })
                                    .when(!self.is_dock_workspace_active(), |el| {
                                        el.when_some(self.render_tab_bar(cx), |el, tab_bar| {
                                            el.child(tab_bar)
                                        })
                                    })
                                    .child(self.render_workspace(window, cx))
                                    .child(self.terminal_view.clone()),
                            ),
                    )
                    .child(self.status_bar_view.clone()),
            )
            .when(
                !self.is_dock_workspace_active()
                    && !self.tabs.is_bar_visible(self.active_cluster_id().is_some())
                    && self.tabs.picker_open,
                |el| {
                let select_entity = cx.entity().clone();
                let cancel_entity = cx.entity().clone();
                let open_change_entity = cx.entity().clone();
                let cmd_state = self.picker_command_state.clone();
                let views = self.tabs.filtered_picker_views();
                let theme_for_popover = theme.clone();
                el.child(
                    div()
                        .absolute()
                        .top(px(Self::tab_picker_top_offset()))
                        .right(px(16.0))
                        .child(
                            orbit_ui::Popover::new("dock-tab-picker-popover")
                                .anchor(gpui::Anchor::TopRight)
                                .p_0()
                                .overlay_closable(true)
                                .open(true)
                                .trigger(
                                    div()
                                        .id("dock-tab-picker-anchor")
                                        .w(px(1.0))
                                        .h(px(1.0))
                                        .opacity(0.0),
                                )
                                .on_open_change(move |open, window, cx| {
                                    if !*open {
                                        open_change_entity.update(cx, |shell, cx| {
                                            shell.close_picker_and_restore_focus(true, window, cx);
                                        });
                                    }
                                })
                                .content(move |_state, _window, _cx| {
                                    let select_entity = select_entity.clone();
                                    let cancel_entity = cancel_entity.clone();
                                    render_tab_picker_command(
                                        &cmd_state,
                                        &views,
                                        &theme_for_popover,
                                        std::rc::Rc::new(move |view, window, cx| {
                                            select_entity.update(cx, |shell, cx| {
                                                shell.select_picker_view(view, window, cx);
                                            });
                                        }),
                                        std::rc::Rc::new(move |window, cx| {
                                            cancel_entity.update(cx, |shell, cx| {
                                                shell.close_picker_and_restore_focus(
                                                    true, window, cx,
                                                );
                                            });
                                        }),
                                    )
                                }),
                        ),
                )
            })
            .when_some(context_menu_overlay, |el, overlay| el.child(overlay))
            .child(OverlayLayer::new(self.overlay_state.clone()))
            .when(
                cfg!(target_os = "linux")
                    && matches!(decorations, gpui::Decorations::Client { .. })
                    && !is_maximized,
                |el| {
                    #[cfg(target_os = "linux")]
                    {
                        use gpui::{CursorStyle, ResizeEdge};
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
            );

        if self.frame_profiler.is_enabled() {
            let now = std::time::Instant::now();
            self.frame_profiler
                .record_frame(now.saturating_duration_since(render_started));
            if let Some(snapshot) = self.frame_profiler.take_publishable_snapshot(now) {
                let status_bar = self.status_bar_view.clone();
                window.defer(cx, move |_window, cx| {
                    status_bar.update(cx, |view, cx| {
                        view.set_frame_profile(Some(snapshot), cx);
                    });
                });
            }
            self.frame_profiler.maybe_log_summary(now);
        }

        root
    }
}
