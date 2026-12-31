use std::collections::HashMap;

use gpui::{AppContext as _, Context, FocusHandle, Window};
use orbit_core::config::OrbitConfig;
use tokio::sync::mpsc;

use super::*;
use crate::bridge::{ClusterBridge, create_cluster_bridge_channels, spawn_cluster_bridge_thread};
use crate::components::{
    ActionToastState, ActiveShellDrawer, AddClusterInputs, CommandPaletteState, ConfirmDialogState,
    ContextMenuState, EditClusterInputs, InlineEditState, NotificationCenterState,
    PortForwardInputs, PortForwardModalState, ResourceDrawerState, WorkloadActionDialogState,
    WorkloadActionModalState, create_text_input_state,
};
use crate::navigation::{EditTabTarget, LogsTabTarget, SidebarLayoutState};
use crate::shell::coordinator::*;
use crate::shell::dialog::ActiveShellDialog;
use crate::state::{
    ACTIVE_CONTEXT_REMOVED_BANNER_ID, AddClusterModalState, AppUpdateState, ClusterBridgeCommand,
    ClusterBridgeEvent, ClusterSwitcherState, DrawerStore, EditClusterModalState,
    KUBECONFIG_ERROR_BANNER_ID, OptimisticSettingsState, OrbitSettingsState, ResourcesStore,
    SearchFilterStore, SettingsSaveTarget, TerminalStore, WatchResourceKind, WorkspaceBannerState,
    WorkspaceResourcesState, WorkspaceTabsState, active_context_removed_banner,
    kubeconfig_error_banner,
};
use crate::theme::{OrbitTheme, ThemeMode, ThemePreset, sync_native_titlebar_appearance};

pub(crate) struct NamespaceSearchInputEntry {
    pub(crate) input: gpui::Entity<orbit_ui::InputState>,
    pub(crate) _subscription: gpui::Subscription,
}

pub(crate) struct CachedClusterWorkspace {
    pub(crate) resources: WorkspaceResourcesState,
    pub(crate) log_tabs: HashMap<LogsTabTarget, views::logs::LogViewerState>,
    pub(crate) edit_tabs: HashMap<EditTabTarget, views::edit::EditTabEntry>,
    pub(crate) drawer: ResourceDrawerState,
    pub(crate) active_view: crate::navigation::WorkspaceView,
}

pub struct OrbitShell {
    pub(crate) state: ClusterSwitcherState,
    pub(crate) sidebar: SidebarLayoutState,
    pub(crate) resources: WorkspaceResourcesState,
    pub(crate) cached_clusters: HashMap<String, CachedClusterWorkspace>,
    pub(crate) banners: WorkspaceBannerState,
    pub(crate) app_update: AppUpdateState,
    pub(crate) drawer: ResourceDrawerState,
    pub(crate) tabs: WorkspaceTabsState,
    pub(crate) docks: HashMap<String, crate::shell::dock::ClusterDockWorkspace>,
    pub(crate) pending_dock_focus_tab: Option<crate::navigation::WorkspaceTab>,
    pub(crate) log_tabs: HashMap<LogsTabTarget, views::logs::LogViewerState>,
    pub(crate) next_log_stream_id: u64,
    pub(crate) edit_tabs: HashMap<EditTabTarget, views::edit::EditTabEntry>,
    pub(crate) next_edit_request_id: u64,
    pub(crate) pending_edit_close:
        Option<(views::edit::PendingCloseTabsAction, ConfirmDialogState)>,
    pub(crate) dry_run_diff_modal: Option<crate::components::DryRunDiffModalState>,
    pub(crate) rollback_diff_modal: Option<crate::components::RollbackDiffModalState>,
    pub(crate) node_drain_modal: Option<crate::components::NodeDrainModalState>,
    pub(crate) next_drain_id: u64,
    pub(crate) pending_stop_all_port_forwards: Option<ConfirmDialogState>,
    pub(crate) focus_handle: FocusHandle,
    pub(crate) namespace_search_inputs: HashMap<String, NamespaceSearchInputEntry>,
    pub(crate) picker_command_state: gpui::Entity<orbit_ui::CommandState>,
    pub(crate) inline_edit: InlineEditState,
    pub(crate) inline_edit_input: gpui::Entity<orbit_ui::InputState>,
    pub(crate) suppress_inline_edit_blur: std::rc::Rc<std::cell::Cell<bool>>,
    pub(crate) suppress_input_sync: std::rc::Rc<std::cell::Cell<bool>>,
    pub(crate) confirm_dialog_input: gpui::Entity<orbit_ui::InputState>,
    pub(crate) scale_modal_input: gpui::Entity<orbit_ui::InputState>,
    pub(crate) drain_grace_input: gpui::Entity<orbit_ui::InputState>,
    pub(crate) drain_timeout_input: gpui::Entity<orbit_ui::InputState>,
    pub(crate) table_search_input: gpui::Entity<orbit_ui::InputState>,
    pub(crate) log_search_input: gpui::Entity<orbit_ui::InputState>,
    pub(crate) port_forward_search_input: gpui::Entity<orbit_ui::InputState>,
    pub(crate) crd_sidebar_filter_input: gpui::Entity<orbit_ui::InputState>,
    pub(crate) _search_input_subscriptions: Vec<gpui::Subscription>,
    pub(crate) command_palette: CommandPaletteState,
    pub(crate) command_palette_input: gpui::Entity<orbit_ui::InputState>,
    pub(crate) command_tx: mpsc::UnboundedSender<ClusterBridgeCommand>,
    pub(crate) bridge_thread: std::sync::Arc<std::sync::Mutex<Option<std::thread::JoinHandle<()>>>>,
    pub(crate) settings: OrbitSettingsState,
    pub(crate) installed_font_names: Vec<String>,
    pub(crate) mono_font_scroll_handle: gpui::component::VirtualListScrollHandle,
    pub(crate) resolved_system_is_dark: bool,
    pub(crate) settings_open: bool,
    pub(crate) settings_error: Option<String>,
    pub(crate) optimistic_settings: OptimisticSettingsState,
    pub(crate) pending_theme_rollback: Option<ThemePreset>,
    pub(crate) pending_glass_rollback: Option<orbit_core::config::GlassPreferences>,
    pub(crate) overlay_state: gpui::Entity<orbit_ui::OverlayState>,
    pub(crate) _overlay_obs: gpui::Subscription,
    pub(crate) context_menu: ContextMenuState,
    pub(crate) add_cluster: AddClusterModalState,
    pub(crate) add_cluster_inputs: Option<AddClusterInputs>,
    pub(crate) add_cluster_subscriptions: Vec<gpui::Subscription>,
    pub(crate) edit_cluster: EditClusterModalState,
    pub(crate) edit_cluster_inputs: Option<EditClusterInputs>,
    pub(crate) edit_cluster_subscriptions: Vec<gpui::Subscription>,
    pub(crate) workload_action_modal: WorkloadActionModalState,
    pub(crate) safe_mode: crate::state::SafeModeState,
    pub(crate) port_forward_modal: Option<PortForwardModalState>,
    pub(crate) port_forward_inputs: Option<PortForwardInputs>,
    pub(crate) port_forward_subscriptions: Vec<gpui::Subscription>,
    pub(crate) table_subscriptions: Vec<gpui::Subscription>,
    pub(crate) action_toast: ActionToastState,
    pub(crate) active_shell_drawer: ActiveShellDrawer,
    pub(crate) mounted_dialog: Option<ActiveShellDialog>,
    pub(crate) dialog_mount_pending: bool,
    pub(crate) mounted_sheet: Option<crate::shell::sheet::ActiveShellSheet>,
    pub(crate) yaml_viewer_editor: Option<gpui::Entity<gpui::component::input::EditorState>>,
    pub(crate) yaml_viewer_synced_text: Option<String>,
    pub(crate) dialog_focus_handle: FocusHandle,
    pub(crate) terminal: gpui::Entity<TerminalStore>,
    pub(crate) drawer_store: gpui::Entity<DrawerStore>,
    pub(crate) search_filter_store: gpui::Entity<SearchFilterStore>,
    pub(crate) resources_store: gpui::Entity<ResourcesStore>,
    pub(crate) terminal_view: gpui::Entity<crate::shell::terminal_view::TerminalPanelView>,
    pub(crate) status_bar_view: gpui::Entity<crate::shell::status_bar::ShellStatusBarView>,
    pub(crate) terminal_focus_handle: FocusHandle,
    pub(crate) notifications: NotificationCenterState,
    pub(crate) table_preferences: orbit_core::config::PersistedTablePreferences,
    pub(crate) startup_timer: Option<StartupTimer>,
    pub(crate) frame_profiler: FrameTimeProfiler,
    pub(crate) root_render_count: u64,
    pub(crate) close_to_tray_flag: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub(crate) force_quit_flag: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub(crate) tray_available: bool,
    pub(crate) migration_welcome: crate::state::MigrationWelcomeState,
    pub(crate) whats_new: crate::state::WhatsNewState,
    pub(crate) install_channel: orbit_core::updater::InstallChannel,
    pub(crate) wallpaper_backdrop: Option<orbit_ui::WallpaperBackdrop>,
    pub(crate) wallpaper_load_attempted: bool,
    pub(crate) applied_glass_background: Option<orbit_ui::GlassBackgroundMode>,
}

impl OrbitShell {
    pub const WINDOW_TITLE: &'static str = "Orbit";
    pub const DEFAULT_WIDTH: f32 = 1200.0;
    pub const DEFAULT_HEIGHT: f32 = 800.0;
    pub const TITLEBAR_HEIGHT: f32 = crate::components::TITLEBAR_HEIGHT;

    pub const fn header_dropdown_top_offset() -> f32 {
        Self::TITLEBAR_HEIGHT + 4.0
    }

    pub const fn tab_picker_top_offset() -> f32 {
        Self::TITLEBAR_HEIGHT + crate::components::TAB_BAR_HEIGHT + 4.0
    }

    pub fn new(config: &OrbitConfig, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::new_with_startup_timer(config, None, window, cx)
    }

    pub fn new_with_startup_timer(
        config: &OrbitConfig,
        startup_timer: Option<StartupTimer>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (
            ClusterBridge {
                command_tx,
                mut event_rx,
            },
            bridge_endpoints,
        ) = create_cluster_bridge_channels();

        let bridge_thread = std::sync::Arc::new(std::sync::Mutex::new(None));
        let bridge_thread_for_defer = std::sync::Arc::clone(&bridge_thread);
        window.defer(cx, move |_window, _cx| {
            let handle = spawn_cluster_bridge_thread(bridge_endpoints);
            if let Ok(mut guard) = bridge_thread_for_defer.lock() {
                *guard = handle;
            }
        });

        cx.spawn(async move |this, cx| {
            let mut last_watch_flush = std::time::Instant::now()
                .checked_sub(FRAME_PACING_INTERVAL)
                .unwrap_or_else(std::time::Instant::now);

            while let Some(first_event) = event_rx.recv().await {
                let batch =
                    drain_ready_events(&mut event_rx, first_event, MAX_EVENTS_PER_FRAME_BATCH);
                let mut summary = BatchApplySummary {
                    should_notify: false,
                    pure_watch_batch: true,
                };

                if this
                    .update(cx, |shell, cx| {
                        let mut pending_notifications = PendingStoreNotifications::default();
                        for event in batch {
                            if let ClusterBridgeEvent::ResourceWatchUpdated {
                                cluster_id,
                                generation,
                                payload,
                            } = event
                            {
                                let is_active = shell.state.active_cluster_id.as_deref()
                                    == Some(cluster_id.as_str());
                                if !is_active {
                                    if let Some(cached) = shell.cached_clusters.get_mut(&cluster_id)
                                    {
                                        let _ = apply_resource_watch_update_for_views(
                                            &mut cached.resources,
                                            &cluster_id,
                                            generation,
                                            payload,
                                            &[cached.active_view],
                                            cached.drawer.target.as_ref(),
                                        );
                                    }
                                    continue;
                                }
                                let kind = payload.kind();
                                let namespaces_changed = kind == WatchResourceKind::Namespaces;
                                let visible_views = shell.visible_workspace_views(cx);
                                let (_outcome, follow_ups) = apply_resource_watch_update_for_views(
                                    &mut shell.resources,
                                    &cluster_id,
                                    generation,
                                    payload,
                                    &visible_views,
                                    shell.drawer.target.as_ref(),
                                );
                                for cmd in follow_ups {
                                    shell.dispatch_command(cmd);
                                }
                                pending_notifications.record_watch(kind, namespaces_changed);
                                if namespaces_changed {
                                    summary.should_notify = true;
                                }
                                continue;
                            }

                            if matches!(
                                event,
                                ClusterBridgeEvent::LogLinesBatch { .. }
                                    | ClusterBridgeEvent::LogLinesReceived { .. }
                            ) {
                                let event_cid = match &event {
                                    ClusterBridgeEvent::LogLinesBatch { cluster_id, .. }
                                    | ClusterBridgeEvent::LogLinesReceived { cluster_id, .. } => {
                                        cluster_id.as_str()
                                    }
                                    _ => "",
                                };
                                let is_active =
                                    shell.state.active_cluster_id.as_deref() == Some(event_cid);
                                if !is_active {
                                    if let Some(cached) = shell.cached_clusters.get_mut(event_cid) {
                                        apply_log_bridge_event(
                                            &mut cached.log_tabs,
                                            Some(event_cid),
                                            &event,
                                        );
                                    }
                                    continue;
                                }
                                let outcome = apply_log_bridge_event(
                                    &mut shell.log_tabs,
                                    shell.state.active_cluster_id.as_deref(),
                                    &event,
                                );
                                if let Some(target) = outcome.updated_target {
                                    pending_notifications.record_log_target(target);
                                }
                                continue;
                            }

                            if matches!(
                                event,
                                ClusterBridgeEvent::TerminalOutput { .. }
                                    | ClusterBridgeEvent::TerminalStarted { .. }
                                    | ClusterBridgeEvent::TerminalClosed { .. }
                                    | ClusterBridgeEvent::TerminalError { .. }
                            ) {
                                shell.handle_terminal_bridge_event(&event, cx);
                                continue;
                            }

                            if shell.state.is_stale_transition_event(&event) {
                                continue;
                            }

                            summary.pure_watch_batch = false;
                            summary.should_notify = true;

                            shell.apply_settings_bridge_event(&event, cx);
                            match &event {
                                ClusterBridgeEvent::AppUpdateDownloading { version } => {
                                    shell.app_update.set_downloading(version.clone());
                                }
                                ClusterBridgeEvent::AppUpdateReady { staged, .. } => {
                                    shell.app_update.set_staged(staged.clone());
                                }
                                ClusterBridgeEvent::AppUpdateUpToDate { .. } => {
                                    shell.app_update.set_up_to_date();
                                }
                                ClusterBridgeEvent::AppUpdateCheckFailed { message, manual } => {
                                    if *manual {
                                        shell.app_update.set_check_failed(message.clone());
                                    } else if shell.app_update.is_checking() {
                                        shell.app_update.reset_check_status();
                                    }
                                }
                                ClusterBridgeEvent::AppUpdateApplied => cx.quit(),
                                ClusterBridgeEvent::AppUpdateApplyFailed {
                                    binary_replaced,
                                    ..
                                } => {
                                    shell.app_update.apply_failed(*binary_replaced);
                                }
                                ClusterBridgeEvent::ReleaseNotesLoaded { request_seq, notes } => {
                                    shell.whats_new.apply_loaded(*request_seq, notes.clone());
                                }
                                ClusterBridgeEvent::ContextsLoaded {
                                    kubeconfig_error: Some(err),
                                    ..
                                } => {
                                    shell
                                        .banners
                                        .reset_session_dismissal(KUBECONFIG_ERROR_BANNER_ID);
                                    shell.banners.upsert(kubeconfig_error_banner(err.clone()));
                                }
                                ClusterBridgeEvent::ContextsLoaded {
                                    kubeconfig_error: None,
                                    ..
                                } => {
                                    shell.banners.remove(KUBECONFIG_ERROR_BANNER_ID);
                                }
                                ClusterBridgeEvent::ClusterConnected { .. }
                                | ClusterBridgeEvent::ClusterDisconnected { .. }
                                | ClusterBridgeEvent::ClusterAdded {
                                    switch_outcome: Some(_),
                                    ..
                                }
                                | ClusterBridgeEvent::ClusterUpdated(
                                    orbit_core::kubernetes::kubeconfig_import::UpdateClusterOutcome {
                                        reconnected: true,
                                        switch_outcome: Some(_),
                                        ..
                                    },
                                ) => {
                                    shell.banners.remove(ACTIVE_CONTEXT_REMOVED_BANNER_ID);
                                }
                                ClusterBridgeEvent::KubeconfigLiveSynced {
                                    active_context_name,
                                    active_context_removed,
                                    clear_kubeconfig_error,
                                    ..
                                } => {
                                    if *clear_kubeconfig_error {
                                        shell.banners.remove(KUBECONFIG_ERROR_BANNER_ID);
                                    }
                                    if shell.state.active_cluster_id.is_some()
                                        && shell.state.active_cluster_id.as_deref()
                                            == active_context_name.as_deref()
                                    {
                                        if *active_context_removed {
                                            let display_name = active_context_name
                                                .as_deref()
                                                .map(|id| shell.state.cluster_display_name(id))
                                                .unwrap_or_default();
                                            shell
                                                .banners
                                                .reset_session_dismissal(
                                                    ACTIVE_CONTEXT_REMOVED_BANNER_ID,
                                                );
                                            shell.banners.upsert(active_context_removed_banner(
                                                &display_name,
                                            ));
                                        } else {
                                            shell.banners.remove(ACTIVE_CONTEXT_REMOVED_BANNER_ID);
                                        }
                                    }
                                }
                                _ => {}
                            }
                            if let Some((severity, title, message)) =
                                live_sync_active_feedback(
                                    shell.state.active_cluster_id.as_deref(),
                                    &event,
                                )
                            {
                                match severity {
                                    crate::components::NotificationSeverity::Info => {
                                        shell.action_toast.show_info(title.clone(), message.clone());
                                    }
                                    crate::components::NotificationSeverity::Warning => {
                                        shell
                                            .action_toast
                                            .show_warning(title.clone(), message.clone());
                                    }
                                    _ => {}
                                }
                                shell.record_notification(severity, title, message);
                            } else if let Some((severity, title, message)) =
                                notification_from_bridge_event(&event)
                            {
                                shell.record_notification(severity, title, message);
                            }
                            apply_add_cluster_modal_event(&mut shell.add_cluster, &event);
                            if !shell.add_cluster.is_open && shell.add_cluster_inputs.is_some() {
                                shell.add_cluster_inputs = None;
                                shell.add_cluster_subscriptions.clear();
                            }
                            apply_edit_cluster_modal_event(&mut shell.edit_cluster, &event);
                            if !shell.edit_cluster.is_open && shell.edit_cluster_inputs.is_some() {
                                shell.edit_cluster_inputs = None;
                                shell.edit_cluster_subscriptions.clear();
                            }
                            apply_drawer_lifecycle_for_event(&mut shell.drawer, &event);
                            if let Some((_, _, refresh_cmds)) = apply_workload_action_event(
                                shell.state.active_cluster_id.as_deref(),
                                &mut shell.workload_action_modal,
                                &mut shell.action_toast,
                                &mut shell.drawer,
                                &mut shell.resources,
                                &event,
                            ) {
                                for cmd in refresh_cmds {
                                    shell.dispatch_command(cmd);
                                }
                            }
                            if let ClusterBridgeEvent::ClusterConnected {
                                evicted_cluster_id: Some(ref evicted_id),
                                ..
                            } = event
                            {
                                let evicted = evicted_id.clone();
                                shell.evict_cluster_workspace(&evicted, cx);
                            }
                            if let ClusterBridgeEvent::KubeconfigLiveSynced {
                                ref removed_background_clusters,
                                ref refreshed_background_clusters,
                                ..
                            } = event
                            {
                                for removed in removed_background_clusters {
                                    shell.evict_cluster_workspace(removed, cx);
                                }
                                for refreshed in refreshed_background_clusters {
                                    if let Some(cached) = shell.cached_clusters.get_mut(refreshed) {
                                        cached.resources.reset_all_for_disconnect();
                                    }
                                }
                            }
                            if let ClusterBridgeEvent::ClusterDisconnected {
                                previous_cluster_id: Some(ref prev_id),
                                ..
                            } = event
                            {
                                let prev = prev_id.clone();
                                shell.evict_cluster_workspace(&prev, cx);
                            }
                            if matches!(
                                event,
                                ClusterBridgeEvent::ClusterAdded {
                                    switch_outcome: Some(_),
                                    ..
                                } | ClusterBridgeEvent::ClusterUpdated(
                                    orbit_core::kubernetes::kubeconfig_import::UpdateClusterOutcome {
                                        reconnected: true,
                                        switch_outcome: Some(_),
                                        ..
                                    },
                                ) | ClusterBridgeEvent::ClusterUnreachable { .. }
                            ) {
                                let target_cid = match &event {
                                    ClusterBridgeEvent::ClusterAdded {
                                        switch_outcome: Some(o),
                                        ..
                                    }
                                    | ClusterBridgeEvent::ClusterUpdated(
                                        orbit_core::kubernetes::kubeconfig_import::UpdateClusterOutcome {
                                            switch_outcome: Some(o),
                                            ..
                                        },
                                    )
                                    | ClusterBridgeEvent::ClusterUnreachable { outcome: o, .. } => {
                                        Some(o.context_name.clone())
                                    }
                                    _ => None,
                                };
                                if let Some(ref cid) = target_cid {
                                    shell.evict_cluster_workspace(cid, cx);
                                }
                                let stop_cmds = clear_all_log_tabs_in_state(
                                    &mut shell.tabs,
                                    &mut shell.log_tabs,
                                );
                                for cmd in stop_cmds {
                                    shell.dispatch_command(cmd);
                                }
                                clear_all_edit_tabs_in_state(&mut shell.tabs, &mut shell.edit_tabs);
                                shell.pending_edit_close = None;
                                shell.dry_run_diff_modal = None;
                                shell.rollback_diff_modal = None;
                                if let Some(drain_id) = shell
                                    .node_drain_modal
                                    .take()
                                    .filter(|m| m.is_running())
                                    .and_then(|m| m.drain_id)
                                {
                                    shell.dispatch_command(
                                        ClusterBridgeCommand::CancelNodeDrain { drain_id },
                                    );
                                }
                                shell.pending_stop_all_port_forwards = None;
                            }
                            match &event {
                                ClusterBridgeEvent::DryRunPreviewReady {
                                    cluster_id,
                                    request_id,
                                    diff,
                                    ..
                                } if shell.state.active_cluster_id.as_deref()
                                    == Some(cluster_id.as_str()) =>
                                {
                                    if let Some(modal) = shell.dry_run_diff_modal.as_mut() {
                                        modal.apply_ready(*request_id, diff.clone());
                                    }
                                }
                                ClusterBridgeEvent::DryRunPreviewFailed {
                                    cluster_id,
                                    request_id,
                                    message,
                                    is_conflict,
                                    ..
                                } if shell.state.active_cluster_id.as_deref()
                                    == Some(cluster_id.as_str()) =>
                                {
                                    if let Some(modal) = shell.dry_run_diff_modal.as_mut() {
                                        modal.apply_failed(
                                            *request_id,
                                            message.clone(),
                                            *is_conflict,
                                        );
                                    }
                                }
                                ClusterBridgeEvent::RolloutHistoryLoaded {
                                    cluster_id,
                                    generation,
                                    kind,
                                    namespace,
                                    name,
                                    snapshot,
                                } => {
                                    shell.drawer.apply_rollout_history_loaded(
                                        cluster_id,
                                        *generation,
                                        kind,
                                        namespace,
                                        name,
                                        snapshot.clone(),
                                    );
                                }
                                ClusterBridgeEvent::RolloutHistoryLoadFailed {
                                    cluster_id,
                                    generation,
                                    kind,
                                    namespace,
                                    name,
                                    message,
                                } => {
                                    shell.drawer.apply_rollout_history_failed(
                                        cluster_id,
                                        *generation,
                                        kind,
                                        namespace,
                                        name,
                                        message.clone(),
                                    );
                                }
                                ClusterBridgeEvent::ResourceEventsLoaded {
                                    cluster_id,
                                    generation,
                                    events,
                                } => {
                                    shell.drawer.apply_events_loaded(
                                        cluster_id,
                                        *generation,
                                        events.clone(),
                                    );
                                }
                                ClusterBridgeEvent::ResourceEventsLoadFailed {
                                    cluster_id,
                                    generation,
                                    message,
                                } => {
                                    shell.drawer.apply_events_failed(
                                        cluster_id,
                                        *generation,
                                        message.clone(),
                                    );
                                }
                                ClusterBridgeEvent::ResourceContextLoaded {
                                    cluster_id,
                                    generation,
                                    kind,
                                    namespace,
                                    name,
                                    snapshot,
                                } => {
                                    shell.drawer.apply_context_loaded(
                                        cluster_id,
                                        *generation,
                                        kind,
                                        namespace,
                                        name,
                                        snapshot.clone(),
                                    );
                                }
                                ClusterBridgeEvent::ResourceContextLoadFailed {
                                    cluster_id,
                                    generation,
                                    kind,
                                    namespace,
                                    name,
                                    message,
                                } => {
                                    shell.drawer.apply_context_failed(
                                        cluster_id,
                                        *generation,
                                        kind,
                                        namespace,
                                        name,
                                        message.clone(),
                                    );
                                }
                                ClusterBridgeEvent::WorkloadActionSucceeded {
                                    cluster_id,
                                    action:
                                        crate::state::WorkloadActionKind::PauseRollout
                                        | crate::state::WorkloadActionKind::ResumeRollout
                                        | crate::state::WorkloadActionKind::Rollback,
                                    kind,
                                    namespace,
                                    name,
                                    ..
                                } if shell.state.active_cluster_id.as_deref()
                                    == Some(cluster_id.as_str()) =>
                                {
                                    if shell
                                        .rollback_diff_modal
                                        .as_ref()
                                        .is_some_and(|m| m.matches_target(kind, namespace, name))
                                    {
                                        shell.rollback_diff_modal = None;
                                    }
                                    let drawer_matches = shell.drawer.is_open
                                        && shell.drawer.target.as_ref().is_some_and(|t| {
                                            t.kind() == kind
                                                && t.namespace() == Some(namespace.as_str())
                                                && t.name() == name
                                        });
                                    if drawer_matches
                                        && let Some(cmd) = shell
                                            .drawer
                                            .retry_rollout_history(Some(cluster_id.as_str()))
                                    {
                                        shell.dispatch_command(cmd);
                                    }
                                }
                                ClusterBridgeEvent::WorkloadActionFailed {
                                    cluster_id,
                                    action: crate::state::WorkloadActionKind::Rollback,
                                    kind,
                                    namespace,
                                    name,
                                    message,
                                } if shell.state.active_cluster_id.as_deref()
                                    == Some(cluster_id.as_str()) =>
                                {
                                    if let Some(modal) = shell.rollback_diff_modal.as_mut()
                                        && modal.matches_target(kind, namespace, name)
                                    {
                                        modal.submitting = false;
                                        modal.error = Some(message.clone());
                                    }
                                }
                                ClusterBridgeEvent::NodeDrainProgress {
                                    cluster_id,
                                    drain_id,
                                    update,
                                    ..
                                } => {
                                    shell.handle_node_drain_progress(
                                        cluster_id,
                                        *drain_id,
                                        update,
                                        cx,
                                    );
                                }
                                ClusterBridgeEvent::NodeDrainFinished {
                                    cluster_id,
                                    drain_id,
                                    report,
                                } => {
                                    shell.handle_node_drain_finished(
                                        cluster_id,
                                        *drain_id,
                                        report,
                                        cx,
                                    );
                                }
                                _ => {}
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
                                matches!(&event, ClusterBridgeEvent::ClusterConnected { .. })
                                    || matches!(
                                        &event,
                                        ClusterBridgeEvent::ClusterAdded {
                                            switch_outcome: Some(outcome),
                                            ..
                                        }
                                        | ClusterBridgeEvent::ClusterUpdated(
                                            orbit_core::kubernetes::kubeconfig_import::UpdateClusterOutcome {
                                                reconnected: true,
                                                switch_outcome: Some(outcome),
                                                ..
                                            },
                                        ) if outcome.healthy
                                    );
                            let is_cluster_disconnected =
                                matches!(event, ClusterBridgeEvent::ClusterDisconnected { .. });
                            for cmd in apply_cluster_event_with_tabs(
                                &mut shell.state,
                                &mut shell.sidebar,
                                &mut shell.resources,
                                &mut shell.tabs,
                                event,
                            ) {
                                shell.dispatch_command(cmd);
                            }
                            let next_safe_mode_cluster = if matches!(
                                shell.state.connection_state,
                                crate::state::ClusterConnectionState::Disconnected
                                    | crate::state::ClusterConnectionState::Unreachable { .. }
                                    | crate::state::ClusterConnectionState::Error { .. }
                            ) {
                                None
                            } else {
                                shell.state.active_cluster_id.as_deref()
                            };
                            shell.safe_mode.on_cluster_changed(next_safe_mode_cluster);
                            if is_cluster_connected {
                                shell.hydrate_exemplar_tables();
                                if shell.migration_welcome.is_open() {
                                    shell.tabs.open_tab(
                                        crate::navigation::WorkspaceTab::MigrationWelcome,
                                    );
                                }
                                if shell.whats_new.is_open() {
                                    let version = shell.whats_new.current_version().to_string();
                                    shell
                                        .tabs
                                        .open_tab(crate::navigation::WorkspaceTab::WhatsNew(
                                            version,
                                        ));
                                }
                            } else if is_cluster_disconnected {
                                if shell.migration_welcome.is_open() {
                                    shell.tabs.activate_disconnected_session();
                                    shell.tabs.open_tab(
                                        crate::navigation::WorkspaceTab::MigrationWelcome,
                                    );
                                }
                                if shell.whats_new.is_open() {
                                    let version = shell.whats_new.current_version().to_string();
                                    shell.tabs.activate_disconnected_session();
                                    shell
                                        .tabs
                                        .open_tab(crate::navigation::WorkspaceTab::WhatsNew(
                                            version,
                                        ));
                                }
                            }
                        }

                        if !pending_notifications.is_empty() {
                            shell.resources_store.update(cx, |store, cx| {
                                for (kind, namespaces_changed) in pending_notifications.watch_kinds
                                {
                                    store.emit_watch_updated(kind, namespaces_changed, cx);
                                }
                                for target in pending_notifications.log_targets {
                                    store.emit_log_lines_updated(target, cx);
                                }
                            });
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
                    if let Some(wait) = should_pace_after_batch(summary, last_watch_flush.elapsed())
                    {
                        cx.background_executor().timer(wait).await;
                    }
                    last_watch_flush = std::time::Instant::now();
                }
            }
        })
        .detach();

        let mut shell = Self::new_inner(config, command_tx, startup_timer, window, cx);
        shell.bridge_thread = bridge_thread;
        if !shell.install_channel.is_store_managed()
            && config.auto_check_updates()
            && shell.app_update.begin_check()
        {
            shell.dispatch_command(ClusterBridgeCommand::CheckAppUpdate {
                current_version: env!("CARGO_PKG_VERSION").to_string(),
                manual: false,
            });
        }

        const OVERVIEW_TELEMETRY_POLL_INTERVAL: std::time::Duration =
            std::time::Duration::from_secs(15);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(OVERVIEW_TELEMETRY_POLL_INTERVAL)
                    .await;
                let keep_running = this
                    .update(cx, |shell, _cx| {
                        let connected = matches!(
                            shell.state.connection_state,
                            crate::state::ClusterConnectionState::Connected { .. }
                        );
                        let already_loading = shell.resources.overview.telemetry_status
                            == crate::state::OverviewLoadStatus::Loading;
                        if connected
                            && !already_loading
                            && shell.sidebar.active_view
                                == crate::navigation::WorkspaceView::Overview
                            && let Some(cmd) = shell.resources.overview.begin_telemetry_load()
                        {
                            shell.dispatch_command(cmd);
                        }
                    })
                    .is_ok();
                if !keep_running {
                    break;
                }
            }
        })
        .detach();

        shell
    }

    #[cfg(test)]
    pub(crate) fn new_for_test(
        config: &OrbitConfig,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (command_tx, _event_rx) = tokio::sync::mpsc::unbounded_channel();
        Self::new_inner(config, command_tx, None, window, cx)
    }

    #[cfg(test)]
    pub(crate) fn set_install_channel_for_test(
        &mut self,
        channel: orbit_core::updater::InstallChannel,
    ) {
        self.install_channel = channel;
    }

    #[cfg(test)]
    pub(crate) fn set_wallpaper_backdrop_for_test(
        &mut self,
        backdrop: Option<orbit_ui::WallpaperBackdrop>,
    ) {
        self.wallpaper_backdrop = backdrop;
        self.wallpaper_load_attempted = true;
        self.applied_glass_background = None;
    }

    pub(crate) fn new_inner(
        config: &OrbitConfig,
        command_tx: tokio::sync::mpsc::UnboundedSender<ClusterBridgeCommand>,
        startup_timer: Option<StartupTimer>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let appearance_entity = cx.entity().clone();
        window
            .observe_window_appearance(move |window, cx| {
                let appearance = window.appearance();
                let is_system_dark = ThemeMode::System.resolve_is_dark(appearance);
                let current = OrbitTheme::get(cx);
                let next_theme = (current.mode == ThemeMode::System)
                    .then(|| current.with_window_appearance(appearance));
                appearance_entity.update(cx, |shell, cx| {
                    shell.resolved_system_is_dark = is_system_dark;
                    if let Some(updated) = next_theme {
                        shell.apply_shell_theme(updated, window, cx);
                    }
                });
                window.defer(cx, |window, cx| {
                    let theme = OrbitTheme::get(cx).clone();
                    sync_native_titlebar_appearance(window, &theme);
                });
            })
            .detach();

        cx.observe_window_bounds(window, |_, _, cx| {
            if OrbitTheme::get(cx).glass_background == orbit_ui::GlassBackgroundMode::Wallpaper {
                cx.notify();
            }
        })
        .detach();

        let resolved_system_is_dark = ThemeMode::System.resolve_is_dark(window.appearance());

        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);

        let picker_command_state = cx.new(|cx| orbit_ui::CommandState::new(window, cx));
        let inline_edit_input = create_text_input_state("", window, cx);
        let inline_edit_sub = {
            use orbit_ui::InputEvent;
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

        let suppress_input_sync = std::rc::Rc::new(std::cell::Cell::new(false));
        let confirm_dialog_input = create_text_input_state("", window, cx);
        let confirm_dialog_sub = {
            use orbit_ui::InputEvent;
            let suppress = suppress_input_sync.clone();
            cx.subscribe_in(
                &confirm_dialog_input,
                window,
                move |shell, input, event: &InputEvent, _window, cx| match event {
                    InputEvent::Change => {
                        if suppress.get() {
                            return;
                        }
                        let value = input.read(cx).value().to_string();
                        if let Some((_, dialog)) = shell.pending_edit_close.as_mut() {
                            dialog.set_typed_confirmation(value);
                        } else if let Some(dialog) = shell.pending_stop_all_port_forwards.as_mut() {
                            dialog.set_typed_confirmation(value);
                        } else if let WorkloadActionDialogState::Confirm(confirm) =
                            &mut shell.workload_action_modal.dialog
                        {
                            confirm.dialog.set_typed_confirmation(value);
                        }
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => {
                        if shell
                            .pending_edit_close
                            .as_ref()
                            .is_some_and(|(_, d)| d.can_submit())
                        {
                            shell.confirm_pending_edit_close(cx);
                        } else if shell
                            .pending_stop_all_port_forwards
                            .as_ref()
                            .is_some_and(|d| d.can_submit())
                        {
                            shell.confirm_stop_all_port_forwards(cx);
                        } else if matches!(
                            &shell.workload_action_modal.dialog,
                            WorkloadActionDialogState::Confirm(c) if c.can_submit()
                        ) {
                            shell.submit_workload_action_modal(cx);
                        }
                    }
                    InputEvent::Focus | InputEvent::Blur => {}
                },
            )
        };

        let scale_modal_input = create_text_input_state("0", window, cx);
        let scale_modal_sub = {
            use orbit_ui::InputEvent;
            let suppress = suppress_input_sync.clone();
            cx.subscribe_in(
                &scale_modal_input,
                window,
                move |shell, input, event: &InputEvent, _window, cx| match event {
                    InputEvent::Change => {
                        if suppress.get() {
                            return;
                        }
                        if let WorkloadActionDialogState::Scale(scale) =
                            &mut shell.workload_action_modal.dialog
                        {
                            let value = input.read(cx).value().to_string();
                            scale.set_input_value(value);
                            cx.notify();
                        }
                    }
                    InputEvent::PressEnter { .. } => {
                        if matches!(
                            &shell.workload_action_modal.dialog,
                            WorkloadActionDialogState::Scale(s) if s.can_submit()
                        ) {
                            shell.submit_workload_action_modal(cx);
                        }
                    }
                    InputEvent::Focus | InputEvent::Blur => {}
                },
            )
        };
        let scale_modal_number_sub = {
            use orbit_ui::{NumberInputEvent, StepAction};
            cx.subscribe_in(
                &scale_modal_input,
                window,
                move |shell, input, event: &NumberInputEvent, window, cx| match event {
                    NumberInputEvent::Step(action) => {
                        let next_value = if let WorkloadActionDialogState::Scale(scale) =
                            &mut shell.workload_action_modal.dialog
                        {
                            if scale.submitting {
                                None
                            } else {
                                match action {
                                    StepAction::Increment => scale.increment(),
                                    StepAction::Decrement => scale.decrement(),
                                }
                                Some(scale.input_value.clone())
                            }
                        } else {
                            None
                        };
                        if let Some(value) = next_value {
                            crate::components::text_input::set_text_input_value(
                                input,
                                value,
                                Some(&shell.suppress_input_sync),
                                window,
                                cx,
                            );
                            cx.notify();
                        }
                    }
                },
            )
        };

        let drain_grace_input = create_text_input_state("", window, cx);
        let drain_grace_sub = {
            use orbit_ui::InputEvent;
            let suppress = suppress_input_sync.clone();
            cx.subscribe_in(
                &drain_grace_input,
                window,
                move |shell, input, event: &InputEvent, _window, cx| {
                    if let InputEvent::Change = event {
                        if suppress.get() {
                            return;
                        }
                        if let Some(modal) = shell.node_drain_modal.as_mut() {
                            modal.grace_period_input = input.read(cx).value().to_string();
                            modal.error = None;
                            cx.notify();
                        }
                    }
                },
            )
        };
        let drain_grace_number_sub = {
            use orbit_ui::{NumberInputEvent, StepAction};
            cx.subscribe_in(
                &drain_grace_input,
                window,
                move |shell, input, event: &NumberInputEvent, window, cx| {
                    let NumberInputEvent::Step(action) = event;
                    let next_value = shell.node_drain_modal.as_mut().and_then(|modal| {
                        if modal.is_running() {
                            return None;
                        }
                        let delta = match action {
                            StepAction::Increment => crate::components::DEFAULT_GRACE_STEP_SECS,
                            StepAction::Decrement => -crate::components::DEFAULT_GRACE_STEP_SECS,
                        };
                        modal.step_grace_period(delta);
                        Some(modal.grace_period_input.clone())
                    });
                    if let Some(value) = next_value {
                        crate::components::text_input::set_text_input_value(
                            input,
                            value,
                            Some(&shell.suppress_input_sync),
                            window,
                            cx,
                        );
                        cx.notify();
                    }
                },
            )
        };

        let drain_timeout_input = create_text_input_state(
            orbit_core::kubernetes::nodes::DEFAULT_DRAIN_TIMEOUT_SECS.to_string(),
            window,
            cx,
        );
        let drain_timeout_sub = {
            use orbit_ui::InputEvent;
            let suppress = suppress_input_sync.clone();
            cx.subscribe_in(
                &drain_timeout_input,
                window,
                move |shell, input, event: &InputEvent, _window, cx| {
                    if let InputEvent::Change = event {
                        if suppress.get() {
                            return;
                        }
                        if let Some(modal) = shell.node_drain_modal.as_mut() {
                            modal.timeout_input = input.read(cx).value().to_string();
                            modal.error = None;
                            cx.notify();
                        }
                    }
                },
            )
        };
        let drain_timeout_number_sub = {
            use orbit_ui::{NumberInputEvent, StepAction};
            cx.subscribe_in(
                &drain_timeout_input,
                window,
                move |shell, input, event: &NumberInputEvent, window, cx| {
                    let NumberInputEvent::Step(action) = event;
                    let next_value = shell.node_drain_modal.as_mut().and_then(|modal| {
                        if modal.is_running() {
                            return None;
                        }
                        let delta = match action {
                            StepAction::Increment => crate::components::DEFAULT_TIMEOUT_STEP_SECS,
                            StepAction::Decrement => -crate::components::DEFAULT_TIMEOUT_STEP_SECS,
                        };
                        modal.step_timeout(delta);
                        Some(modal.timeout_input.clone())
                    });
                    if let Some(value) = next_value {
                        crate::components::text_input::set_text_input_value(
                            input,
                            value,
                            Some(&shell.suppress_input_sync),
                            window,
                            cx,
                        );
                        cx.notify();
                    }
                },
            )
        };

        let table_search_input = create_text_input_state("Filter...", window, cx);
        let table_search_sub = {
            use orbit_ui::InputEvent;
            let suppress = suppress_input_sync.clone();
            cx.subscribe_in(
                &table_search_input,
                window,
                move |shell, input, event: &InputEvent, _window, cx| match event {
                    InputEvent::Change => {
                        if suppress.get() {
                            return;
                        }
                        let query = input.read(cx).value().to_string();
                        let active_view = shell.sidebar.active_view;
                        if let Some((table_id, table, _)) = shell.exemplar_table_mut(active_view) {
                            table.set_search_query(query);
                            let filters = table.to_persisted_filters();
                            shell.persist_cluster_table_filters(table_id, filters);
                            cx.notify();
                        }
                    }
                    InputEvent::Focus => {
                        let active_view = shell.sidebar.active_view;
                        if let Some((_, table, _)) = shell.exemplar_table_mut(active_view) {
                            table.filters.search_focused = true;
                            table.config_popover_open = false;
                            cx.notify();
                        }
                    }
                    InputEvent::Blur => {
                        let active_view = shell.sidebar.active_view;
                        if let Some((_, table, _)) = shell.exemplar_table_mut(active_view) {
                            table.filters.search_focused = false;
                            cx.notify();
                        }
                    }
                    InputEvent::PressEnter { .. } => {}
                },
            )
        };

        let log_search_input = create_text_input_state("Filter logs...", window, cx);
        let log_search_sub = {
            use orbit_ui::InputEvent;
            let suppress = suppress_input_sync.clone();
            cx.subscribe_in(
                &log_search_input,
                window,
                move |shell, input, event: &InputEvent, _window, cx| match event {
                    InputEvent::Change => {
                        if suppress.get() {
                            return;
                        }
                        if let Some(crate::navigation::WorkspaceTab::Logs(target)) =
                            shell.tabs.active_tab()
                            && let Some(log_state) = shell.log_tabs.get_mut(&target)
                        {
                            let query = input.read(cx).value().to_string();
                            log_state.set_search_query(query);
                            cx.notify();
                        }
                    }
                    InputEvent::PressEnter { shift, .. } => {
                        if let Some(crate::navigation::WorkspaceTab::Logs(target)) =
                            shell.tabs.active_tab()
                            && let Some(log_state) = shell.log_tabs.get_mut(&target)
                        {
                            if *shift {
                                log_state.prev_match();
                            } else {
                                log_state.next_match();
                            }
                            cx.notify();
                        }
                    }
                    InputEvent::Focus => {
                        if let Some(crate::navigation::WorkspaceTab::Logs(target)) =
                            shell.tabs.active_tab()
                            && let Some(log_state) = shell.log_tabs.get_mut(&target)
                        {
                            log_state.search_focused = true;
                            cx.notify();
                        }
                    }
                    InputEvent::Blur => {
                        if let Some(crate::navigation::WorkspaceTab::Logs(target)) =
                            shell.tabs.active_tab()
                            && let Some(log_state) = shell.log_tabs.get_mut(&target)
                        {
                            log_state.search_focused = false;
                            cx.notify();
                        }
                    }
                },
            )
        };

        let port_forward_search_input = create_text_input_state("Filter tunnels...", window, cx);
        let crd_sidebar_filter_input = create_text_input_state("Filter CRDs...", window, cx);
        let crd_sidebar_filter_sub = {
            use orbit_ui::InputEvent;
            let suppress = suppress_input_sync.clone();
            cx.subscribe_in(
                &crd_sidebar_filter_input,
                window,
                move |shell, input, event: &InputEvent, _window, cx| {
                    if let InputEvent::Change = event {
                        if suppress.get() {
                            return;
                        }
                        shell.resources.crds.sidebar_filter = input.read(cx).value().to_string();
                        cx.notify();
                    }
                },
            )
        };
        let port_forward_search_sub = {
            use orbit_ui::InputEvent;
            let suppress = suppress_input_sync.clone();
            cx.subscribe_in(
                &port_forward_search_input,
                window,
                move |shell, input, event: &InputEvent, _window, cx| match event {
                    InputEvent::Change => {
                        if suppress.get() {
                            return;
                        }
                        shell.resources.port_forwards.search_query =
                            input.read(cx).value().to_string();
                        cx.notify();
                    }
                    InputEvent::Focus => {
                        shell.resources.port_forwards.search_focused = true;
                        cx.notify();
                    }
                    InputEvent::Blur => {
                        shell.resources.port_forwards.search_focused = false;
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => {}
                },
            )
        };

        let command_palette_input = create_text_input_state(
            "Search resources, views, clusters, namespaces, or actions...",
            window,
            cx,
        );
        let command_palette_sub = {
            use orbit_ui::InputEvent;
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

        let terminal = cx.new(|_| TerminalStore::new());
        let drawer_store = cx.new(|_| DrawerStore::new());
        let search_filter_store = cx.new(|_| SearchFilterStore::new());
        let resources_store = cx.new(|_| ResourcesStore::new());
        let shell_weak = cx.entity().downgrade();
        let terminal_view = cx.new(|cx| {
            crate::shell::terminal_view::TerminalPanelView::new(
                shell_weak.clone(),
                terminal.clone(),
                cx,
            )
        });
        let status_bar_view = cx.new(|cx| {
            crate::shell::status_bar::ShellStatusBarView::new(shell_weak, terminal.clone(), cx)
        });
        let overlay_state = orbit_ui::OverlayState::attach(window, cx);
        let overlay_obs = cx.observe(&overlay_state, |_, _, cx| cx.notify());

        let mut shell = Self {
            state: ClusterSwitcherState::new(),
            sidebar: SidebarLayoutState::new(),
            resources: WorkspaceResourcesState::from_config(config),
            cached_clusters: HashMap::new(),
            banners: WorkspaceBannerState::from_persisted(config.dismissed_banners()),
            app_update: AppUpdateState::default(),
            drawer: ResourceDrawerState::default(),
            tabs: WorkspaceTabsState::from_config(config),
            docks: HashMap::new(),
            pending_dock_focus_tab: None,
            log_tabs: HashMap::new(),
            next_log_stream_id: 1,
            edit_tabs: HashMap::new(),
            next_edit_request_id: 1,
            pending_edit_close: None,
            dry_run_diff_modal: None,
            rollback_diff_modal: None,
            node_drain_modal: None,
            next_drain_id: 1,
            pending_stop_all_port_forwards: None,
            focus_handle,
            namespace_search_inputs: HashMap::new(),
            picker_command_state,
            inline_edit: InlineEditState::default(),
            inline_edit_input,
            suppress_inline_edit_blur: std::rc::Rc::new(std::cell::Cell::new(false)),
            suppress_input_sync,
            confirm_dialog_input,
            scale_modal_input,
            drain_grace_input,
            drain_timeout_input,
            table_search_input,
            log_search_input,
            port_forward_search_input,
            crd_sidebar_filter_input,
            _search_input_subscriptions: vec![
                crd_sidebar_filter_sub,
                inline_edit_sub,
                confirm_dialog_sub,
                scale_modal_sub,
                scale_modal_number_sub,
                drain_grace_sub,
                drain_grace_number_sub,
                drain_timeout_sub,
                drain_timeout_number_sub,
                table_search_sub,
                log_search_sub,
                port_forward_search_sub,
                command_palette_sub,
            ],
            command_palette: CommandPaletteState::default(),
            command_palette_input,
            command_tx,
            bridge_thread: std::sync::Arc::new(std::sync::Mutex::new(None)),
            settings: OrbitSettingsState::from_config(config),
            installed_font_names: cx.text_system().all_font_names(),
            mono_font_scroll_handle: gpui::component::VirtualListScrollHandle::new(),
            resolved_system_is_dark,
            settings_open: false,
            settings_error: None,
            optimistic_settings: OptimisticSettingsState::default(),
            pending_theme_rollback: None,
            pending_glass_rollback: None,
            overlay_state,
            _overlay_obs: overlay_obs,
            context_menu: ContextMenuState::new(),
            add_cluster: AddClusterModalState::default(),
            add_cluster_inputs: None,
            add_cluster_subscriptions: Vec::new(),
            edit_cluster: EditClusterModalState::default(),
            edit_cluster_inputs: None,
            edit_cluster_subscriptions: Vec::new(),
            workload_action_modal: WorkloadActionModalState::default(),
            safe_mode: crate::state::SafeModeState::default(),
            port_forward_modal: None,
            port_forward_inputs: None,
            port_forward_subscriptions: Vec::new(),
            table_subscriptions: Vec::new(),
            action_toast: {
                let mut toast = ActionToastState::default();
                toast.set_notification_preferences(config.notification_preferences_typed());
                toast
            },
            active_shell_drawer: ActiveShellDrawer::default(),
            mounted_dialog: None,
            dialog_mount_pending: false,
            mounted_sheet: None,
            yaml_viewer_editor: None,
            yaml_viewer_synced_text: None,
            dialog_focus_handle: cx.focus_handle(),
            terminal,
            drawer_store,
            search_filter_store,
            resources_store,
            terminal_view,
            status_bar_view,
            terminal_focus_handle: cx.focus_handle(),
            notifications: NotificationCenterState::default(),
            table_preferences: config.table_preferences(),
            startup_timer,
            frame_profiler: FrameTimeProfiler::from_env(),
            root_render_count: 0,
            close_to_tray_flag: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(
                config.close_to_tray(),
            )),
            force_quit_flag: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            tray_available: false,
            migration_welcome: crate::state::MigrationWelcomeState::default(),
            whats_new: crate::state::WhatsNewState::default(),
            install_channel: orbit_core::updater::detect_install_channel(),
            wallpaper_backdrop: None,
            wallpaper_load_attempted: false,
            applied_glass_background: None,
        };
        shell.hydrate_exemplar_tables();
        if orbit_ui::OrbitTheme::try_get(cx).is_none() {
            let orbit = OrbitTheme::get(cx).clone();
            crate::theme::ui_bridge::sync_ui_theme(&orbit, cx);
        }
        shell.sync_glass_backdrop(window, cx);
        shell
    }

    pub(crate) fn configure_tray_lifecycle(
        &mut self,
        close_to_tray_flag: std::sync::Arc<std::sync::atomic::AtomicBool>,
        force_quit_flag: std::sync::Arc<std::sync::atomic::AtomicBool>,
        tray_available: bool,
        autostart_status: Option<orbit_core::autostart::AutostartStatusSnapshot>,
    ) {
        self.close_to_tray_flag = close_to_tray_flag;
        self.force_quit_flag = force_quit_flag;
        self.tray_available = tray_available;
        self.settings.autostart_status = autostart_status;
    }

    pub(crate) fn configure_migration_welcome(
        &mut self,
        marker: Option<orbit_core::migration::MigrationMarker>,
        config: &OrbitConfig,
    ) {
        self.migration_welcome = crate::state::MigrationWelcomeState::from_startup(marker, config);
        if self.migration_welcome.is_open()
            && matches!(
                self.state.connection_state,
                crate::state::ClusterConnectionState::Disconnected
            )
        {
            self.tabs.activate_disconnected_session();
            self.tabs
                .open_tab(crate::navigation::WorkspaceTab::MigrationWelcome);
        }
    }

    pub(crate) fn configure_whats_new(&mut self, current_version: &str, config: &OrbitConfig) {
        let (state, silent_persist_version) = crate::state::WhatsNewState::from_startup(
            current_version,
            config,
            self.migration_welcome.is_open(),
        );
        self.whats_new = state;

        if let Some(version) = silent_persist_version {
            self.dispatch_command(ClusterBridgeCommand::SetLastSeenVersion { version });
        }

        if self.whats_new.is_open() {
            if matches!(
                self.state.connection_state,
                crate::state::ClusterConnectionState::Disconnected
            ) {
                self.tabs.activate_disconnected_session();
            }
            let version = self.whats_new.current_version().to_string();
            self.tabs
                .open_tab(crate::navigation::WorkspaceTab::WhatsNew(version.clone()));
            self.dispatch_command(ClusterBridgeCommand::FetchReleaseNotes {
                request_seq: self.whats_new.request_seq(),
                current_version: version,
                previous_version: self.whats_new.previous_version().map(ToString::to_string),
            });
        }
    }

    pub(crate) fn apply_settings_bridge_event(
        &mut self,
        event: &ClusterBridgeEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            ClusterBridgeEvent::SettingsSaved { target } => {
                self.optimistic_settings.confirm(*target);
                self.settings_error = None;
            }
            ClusterBridgeEvent::AutostartStatusUpdated { status } => {
                self.settings.autostart_status = Some(status.clone());
            }
            ClusterBridgeEvent::SettingsSaveFailed { target, message } => {
                self.settings_error = Some(message.clone());
                match target {
                    SettingsSaveTarget::ThemePreset => {
                        if let Some(prev_preset) = self.optimistic_settings.rollback_theme_preset()
                        {
                            self.pending_theme_rollback = Some(prev_preset);
                        }
                    }
                    SettingsSaveTarget::ThemeMode => {}
                    SettingsSaveTarget::MaxLogFiles => {
                        if let Some(prev) = self.optimistic_settings.rollback_max_log_files() {
                            self.settings.max_log_files = prev;
                        }
                    }
                    SettingsSaveTarget::CustomKubeconfigPaths => {
                        if let Some(prev) =
                            self.optimistic_settings.rollback_custom_kubeconfig_paths()
                        {
                            self.settings.custom_kubeconfig_paths = prev;
                        }
                    }
                    SettingsSaveTarget::AutoCheckUpdates => {
                        if let Some(prev) = self.optimistic_settings.rollback_auto_check_updates() {
                            self.settings.auto_check_updates = prev;
                        }
                    }
                    SettingsSaveTarget::LaunchOnStartup => {
                        if let Some(prev) = self.optimistic_settings.rollback_launch_on_startup() {
                            self.settings.launch_on_startup = prev;
                        }
                    }
                    SettingsSaveTarget::CloseToTray => {
                        if let Some(prev) = self.optimistic_settings.rollback_close_to_tray() {
                            self.settings.close_to_tray = prev;
                            self.close_to_tray_flag
                                .store(prev, std::sync::atomic::Ordering::SeqCst);
                        }
                    }
                    SettingsSaveTarget::DefaultTerminalShell => {
                        if let Some(prev) =
                            self.optimistic_settings.rollback_default_terminal_shell()
                        {
                            self.settings.default_terminal_shell = prev;
                        }
                    }
                    SettingsSaveTarget::MonoFontFamily => {
                        if let Some(prev) = self.optimistic_settings.rollback_mono_font_family() {
                            self.settings.mono_font_family = prev.clone();
                            Self::apply_mono_font_theme(&prev, cx);
                        }
                    }
                    SettingsSaveTarget::NotificationPreferences => {
                        if let Some(prev) =
                            self.optimistic_settings.rollback_notification_preferences()
                        {
                            self.settings.notification_preferences = prev.clone();
                            self.action_toast.set_notification_preferences(prev);
                        }
                    }
                    SettingsSaveTarget::ProxySettings => {
                        if let Some(prev) = self.optimistic_settings.rollback_proxy_settings() {
                            self.settings.proxy_settings = prev;
                        }
                    }
                    SettingsSaveTarget::KeyboardShortcuts => {
                        if let Some(prev) = self.optimistic_settings.rollback_keyboard_shortcuts() {
                            self.settings.keyboard_shortcuts = prev;
                            crate::state::apply_orbit_keybindings(
                                &self.settings.keyboard_shortcuts,
                                cx,
                            );
                        }
                    }
                    SettingsSaveTarget::GlassPreferences => {
                        if let Some(prev) = self.optimistic_settings.rollback_glass_preferences() {
                            self.settings.glass_preferences = prev.clone();
                            self.pending_glass_rollback = Some(prev);
                        }
                    }
                    SettingsSaveTarget::MotionPreferences => {
                        if let Some(prev) = self.optimistic_settings.rollback_motion_preferences() {
                            self.settings.motion_preferences = prev.clone();
                            Self::apply_motion_theme(&prev, cx);
                        }
                    }
                    SettingsSaveTarget::ClusterCustomization
                    | SettingsSaveTarget::TableConfig
                    | SettingsSaveTarget::ClusterTableFilters => {
                        self.optimistic_settings.rollback_target(*target);
                    }
                }
                self.action_toast
                    .show_error("Settings Save Failed", message.clone());
            }
            _ => {}
        }
    }

    pub(crate) fn visible_workspace_tabs(
        &self,
        _cx: &gpui::App,
    ) -> Vec<crate::navigation::WorkspaceTab> {
        if let Some(cluster_id) = self.state.active_cluster_id.as_deref()
            && let Some(dock) = self.docks.get(cluster_id)
        {
            let tabs = dock.visible_tabs();
            if !tabs.is_empty() {
                return tabs;
            }
        }
        self.tabs.active_tab().into_iter().collect()
    }

    pub(crate) fn visible_workspace_views(
        &self,
        cx: &gpui::App,
    ) -> Vec<crate::navigation::WorkspaceView> {
        if let Some(cluster_id) = self.state.active_cluster_id.as_deref()
            && let Some(dock) = self.docks.get(cluster_id)
        {
            let views = dock.visible_views();
            if !views.is_empty() {
                return views;
            }
        }
        let mut views = Vec::new();
        for tab in self.visible_workspace_tabs(cx) {
            if let crate::navigation::WorkspaceTab::View(view) = tab
                && !views.contains(&view)
            {
                views.push(view);
            }
        }
        if views.is_empty() {
            views.push(self.sidebar.active_view);
        }
        views
    }
}

impl Drop for OrbitShell {
    fn drop(&mut self) {
        let _ = self.command_tx.send(ClusterBridgeCommand::Shutdown);
        if let Ok(mut guard) = self.bridge_thread.lock()
            && let Some(handle) = guard.take()
        {
            let _ = handle.join();
        }
    }
}
