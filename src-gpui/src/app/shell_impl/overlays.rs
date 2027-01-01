use std::time::{SystemTime, UNIX_EPOCH};

use gpui::{AnyElement, App, Context, Window, div, prelude::*, px};

use super::super::*;
use crate::components::{
    ActiveShellDrawer, CommandPaletteAction, CommandPaletteCallbacks, CommandPaletteItem,
    NotificationDrawerCallbacks, NotificationSeverity, ProfileDrawerCallbacks, ResourceDrawerTabId,
    TabBarCallbacks, TabContextMenuCallbacks, TabPickerPopoverProps, build_command_palette_items,
    build_tab_context_menu_entries, clear_text_input, create_text_input_state, focus_text_input,
    render_command_palette_overlay, render_notification_drawer, render_profile_drawer,
    render_workspace_tab_bar, text_input_focus_handle,
};
use crate::navigation::WorkspaceView;
use crate::state::ClusterConnectionState;
use crate::theme::OrbitTheme;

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
                let disconnect_e = cx.entity().clone();
                let edit_e = cx.entity().clone();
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
                        on_disconnect_cluster: std::rc::Rc::new(move |cluster_id, _w, cx| {
                            disconnect_e.update(cx, |shell, cx| {
                                shell.disconnect_cluster_by_id(&cluster_id, cx);
                            });
                        }),
                        on_edit_cluster: std::rc::Rc::new(move |cluster_id, window, cx| {
                            edit_e.update(cx, |shell, cx| {
                                shell.active_shell_drawer.close();
                                shell.open_edit_cluster_modal(&cluster_id, window, cx);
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
                        on_open_settings: std::rc::Rc::new(move |window, cx| {
                            settings_e.update(cx, |shell, cx| {
                                shell.open_settings_dialog(window, cx);
                            });
                        }),
                    },
                ))
            }
        }
    }

    pub(crate) fn dismiss_overlays(&mut self) {
        self.dismiss_overlays_internal(true);
    }

    fn dismiss_overlays_internal(&mut self, clear_pending_split: bool) {
        self.dismiss_context_menu();
        self.tabs.close_picker();
        if clear_pending_split {
            self.clear_pending_dock_split();
        }
        self.command_palette.close();
        self.settings_open = false;
        self.state.dropdown_open = false;
        self.resources.namespaces.close_all_dropdowns();
        self.active_shell_drawer.close();
    }

    pub(crate) fn open_settings_dialog(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_overlays();
        self.settings_open = true;
        cx.notify();
    }

    pub(crate) fn close_settings_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_open = false;
        self.settings.editing_shortcut_id = None;
        self.settings.shortcut_error = None;
        self.focus_handle.focus(window, cx);
        cx.notify();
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
            CommandPaletteAction::ToggleTerminal => {
                self.toggle_terminal_panel(window, cx);
            }
            CommandPaletteAction::NewLocalTerminal => {
                self.open_local_terminal(None, window, cx);
            }
            CommandPaletteAction::OpenSettings => {
                self.open_settings_dialog(window, cx);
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
            ShellFocusTarget::PickerSearch => self
                .picker_command_state
                .update(cx, |cmd, cx| cmd.focus(window, cx)),
            ShellFocusTarget::NamespaceSearch(ref tab_id) => {
                if let Some(entry) = self.namespace_search_inputs.get(tab_id) {
                    text_input_focus_handle(&entry.input, cx).focus(window, cx);
                }
            }
        }
    }

    pub(crate) fn ensure_namespace_search_input(
        &mut self,
        tab_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Entity<orbit_ui::InputState> {
        if let Some(entry) = self.namespace_search_inputs.get(tab_id) {
            return entry.input.clone();
        }
        let input = create_text_input_state("Filter namespaces...", window, cx);
        let tab_id_owned = tab_id.to_string();
        let subscription = {
            use orbit_ui::InputEvent;
            cx.subscribe_in(
                &input,
                window,
                move |shell, input, event: &InputEvent, _window, cx| {
                    if let InputEvent::Change = event {
                        let query = input.read(cx).value().to_string();
                        shell
                            .resources
                            .namespaces
                            .set_search_query_for(&tab_id_owned, query);
                        cx.notify();
                    }
                },
            )
        };
        self.namespace_search_inputs.insert(
            tab_id.to_string(),
            NamespaceSearchInputEntry {
                input: input.clone(),
                _subscription: subscription,
            },
        );
        input
    }

    pub(crate) fn set_namespace_dropdown_open_for(
        &mut self,
        tab_id: &str,
        open: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.resources.namespaces.is_dropdown_open_for(tab_id) == open {
            return;
        }
        if open {
            self.dismiss_context_menu();
            self.state.close_dropdown();
            let input = self.ensure_namespace_search_input(tab_id, window, cx);
            clear_text_input(&input, window, cx);
            self.resources.namespaces.open_dropdown_for(tab_id);
            self.apply_focus_target(
                focus_target_for_namespace_dropdown_transition(tab_id, true),
                window,
                cx,
            );
            cx.notify();
        } else {
            self.close_namespace_dropdown_for(tab_id, window, cx);
        }
    }

    pub(crate) fn close_namespace_dropdown_for(
        &mut self,
        tab_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.resources.namespaces.close_dropdown_for(tab_id);
        if let Some(entry) = self.namespace_search_inputs.get(tab_id) {
            clear_text_input(&entry.input, window, cx);
        }
        if !self.resources.namespaces.is_dropdown_open() {
            self.apply_focus_target(
                focus_target_for_namespace_dropdown_transition(tab_id, false),
                window,
                cx,
            );
        }
        cx.notify();
    }

    pub(crate) fn close_all_namespace_dropdowns(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.resources.namespaces.is_dropdown_open() {
            return;
        }
        let open_ids: Vec<String> = self
            .resources
            .namespaces
            .open_dropdowns
            .keys()
            .cloned()
            .collect();
        self.resources.namespaces.close_all_dropdowns();
        for tab_id in open_ids {
            if let Some(entry) = self.namespace_search_inputs.get(&tab_id) {
                clear_text_input(&entry.input, window, cx);
            }
        }
        self.apply_focus_target(ShellFocusTarget::ShellRoot, window, cx);
        cx.notify();
    }

    pub(crate) fn prune_closed_namespace_search_inputs(&mut self) {
        let open_ids: std::collections::HashSet<String> = self
            .tabs
            .open_tabs()
            .iter()
            .map(crate::navigation::WorkspaceTab::tab_id)
            .collect();
        self.namespace_search_inputs
            .retain(|tab_id, _| open_ids.contains(tab_id));
        self.resources
            .namespaces
            .open_dropdowns
            .retain(|tab_id, _| open_ids.contains(tab_id));
    }

    pub(crate) fn open_or_toggle_picker(
        &mut self,
        toggle: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_picker_with_options(toggle, true, window, cx);
    }

    pub(crate) fn open_picker_for_pending_split(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_picker_with_options(false, false, window, cx);
    }

    fn reset_picker_query(&self, window: &mut Window, cx: &mut App) {
        self.picker_command_state
            .update(cx, |cmd, cx| cmd.set_query("", window, cx));
    }

    pub(crate) fn close_picker_and_restore_focus(
        &mut self,
        clear_pending_split: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.tabs.close_picker();
        if clear_pending_split {
            self.clear_pending_dock_split();
        }
        self.reset_picker_query(window, cx);
        self.apply_focus_target(focus_target_for_picker_transition(false), window, cx);
        cx.notify();
    }

    pub(crate) fn select_picker_view(
        &mut self,
        view: WorkspaceView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.tabs.close_picker();
        self.reset_picker_query(window, cx);
        self.apply_focus_target(focus_target_for_picker_transition(false), window, cx);
        self.select_workspace_view(view, cx);
    }

    fn open_picker_with_options(
        &mut self,
        toggle: bool,
        clear_pending_split: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let should_open = if toggle { !self.tabs.picker_open } else { true };
        self.dismiss_overlays_internal(clear_pending_split);
        self.reset_picker_query(window, cx);
        if should_open {
            let dock_key = self.active_dock_key();
            if let Some(dock) = self.docks.get_mut(&dock_key)
                && dock.picker_pane.is_none()
            {
                dock.picker_pane = dock.focused_pane;
            }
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

        let picker_open_change_entity = cx.entity().clone();
        let picker_select_entity = cx.entity().clone();
        let picker_cancel_entity = cx.entity().clone();
        let picker_popover = Some(TabPickerPopoverProps {
            open: self.tabs.picker_open,
            command_state: &self.picker_command_state,
            views: self.tabs.filtered_picker_views(),
            on_open_change: std::rc::Rc::new(move |open, window, cx| {
                let open = *open;
                picker_open_change_entity.update(cx, |shell, cx| {
                    if open {
                        shell.open_or_toggle_picker(false, window, cx);
                    } else {
                        shell.close_picker_and_restore_focus(true, window, cx);
                    }
                });
            }),
            on_select_view: std::rc::Rc::new(move |view, window, cx| {
                picker_select_entity.update(cx, |shell, cx| {
                    shell.select_picker_view(view, window, cx);
                });
            }),
            on_cancel: std::rc::Rc::new(move |window, cx| {
                picker_cancel_entity.update(cx, |shell, cx| {
                    shell.close_picker_and_restore_focus(true, window, cx);
                });
            }),
        });

        Some(render_workspace_tab_bar(
            &mut self.tabs,
            &theme,
            callbacks,
            picker_popover,
        ))
    }

    pub(crate) fn render_workspace(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = OrbitTheme::get(cx).clone();

        let body = match &self.state.connection_state {
            ClusterConnectionState::Disconnected => {
                let render_clusters_welcome = || {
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
                };

                if !self.tabs.open_tabs().is_empty() {
                    self.render_active_cluster_dock(
                        crate::state::DISCONNECTED_WORKSPACE_CLUSTER_ID,
                        window,
                        cx,
                    )
                } else {
                    render_clusters_welcome()
                }
            }
            ClusterConnectionState::Connecting {
                cluster_id,
                display_name,
            } => Self::render_connecting_workspace(cluster_id, display_name, &theme),
            ClusterConnectionState::Connected {
                cluster_id,
                display_name,
                k8s_version: _,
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
                    self.render_active_cluster_dock(&cluster_id, window, cx)
                }
            }
            ClusterConnectionState::Unreachable { .. } | ClusterConnectionState::Error { .. } => {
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
                    let on_switch = move |window: &mut Window, cx: &mut App| {
                        switch_entity.update(cx, |shell, cx| {
                            shell.toggle_command_palette(window, cx);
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
        };

        let is_full_bleed = self.is_dock_workspace_active();

        let workspace_main = if is_full_bleed {
            div()
                .id("orbit-workspace-scroll")
                .flex_1()
                .min_h(px(0.0))
                .overflow_hidden()
                .when(!theme.style.is_translucent, |el| {
                    el.bg(theme.surface.bg_app)
                })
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
                    !matches!(
                        self.state.connection_state,
                        ClusterConnectionState::Disconnected
                    ),
                    |el| el.child(self.render_workspace_view_header(&theme, cx)),
                )
                .child(body)
        };

        div()
            .relative()
            .flex_1()
            .min_h(px(0.0))
            .min_w(px(0.0))
            .flex()
            .overflow_hidden()
            .child(workspace_main)
            .into_any_element()
    }
}
