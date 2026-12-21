use std::collections::HashMap;
use std::rc::Rc;

use gpui::component::command::CommandState;
use gpui::component::resizable::{h_resizable, resizable_panel, v_resizable};
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _, MouseButton,
    ParentElement as _, ScrollHandle, SharedString, Styled as _, WeakEntity, Window, div,
    prelude::*, px,
};

use crate::OrbitShell;
use crate::components::{
    DraggedWorkspaceTab, PaneTabBarOptions, TabBarCallbacks, TabPickerPopoverProps,
    render_pane_tab_bar,
};
use crate::navigation::{WorkspaceTab, WorkspaceView};
use crate::shell::dock::{
    PaneCloseScope, PaneDropZone, PaneId, PendingSplitTarget, SplitAxis, SplitDirection, SplitNode,
    SplitTree, WorkspaceDockPanel, resolve_pane_drop_zone,
};
use crate::state::{ResourcesStore, SearchFilterStore, TabDropPosition, resolve_tab_drop_target};
use crate::theme::OrbitTheme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitOutcome {
    SplitCreated,
    NeedsTabPicker,
    Unavailable,
}

#[derive(Default)]
pub struct PaneUiState {
    pub scroll_handle: ScrollHandle,
    pub pending_scroll_to_active: bool,
    pub dragging_index: Option<usize>,
    pub drop_target: Option<(usize, TabDropPosition)>,
}

pub struct PanePickerRenderContext<'a> {
    pub picker_open: bool,
    pub command_state: &'a Entity<CommandState>,
    pub views: Vec<WorkspaceView>,
}

pub struct ClusterDockWorkspace {
    pub cluster_id: String,
    pub tree: SplitTree,
    pub panels: HashMap<WorkspaceTab, Entity<WorkspaceDockPanel>>,
    pub pane_ui: HashMap<PaneId, PaneUiState>,
    pub focused_pane: Option<PaneId>,
    pub pending_split: Option<PendingSplitTarget>,
    pub picker_pane: Option<PaneId>,
    pub pane_drop_preview: Option<(PaneId, PaneDropZone)>,
    resources_store: Entity<ResourcesStore>,
    search_filter_store: Entity<SearchFilterStore>,
}

impl ClusterDockWorkspace {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        cluster_id: &str,
        initial_tabs: &[WorkspaceTab],
        active_tab: Option<&WorkspaceTab>,
        shell: WeakEntity<OrbitShell>,
        resources_store: Entity<ResourcesStore>,
        search_filter_store: Entity<SearchFilterStore>,
        window: &mut Window,
        cx: &mut Context<OrbitShell>,
    ) -> Self {
        let tree = SplitTree::from_tabs(initial_tabs, active_tab);
        let mut panels = HashMap::new();
        for tab in initial_tabs {
            if panels.contains_key(tab) {
                continue;
            }
            let panel = cx.new(|cx| {
                WorkspaceDockPanel::new(
                    tab.clone(),
                    shell.clone(),
                    resources_store.clone(),
                    search_filter_store.clone(),
                    window,
                    cx,
                )
            });
            panels.insert(tab.clone(), panel);
        }

        let focused_pane = tree.first_pane_id();
        let mut pane_ui = HashMap::new();
        for pane_id in tree.pane_ids() {
            pane_ui.insert(pane_id, PaneUiState::default());
        }

        Self {
            cluster_id: cluster_id.to_string(),
            tree,
            panels,
            pane_ui,
            focused_pane,
            pending_split: None,
            picker_pane: None,
            pane_drop_preview: None,
            resources_store,
            search_filter_store,
        }
    }

    fn ensure_panel(
        &mut self,
        tab: &WorkspaceTab,
        shell: WeakEntity<OrbitShell>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if self.panels.contains_key(tab) {
            return;
        }
        let resources_store = self.resources_store.clone();
        let search_filter_store = self.search_filter_store.clone();
        let panel = cx.new(|cx| {
            WorkspaceDockPanel::new(
                tab.clone(),
                shell,
                resources_store,
                search_filter_store,
                window,
                cx,
            )
        });
        self.panels.insert(tab.clone(), panel);
    }

    fn prune_stale_state(&mut self) {
        let live_panes = self.tree.pane_ids();
        self.pane_ui.retain(|id, _| live_panes.contains(id));
        for id in &live_panes {
            self.pane_ui.entry(*id).or_default();
        }
        self.focused_pane = self.tree.reconcile_focused_pane(self.focused_pane);
        if let Some(picker_id) = self.picker_pane
            && !live_panes.contains(&picker_id)
        {
            self.picker_pane = self.focused_pane;
        }
        if let Some(split) = self.pending_split
            && !live_panes.contains(&split.anchor_pane)
        {
            self.pending_split = None;
        }
        if let Some((preview_pane, _)) = self.pane_drop_preview
            && !live_panes.contains(&preview_pane)
        {
            self.pane_drop_preview = None;
        }
    }

    pub fn open_or_focus_tab(
        &mut self,
        tab: &WorkspaceTab,
        shell: WeakEntity<OrbitShell>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(existing_pane) = self.tree.select_tab(tab) {
            self.pending_split = None;
            self.ensure_panel(tab, shell, window, cx);
            self.focused_pane = Some(existing_pane);
            if let Some(ui) = self.pane_ui.get_mut(&existing_pane) {
                ui.pending_scroll_to_active = true;
            }
            return;
        }

        self.ensure_panel(tab, shell, window, cx);
        let pane_id = if let Some(split) = self.pending_split.take() {
            self.tree
                .split_pane_with_new_tab(split.anchor_pane, split.direction, tab.clone())
        } else {
            let target = self.tree.reconcile_focused_pane(self.focused_pane);
            self.tree.add_tab_to_pane(target, tab.clone())
        };
        self.focused_pane = Some(pane_id);
        self.prune_stale_state();
        if let Some(ui) = self.pane_ui.get_mut(&pane_id) {
            ui.pending_scroll_to_active = true;
        }
    }

    pub fn focus_tab(&mut self, tab: &WorkspaceTab) -> bool {
        self.pending_split = None;
        let Some(pane_id) = self.tree.select_tab(tab) else {
            return false;
        };
        let changed = self.focused_pane != Some(pane_id);
        self.focused_pane = Some(pane_id);
        if let Some(ui) = self.pane_ui.get_mut(&pane_id) {
            ui.pending_scroll_to_active = true;
        }
        changed
    }

    pub fn focus_pane(&mut self, pane_id: PaneId) -> Option<WorkspaceTab> {
        let leaf = self.tree.find_pane(pane_id)?;
        let active = leaf.active_tab().cloned();
        self.focused_pane = Some(pane_id);
        active
    }

    pub fn remove_tabs(&mut self, tabs: &[WorkspaceTab]) {
        for tab in tabs {
            self.tree.remove_tab(tab);
            self.panels.remove(tab);
        }
        self.prune_stale_state();
    }

    pub fn split_pane(&mut self, pane_id: Option<PaneId>, direction: SplitDirection) -> SplitOutcome {
        let Some(target_pane) = pane_id
            .filter(|id| self.tree.find_pane(*id).is_some())
            .or_else(|| self.tree.reconcile_focused_pane(self.focused_pane))
        else {
            return SplitOutcome::Unavailable;
        };

        if !self.tree.can_split_pane(target_pane) {
            self.pending_split = Some(PendingSplitTarget {
                anchor_pane: target_pane,
                direction,
            });
            self.picker_pane = Some(target_pane);
            return SplitOutcome::NeedsTabPicker;
        }

        self.pending_split = None;
        let Some(new_pane_id) = self.tree.split_pane_moving_active(target_pane, direction) else {
            return SplitOutcome::Unavailable;
        };
        self.focused_pane = Some(new_pane_id);
        self.prune_stale_state();
        SplitOutcome::SplitCreated
    }

    pub fn set_pane_drag_start(&mut self, pane_id: PaneId, index: usize) {
        if let Some(ui) = self.pane_ui.get_mut(&pane_id) {
            ui.dragging_index = Some(index);
            ui.drop_target = None;
        }
    }

    pub fn update_pane_drop_target(
        &mut self,
        pane_id: PaneId,
        hover_index: usize,
        pos: TabDropPosition,
    ) -> bool {
        let Some(tab_count) = self.tree.find_pane(pane_id).map(|leaf| leaf.tabs.len()) else {
            return false;
        };
        let Some(ui) = self.pane_ui.get_mut(&pane_id) else {
            return false;
        };
        let next = ui
            .dragging_index
            .and_then(|from| resolve_tab_drop_target(from, hover_index, pos, tab_count));
        if ui.drop_target == next {
            return false;
        }
        ui.drop_target = next;
        true
    }

    pub fn clear_pane_drop_target(&mut self, pane_id: PaneId) -> bool {
        let Some(ui) = self.pane_ui.get_mut(&pane_id) else {
            return false;
        };
        ui.drop_target.take().is_some()
    }

    pub fn update_pane_drop_preview(&mut self, pane_id: PaneId, zone: Option<PaneDropZone>) -> bool {
        let next = zone.map(|z| (pane_id, z));
        if self.pane_drop_preview == next {
            return false;
        }
        // Only clear when clearing the pane that owns the current preview.
        if next.is_none()
            && self
                .pane_drop_preview
                .is_some_and(|(current_pane, _)| current_pane != pane_id)
        {
            return false;
        }
        self.pane_drop_preview = next;
        true
    }

    pub fn clear_all_drag_state(&mut self) {
        self.pane_drop_preview = None;
        for ui in self.pane_ui.values_mut() {
            ui.dragging_index = None;
            ui.drop_target = None;
        }
    }

    pub fn move_tab_to_pane_zone(
        &mut self,
        tab: &WorkspaceTab,
        target_pane: PaneId,
        zone: PaneDropZone,
    ) -> Option<(Vec<WorkspaceTab>, PaneId)> {
        self.clear_all_drag_state();
        let dest_pane = self.tree.move_tab_to_pane_zone(tab, target_pane, zone)?;
        self.focused_pane = Some(dest_pane);
        self.pending_split = None;
        self.prune_stale_state();
        if let Some(ui) = self.pane_ui.get_mut(&dest_pane) {
            ui.pending_scroll_to_active = true;
        }
        Some((self.tree.all_tabs_in_tree_order(), dest_pane))
    }

    pub fn reorder_pane_tab(
        &mut self,
        pane_id: PaneId,
        from_idx: usize,
        hover_idx: usize,
        pos: TabDropPosition,
    ) -> Option<(Vec<WorkspaceTab>, Option<WorkspaceTab>)> {
        if let Some(ui) = self.pane_ui.get_mut(&pane_id) {
            ui.dragging_index = None;
            ui.drop_target = None;
        }
        if !self.tree.reorder_tab_in_pane(pane_id, from_idx, hover_idx, pos) {
            return None;
        }
        let ordered = self.tree.all_tabs_in_tree_order();
        let active = self
            .focused_pane
            .and_then(|id| self.tree.find_pane(id))
            .and_then(|leaf| leaf.active_tab().cloned())
            .or_else(|| ordered.first().cloned());
        Some((ordered, active))
    }

    pub fn close_targets_for_scope(
        &self,
        pane_id: Option<PaneId>,
        target_tab: &WorkspaceTab,
        scope: PaneCloseScope,
    ) -> Vec<WorkspaceTab> {
        let Some(target) = pane_id.or_else(|| self.tree.reconcile_focused_pane(self.focused_pane))
        else {
            return Vec::new();
        };
        self.tree.close_targets_for_scope(target, target_tab, scope)
    }

    pub fn visible_views(&self) -> Vec<WorkspaceView> {
        self.tree.visible_views()
    }

    pub fn visible_tabs(&self) -> Vec<WorkspaceTab> {
        self.tree.visible_tabs()
    }

    pub fn render(
        &mut self,
        shell: &Entity<OrbitShell>,
        dirty_tabs: &[WorkspaceTab],
        picker: &PanePickerRenderContext<'_>,
        theme: &OrbitTheme,
    ) -> AnyElement {
        let Some(root) = self.tree.root().cloned() else {
            return div().size_full().into_any_element();
        };
        let pane_count = self.tree.pane_count();
        let focused_pane = self.tree.reconcile_focused_pane(self.focused_pane);
        self.focused_pane = focused_pane;
        let active_picker_pane = self.picker_pane.or(focused_pane);

        self.render_node(
            &root,
            pane_count,
            focused_pane,
            active_picker_pane,
            shell,
            dirty_tabs,
            picker,
            theme,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn render_node(
        &mut self,
        node: &SplitNode,
        pane_count: usize,
        focused_pane: Option<PaneId>,
        active_picker_pane: Option<PaneId>,
        shell: &Entity<OrbitShell>,
        dirty_tabs: &[WorkspaceTab],
        picker: &PanePickerRenderContext<'_>,
        theme: &OrbitTheme,
    ) -> AnyElement {
        match node {
            SplitNode::Leaf(leaf) => self.render_leaf(
                leaf.id,
                &leaf.tabs,
                leaf.active_tab(),
                pane_count,
                focused_pane == Some(leaf.id),
                active_picker_pane == Some(leaf.id),
                shell,
                dirty_tabs,
                picker,
                theme,
            ),
            SplitNode::Split { id, axis, children } => {
                let group_id = SharedString::from(format!("orbit-split-{}-{}", self.cluster_id, id.0));
                let mut group = match axis {
                    SplitAxis::Horizontal => h_resizable(group_id),
                    SplitAxis::Vertical => v_resizable(group_id),
                };
                for child in children {
                    let child_el = self.render_node(
                        child,
                        pane_count,
                        focused_pane,
                        active_picker_pane,
                        shell,
                        dirty_tabs,
                        picker,
                        theme,
                    );
                    group = group.child(resizable_panel().child(child_el));
                }
                group.into_any_element()
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_leaf(
        &mut self,
        pane_id: PaneId,
        tabs: &[WorkspaceTab],
        active_tab: Option<&WorkspaceTab>,
        pane_count: usize,
        is_focused: bool,
        is_picker_anchor: bool,
        shell: &Entity<OrbitShell>,
        dirty_tabs: &[WorkspaceTab],
        picker: &PanePickerRenderContext<'_>,
        theme: &OrbitTheme,
    ) -> AnyElement {
        let ui = self.pane_ui.entry(pane_id).or_default();
        if ui.pending_scroll_to_active {
            if let Some(active) = active_tab
                && let Some(idx) = tabs.iter().position(|t| t == active)
            {
                ui.scroll_handle.scroll_to_item(idx);
            }
            ui.pending_scroll_to_active = false;
        }
        let scroll_handle = ui.scroll_handle.clone();
        let dragging_index = ui.dragging_index;
        let drop_target = ui.drop_target;

        let id_prefix = format!("dock-pane-{}", pane_id.0);

        let select_e = shell.clone();
        let close_e = shell.clone();
        let menu_e = shell.clone();
        let drag_start_e = shell.clone();
        let drag_move_e = shell.clone();
        let drag_leave_e = shell.clone();
        let drop_e = shell.clone();
        let toggle_picker_e = shell.clone();

        let callbacks = TabBarCallbacks {
            on_select: Rc::new(move |tab, _window, cx| {
                select_e.update(cx, |s, cx| {
                    s.select_dock_pane_tab(pane_id, tab, cx);
                });
            }),
            on_close: Rc::new(move |tab, _window, cx| {
                close_e.update(cx, |s, cx| {
                    s.close_tab(tab, cx);
                });
            }),
            on_context_menu: Rc::new(move |tab, _index, position, window, cx| {
                menu_e.update(cx, |s, cx| {
                    s.open_pane_tab_context_menu(pane_id, tab, position, window, cx);
                });
            }),
            on_drag_start: Rc::new(move |index, _window, cx| {
                drag_start_e.update(cx, |s, cx| {
                    s.set_dock_pane_drag_start(pane_id, index, cx);
                });
            }),
            on_drag_move: Rc::new(move |hover_idx, pos, _window, cx| {
                drag_move_e.update(cx, |s, cx| {
                    s.update_dock_pane_drop_target(pane_id, hover_idx, pos, cx);
                });
            }),
            on_drag_leave: Rc::new(move |_window, cx| {
                drag_leave_e.update(cx, |s, cx| {
                    s.clear_dock_pane_drop_target(pane_id, cx);
                });
            }),
            on_drop: Rc::new(move |from_idx, hover_idx, pos, _window, cx| {
                drop_e.update(cx, |s, cx| {
                    s.reorder_dock_pane_tab(pane_id, from_idx, hover_idx, pos, cx);
                });
            }),
            on_toggle_picker: Rc::new(move |window, cx| {
                toggle_picker_e.update(cx, |s, cx| {
                    s.open_picker_for_pane(pane_id, window, cx);
                });
            }),
        };

        let open_change_e = shell.clone();
        let select_view_e = shell.clone();
        let cancel_e = shell.clone();
        let picker_popover = Some(TabPickerPopoverProps {
            open: picker.picker_open && is_picker_anchor,
            command_state: picker.command_state,
            views: picker.views.clone(),
            on_open_change: Rc::new(move |open, window, cx| {
                let open = *open;
                open_change_e.update(cx, |s, cx| {
                    if open {
                        s.open_picker_for_pane(pane_id, window, cx);
                    } else {
                        s.close_picker_and_restore_focus(true, window, cx);
                    }
                });
            }),
            on_select_view: Rc::new(move |view, window, cx| {
                select_view_e.update(cx, |s, cx| {
                    s.select_picker_view(view, window, cx);
                });
            }),
            on_cancel: Rc::new(move |window, cx| {
                cancel_e.update(cx, |s, cx| {
                    s.close_picker_and_restore_focus(true, window, cx);
                });
            }),
        });

        let split_right_e = shell.clone();
        let split_down_e = shell.clone();
        let split_actions = Some((
            Rc::new(move |window: &mut Window, cx: &mut App| {
                split_right_e.update(cx, |s, cx| {
                    s.split_dock_pane(Some(pane_id), SplitDirection::Right, window, cx);
                });
            }) as Rc<dyn Fn(&mut Window, &mut App)>,
            Rc::new(move |window: &mut Window, cx: &mut App| {
                split_down_e.update(cx, |s, cx| {
                    s.split_dock_pane(Some(pane_id), SplitDirection::Down, window, cx);
                });
            }) as Rc<dyn Fn(&mut Window, &mut App)>,
        ));

        let tab_bar = render_pane_tab_bar(
            PaneTabBarOptions {
                id_prefix: &id_prefix,
                pane_id: Some(pane_id.0),
                is_focused_pane: is_focused,
                dim_when_unfocused: pane_count >= 2,
                open_tabs: tabs,
                active_tab,
                dirty_tabs,
                dragging_index,
                drop_target,
                scroll_handle: &scroll_handle,
                split_actions,
            },
            theme,
            callbacks,
            picker_popover,
        );

        let body: AnyElement = active_tab
            .and_then(|tab| self.panels.get(tab).cloned())
            .map(|panel| panel.into_any_element())
            .unwrap_or_else(|| div().flex_1().size_full().into_any_element());

        let preview_zone = self
            .pane_drop_preview
            .and_then(|(id, zone)| (id == pane_id).then_some(zone));

        let focus_e = shell.clone();
        let drag_move_body_e = shell.clone();
        let drop_body_e = shell.clone();
        let drop_overlay = preview_zone.map(|zone| {
            let mut overlay = div()
                .absolute()
                .bg(theme.accent.accent.opacity(0.14))
                .border_2()
                .border_color(theme.accent.accent.opacity(0.75))
                .rounded(theme.style.radius_control);
            overlay = match zone {
                PaneDropZone::Left => overlay.top_0().bottom_0().left_0().w(gpui::relative(0.5)),
                PaneDropZone::Right => overlay.top_0().bottom_0().right_0().w(gpui::relative(0.5)),
                PaneDropZone::Top => overlay.top_0().left_0().right_0().h(gpui::relative(0.5)),
                PaneDropZone::Bottom => overlay.bottom_0().left_0().right_0().h(gpui::relative(0.5)),
                PaneDropZone::Center => overlay.inset_0(),
            };
            overlay
        });

        div()
            .id(SharedString::from(format!("orbit-pane-shell-{}", pane_id.0)))
            .size_full()
            .min_h(px(0.0))
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, move |_, _window, cx| {
                focus_e.update(cx, |s, cx| {
                    s.focus_dock_pane(pane_id, cx);
                });
            })
            .child(tab_bar)
            .child(
                div()
                    .id(SharedString::from(format!("orbit-pane-body-{}", pane_id.0)))
                    .relative()
                    .flex_1()
                    .min_h(px(0.0))
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .on_drag_move::<DraggedWorkspaceTab>(move |event, _window, cx| {
                        let tab = event.drag(cx).tab.clone();
                        let next_zone = if event.bounds.contains(&event.event.position) {
                            Some(resolve_pane_drop_zone(
                                f32::from(event.event.position.x),
                                f32::from(event.event.position.y),
                                f32::from(event.bounds.left()),
                                f32::from(event.bounds.top()),
                                f32::from(event.bounds.size.width),
                                f32::from(event.bounds.size.height),
                            ))
                        } else {
                            None
                        };
                        drag_move_body_e.update(cx, |s, cx| {
                            s.update_pane_drop_preview(pane_id, &tab, next_zone, cx);
                        });
                    })
                    .on_drop::<DraggedWorkspaceTab>(move |dragged, _window, cx| {
                        let tab = dragged.tab.clone();
                        drop_body_e.update(cx, |s, cx| {
                            s.drop_tab_on_pane_zone(pane_id, tab, cx);
                        });
                    })
                    .child(body)
                    .when_some(drop_overlay, |el, overlay| el.child(overlay)),
            )
            .into_any_element()
    }
}
