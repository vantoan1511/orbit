use std::time::{SystemTime, UNIX_EPOCH};

use gpui::{AnyElement, App, Context, FontWeight, Window, div, prelude::*, px};

use super::super::*;
use crate::components::{
    ActiveShellDrawer, CommandPaletteAction, CommandPaletteCallbacks, CommandPaletteItem,
    NotificationDrawerCallbacks, NotificationSeverity, ProfileDrawerCallbacks, ResourceDrawerTabId,
    TabBarCallbacks, TabContextMenuCallbacks, build_command_palette_items,
    build_tab_context_menu_entries, clear_text_input, focus_text_input,
    render_command_palette_overlay, render_notification_drawer, render_profile_drawer,
    render_workspace_tab_bar, text_input_focus_handle,
};
use crate::navigation::{WorkspaceTab, WorkspaceView};
use crate::state::ClusterConnectionState;
use crate::theme::{OrbitTheme, apply_text_step};

impl OrbitShell {
    pub(crate) fn notify_copied(
        &mut self,
        title: impl Into<String>,
        message: impl Into<String>,
        cx: &mut Context<Self>,
    ) {
        self.action_toast.show_success(title, message);
        cx.notify();
    }

    pub(crate) fn record_notification(
        &mut self,
        severity: NotificationSeverity,
        title: impl Into<String>,
        message: impl Into<String>,
    ) {
        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        self.notifications.push(severity, title, message, now_secs);
    }

    pub(crate) fn render_shell_drawer_overlay(
        &self,
        window_width: f32,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let theme = OrbitTheme::get(cx).clone();
        match self.active_shell_drawer {
            ActiveShellDrawer::None => None,
            ActiveShellDrawer::Notifications => {
                let close_e = cx.entity().clone();
                let filter_e = cx.entity().clone();
                let mark_e = cx.entity().clone();
                let mark_all_e = cx.entity().clone();
                let remove_e = cx.entity().clone();
                let clear_e = cx.entity().clone();
                let copy_e = cx.entity().clone();
                Some(render_notification_drawer(
                    &self.notifications,
                    window_width,
                    &theme,
                    NotificationDrawerCallbacks {
                        on_close: std::rc::Rc::new(move |_w, cx| {
                            close_e.update(cx, |shell, cx| {
                                if shell.active_shell_drawer.close() {
                                    cx.notify();
                                }
                            });
                        }),
                        on_select_filter: std::rc::Rc::new(move |tab, _w, cx| {
                            filter_e.update(cx, |shell, cx| {
                                if shell.notifications.filter != tab {
                                    shell.notifications.filter = tab;
                                    cx.notify();
                                }
                            });
                        }),
                        on_mark_read: std::rc::Rc::new(move |id, _w, cx| {
                            mark_e.update(cx, |shell, cx| {
                                if shell.notifications.mark_read(id) {
                                    cx.notify();
                                }
                            });
                        }),
                        on_mark_all_read: std::rc::Rc::new(move |_w, cx| {
                            mark_all_e.update(cx, |shell, cx| {
                                if shell.notifications.mark_all_read() {
                                    cx.notify();
                                }
                            });
                        }),
                        on_remove: std::rc::Rc::new(move |id, _w, cx| {
                            remove_e.update(cx, |shell, cx| {
                                if shell.notifications.remove(id) {
                                    cx.notify();
                                }
                            });
                        }),
                        on_clear_all: std::rc::Rc::new(move |_w, cx| {
                            clear_e.update(cx, |shell, cx| {
                                if shell.notifications.clear_all() {
                                    cx.notify();
                                }
                            });
                        }),
                        on_copy: std::rc::Rc::new(move |_text, _w, cx| {
                            copy_e.update(cx, |shell, cx| {
                                shell.notify_copied(
                                    "Copied Notification",
                                    "Copied notification details to clipboard",
                                    cx,
                                );
                            });
                        }),
                    },
                ))
            }
            ActiveShellDrawer::UserProfile => {
                let close_e = cx.entity().clone();
                let switch_e = cx.entity().clone();
                let add_e = cx.entity().clone();
                let refresh_e = cx.entity().clone();
                let settings_e = cx.entity().clone();
                Some(render_profile_drawer(
                    self.state.active_profile.as_ref(),
                    &self.state.clusters,
                    self.state.active_cluster_id.as_deref(),
                    window_width,
                    &theme,
                    ProfileDrawerCallbacks {
                        on_close: std::rc::Rc::new(move |_w, cx| {
                            close_e.update(cx, |shell, cx| {
                                if shell.active_shell_drawer.close() {
                                    cx.notify();
                                }
                            });
                        }),
                        on_switch_cluster: std::rc::Rc::new(move |cluster_id, _w, cx| {
                            switch_e.update(cx, |shell, cx| {
                                shell.active_shell_drawer.close();
                                shell.select_cluster(&cluster_id, cx);
                            });
                        }),
                        on_add_cluster: std::rc::Rc::new(move |window, cx| {
                            add_e.update(cx, |shell, cx| {
                                shell.active_shell_drawer.close();
                                shell.open_add_cluster_modal(window, cx);
                            });
                        }),
                        on_refresh: std::rc::Rc::new(move |_w, cx| {
                            refresh_e.update(cx, |shell, cx| {
                                shell.refresh_workspace(cx);
                            });
                        }),
                        on_open_settings: std::rc::Rc::new(move |_w, cx| {
                            settings_e.update(cx, |shell, cx| {
                                shell.active_shell_drawer.close();
                                shell.select_workspace_view(WorkspaceView::Settings, cx);
                            });
                        }),
                    },
                ))
            }
        }
    }

    pub(crate) fn dismiss_overlays(&mut self) {
        self.dismiss_context_menu();
        self.tabs.close_picker();
        self.command_palette.close();
        self.state.dropdown_open = false;
        self.resources.namespaces.close_dropdown();
        self.settings_dropdown.close();
        self.active_shell_drawer.close();
    }

    pub(crate) fn ensure_search_everywhere_resources_loaded(&mut self) {
        let ClusterConnectionState::Connected { cluster_id, .. } = &self.state.connection_state
        else {
            return;
        };
        let cluster_id = cluster_id.clone();
        for cmd in self.resources.begin_search_everywhere_loads(&cluster_id) {
            self.dispatch_command(cmd);
        }
    }

    pub(crate) fn toggle_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.command_palette.is_open {
            self.close_command_palette(window, cx);
        } else {
            self.dismiss_overlays();
            clear_text_input(&self.command_palette_input, window, cx);
            self.command_palette.open();
            self.ensure_search_everywhere_resources_loaded();
            focus_text_input(&self.command_palette_input, window, cx);
            cx.notify();
        }
    }

    pub(crate) fn close_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.command_palette.close();
        clear_text_input(&self.command_palette_input, window, cx);
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn execute_selected_command_palette_item(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.command_palette.is_open {
            return;
        }
        let catalog = self.build_search_everywhere_catalog();
        let filtered = self.command_palette.filter_items(&catalog);
        if filtered.is_empty() {
            return;
        }
        let idx = self.command_palette.selected_index.min(filtered.len() - 1);
        if let Some(item) = filtered.get(idx) {
            self.execute_command_palette_action(item.action.clone(), window, cx);
        }
    }

    pub(crate) fn build_search_everywhere_catalog(&self) -> Vec<CommandPaletteItem> {
        build_command_palette_items(
            &self.state.clusters,
            self.state.active_cluster_id.as_deref(),
            &self.resources,
            self.tabs.active_view(),
        )
    }

    pub(crate) fn execute_command_palette_action(
        &mut self,
        action: CommandPaletteAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.command_palette.close();
        clear_text_input(&self.command_palette_input, window, cx);
        self.focus_handle.focus(window, cx);
        match action {
            CommandPaletteAction::OpenResource { view, target } => {
                self.select_workspace_view(view, cx);
                self.open_resource_drawer(target, ResourceDrawerTabId::Overview, cx);
            }
            CommandPaletteAction::NavigateView(view) => {
                self.select_workspace_view(view, cx);
            }
            CommandPaletteAction::SwitchCluster(cluster_id) => {
                self.select_cluster(&cluster_id, cx);
            }
            CommandPaletteAction::SelectAllNamespaces
            | CommandPaletteAction::ClearNamespaceFilter => {
                if let Some(view) = self.active_namespaced_view() {
                    let cleared = self
                        .resources
                        .namespaces
                        .select_all_namespaces_for_view(view);
                    self.apply_namespace_selection_change(view, cleared, cx);
                }
            }
            CommandPaletteAction::ToggleNamespace(ns_name) => {
                if let Some(view) = self.active_namespaced_view() {
                    let updated = self
                        .resources
                        .namespaces
                        .toggle_namespace_for_view(view, &ns_name);
                    self.apply_namespace_selection_change(view, updated, cx);
                }
            }
            CommandPaletteAction::RefreshWorkspace => {
                self.refresh_workspace(cx);
            }
            CommandPaletteAction::ToggleSidebar => {
                self.sidebar.toggle_collapse();
                cx.notify();
            }
            CommandPaletteAction::OpenSettings => {
                self.select_workspace_view(WorkspaceView::Settings, cx);
            }
            CommandPaletteAction::AddCluster => {
                self.open_add_cluster_modal(window, cx);
            }
            CommandPaletteAction::DisconnectCluster => {
                self.disconnect_cluster(cx);
            }
        }
    }

    pub(crate) fn render_command_palette_overlay_view(
        &self,
        _window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.command_palette.is_open {
            return None;
        }
        let theme = OrbitTheme::get(cx).clone();
        let catalog = self.build_search_everywhere_catalog();
        let filtered = self.command_palette.filter_items(&catalog);
        let exec_entity = cx.entity().clone();
        let category_entity = cx.entity().clone();
        Some(render_command_palette_overlay(
            &self.command_palette,
            &filtered,
            &theme,
            &self.command_palette_input,
            self.resources.is_loading_search_resources(),
            CommandPaletteCallbacks {
                on_execute: std::rc::Rc::new(move |action, window, cx| {
                    exec_entity.update(cx, |shell, cx| {
                        shell.execute_command_palette_action(action, window, cx);
                    });
                }),
                on_select_category: std::rc::Rc::new(move |category, window, cx| {
                    category_entity.update(cx, |shell, cx| {
                        shell.command_palette.set_category_filter(category);
                        shell.ensure_search_everywhere_resources_loaded();
                        focus_text_input(&shell.command_palette_input, window, cx);
                        cx.notify();
                    });
                }),
            },
        ))
    }

    pub(crate) fn apply_focus_target(
        &self,
        target: ShellFocusTarget,
        window: &mut Window,
        cx: &mut App,
    ) {
        match target {
            ShellFocusTarget::ShellRoot => self.focus_handle.focus(window, cx),
            ShellFocusTarget::PickerSearch => {
                text_input_focus_handle(&self.picker_search_input, cx).focus(window, cx)
            }
            ShellFocusTarget::NamespaceSearch => {
                text_input_focus_handle(&self.namespace_search_input, cx).focus(window, cx)
            }
        }
    }

    pub(crate) fn toggle_namespace_dropdown(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        clear_text_input(&self.namespace_search_input, window, cx);
        self.resources.namespaces.toggle_dropdown();
        self.apply_focus_target(
            focus_target_for_namespace_dropdown_transition(self.resources.namespaces.dropdown_open),
            window,
            cx,
        );
        cx.notify();
    }

    pub(crate) fn close_namespace_dropdown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.resources.namespaces.close_dropdown();
        clear_text_input(&self.namespace_search_input, window, cx);
        self.apply_focus_target(
            focus_target_for_namespace_dropdown_transition(false),
            window,
            cx,
        );
        cx.notify();
    }

    pub(crate) fn open_or_toggle_picker(
        &mut self,
        toggle: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let should_open = if toggle { !self.tabs.picker_open } else { true };
        self.dismiss_overlays();
        clear_text_input(&self.picker_search_input, window, cx);
        if should_open {
            self.tabs.open_picker();
        }
        self.apply_focus_target(
            focus_target_for_picker_transition(self.tabs.picker_open),
            window,
            cx,
        );
        cx.notify();
    }

    pub(crate) fn build_tab_context_menu_callbacks(cx: &Context<Self>) -> TabContextMenuCallbacks {
        let move_left_e = cx.entity().clone();
        let move_right_e = cx.entity().clone();
        let close_e = cx.entity().clone();
        let close_others_e = cx.entity().clone();
        let close_right_e = cx.entity().clone();
        let close_all_e = cx.entity().clone();

        TabContextMenuCallbacks {
            on_move_left: std::rc::Rc::new(move |v, _w, cx| {
                move_left_e.update(cx, |s, cx| s.move_tab_left(v, cx));
            }),
            on_move_right: std::rc::Rc::new(move |v, _w, cx| {
                move_right_e.update(cx, |s, cx| s.move_tab_right(v, cx));
            }),
            on_close: std::rc::Rc::new(move |v, _w, cx| {
                close_e.update(cx, |s, cx| s.close_tab(v, cx));
            }),
            on_close_others: std::rc::Rc::new(move |v, _w, cx| {
                close_others_e.update(cx, |s, cx| s.close_other_tabs(v, cx));
            }),
            on_close_right: std::rc::Rc::new(move |v, _w, cx| {
                close_right_e.update(cx, |s, cx| s.close_tabs_to_right(v, cx));
            }),
            on_close_all: std::rc::Rc::new(move |_w, cx| {
                close_all_e.update(cx, |s, cx| s.close_all_tabs(cx));
            }),
        }
    }

    pub(crate) fn render_tab_bar(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let has_active_cluster = self.active_cluster_id().is_some();
        if !self.tabs.is_bar_visible(has_active_cluster) {
            return None;
        }
        let theme = OrbitTheme::get(cx).clone();
        let total = self.tabs.open_tabs().len();

        let select_entity = cx.entity().clone();
        let close_entity = cx.entity().clone();
        let menu_entity = cx.entity().clone();
        let drag_start_entity = cx.entity().clone();
        let drag_move_entity = cx.entity().clone();
        let drag_leave_entity = cx.entity().clone();
        let drop_entity = cx.entity().clone();
        let picker_entity = cx.entity().clone();

        let callbacks = TabBarCallbacks {
            on_select: std::rc::Rc::new(move |view, _window, cx| {
                select_entity.update(cx, |shell, cx| {
                    shell.activate_tab(view, cx);
                });
            }),
            on_close: std::rc::Rc::new(move |view, _window, cx| {
                close_entity.update(cx, |shell, cx| {
                    shell.close_tab(view, cx);
                });
            }),
            on_context_menu: std::rc::Rc::new(move |view, index, position, window, cx| {
                menu_entity.update(cx, |shell, cx| {
                    shell.dismiss_overlays();
                    let entries = build_tab_context_menu_entries(
                        view,
                        index,
                        total,
                        &Self::build_tab_context_menu_callbacks(cx),
                    );
                    shell.open_context_menu(position, entries, window, cx);
                });
            }),
            on_drag_start: std::rc::Rc::new(move |idx, _window, cx| {
                drag_start_entity.update(cx, |shell, cx| {
                    shell.tabs.dragging_index = Some(idx);
                    cx.notify();
                });
            }),
            on_drag_move: std::rc::Rc::new(move |idx, pos, _window, cx| {
                drag_move_entity.update(cx, |shell, cx| {
                    if shell.tabs.update_drop_target(idx, pos) {
                        cx.notify();
                    }
                });
            }),
            on_drag_leave: std::rc::Rc::new(move |_window, cx| {
                drag_leave_entity.update(cx, |shell, cx| {
                    if shell.tabs.clear_drop_target() {
                        cx.notify();
                    }
                });
            }),
            on_drop: std::rc::Rc::new(move |from_idx, hover_idx, pos, _window, cx| {
                drop_entity.update(cx, |shell, cx| {
                    shell.reorder_tab_drop(from_idx, hover_idx, pos, cx);
                });
            }),
            on_toggle_picker: std::rc::Rc::new(move |window, cx| {
                picker_entity.update(cx, |shell, cx| {
                    shell.open_or_toggle_picker(true, window, cx);
                });
            }),
        };

        Some(render_workspace_tab_bar(&mut self.tabs, &theme, callbacks))
    }

    pub(crate) fn is_settings_dropdown_visible(&self) -> bool {
        self.sidebar.active_view == WorkspaceView::Settings
            && !self
                .tabs
                .active_tab()
                .as_ref()
                .is_some_and(WorkspaceTab::is_ephemeral)
            && self.settings_dropdown.is_any_open()
    }

    pub(crate) fn render_workspace(
        &mut self,
        window_width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = OrbitTheme::get(cx).clone();

        let body = if self.sidebar.active_view == WorkspaceView::Settings
            && !self
                .tabs
                .active_tab()
                .as_ref()
                .is_some_and(WorkspaceTab::is_ephemeral)
        {
            self.render_settings_workspace(&theme, cx)
        } else {
            match &self.state.connection_state {
                ClusterConnectionState::Disconnected => {
                    let select_entity = cx.entity().clone();
                    let on_select =
                        std::rc::Rc::new(move |cid: String, _window: &mut Window, cx: &mut App| {
                            select_entity.update(cx, |shell, cx| {
                                shell.select_cluster(&cid, cx);
                            });
                        });
                    let refresh_entity = cx.entity().clone();
                    let on_refresh = move |_window: &mut Window, cx: &mut App| {
                        refresh_entity.update(cx, |shell, cx| {
                            shell.refresh_workspace(cx);
                        });
                    };
                    let add_entity = cx.entity().clone();
                    let on_add_cluster = move |window: &mut Window, cx: &mut App| {
                        add_entity.update(cx, |shell, cx| {
                            shell.open_add_cluster_modal(window, cx);
                        });
                    };
                    views::welcome::render_welcome_view(
                        &self.state.clusters,
                        self.state.kubeconfig_error.as_deref(),
                        &theme,
                        on_select,
                        on_refresh,
                        on_add_cluster,
                    )
                }
                ClusterConnectionState::Connecting {
                    cluster_id,
                    display_name,
                } => Self::render_connecting_workspace(cluster_id, display_name, &theme),
                ClusterConnectionState::Connected {
                    cluster_id,
                    display_name,
                    k8s_version,
                } => {
                    if self.tabs.open_tabs().is_empty() {
                        let open_view_entity = cx.entity().clone();
                        let on_open_view = std::rc::Rc::new(
                            move |view: WorkspaceView, _window: &mut Window, cx: &mut App| {
                                open_view_entity.update(cx, |shell, cx| {
                                    shell.select_workspace_view(view, cx);
                                });
                            },
                        );
                        let open_picker_entity = cx.entity().clone();
                        let on_open_picker = move |window: &mut Window, cx: &mut App| {
                            open_picker_entity.update(cx, |shell, cx| {
                                shell.open_or_toggle_picker(false, window, cx);
                            });
                        };
                        views::welcome::render_empty_tabs_workspace(
                            display_name,
                            &theme,
                            on_open_view,
                            on_open_picker,
                        )
                    } else {
                        let cluster_id = cluster_id.clone();
                        let display_name = display_name.clone();
                        let k8s_version = k8s_version.clone();
                        self.ensure_kit_table_for_view(
                            self.sidebar.active_view,
                            &theme,
                            window,
                            cx,
                        );
                        self.render_connected_workspace(
                            &cluster_id,
                            &display_name,
                            k8s_version.as_deref(),
                            &theme,
                            window,
                            cx,
                        )
                    }
                }
                ClusterConnectionState::Unreachable { .. }
                | ClusterConnectionState::Error { .. } => {
                    if let Some(model) =
                        views::offline::offline_view_model(&self.state.connection_state)
                    {
                        let retry_entity = cx.entity().clone();
                        let on_retry = move |_window: &mut Window, cx: &mut App| {
                            retry_entity.update(cx, |shell, cx| {
                                shell.reconnect_cluster(cx);
                            });
                        };
                        let switch_entity = cx.entity().clone();
                        let on_switch = move |_window: &mut Window, cx: &mut App| {
                            switch_entity.update(cx, |shell, cx| {
                                shell.state.dropdown_open = true;
                                cx.notify();
                            });
                        };
                        let disconnect_entity = cx.entity().clone();
                        let on_disconnect = move |_window: &mut Window, cx: &mut App| {
                            disconnect_entity.update(cx, |shell, cx| {
                                shell.disconnect_cluster(cx);
                            });
                        };
                        views::offline::render_offline_view(
                            &model,
                            &theme,
                            on_retry,
                            on_switch,
                            on_disconnect,
                        )
                    } else {
                        div().into_any_element()
                    }
                }
            }
        };

        let is_full_bleed = (is_full_bleed_table_view(self.sidebar.active_view)
            || self
                .tabs
                .active_tab()
                .as_ref()
                .is_some_and(WorkspaceTab::is_ephemeral))
            && matches!(
                self.state.connection_state,
                ClusterConnectionState::Connected { .. }
            )
            && !self.tabs.open_tabs().is_empty();

        let workspace_main = if is_full_bleed {
            div()
                .id("orbit-workspace-scroll")
                .flex_1()
                .min_h(px(0.0))
                .overflow_hidden()
                .bg(theme.surface.bg_app)
                .flex()
                .flex_col()
                .child(body)
        } else {
            div()
                .id("orbit-workspace-scroll")
                .flex_1()
                .overflow_y_scroll()
                .p_4()
                .bg(theme.surface.bg_app)
                .flex()
                .flex_col()
                .gap_4()
                .when(
                    should_render_workspace_view_header(
                        self.sidebar.active_view,
                        self.tabs
                            .active_tab()
                            .as_ref()
                            .is_some_and(WorkspaceTab::is_ephemeral),
                    ),
                    |el| el.child(self.render_workspace_view_header(&theme, cx)),
                )
                .child(body)
        };

        let drawer = self.render_active_drawer(window_width, &theme, cx);

        div()
            .relative()
            .flex_1()
            .min_h(px(0.0))
            .min_w(px(0.0))
            .flex()
            .overflow_hidden()
            .child(workspace_main)
            .when_some(drawer, |el, panel| el.child(panel))
            .into_any_element()
    }

    pub(crate) fn render_footer(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = OrbitTheme::get(cx).clone();
        let presentation = format_cluster_status(&self.state, &theme);
        let k8s_version = match &self.state.connection_state {
            ClusterConnectionState::Connected { k8s_version, .. } => k8s_version.clone(),
            _ => None,
        };

        div()
            .id("orbit-footer-status-bar")
            .h(px(Self::FOOTER_HEIGHT))
            .flex_shrink_0()
            .px_3()
            .border_t_1()
            .border_color(theme.border.default)
            .bg(theme.surface.bg_sidebar)
            .flex()
            .items_center()
            .justify_between()
            .child(div().flex().items_center().gap_3())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .w(px(7.0))
                            .h(px(7.0))
                            .rounded_full()
                            .bg(presentation.color),
                    )
                    .child(
                        apply_text_step(div(), theme.typography.size_2xs)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text.primary)
                            .child(presentation.pill_label),
                    )
                    .child(
                        apply_text_step(div(), theme.typography.size_2xs)
                            .text_color(theme.text.muted)
                            .child(presentation.status_label),
                    )
                    .when_some(k8s_version, |el, ver| {
                        el.child(
                            apply_text_step(div(), theme.typography.size_2xs)
                                .text_color(theme.text.muted)
                                .child(format!("• {ver}")),
                        )
                    }),
            )
            .into_any_element()
    }
}
