use std::rc::Rc;

use gpui::component::Sizable as _;
use gpui::component::button::ButtonVariants as _;
use gpui::component::input::InputState;
use gpui::{AnyElement, Context, Entity, Pixels, Point, Window, div, prelude::*, px};

use super::super::*;
use crate::navigation::{WorkspaceTab, WorkspaceView};
use crate::shell::dock::{
    ClusterDockWorkspace, DockTabContextMenuCallbacks, PaneCloseScope, PaneDropZone, PaneId,
    PanePickerRenderContext, SplitDirection, SplitOutcome, build_dock_tab_context_menu_entries,
};
use crate::state::{ClusterConnectionState, TabDropPosition};
use crate::theme::OrbitTheme;

impl OrbitShell {
    pub(crate) fn is_dock_workspace_active(&self) -> bool {
        matches!(
            self.state.connection_state,
            ClusterConnectionState::Connected { .. } | ClusterConnectionState::Disconnected
        ) && !self.tabs.open_tabs().is_empty()
    }

    pub(crate) fn active_dock_key(&self) -> String {
        self.active_cluster_id()
            .map(str::to_string)
            .unwrap_or_else(|| crate::state::DISCONNECTED_WORKSPACE_CLUSTER_ID.to_string())
    }

    pub(crate) fn clear_pending_dock_split(&mut self) {
        let dock_key = self.active_dock_key();
        if let Some(dock) = self.docks.get_mut(&dock_key) {
            dock.pending_split = None;
        }
    }

    pub(crate) fn render_active_cluster_dock(
        &mut self,
        cluster_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open_tabs = self.tabs.open_tabs().to_vec();
        let active_tab = self.tabs.active_tab();
        let dirty_tabs: Vec<WorkspaceTab> = open_tabs
            .iter()
            .filter(|tab| self.is_tab_dirty(tab))
            .cloned()
            .collect();
        let shell_entity = cx.entity().clone();
        let shell_weak = shell_entity.downgrade();
        let focus_tab = self.pending_dock_focus_tab.take();
        let theme = OrbitTheme::get(cx).clone();
        let picker = PanePickerRenderContext {
            picker_open: self.tabs.picker_open,
            command_state: &self.picker_command_state,
            views: self.tabs.filtered_picker_views(),
        };

        if !self.docks.contains_key(cluster_id) {
            let workspace = ClusterDockWorkspace::new(
                cluster_id,
                &open_tabs,
                active_tab.as_ref(),
                shell_weak,
                self.resources_store.clone(),
                self.search_filter_store.clone(),
                window,
                cx,
            );
            self.docks.insert(cluster_id.to_string(), workspace);
        } else if let Some(dock) = self.docks.get_mut(cluster_id) {
            let removed: Vec<WorkspaceTab> = dock
                .panels
                .keys()
                .filter(|tab| !open_tabs.contains(tab))
                .cloned()
                .collect();
            if !removed.is_empty() {
                dock.remove_tabs(&removed);
            }

            for tab in &open_tabs {
                if !dock.panels.contains_key(tab) {
                    dock.open_or_focus_tab(tab, shell_weak.clone(), window, cx);
                }
            }

            if let Some(target) = focus_tab {
                dock.focus_tab(&target);
            }
        }

        let Some(dock) = self.docks.get_mut(cluster_id) else {
            return div().size_full().into_any_element();
        };
        dock.render(&shell_entity, &dirty_tabs, &picker, &theme)
    }

    pub(crate) fn is_tab_dirty(&self, tab: &WorkspaceTab) -> bool {
        match tab {
            WorkspaceTab::Edit(target) => self
                .edit_tabs
                .get(target)
                .is_some_and(|entry| entry.session.is_dirty()),
            WorkspaceTab::View(_)
            | WorkspaceTab::Logs(_)
            | WorkspaceTab::CustomResource(_)
            | WorkspaceTab::MigrationWelcome
            | WorkspaceTab::WhatsNew(_) => false,
        }
    }

    pub(crate) fn active_dock_search_input(&self, cx: &gpui::App) -> Option<Entity<InputState>> {
        let cluster_id = self.active_cluster_id()?;
        let active_tab = self.tabs.active_tab()?;
        self.docks
            .get(cluster_id)?
            .panels
            .get(&active_tab)
            .map(|panel| panel.read(cx).search_input.clone())
    }

    pub(crate) fn tab_search_query(&self, tab: &WorkspaceTab) -> Option<String> {
        match tab {
            WorkspaceTab::Logs(target) => self
                .log_tabs
                .get(target)
                .map(|state| state.search_query.clone()),
            WorkspaceTab::View(WorkspaceView::PortForward) => {
                Some(self.resources.port_forwards.search_query.clone())
            }
            WorkspaceTab::View(view) => self
                .table_ref_for_view(*view)
                .map(|table| table.filters.search_query.clone()),
            WorkspaceTab::CustomResource(_) => {
                Some(self.resources.dynamic_resources.table.filters.search_query.clone())
            }
            WorkspaceTab::Edit(_) | WorkspaceTab::MigrationWelcome | WorkspaceTab::WhatsNew(_) => {
                None
            }
        }
    }

    pub(crate) fn set_panel_search_focused(
        &mut self,
        tab: &WorkspaceTab,
        focused: bool,
        cx: &mut Context<Self>,
    ) {
        match tab {
            WorkspaceTab::Logs(target) => {
                if let Some(log_state) = self.log_tabs.get_mut(target)
                    && log_state.search_focused != focused
                {
                    log_state.search_focused = focused;
                    self.search_filter_store.update(cx, |store, cx| {
                        store.emit_tab_changed(tab.clone(), cx);
                    });
                }
            }
            WorkspaceTab::View(WorkspaceView::PortForward) => {
                if self.resources.port_forwards.search_focused != focused {
                    self.resources.port_forwards.search_focused = focused;
                    self.search_filter_store.update(cx, |store, cx| {
                        store.emit_tab_changed(tab.clone(), cx);
                    });
                }
            }
            WorkspaceTab::View(view) => {
                if let Some((_, table, _)) = self.exemplar_table_mut(*view)
                    && table.filters.search_focused != focused
                {
                    table.filters.search_focused = focused;
                    self.search_filter_store.update(cx, |store, cx| {
                        store.emit_tab_changed(tab.clone(), cx);
                    });
                }
            }
            WorkspaceTab::CustomResource(_) => {
                if self.resources.dynamic_resources.table.filters.search_focused != focused {
                    self.resources.dynamic_resources.table.filters.search_focused = focused;
                    cx.notify();
                }
            }
            WorkspaceTab::Edit(_) | WorkspaceTab::MigrationWelcome | WorkspaceTab::WhatsNew(_) => {}
        }
    }

    pub(crate) fn handle_panel_search_enter(
        &mut self,
        tab: &WorkspaceTab,
        shift: bool,
        cx: &mut Context<Self>,
    ) {
        if let WorkspaceTab::Logs(target) = tab
            && let Some(log_state) = self.log_tabs.get_mut(target)
        {
            if shift {
                log_state.prev_match();
            } else {
                log_state.next_match();
            }
            self.search_filter_store.update(cx, |store, cx| {
                store.emit_tab_changed(tab.clone(), cx);
            });
        }
    }

    pub(crate) fn apply_panel_search_query(
        &mut self,
        tab: &WorkspaceTab,
        query: String,
        cx: &mut Context<Self>,
    ) {
        match tab {
            WorkspaceTab::Logs(target) => {
                if let Some(log_state) = self.log_tabs.get_mut(target)
                    && log_state.search_query != query
                {
                    log_state.set_search_query(query);
                    self.search_filter_store.update(cx, |store, cx| {
                        store.emit_tab_changed(tab.clone(), cx);
                    });
                }
            }
            WorkspaceTab::View(WorkspaceView::PortForward) => {
                if self.resources.port_forwards.search_query != query {
                    self.resources.port_forwards.search_query = query;
                    self.search_filter_store.update(cx, |store, cx| {
                        store.emit_tab_changed(tab.clone(), cx);
                    });
                }
            }
            WorkspaceTab::View(view) => {
                if let Some((table_id, table, _)) = self.exemplar_table_mut(*view)
                    && table.filters.search_query != query
                {
                    table.set_search_query(query);
                    let filters = table.to_persisted_filters();
                    self.persist_cluster_table_filters(table_id, filters);
                    self.search_filter_store.update(cx, |store, cx| {
                        store.emit_tab_changed(tab.clone(), cx);
                    });
                }
            }
            WorkspaceTab::CustomResource(_) => {
                if self.resources.dynamic_resources.table.filters.search_query != query {
                    self.resources.dynamic_resources.table.set_search_query(query);
                    cx.notify();
                }
            }
            WorkspaceTab::Edit(_) | WorkspaceTab::MigrationWelcome | WorkspaceTab::WhatsNew(_) => {}
        }
    }

    pub(crate) fn render_dock_panel_content(
        &mut self,
        tab: &WorkspaceTab,
        panel_search_input: Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = OrbitTheme::get(cx).clone();
        if matches!(
            tab,
            WorkspaceTab::MigrationWelcome | WorkspaceTab::WhatsNew(_)
        ) {
            let body = self.render_workspace_tab_body(
                tab,
                Some(panel_search_input),
                "",
                "",
                None,
                &theme,
                window,
                cx,
            );
            return div()
                .id(gpui::SharedString::from(format!("dock-pane-{}", tab.tab_id())))
                .flex_1()
                .size_full()
                .min_h(px(0.0))
                .overflow_hidden()
                .bg(theme.surface.bg_app)
                .flex()
                .flex_col()
                .child(body)
                .into_any_element();
        }
        let ClusterConnectionState::Connected {
            cluster_id,
            display_name,
            k8s_version,
        } = &self.state.connection_state
        else {
            if matches!(
                self.state.connection_state,
                ClusterConnectionState::Disconnected
            ) {
                let add_entity = cx.entity().clone();
                let on_add_cluster = move |window: &mut Window, cx: &mut gpui::App| {
                    add_entity.update(cx, |shell, cx| {
                        shell.open_add_cluster_modal(window, cx);
                    });
                };
                let switcher_entity = cx.entity().clone();
                let on_select_cluster = move |_window: &mut Window, cx: &mut gpui::App| {
                    switcher_entity.update(cx, |shell, cx| {
                        shell.tabs.close_all_tabs();
                        cx.notify();
                    });
                };
                return div()
                    .id(gpui::SharedString::from(format!(
                        "dock-pane-disconnected-{}",
                        tab.tab_id()
                    )))
                    .flex_1()
                    .size_full()
                    .min_h(px(0.0))
                    .bg(theme.surface.bg_app)
                    .flex()
                    .items_center()
                    .justify_center()
                    .p_6()
                    .child(
                        div()
                            .max_w(px(420.0))
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_3()
                            .child(crate::icons::render_icon(
                                lucide_icons::Icon::Server,
                                px(28.0),
                                theme.text.muted,
                            ))
                            .child(
                                crate::theme::apply_text_step(div(), theme.typography.size_base)
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(theme.text.primary)
                                    .child("No Cluster Connected"),
                            )
                            .child(
                                crate::theme::apply_text_step(div(), theme.typography.size_sm)
                                    .text_color(theme.text.secondary)
                                    .child(format!(
                                        "Connect to a cluster to inspect {}.",
                                        tab.label()
                                    )),
                            )
                            .child(
                                div()
                                    .mt_2()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        gpui::component::button::Button::new(
                                            "disconnected-tab-select-cluster",
                                        )
                                        .primary()
                                        .small()
                                        .label("Select Cluster")
                                        .on_click(move |_, window, cx| {
                                            on_select_cluster(window, cx)
                                        }),
                                    )
                                    .child(
                                        gpui::component::button::Button::new(
                                            "disconnected-tab-add-cluster",
                                        )
                                        .ghost()
                                        .small()
                                        .label("Add Cluster")
                                        .on_click(move |_, window, cx| {
                                            on_add_cluster(window, cx)
                                        }),
                                    ),
                            ),
                    )
                    .into_any_element();
            }
            return div().size_full().into_any_element();
        };
        let cluster_id = cluster_id.clone();
        let display_name = display_name.clone();
        let k8s_version = k8s_version.clone();

        if let Some(view) = tab.as_view() {
            self.ensure_kit_table_for_view(view, &theme, window, cx);
        } else if matches!(tab, WorkspaceTab::CustomResource(_)) {
            self.ensure_kit_table_for_custom_resource(&theme, window, cx);
        }

        let body = self.render_workspace_tab_body(
            tab,
            Some(panel_search_input),
            &cluster_id,
            &display_name,
            k8s_version.as_deref(),
            &theme,
            window,
            cx,
        );

        let is_full_bleed =
            tab.is_ephemeral() || tab.as_view().is_some_and(is_full_bleed_table_view);

        if is_full_bleed {
            div()
                .id(gpui::SharedString::from(format!("dock-pane-{}", tab.tab_id())))
                .flex_1()
                .size_full()
                .min_h(px(0.0))
                .overflow_hidden()
                .bg(theme.surface.bg_app)
                .flex()
                .flex_col()
                .child(body)
                .into_any_element()
        } else {
            div()
                .id(gpui::SharedString::from(format!("dock-pane-{}", tab.tab_id())))
                .flex_1()
                .size_full()
                .overflow_y_scroll()
                .p_4()
                .bg(theme.surface.bg_app)
                .flex()
                .flex_col()
                .gap_4()
                .child(self.render_workspace_view_header_for_tab(tab, &theme, cx))
                .child(body)
                .into_any_element()
        }
    }

    pub(crate) fn focus_dock_pane(&mut self, pane_id: PaneId, cx: &mut Context<Self>) {
        let dock_key = self.active_dock_key();
        let Some(dock) = self.docks.get_mut(&dock_key) else {
            return;
        };
        let was_focused = dock.focused_pane == Some(pane_id);
        let Some(active_tab) = dock.focus_pane(pane_id) else {
            return;
        };
        let mut changed = !was_focused;
        if self.tabs.active_tab().as_ref() != Some(&active_tab) {
            let prev_view = self.sidebar.active_view;
            self.tabs.set_active_tab(active_tab);
            // Keep open namespace popovers alive when moving focus between visible split panes.
            self.sync_active_tab_view_internal(prev_view, false);
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    pub(crate) fn select_dock_pane_tab(
        &mut self,
        _pane_id: PaneId,
        tab: WorkspaceTab,
        cx: &mut Context<Self>,
    ) {
        let mut changed = false;
        let dock_key = self.active_dock_key();
        if let Some(dock) = self.docks.get_mut(&dock_key) {
            changed |= dock.focus_tab(&tab);
        }
        if self.tabs.active_tab().as_ref() != Some(&tab) {
            let prev_view = self.sidebar.active_view;
            self.tabs.set_active_tab(tab);
            self.sync_active_tab_view_internal(prev_view, false);
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    pub(crate) fn set_dock_pane_drag_start(
        &mut self,
        pane_id: PaneId,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        let dock_key = self.active_dock_key();
        if let Some(dock) = self.docks.get_mut(&dock_key) {
            dock.set_pane_drag_start(pane_id, index);
            cx.notify();
        }
    }

    pub(crate) fn update_dock_pane_drop_target(
        &mut self,
        pane_id: PaneId,
        hover_index: usize,
        pos: TabDropPosition,
        cx: &mut Context<Self>,
    ) {
        let dock_key = self.active_dock_key();
        if let Some(dock) = self.docks.get_mut(&dock_key)
            && dock.update_pane_drop_target(pane_id, hover_index, pos)
        {
            cx.notify();
        }
    }

    pub(crate) fn clear_dock_pane_drop_target(
        &mut self,
        pane_id: PaneId,
        cx: &mut Context<Self>,
    ) {
        let dock_key = self.active_dock_key();
        if let Some(dock) = self.docks.get_mut(&dock_key)
            && dock.clear_pane_drop_target(pane_id)
        {
            cx.notify();
        }
    }

    pub(crate) fn update_pane_drop_preview(
        &mut self,
        pane_id: PaneId,
        tab: &WorkspaceTab,
        zone: Option<PaneDropZone>,
        cx: &mut Context<Self>,
    ) {
        let dock_key = self.active_dock_key();
        let Some(dock) = self.docks.get_mut(&dock_key) else {
            return;
        };
        let allowed_zone = zone.filter(|z| dock.tree.can_drop_tab_on_pane(tab, pane_id, *z));
        if dock.update_pane_drop_preview(pane_id, allowed_zone) {
            cx.notify();
        }
    }

    pub(crate) fn drop_tab_on_pane_zone(
        &mut self,
        target_pane: PaneId,
        tab: WorkspaceTab,
        cx: &mut Context<Self>,
    ) {
        let dock_key = self.active_dock_key();
        let Some(dock) = self.docks.get_mut(&dock_key) else {
            return;
        };
        let Some((preview_pane, zone)) = dock.pane_drop_preview else {
            dock.clear_all_drag_state();
            cx.notify();
            return;
        };
        if preview_pane != target_pane {
            dock.clear_all_drag_state();
            cx.notify();
            return;
        }
        let Some((ordered_tabs, _dest_pane)) = dock.move_tab_to_pane_zone(&tab, target_pane, zone)
        else {
            cx.notify();
            return;
        };
        if ordered_tabs.len() == self.tabs.open_tabs().len()
            && ordered_tabs
                .iter()
                .all(|t| self.tabs.open_tabs().contains(t))
        {
            let prev_view = self.sidebar.active_view;
            self.tabs.sync_order_from_dock(ordered_tabs, Some(tab));
            self.sync_active_tab_view_internal(prev_view, false);
        }
        cx.notify();
    }

    pub(crate) fn reorder_dock_pane_tab(
        &mut self,
        pane_id: PaneId,
        from_idx: usize,
        hover_idx: usize,
        pos: TabDropPosition,
        cx: &mut Context<Self>,
    ) {
        let dock_key = self.active_dock_key();
        let Some(dock) = self.docks.get_mut(&dock_key) else {
            return;
        };
        let Some((ordered_tabs, active_tab)) =
            dock.reorder_pane_tab(pane_id, from_idx, hover_idx, pos)
        else {
            cx.notify();
            return;
        };
        if ordered_tabs.len() == self.tabs.open_tabs().len()
            && ordered_tabs
                .iter()
                .all(|tab| self.tabs.open_tabs().contains(tab))
        {
            let prev_view = self.sidebar.active_view;
            if self.tabs.sync_order_from_dock(ordered_tabs, active_tab) {
                self.sync_active_tab_view(prev_view);
            }
        }
        cx.notify();
    }

    pub(crate) fn open_picker_for_pane(
        &mut self,
        pane_id: PaneId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dock_key = self.active_dock_key();
        if let Some(dock) = self.docks.get_mut(&dock_key) {
            if dock.tree.find_pane(pane_id).is_some() {
                dock.focused_pane = Some(pane_id);
                dock.picker_pane = Some(pane_id);
            }
            dock.pending_split = None;
        }
        self.open_or_toggle_picker(false, window, cx);
    }

    pub(crate) fn split_dock_pane(
        &mut self,
        pane_id: Option<PaneId>,
        direction: SplitDirection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dock_key = self.active_dock_key();
        let Some(dock) = self.docks.get_mut(&dock_key) else {
            return;
        };
        match dock.split_pane(pane_id, direction) {
            SplitOutcome::SplitCreated => {
                cx.notify();
            }
            SplitOutcome::NeedsTabPicker => {
                self.open_picker_for_pending_split(window, cx);
            }
            SplitOutcome::Unavailable => {}
        }
    }

    pub(crate) fn request_pane_close_scope(
        &mut self,
        pane_id: PaneId,
        target_tab: &WorkspaceTab,
        scope: PaneCloseScope,
        cx: &mut Context<Self>,
    ) {
        let dock_key = self.active_dock_key();
        let Some(dock) = self.docks.get(&dock_key) else {
            return;
        };
        let targets = dock.close_targets_for_scope(Some(pane_id), target_tab, scope);
        if targets.is_empty() {
            return;
        }
        self.request_close_tabs_action(
            views::edit::PendingCloseTabsAction::CloseSubset(targets),
            cx,
        );
    }

    pub(crate) fn open_pane_tab_context_menu(
        &mut self,
        pane_id: PaneId,
        target_tab: WorkspaceTab,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dock_key = self.active_dock_key();
        let (has_others, has_right) = if let Some(dock) = self.docks.get(&dock_key) {
            (
                !dock
                    .close_targets_for_scope(Some(pane_id), &target_tab, PaneCloseScope::Others)
                    .is_empty(),
                !dock
                    .close_targets_for_scope(Some(pane_id), &target_tab, PaneCloseScope::Right)
                    .is_empty(),
            )
        } else {
            (false, false)
        };

        self.dismiss_overlays();

        let split_right_e = cx.entity().clone();
        let split_down_e = cx.entity().clone();
        let close_e = cx.entity().clone();
        let others_e = cx.entity().clone();
        let right_e = cx.entity().clone();
        let all_e = cx.entity().clone();

        let entries = build_dock_tab_context_menu_entries(
            has_others,
            has_right,
            DockTabContextMenuCallbacks {
                on_split_right: Rc::new(move |w, cx| {
                    split_right_e.update(cx, |shell, cx| {
                        shell.split_dock_pane(Some(pane_id), SplitDirection::Right, w, cx);
                    });
                }),
                on_split_down: Rc::new(move |w, cx| {
                    split_down_e.update(cx, |shell, cx| {
                        shell.split_dock_pane(Some(pane_id), SplitDirection::Down, w, cx);
                    });
                }),
                on_close: {
                    let tab = target_tab.clone();
                    Rc::new(move |_w, cx| {
                        let tab = tab.clone();
                        close_e.update(cx, |shell, cx| shell.close_tab(tab, cx));
                    })
                },
                on_close_others: {
                    let tab = target_tab.clone();
                    Rc::new(move |_w, cx| {
                        let tab = tab.clone();
                        others_e.update(cx, |shell, cx| {
                            shell.request_pane_close_scope(
                                pane_id,
                                &tab,
                                PaneCloseScope::Others,
                                cx,
                            );
                        });
                    })
                },
                on_close_right: {
                    let tab = target_tab.clone();
                    Rc::new(move |_w, cx| {
                        let tab = tab.clone();
                        right_e.update(cx, |shell, cx| {
                            shell.request_pane_close_scope(
                                pane_id,
                                &tab,
                                PaneCloseScope::Right,
                                cx,
                            );
                        });
                    })
                },
                on_close_all: {
                    let tab = target_tab;
                    Rc::new(move |_w, cx| {
                        let tab = tab.clone();
                        all_e.update(cx, |shell, cx| {
                            shell.request_pane_close_scope(pane_id, &tab, PaneCloseScope::All, cx);
                        });
                    })
                },
            },
        );
        self.open_context_menu(position, entries, window, cx);
    }
}
