use std::collections::HashMap;

use gpui::{
    Context,
    FocusHandle, Window, };
use orbit_core::config::OrbitConfig;
use tokio::sync::mpsc;

use crate::bridge::{ClusterBridge, start_cluster_bridge};
use crate::components::{
    ActionToastState, ActiveShellDrawer, AddClusterInputs,
    CommandPaletteState,
    ConfirmDialogState, ContextMenuState, InlineEditState,
    NotificationCenterState, PortForwardInputs,
    PortForwardModalState, ResourceDrawerState,
    WorkloadActionModalState, clear_text_input, create_text_input_state,
};
use crate::navigation::{
    EditTabTarget, LogsTabTarget, SidebarLayoutState,
};
use crate::shell::coordinator::*;
use crate::shell::dialog::ActiveShellDialog;
use crate::state::{
    AddClusterModalState, ClusterBridgeCommand,
    ClusterBridgeEvent, ClusterSwitcherState, WorkspaceResourcesState, WorkspaceTabsState,
};
use crate::theme::{OrbitTheme, ThemeMode, sync_native_titlebar_appearance};
use super::*;

pub struct OrbitShell {
    pub(crate) state: ClusterSwitcherState,
    pub(crate) sidebar: SidebarLayoutState,
    pub(crate) resources: WorkspaceResourcesState,
    pub(crate) drawer: ResourceDrawerState,
    pub(crate) tabs: WorkspaceTabsState,
    pub(crate) log_tabs: HashMap<LogsTabTarget, views::logs::LogViewerState>,
    pub(crate) next_log_stream_id: u64,
    pub(crate) edit_tabs: HashMap<EditTabTarget, views::edit::EditTabEntry>,
    pub(crate) next_edit_request_id: u64,
    pub(crate) pending_edit_close: Option<(views::edit::PendingCloseTabsAction, ConfirmDialogState)>,
    pub(crate) pending_stop_all_port_forwards: Option<ConfirmDialogState>,
    pub(crate) focus_handle: FocusHandle,
    pub(crate) namespace_search_input: gpui::Entity<gpui::component::input::InputState>,
    pub(crate) picker_search_input: gpui::Entity<gpui::component::input::InputState>,
    pub(crate) inline_edit: InlineEditState,
    pub(crate) inline_edit_input: gpui::Entity<gpui::component::input::InputState>,
    pub(crate) suppress_inline_edit_blur: std::rc::Rc<std::cell::Cell<bool>>,
    pub(crate) log_search_focus: FocusHandle,
    pub(crate) _search_input_subscriptions: Vec<gpui::Subscription>,
    pub(crate) command_palette: CommandPaletteState,
    pub(crate) command_palette_input: gpui::Entity<gpui::component::input::InputState>,
    pub(crate) command_tx: mpsc::UnboundedSender<ClusterBridgeCommand>,
    pub(crate) enable_experience_features: bool,
    pub(crate) resolved_system_is_dark: bool,
    pub(crate) settings_error: Option<String>,
    pub(crate) settings_dropdown: views::settings::SettingsDropdownState,
    pub(crate) context_menu: ContextMenuState,
    pub(crate) add_cluster: AddClusterModalState,
    pub(crate) add_cluster_inputs: Option<AddClusterInputs>,
    pub(crate) add_cluster_subscriptions: Vec<gpui::Subscription>,
    pub(crate) workload_action_modal: WorkloadActionModalState,
    pub(crate) port_forward_modal: Option<PortForwardModalState>,
    pub(crate) port_forward_inputs: Option<PortForwardInputs>,
    pub(crate) port_forward_subscriptions: Vec<gpui::Subscription>,
    pub(crate) table_subscriptions: Vec<gpui::Subscription>,
    pub(crate) action_toast: ActionToastState,
    pub(crate) active_shell_drawer: ActiveShellDrawer,
    pub(crate) mounted_dialog: Option<ActiveShellDialog>,
    pub(crate) dialog_focus_handle: FocusHandle,
    pub(crate) notifications: NotificationCenterState,
    pub(crate) table_preferences: orbit_core::config::PersistedTablePreferences,
}

impl OrbitShell {
    pub const WINDOW_TITLE: &'static str = "Orbit";
    pub const DEFAULT_WIDTH: f32 = 1200.0;
    pub const DEFAULT_HEIGHT: f32 = 800.0;
    pub const TITLEBAR_HEIGHT: f32 = crate::components::TITLEBAR_HEIGHT;
    pub const FOOTER_HEIGHT: f32 = 26.0;

    pub const fn header_dropdown_top_offset() -> f32 {
        Self::TITLEBAR_HEIGHT + 4.0
    }

    pub const fn tab_picker_top_offset() -> f32 {
        Self::TITLEBAR_HEIGHT + crate::components::TAB_BAR_HEIGHT + 4.0
    }

    pub fn new(config: &OrbitConfig, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let ClusterBridge {
            command_tx,
            mut event_rx,
        } = start_cluster_bridge();

        cx.spawn(async move |this, cx| {
            let mut last_watch_flush = std::time::Instant::now()
                .checked_sub(FRAME_PACING_INTERVAL)
                .unwrap_or_else(std::time::Instant::now);

            while let Some(first_event) = event_rx.recv().await {
                let batch = drain_ready_events(&mut event_rx, first_event, MAX_EVENTS_PER_FRAME_BATCH);
                let mut summary = BatchApplySummary {
                    should_notify: false,
                    pure_watch_batch: true,
                };

                if this
                    .update(cx, |shell, cx| {
                        for event in batch {
                            if let ClusterBridgeEvent::ResourceWatchUpdated {
                                cluster_id,
                                generation,
                                payload,
                            } = event
                            {
                                let (outcome, follow_ups) = apply_resource_watch_update(
                                    &mut shell.resources,
                                    &cluster_id,
                                    generation,
                                    payload,
                                    shell.sidebar.active_view,
                                    shell.drawer.target.as_ref(),
                                );
                                for cmd in follow_ups {
                                    shell.dispatch_command(cmd);
                                }
                                if outcome.affects_active_ui {
                                    summary.should_notify = true;
                                }
                                continue;
                            }

                            if matches!(
                                event,
                                ClusterBridgeEvent::LogLinesBatch { .. }
                                    | ClusterBridgeEvent::LogLinesReceived { .. }
                            ) {
                                let outcome = apply_log_bridge_event(
                                    &mut shell.log_tabs,
                                    shell.state.active_cluster_id.as_deref(),
                                    &event,
                                );
                                if log_event_affects_active_tab(
                                    shell.tabs.active_tab().as_ref(),
                                    &outcome,
                                ) {
                                    summary.should_notify = true;
                                }
                                continue;
                            }

                            summary.pure_watch_batch = false;
                            summary.should_notify = true;

                            if let ClusterBridgeEvent::SettingsSaveFailed { ref message } = event {
                                shell.settings_error = Some(message.clone());
                            }
                            if let Some((severity, title, message)) =
                                notification_from_bridge_event(&event)
                            {
                                shell.record_notification(severity, title, message);
                            }
                            apply_add_cluster_modal_event(&mut shell.add_cluster, &event);
                            if !shell.add_cluster.is_open && shell.add_cluster_inputs.is_some() {
                                shell.add_cluster_inputs = None;
                                shell.add_cluster_subscriptions.clear();
                            }
                            apply_drawer_lifecycle_for_event(&mut shell.drawer, &event);
                            if let Some((_, _, refresh_cmds)) =
                                apply_workload_action_event(
                                    shell.state.active_cluster_id.as_deref(),
                                    &mut shell.workload_action_modal,
                                    &mut shell.action_toast,
                                    &mut shell.drawer,
                                    &mut shell.resources,
                                    &event,
                                )
                            {
                                for cmd in refresh_cmds {
                                    shell.dispatch_command(cmd);
                                }
                            }
                            if matches!(
                                event,
                                ClusterBridgeEvent::ClusterConnected { .. }
                                    | ClusterBridgeEvent::ClusterDisconnected { .. }
                                    | ClusterBridgeEvent::ClusterUnreachable { .. }
                            ) {
                                let stop_cmds =
                                    clear_all_log_tabs_in_state(&mut shell.tabs, &mut shell.log_tabs);
                                for cmd in stop_cmds {
                                    shell.dispatch_command(cmd);
                                }
                                clear_all_edit_tabs_in_state(&mut shell.tabs, &mut shell.edit_tabs);
                                shell.pending_edit_close = None;
                                shell.pending_stop_all_port_forwards = None;
                            }
                            apply_log_bridge_event(
                                &mut shell.log_tabs,
                                shell.state.active_cluster_id.as_deref(),
                                &event,
                            );
                            if let Some((_, edit_cmds)) = apply_edit_bridge_event(
                                &mut shell.tabs,
                                &mut shell.edit_tabs,
                                &mut shell.resources,
                                &mut shell.drawer,
                                &mut shell.action_toast,
                                shell.state.active_cluster_id.as_deref(),
                                &event,
                            ) {
                                for cmd in edit_cmds {
                                    shell.dispatch_command(cmd);
                                }
                            }
                            if let Some((pf_cmds, _)) = apply_port_forward_event(
                                &mut shell.resources.port_forwards,
                                &mut shell.port_forward_modal,
                                &mut shell.action_toast,
                                &event,
                            ) {
                                if shell.port_forward_modal.is_none() {
                                    shell.close_port_forward_modal();
                                }
                                for cmd in pf_cmds {
                                    shell.dispatch_command(cmd);
                                }
                            }
                            let is_cluster_connected =
                                matches!(event, ClusterBridgeEvent::ClusterConnected { .. });
                            for cmd in apply_cluster_event_with_tabs(
                                &mut shell.state,
                                &mut shell.sidebar,
                                &mut shell.resources,
                                &mut shell.tabs,
                                event,
                            ) {
                                shell.dispatch_command(cmd);
                            }
                            if is_cluster_connected {
                                shell.hydrate_exemplar_tables();
                            }
                        }

                        if summary.should_notify {
                            shell.reconcile_drawer_target_exists();
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }

                if summary.should_notify {
                    if let Some(wait) =
                        should_pace_after_batch(summary, last_watch_flush.elapsed())
                    {
                        cx.background_executor().timer(wait).await;
                    }
                    last_watch_flush = std::time::Instant::now();
                }
            }
        })
        .detach();

        Self::new_inner(config, command_tx, window, cx)
    }

    #[cfg(test)]
    pub(crate) fn new_for_test(config: &OrbitConfig, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (command_tx, _event_rx) = tokio::sync::mpsc::unbounded_channel();
        Self::new_inner(config, command_tx, window, cx)
    }

    pub(crate) fn new_inner(
        config: &OrbitConfig,
        command_tx: tokio::sync::mpsc::UnboundedSender<ClusterBridgeCommand>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let appearance_entity = cx.entity().clone();
        window
            .observe_window_appearance(move |window, cx| {
                let appearance = window.appearance();
                let is_system_dark = ThemeMode::System.resolve_is_dark(appearance);
                appearance_entity.update(cx, |shell, _cx| {
                    shell.resolved_system_is_dark = is_system_dark;
                });
                let current = OrbitTheme::get(cx);
                if current.mode == ThemeMode::System {
                    let updated = current.with_window_appearance(appearance);
                    apply_theme(updated, window, cx);
                    window.refresh();
                }
                window.defer(cx, |window, cx| {
                    let theme = OrbitTheme::get(cx).clone();
                    sync_native_titlebar_appearance(window, &theme);
                });
            })
            .detach();

        let resolved_system_is_dark = ThemeMode::System.resolve_is_dark(window.appearance());

        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);

        let namespace_search_input =
            create_text_input_state("Filter namespaces...", window, cx);
        let namespace_sub = {
            use gpui::component::input::InputEvent;
            cx.subscribe_in(
                &namespace_search_input,
                window,
                |shell, input, event: &InputEvent, _window, cx| {
                    if let InputEvent::Change = event {
                        let query = input.read(cx).value().to_string();
                        shell.resources.namespaces.set_search_query(query);
                        cx.notify();
                    }
                },
            )
        };
        let picker_search_input = create_text_input_state(
            "Search views (e.g. Pods, Deployments, Nodes)...",
            window,
            cx,
        );
        let picker_sub = {
            use gpui::component::input::InputEvent;
            cx.subscribe_in(
                &picker_search_input,
                window,
                |shell, input, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => {
                        let query = input.read(cx).value().to_string();
                        shell.tabs.set_picker_query(query);
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => {
                        if let Some(view) = shell.tabs.confirm_picker_selection() {
                            clear_text_input(&shell.picker_search_input, window, cx);
                            shell.apply_focus_target(
                                focus_target_for_picker_transition(false),
                                window,
                                cx,
                            );
                            shell.select_workspace_view(view, cx);
                        }
                    }
                    InputEvent::Focus | InputEvent::Blur => {}
                },
            )
        };
        let inline_edit_input = create_text_input_state("", window, cx);
        let inline_edit_sub = {
            use gpui::component::input::InputEvent;
            cx.subscribe_in(
                &inline_edit_input,
                window,
                |shell, input, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => {
                        shell
                            .inline_edit
                            .update_draft(input.read(cx).value().to_string());
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => {
                        shell.commit_inline_edit(window, cx);
                    }
                    InputEvent::Blur => {
                        shell.cancel_inline_edit_on_blur(cx);
                    }
                    InputEvent::Focus => {}
                },
            )
        };

        let command_palette_input = create_text_input_state(
            "Search resources, views, clusters, namespaces, or actions...",
            window,
            cx,
        );
        let command_palette_sub = {
            use gpui::component::input::InputEvent;
            cx.subscribe_in(
                &command_palette_input,
                window,
                |shell, input, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => {
                        let query = input.read(cx).value().to_string();
                        shell.command_palette.set_query(query);
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => {
                        shell.execute_selected_command_palette_item(window, cx);
                    }
                    InputEvent::Focus | InputEvent::Blur => {}
                },
            )
        };

        let mut shell = Self {
            state: ClusterSwitcherState::new(),
            sidebar: SidebarLayoutState::new(),
            resources: WorkspaceResourcesState::from_config(config),
            drawer: ResourceDrawerState::default(),
            tabs: WorkspaceTabsState::from_config(config),
            log_tabs: HashMap::new(),
            next_log_stream_id: 1,
            edit_tabs: HashMap::new(),
            next_edit_request_id: 1,
            pending_edit_close: None,
            pending_stop_all_port_forwards: None,
            focus_handle,
            namespace_search_input,
            picker_search_input,
            inline_edit: InlineEditState::default(),
            inline_edit_input,
            suppress_inline_edit_blur: std::rc::Rc::new(std::cell::Cell::new(false)),
            log_search_focus: cx.focus_handle(),
            _search_input_subscriptions: vec![
                namespace_sub,
                picker_sub,
                inline_edit_sub,
                command_palette_sub,
            ],
            command_palette: CommandPaletteState::default(),
            command_palette_input,
            command_tx,
            enable_experience_features: config.enable_experience_features(),
            resolved_system_is_dark,
            settings_error: None,
            settings_dropdown: views::settings::SettingsDropdownState::default(),
            context_menu: ContextMenuState::new(),
            add_cluster: AddClusterModalState::default(),
            add_cluster_inputs: None,
            add_cluster_subscriptions: Vec::new(),
            workload_action_modal: WorkloadActionModalState::default(),
            port_forward_modal: None,
            port_forward_inputs: None,
            port_forward_subscriptions: Vec::new(),
            table_subscriptions: Vec::new(),
            action_toast: ActionToastState::default(),
            active_shell_drawer: ActiveShellDrawer::default(),
            mounted_dialog: None,
            dialog_focus_handle: cx.focus_handle(),
            notifications: NotificationCenterState::default(),
            table_preferences: config.table_preferences(),
        };
        shell.hydrate_exemplar_tables();
        shell
    }
}
